package io.matterflow.mobile

import android.content.Context
import android.content.RestrictionsManager
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import java.net.Socket
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.*
import javax.net.ssl.*

internal const val ROOT_HASH="d26d2d0231b7c39f92cc738512ba54103519e4405d68b5bd703e9788ca8ecf31"

internal fun embeddedRootAllowed(ctx:Context):Boolean = runCatching {
 ctx.getSystemService(RestrictionsManager::class.java).applicationRestrictions
  .getBoolean("allow_embedded_root",true)
}.getOrDefault(false)

internal fun verifiedRoot(bytes:ByteArray):X509Certificate {
 val digest=MessageDigest.getInstance("SHA-256").digest(bytes).joinToString(""){"%02x".format(it)}
 if(digest!=ROOT_HASH)throw CertificateException("Unexpected root")
 val root=CertificateFactory.getInstance("X.509").generateCertificate(bytes.inputStream()) as X509Certificate
 if(root.basicConstraints<0)throw CertificateException("Not a CA")
 root.verify(root.publicKey)
 root.checkValidity()
 return root
}

internal fun Throwable.causes()=generateSequence(this){it.cause}.take(12)

internal fun Throwable.missingAnchor():Boolean {
 val path=causes().filterIsInstance<CertPathValidatorException>().firstOrNull()?:return false
 return path.reason.toString()=="NO_TRUST_ANCHOR" ||
  (path.reason==CertPathValidatorException.BasicReason.UNSPECIFIED &&
   path.message.orEmpty().startsWith("Trust anchor for certification path not found"))
}

// Issuers are chain elements only. The existing root remains the sole extra trust anchor.
internal fun bundledIssuers(ctx:Context,root:X509Certificate):List<X509Certificate> =
 listOf(R.raw.russian_trusted_sub_2022 to "bbbde2103e790b999ec62bd03cf625a5a2e7c316e10afe6a490eedead8b3fd9b",
        R.raw.russian_trusted_sub_2024 to "2155785036c900dbb5f1bb2a1569c80c55595bd6bf94867a29bbddbc7d88a3f2").mapNotNull{(id,digest)->
  runCatching{
   val bytes=ctx.resources.openRawResource(id).use{it.readBytes()}
   require(MessageDigest.getInstance("SHA-256").digest(bytes).joinToString(""){"%02x".format(it)}==digest)
   val issuer=CertificateFactory.getInstance("X.509").generateCertificate(bytes.inputStream()) as X509Certificate
   require(issuer.basicConstraints>=0&&issuer.issuerX500Principal==root.subjectX500Principal)
   issuer.verify(root.publicKey)
   issuer.checkValidity()
   issuer
  }.getOrNull()
 }

internal fun completeChain(chain:Array<X509Certificate>,issuers:List<X509Certificate>):Array<X509Certificate>{
 val leaf=chain.firstOrNull()?:return chain
 return issuers.firstOrNull{ca->
  leaf.issuerX500Principal==ca.subjectX500Principal&&runCatching{ca.checkValidity();leaf.verify(ca.publicKey)}.isSuccess
 }?.let{if(it in chain)chain else chain+it}?:chain
}

private fun manager(store:KeyStore?):X509TrustManager {
 val factory=TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
 factory.init(store)
 return factory.trustManagers.filterIsInstance<X509TrustManager>().single()
}

