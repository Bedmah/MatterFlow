package io.matterflow.mobile

import org.junit.Test
import org.junit.Assert.*
import java.io.File
import java.net.*
import java.security.cert.*
import javax.net.ssl.*
import org.json.JSONObject

class ServerTlsTest {
 @Test fun integrity(){
  val der=File("src/main/res/raw/russian_trusted_root.der").readBytes()
  val ca=verifiedRoot(der)
  assertTrue(ca.subjectX500Principal.name.contains("Russian Trusted Root CA"))
  der[12]=(der[12].toInt() xor 1).toByte()
  assertThrows(CertificateException::class.java){verifiedRoot(der)}
 }
 @Test fun defaultOffAndSavedPerSession(){
  val a=Session("https://example.test","token",Person("a","u","User"),"t")
  assertFalse(a.encoded().getBoolean("embedded_root"))
  assertTrue(a.copy(embedded=true).encoded().getBoolean("embedded_root"))
  assertEquals(a.scope,a.copy(embedded=true).scope)
  assertFalse(JSONObject().optBoolean("embedded_root",false))
 }
 @Test fun trustFailuresAreDistinct(){
  val missing=CertificateException(CertPathValidatorException("Trust anchor for certification path not found."))
  assertTrue(missing.missingAnchor())
  for(failure in listOf(CertificateException("denied"),CertificateExpiredException(),SSLPeerUnverifiedException("wrong name"),CertPathValidatorException("blocked"))){
   assertFalse(failure.missingAnchor())
  }
  assertThrows(IllegalArgumentException::class.java){
   clientForTest("http://example.test")
  }
 }
 private fun clientForTest(url:String){
  val root=verifiedRoot(File("src/main/res/raw/russian_trusted_root.der").readBytes())
  okhttp3.OkHttpClient.Builder().withAnchor(url,root){true}
 }
 @Test fun loginErrors(){
  val secret="do-not-render"
  val messages=listOf(UnknownHostException(secret),SocketTimeoutException(secret),SSLPeerUnverifiedException(secret),
   CertificateExpiredException(secret),Remote(401),Remote(403),Remote(302),Remote(404)).map(::loginProblem)
  assertEquals(8,messages.distinct().size)
  assertTrue(messages.all{it.isNotBlank()&&!it.contains(secret)})
 }
}

