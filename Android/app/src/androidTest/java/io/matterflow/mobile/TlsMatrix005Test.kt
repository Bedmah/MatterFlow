package io.matterflow.mobile

import androidx.test.platform.app.InstrumentationRegistry
import java.net.InetAddress
import java.net.Proxy
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import org.junit.Test
import org.junit.Assert.*

/** Only disposable certificates, reserved test identities and a numeric loopback address. */
class TlsMatrix005Test {
 @Test fun localIssuerMatrix() {
  val context=InstrumentationRegistry.getInstrumentation().targetContext
  check(context.packageName.endsWith(".parityqa")&&Lab.testing)
  val root=HeldCertificate.Builder().certificateAuthority(2).commonName("Offline root").build()
  fun issuer()=HeldCertificate.Builder().certificateAuthority(0).signedBy(root).commonName("Offline intermediate").build()
  val old=issuer()
  val current=issuer()
  fun leaf(parent:HeldCertificate,host:String="127.0.0.1")=
   HeldCertificate.Builder().signedBy(parent).commonName(host).addSubjectAlternativeName(host).build()
  val a=leaf(old)
  val b=leaf(current)
  val locals=listOf(old.certificate,current.certificate)
  val report=mutableListOf<String>()
  val loop=InetAddress.getByAddress(byteArrayOf(127,0,0,1))
  fun exercise(label:String,serverLeaf:HeldCertificate,serverChain:List<X509Certificate>,expected:Boolean,
               local:List<X509Certificate> = locals,policy:Boolean=true) {
   MockWebServer().use { server->
    val keys=HandshakeCertificates.Builder().heldCertificate(serverLeaf,*serverChain.toTypedArray()).build()
    server.useHttps(keys.sslSocketFactory(),false)
    server.enqueue(MockResponse().setBody("ok"))
    server.start(loop,0)
    val base="https://127.0.0.1:"+server.port
    val client=OkHttpClient.Builder().proxy(Proxy.NO_PROXY).callTimeout(4,TimeUnit.SECONDS)
      .retryOnConnectionFailure(false).followRedirects(false).followSslRedirects(false)
      .withAnchor(base,root.certificate,local){policy}.build()
    val req=Request.Builder().url(base+"/test").post("test".toRequestBody()).build()
    val result=runCatching{client.newCall(req).execute().use{it.isSuccessful}}
    client.connectionPool.evictAll()
    val count=server.requestCount
    val accepted=result.getOrDefault(false)
    val pass=accepted==expected&&count==(if(expected)1 else 0)
    val line="$label "+(if(pass)"PASS" else "FAIL")+" accepted=$accepted HTTP=$count "+(result.exceptionOrNull()?.javaClass?.simpleName?:"")
    android.util.Log.i("MF_TLS_005",line)
    report.add(line)
   }
  }
  exercise("leaf_old",a,emptyList(),true)
  exercise("leaf_current",b,emptyList(),true)
  exercise("normal_chain",b,listOf(current.certificate),true)
  exercise("policy_block",b,emptyList(),false,policy=false)
  exercise("wrong_host",leaf(current,"desk.example.test"),emptyList(),false)
  exercise("same_name_wrong_key",b,emptyList(),false,local=listOf(old.certificate))
  exercise("leaf_plus_root_missing_intermediate",b,listOf(root.certificate),true)
  exercise("leaf_plus_other_issuer",b,listOf(old.certificate),true)
  context.openFileOutput("tls-matrix-005.txt",0).bufferedWriter().use{it.write(report.joinToString("\n"))}
  assertTrue(report.joinToString("\n"),report.none{"FAIL" in it})
 }
}
