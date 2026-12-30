package io.matterflow.mobile

import android.content.Context
import kotlinx.coroutines.*
import java.io.Closeable
import android.util.Log
import okhttp3.*
import okhttp3.mockwebserver.*
import okhttp3.tls.*
import java.net.InetAddress
import java.util.concurrent.TimeUnit
import java.util.concurrent.CountDownLatch

// Only runs in the isolated lab, using disposable in-memory keys and loopback.
internal object TlsChecks {
 fun run(ctx:Context){
  try{
   val embedded=verifiedRoot(ctx.resources.openRawResource(R.raw.russian_trusted_root).use{it.readBytes()})
   val ca=HeldCertificate.Builder().certificateAuthority(1).commonName("Test CA").build()
   fun leaf(dns:String="127.0.0.1",expired:Boolean=false):HeldCertificate {
    val builder=HeldCertificate.Builder().signedBy(ca).commonName(dns).addSubjectAlternativeName(dns)
    if(expired)builder.validityInterval(1000000000000L,1010000000000L)
    return builder.build()
   }
   fun checkTls(label:String,cert:HeldCertificate,enable:Boolean=true,policy:Boolean=true,other:Boolean=false,expected:Boolean=false,wss:Boolean=false,issuers:List<java.security.cert.X509Certificate> = emptyList()){
    MockWebServer().use{server->
     val accepted=CountDownLatch(1)
     val keys=HandshakeCertificates.Builder().heldCertificate(cert).build()
     server.useHttps(keys.sslSocketFactory(),false)
     server.enqueue(if(!wss)MockResponse().setBody("ok")else MockResponse().withWebSocketUpgrade(object:WebSocketListener(){}))
     server.start(InetAddress.getByName("127.0.0.1"),0)
     val base="https://127.0.0.1:"+server.port
     val client=OkHttpClient.Builder().callTimeout(4,TimeUnit.SECONDS).apply {
      if(enable)withAnchor(base,if(other)embedded else ca.certificate,issuers){policy}
     }.build()
     val result=runCatching{
      val request=Request.Builder().url(base+"/test").build()
      if(wss){
       val ws=client.newWebSocket(request,object:WebSocketListener(){
        override fun onOpen(webSocket:WebSocket,response:Response){accepted.countDown();webSocket.close(1000,null)}
       })
       val ready=accepted.await(4,TimeUnit.SECONDS);ws.cancel();ready
      }else client.newCall(request).execute().use{it.isSuccessful}
     }
     if(label=="trusted"){
      check(client.connectionPool.idleConnectionCount()>0)
      var closedOffMain=false
      runBlocking {
       withContext(Dispatchers.Main){
        releaseTransport(null,Closeable{
         client.connectionPool.evictAll()
         closedOffMain=android.os.Looper.myLooper()!=android.os.Looper.getMainLooper()
        }).join()
       }
      }
      check(closedOffMain&&client.connectionPool.connectionCount()==0)
      Log.i("MF_TLS_QA","logout-idle-socket PASS")
     }else client.connectionPool.evictAll()
     val ok=result.getOrDefault(false)==expected && (expected||server.requestCount==0)
     val reason=if(ok)"" else result.exceptionOrNull()?.causes()?.joinToString(">"){it.javaClass.simpleName+":"+it.message?.take(90)}
     Log.i("MF_TLS_QA",label+" "+if(ok)"PASS" else "FAIL "+reason)
    }
   }
   val issuer=HeldCertificate.Builder().certificateAuthority(0).signedBy(ca).commonName("Intermediate").build()
   val chainLeaf=HeldCertificate.Builder().signedBy(issuer).commonName("127.0.0.1").addSubjectAlternativeName("127.0.0.1").build()
   checkTls("incomplete",chainLeaf)
   checkTls("completed",chainLeaf,issuers=listOf(issuer.certificate),expected=true)
   checkTls("not-anchor",chainLeaf,issuers=listOf(issuer.certificate),other=true)
   checkTls("disabled",chainLeaf,issuers=listOf(issuer.certificate),policy=false)
   val valid=leaf()
   checkTls("system-only",valid,enable=false)
   checkTls("trusted",valid,expected=true)
   checkTls("policy",valid,policy=false)
   checkTls("different-root",valid,other=true)
   checkTls("wrong-name",leaf("other.example.test"))
   checkTls("expired",leaf(expired=true))
   checkTls("wss",valid,expected=true,wss=true)
   Log.i("MF_TLS_QA","complete")
  }catch(e:Exception){Log.e("MF_TLS_QA","lab error "+e.javaClass.simpleName+" "+e.message?.take(100))}
 }
}