// Each instance belongs to a single Mattermost client. No global trust or hostname overrides.
internal class ScopedTrust(
 private val origin:HttpUrl,
 private val anchor:X509Certificate,
 private val allowed:()->Boolean,
 private val issuers:List<X509Certificate> = emptyList()
):X509ExtendedTrustManager(){
 private val platform=manager(null)
 private val extra=manager(KeyStore.getInstance(KeyStore.getDefaultType()).apply{
  load(null,null);setCertificateEntry("local-root",anchor)
 })
 override fun getAcceptedIssuers()=platform.acceptedIssuers
 override fun checkClientTrusted(chain:Array<X509Certificate>,auth:String)=platform.checkClientTrusted(chain,auth)
 override fun checkClientTrusted(chain:Array<X509Certificate>,auth:String,socket:Socket)=
  if(platform is X509ExtendedTrustManager)platform.checkClientTrusted(chain,auth,socket)else platform.checkClientTrusted(chain,auth)
 override fun checkClientTrusted(chain:Array<X509Certificate>,auth:String,engine:SSLEngine)=
  if(platform is X509ExtendedTrustManager)platform.checkClientTrusted(chain,auth,engine)else platform.checkClientTrusted(chain,auth)
 // A peer without a verified connection context can only use normal system trust.
 override fun checkServerTrusted(chain:Array<X509Certificate>,auth:String)=platform.checkServerTrusted(chain,auth)
 override fun checkServerTrusted(chain:Array<X509Certificate>,auth:String,engine:SSLEngine)=
  if(platform is X509ExtendedTrustManager)platform.checkServerTrusted(chain,auth,engine)else platform.checkServerTrusted(chain,auth)
 override fun checkServerTrusted(chain:Array<X509Certificate>,auth:String,socket:Socket){
  try{
   if(platform is X509ExtendedTrustManager)platform.checkServerTrusted(chain,auth,socket)
   else platform.checkServerTrusted(chain,auth)
  }catch(failure:CertificateException){
   if(!failure.missingAnchor())throw failure
   val peer=(socket as? SSLSocket)?.handshakeSession?:throw failure
   if(!origin.isHttps||!origin.host.equals(peer.peerHost,true)||origin.port!=peer.peerPort||!allowed())throw failure
   anchor.checkValidity()
   chain.forEach{it.checkValidity()}
   val completed=completeChain(chain,issuers)
   if(extra is X509ExtendedTrustManager)extra.checkServerTrusted(completed,auth,socket)
   else extra.checkServerTrusted(completed,auth)
  }
 }
}

internal fun OkHttpClient.Builder.withAnchor(base:String,anchor:X509Certificate,issuers:List<X509Certificate> = emptyList(),allowed:()->Boolean):OkHttpClient.Builder {
 val origin=base.toHttpUrl()
 require(origin.isHttps)
 val trust=ScopedTrust(origin,anchor,allowed,issuers)
 val tls=SSLContext.getInstance("TLS").apply{init(null,arrayOf(trust),null)}
 return sslSocketFactory(tls.socketFactory,trust).addInterceptor { c->
  val dest=c.request().url
  require(dest.isHttps&&dest.host==origin.host&&dest.port==origin.port)
  c.proceed(c.request())
 }
}

internal fun loginProblem(t:Throwable):String {
 val causes=t.causes().toList()
 return when {
  causes.any{it is CertificateExpiredException || it is CertificateNotYetValidException ||
   it is CertPathValidatorException && it.reason.toString() in setOf("EXPIRED","NOT_YET_VALID")} ->
   "Сертификат вне срока действия. Проверьте дату и время телефона."
  causes.any{it is SSLPeerUnverifiedException}->"Сертификат не соответствует адресу сервера. Проверьте адрес."
  t.missingAnchor()->"Android не доверяет цепочке сертификатов. Проверьте адрес и сертификаты сервера."
  causes.any{it is SSLException || it is CertificateException}->"Не удалось подтвердить защищённое соединение. Проверьте сертификат сервера."
  t is java.net.UnknownHostException->"Не найден адрес сервера. Проверьте написание, DNS и VPN."
  t is java.net.SocketTimeoutException->"Сервер не ответил вовремя. Проверьте сеть и VPN."
  t is java.net.ConnectException->"Не удалось подключиться к серверу. Проверьте адрес, сеть и VPN."
  t is org.json.JSONException->"Сервер вернул неожиданный ответ. Проверьте адрес Mattermost и способ входа."
  t is Remote->when(t.status){
   in 300..399->"Сервер перенаправляет запрос. Введите конечный адрес Mattermost. Для SSO выберите «Войти через браузер»."
   400,401->"Сервер отклонил вход. Проверьте логин, пароль, код MFA или токен."
   403->"Сервер запретил доступ. Проверьте права и доступный способ входа."
   404->"Не найден API Mattermost. Проверьте адрес и путь к серверу."
   else->problem(t)+" (HTTP "+t.status+")"
  }
  else->problem(t)
 }
}

