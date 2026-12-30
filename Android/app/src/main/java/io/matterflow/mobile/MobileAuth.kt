package io.matterflow.mobile

import android.content.Context
import android.content.Intent
import android.net.Uri
import okhttp3.HttpUrl.Companion.toHttpUrl
import java.net.URI
import java.net.URLDecoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

internal const val APP_CALLBACK="io.matterflow.mobile://oauth/callback"
private fun url64(b:ByteArray)=Base64.getUrlEncoder().withoutPadding().encodeToString(b)
private fun randomText()=url64(ByteArray(32).also{SecureRandom().nextBytes(it)})

// One pending interactive login, never written to disk or placed in a Bundle.
internal class AuthAttempt(val site:String,val clientId:String,val embedded:Boolean,private val started:Long){
 init{
  require(site.toHttpUrl().isHttps&&site==origin(site))
  require(clientId.matches(Regex("[a-zA-Z0-9._-]{3,128}")))
 }
 private val state=randomText()
 val verifier=randomText()
 private var used=false
 fun requestUrl()=(site+"/oauth/authorize").toHttpUrl().newBuilder()
  .addQueryParameter("client_id",clientId)
  .addQueryParameter("response_type","code")
  .addQueryParameter("redirect_uri",APP_CALLBACK)
  .addQueryParameter("state",state)
  .addQueryParameter("code_challenge",url64(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray())))
  .addQueryParameter("code_challenge_method","S256").build()
 fun takeCode(raw:String,now:Long):String?{
  if(used||now-started !in 0L..300000L||raw.length>4096||raw.substringBefore('?')!=APP_CALLBACK||'#' in raw)return null
  return runCatching{
   val pairs=URI(raw).rawQuery.split('&').map{part->
    URLDecoder.decode(part.substringBefore('='),"UTF-8") to URLDecoder.decode(part.substringAfter('=',""),"UTF-8")
   }
   if(pairs.map{it.first}.distinct().size!=pairs.size)return null
   val data=pairs.toMap()
   if(data["state"]!=state)return null
   used=true
   if("error" in data)null else data["code"]?.takeIf{it.matches(Regex("[a-zA-Z0-9._~-]{1,2048}"))}
  }.getOrNull()
 }
}
internal fun webClientsInput(value:String):List<String>{
 val clients=value.lines().filter{it.isNotBlank()}.map{origin(it)}.distinct()
 require(clients.size<=8)
 return clients
}
internal fun secureTab(ctx:Context,url:String):Boolean{
 val uri=Uri.parse(url)
 if(uri.scheme!="https"||uri.host.isNullOrBlank()||uri.userInfo!=null)return false
 val i=Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE)
 val options=android.os.Bundle()
 options.putBinder("android.support.customtabs.extra.SESSION",null)
 options.putBoolean("android.support.customtabs.extra.EXTRA_ENABLE_INSTANT_APPS",false)
 i.putExtras(options)
 return runCatching{ctx.startActivity(i);true}.getOrDefault(false)
}
