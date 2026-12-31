package io.matterflow.mobile

import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import kotlinx.coroutines.*
import okhttp3.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import okio.BufferedSink
import org.json.*
import java.io.*
import java.security.KeyStore
import java.util.concurrent.TimeUnit
import javax.crypto.*
import javax.crypto.spec.GCMParameterSpec

fun obj(vararg values:Pair<String,Any?>)=JSONObject().apply { values.forEach { put(it.first,it.second) } }
fun JSONObject.s(k:String)=optString(k,"").takeUnless { it=="null" }.orEmpty()
fun JSONObject.o(k:String)=optJSONObject(k)?:JSONObject()
fun JSONObject.a(k:String)=optJSONArray(k)?:JSONArray()
fun JSONArray.rows()=(0 until length()).mapNotNull{ optJSONObject(it) }
fun JSONArray.strings()=(0 until length()).mapNotNull{ optString(it,"").takeIf(String::isNotBlank) }
fun String.seg():String { require(matches(Regex("[A-Za-z0-9_+-]{1,128}")));return this }
fun origin(input:String,lab:Boolean=false):String {
 val text=input.trim().trimEnd('/')
 val u=(if(text.contains("://")) text else "https://"+text).toHttpUrlOrNull()?:throw IllegalArgumentException()
 require(u.username.isEmpty()&&u.password.isEmpty()&&u.fragment==null&&u.query==null)
 require(u.isHttps || (lab&&Lab.testing&&u.toString().trimEnd('/')==Lab.base))
 return u.toString().trimEnd('/')
}
class Remote(val status:Int,val retryMillis:Long=0):IOException()
class Limit:IOException()
fun problem(t:Throwable)=when(t) {
 is FolderConflict->"Папки изменились. Проверьте список и повторите действие."
 is Remote -> when(t.status){401->"Проверьте данные для входа или войдите заново";403->"Сервер не разрешил это действие";404->"Данные недоступны";413->"Превышен размер файла";429->"Слишком много запросов. Попробуйте позже";else->"Сервер вернул ошибку "+t.status}
 is Limit->"Превышен лимит размера или количества файлов"
 is javax.net.ssl.SSLException->"Не удалось подтвердить сертификат сервера"
 is IllegalArgumentException->"Проверьте адрес HTTPS и введённые данные"
 is SecurityException->"Нет доступа к файлу"
 is IOException->"Нет связи с сервером. Проверьте сеть и VPN"
 else->"Не удалось обработать данные"
}

class SafeStore(context:Context) {
 private val file=context.getSharedPreferences("private",0)
 private val alias="matterflow.local.v1"
 private val key:SecretKey by lazy {
   val ks=KeyStore.getInstance("AndroidKeyStore").apply {load(null)}
   ks.getKey(alias,null) as? SecretKey ?: KeyGenerator.getInstance("AES","AndroidKeyStore").apply {
    init(KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
   }.generateKey()
 }
 internal fun mediaCipher(file:File,iv:ByteArray?=null):Cipher=Cipher.getInstance("AES/GCM/NoPadding").apply{
  if(iv==null)init(Cipher.ENCRYPT_MODE,key) else init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,iv))
  updateAAD(("draft-media/"+file.name).toByteArray())
 }
 @Synchronized fun write(id:String,data:String) {
   if(data.isEmpty()){file.edit().remove(id).apply();return}
   val c=Cipher.getInstance("AES/GCM/NoPadding")
   c.init(Cipher.ENCRYPT_MODE,key)
   c.updateAAD(id.toByteArray())
   val bytes=c.iv+c.doFinal(data.toByteArray())
   file.edit().putString(id,Base64.encodeToString(bytes,Base64.NO_WRAP)).apply()
 }
 @Synchronized fun read(id:String):String {
   val bytes=Base64.decode(file.getString(id,null)?:return "",Base64.DEFAULT)
   val c=Cipher.getInstance("AES/GCM/NoPadding")
   c.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,bytes,0,12))
   c.updateAAD(id.toByteArray())
   return c.doFinal(bytes,12,bytes.size-12).decodeToString()
 }
 @Synchronized fun ids(prefix:String)=file.all.keys.filter{it.startsWith(prefix)}
 @Synchronized fun removeScope(prefix:String){val e=file.edit();file.all.keys.filter{it.startsWith(prefix)}.forEach{e.remove(it)};e.apply()}
}

data class Pick(val uri:Uri,val name:String,val size:Long,val mime:String,val source:Original?=null,val copyBytes:ByteArray?=null,
 val stored:File?=null,val vaultId:String=java.util.UUID.randomUUID().toString())
data class Original(val file:String,val post:String,val channel:String)
class Api(val base:String,private var token:String="",private val jira:Boolean=false,trustContext:Context?=null):java.io.Closeable {
 private val anchorContext=trustContext?.also{require(!jira)}
 @Volatile private var closed=false
 private var extraEnabled=anchorContext?.let(::embeddedRootAllowed)==true
 @Volatile private var client:OkHttpClient=makeClient(extraEnabled)

 private fun makeClient(enable:Boolean):OkHttpClient{
  lateinit var selected:OkHttpClient
  selected=OkHttpClient.Builder().connectTimeout(12,TimeUnit.SECONDS).readTimeout(35,TimeUnit.SECONDS)
   .writeTimeout(90,TimeUnit.SECONDS).followRedirects(false).followSslRedirects(false).retryOnConnectionFailure(false)
   .addInterceptor{chain->
    // A media call or a socket may have been created before a policy change but not started yet.
    if(closed||client!==selected)throw IOException("Transport retired")
    chain.proceed(chain.request())
   }.apply{
    if(enable){
     val context=requireNotNull(anchorContext)
     val anchor=context.resources.openRawResource(R.raw.russian_trusted_root).use{verifiedRoot(it.readBytes())}
     withAnchor(base,anchor,bundledIssuers(context,anchor)){embeddedRootAllowed(context)}
    }
   }.build()
  return selected
 }
 private fun retire(old:OkHttpClient){
  try{old.dispatcher.cancelAll()}finally{old.connectionPool.evictAll()}
 }
 // Call on IO. A new TLS context also discards previously negotiated TLS sessions.
 internal fun rotateTrust(allowed:Boolean):Boolean{
  val old=synchronized(this){
   if(closed||anchorContext==null||allowed==extraEnabled)return false
   val previous=client
   client=makeClient(allowed)
   extraEnabled=allowed
   previous
  }
  retire(old)
  return true
 }
 private fun request(route:String):Request.Builder {
  val prefix=base+if(jira)"/rest/api/2/" else "/api/v4/"
  val b=Request.Builder().url(prefix+route)
  require(b.build().url.toString().startsWith(prefix))
  if(token.isNotBlank())b.header("Authorization","Bearer "+token)
  return b
 }
 override fun close(){
  val old=synchronized(this){if(closed)return;closed=true;client}
  retire(old)
 }
 fun stream(events:WebSocketListener):WebSocket=client.newBuilder().pingInterval(35,TimeUnit.SECONDS).build()
  .newWebSocket(request("websocket").build(),events)
 fun handshake()=obj("seq" to 1,"action" to "authentication_challenge","data" to obj("token" to token)).toString()
 internal fun exchange(attempt:AuthAttempt,code:String):String{
  require(!jira&&token.isBlank()&&attempt.site==base)
  val form=FormBody.Builder().add("client_id",attempt.clientId).add("grant_type","authorization_code")
   .add("redirect_uri",APP_CALLBACK).add("code",code).add("code_verifier",attempt.verifier).build()
  val request=Request.Builder().url(base+"/oauth/access_token").post(form).build()
  return call(request,20).use{
   val result=JSONObject(it.bytes(65536).decodeToString())
   require(result.s("token_type").ifBlank{"Bearer"}.equals("bearer",true))
   result.getString("access_token").also{value->require(value.length in 1..8192&&value.all{it in '!'..'~'});token=value}
  }
 }
 internal fun createMeeting(channel:String,root:String,sound:Boolean):String?{
  require(!jira&&token.isNotBlank()&&(base.startsWith("https://")||Lab.testing&&base.startsWith("http://127.0.0.1:")))
  val data=obj("channel_id" to channel.seg(),"topic" to "","root_id" to root.ifBlank{""}.also{if(it.isNotBlank())it.seg()},"call_everyone" to sound)
  val req=Request.Builder().url(base+"/plugins/"+TALK_PLUGIN+"/api/v1/meetings")
   .header("Authorization","Bearer "+token).post(json(data)).build()
  return call(req,18).use{meetingResponse(it.bytes(65536).decodeToString())}
 }
 fun authenticate(login:String,pass:String,otp:String):String {
  if(pass.isNotEmpty()){
   val body=obj("login_id" to login.trim(),"password" to pass,"token" to otp.trim())
   call(request("users/login").post(json(body)).build()).use {
    token=it.header("Token")?.takeIf{it.isNotBlank()}?:throw Remote(401)
   }
  }
  require(token.isNotBlank())
  return token
 }
 private fun json(body:Any)=body.toString().toRequestBody("application/json; charset=utf-8".toMediaType())
 private fun call(req:Request,timeoutSeconds:Long=0):Response {
  val pending=client.newCall(req)
  if(timeoutSeconds>0)pending.timeout().timeout(timeoutSeconds,TimeUnit.SECONDS)
  val r=pending.execute()
  if(!r.isSuccessful){
   val wait=r.header("Retry-After")?.toLongOrNull()?.coerceIn(0,86400)?.times(1000L)?:0L
   r.close();throw Remote(r.code,wait)
  }
  return r
 }
 private fun Response.bytes(limit:Int):ByteArray {
  val stream=body?:throw IOException()
  if(stream.contentLength()>limit)throw Limit()
  val source=stream.source()
  if(source.request(limit+1L))throw Limit()
  return source.readByteArray()
 }
 fun raw(path:String,method:String="GET",body:Any=JSONObject(),deadline:Long=0):String {
  val b=request(path)
  when(method){"POST"->b.post(json(body));"PUT"->b.put(json(body));"DELETE"->b.delete();"GET"->Unit;else->error("method")}
  return call(b.build(),deadline).use{it.bytes(12*1024*1024).decodeToString()}
 }
 fun get(path:String)=JSONObject(raw(path))
 fun progressSnapshot(path:String)=call(request(path).build(),6).use{
  JSONObject(it.bytes(256*1024).decodeToString())
 }
 fun dmBoundary(dm:Direct):Boundary?{
  require(!jira&&token.isNotBlank())
  val route=base+"/plugins/io.github.686f6c61.read-receipts/seen/"+dm.channel.seg()
  val request=Request.Builder().url(route).header("Authorization","Bearer "+token).build()
  require(request.url.toString()==route)
  return call(request,5).use{if(it.code==204)null else dm.plugin(JSONObject(it.bytes(4096).decodeToString()))}
 }
 fun array(path:String)=JSONArray(raw(path)).rows()
 fun post(path:String,data:Any)=JSONObject(raw(path,"POST",data))
 fun people(ids:Collection<String>)=ids.filter{it.isNotEmpty()}.distinct().chunked(100).flatMap {
  JSONArray(raw("users/ids","POST",JSONArray(it))).rows().map(::person)
 }
 fun noticeAvatar(id:String)=call(request("users/"+id.seg()+"/image").build(),4).use{it.bytes(1024*1024)}
 fun picture(path:String,limit:Int=24*1024*1024)=call(request(path).build()).use{it.bytes(limit)}
 internal fun jiraImage(file:JSONObject,limit:Int):ByteArray {
  require(jira)
  val url=requireNotNull(safeJiraFile(base,file))
  return call(Request.Builder().url(url).header("Authorization","Bearer "+token).build()).use{it.bytes(limit)}
 }
 internal fun jiraDownload(file:JSONObject,out:OutputStream){
  require(jira)
  val url=requireNotNull(safeJiraFile(base,file))
  val req=Request.Builder().url(url).header("Authorization","Bearer "+token).build()
  call(req).use{response->response.body!!.byteStream().use{it.copyTo(out)}}
 }
 internal fun mediaCall(file:FileRef,start:Long,end:Long?=null,plain:Boolean=false):Call{
  require(!jira&&start>=0&&(end==null||end>=start))
  val r=request("files/"+file.id.seg()).header("Accept-Encoding","identity")
  if(!plain)r.header("Range","bytes=$start-"+(end?.toString()?:""))
  return client.newCall(r.build())
 }
 fun download(id:String,out:OutputStream){
  call(request("files/"+id.seg()).build()).use { r -> r.body!!.byteStream().use{it.copyTo(out)} }
 }
 fun upload(context:Context,ch:String,f:Pick,limit:Long,progress:(Long)->Unit):String {
  val part=object:RequestBody(){
   override fun contentType()=runCatching{f.mime.toMediaType()}.getOrNull()
   override fun contentLength()=if(f.size>=0) f.size else -1
   override fun writeTo(sink:BufferedSink){
    val buf=ByteArray(65536)
    val stream=if(f.stored!=null||f.copyBytes!=null)f.mediaBytes(context)!!.inputStream() else if(f.source==null)context.contentResolver.openInputStream(f.uri) else {
     check(!jira)
     val res=call(request("files/"+f.source.file.seg()).header("Accept-Encoding","identity").build())
     val payload=res.body
     if(payload==null||res.code!=200||payload.contentLength()>limit){res.close();throw IOException()}
     payload.byteStream()
    }
    (stream?:throw IOException()).use {input->
     var count=0L
     while(true){val n=input.read(buf);if(n<0)break;count+=n;if(count>limit)throw Limit();sink.write(buf,0,n);progress(count)}
     if(f.size>=0&&count!=f.size)throw IOException()
    }
   }
  }
  val data=MultipartBody.Builder().setType(MultipartBody.FORM).addFormDataPart("channel_id",ch)
   .addFormDataPart("files",f.name.replace(Regex("[\\\\/\r\n]"),"_"),part).build()
  return call(request("files").post(data).build()).use{
   JSONObject(it.bytes(1024*1024).decodeToString()).getJSONArray("file_infos").getJSONObject(0).getString("id").seg()
  }
 }
}
data class Person(val id:String,val login:String,val name:String,val position:String="",val mail:String="",val nick:String="",val mood:Mood?=null,val zone:String="",val showActivity:Boolean=false,
 val first:String=name.takeUnless{it==login}.orEmpty(),val last:String="",val bot:Boolean=false,val inactive:Boolean=false){
 val original get()=(first+" "+last).trim().ifBlank{login}
}
fun person(o:JSONObject):Person {
 val username=o.s("username")
 return Person(o.getString("id"),username,(o.s("first_name")+" "+o.s("last_name")).trim().ifBlank{username},o.s("position"),o.s("email"),o.s("nickname"),mood(o.o("props")),userZone(o.o("timezone")),!o.optBoolean("is_bot")&&o.o("props").optBoolean("show_last_active",true),o.s("first_name"),o.s("last_name"),o.optBoolean("is_bot"),o.optLong("delete_at")>0)
}
data class Room(val id:String,val kind:String,val name:String,val title:String,val time:Long,val peer:String,val unread:Int,val mentions:Int,val seen:Long,val muted:Boolean,val admin:Boolean,val header:String,val purpose:String,val push:String,val rootTime:Long=0)
fun room(c:JSONObject,m:JSONObject,me:String,flatDM:Boolean=true):Room {
 val type=c.s("type")
 val peer=if(type=="D") c.s("name").split("__").firstOrNull{it!=me}?:me else ""
 val root=c.optLong("total_msg_count_root")>0&&m.has("msg_count_root")&&!inlineEnabled(flatDM,type)
 val total=c.optLong(if(root)"total_msg_count_root" else "total_msg_count")
 val read=m.optLong(if(root)"msg_count_root" else "msg_count")
 val mentions=m.optInt(if(root)"mention_count_root" else "mention_count")
 return Room(c.getString("id"),type,c.s("name"),c.s("display_name"),c.optLong("last_post_at"),peer,
  if(m.length()==0)0 else maxOf(mentions,(total-read).coerceIn(0,99999).toInt()),mentions,m.optLong("last_viewed_at"),
  m.o("notify_props").s("mark_unread")=="mention",m.optBoolean("scheme_admin")||"channel_admin" in m.s("roles").split(" "),c.s("header"),c.s("purpose"),m.o("notify_props").s("push"),c.optLong("last_root_post_at"))
}
data class FileRef(val id:String,val name:String,val size:Long,val image:Boolean,val mime:String="")
data class Post(val id:String,val ch:String,val uid:String,val time:Long,val text:String,val root:String,val count:Int,val pinned:Boolean,val edited:Boolean,val deleted:Boolean,val files:List<FileRef>,val reacts:Map<String,List<String>>,val event:ChannelEvent?=null,val kind:String="",val ack:Set<String> = emptySet(),val follows:Boolean?=null,val cards:List<PostCard> = emptyList(),val meeting:String?=null) {
 fun tombstone()=copy(text="",cards=emptyList(),meeting=null,event=null,ack=emptySet(),deleted=true,files=emptyList(),reacts=emptyMap(),edited=false,pinned=false)
}
internal fun attachment(id:String,f:JSONObject):FileRef{
 val mime=f.s("mime_type")
 return FileRef(id,f.s("name").ifBlank{"Вложение"},f.optLong("size"),mime.startsWith("image/",true),mime)
}
fun post(o:JSONObject):Post {
 val meta=o.o("metadata")
 val info=meta.a("files").rows().associateBy{it.s("id")}
 val files=(o.a("file_ids").strings()+info.keys).distinct().map { id ->
  id.seg();val f=info[id]?:JSONObject()
  attachment(id,f)
 }
 val reactions=meta.a("reactions").rows().groupBy({it.s("emoji_name")},{it.s("user_id")})
 val event=if(files.isEmpty())channelEvent(o)else null
 val cards=if(event!=null||o.optLong("delete_at")>0)emptyList() else postCards(o,files.isEmpty()&&o.s("message").isBlank())
 val p=Post(o.getString("id"),o.getString("channel_id"),o.s("user_id"),o.optLong("create_at"),o.s("message"),o.s("root_id"),o.optInt("reply_count"),o.optBoolean("is_pinned"),o.optLong("edit_at")>0,false,files,reactions,event,o.s("type"),meeting=meetingPost(o),cards=cards,follows=if(o.isNull("is_following"))null else o.optBoolean("is_following"))
 return if(o.optLong("delete_at")>0)p.tombstone() else if(meta.has("acknowledgements"))p.copy(ack=acknowledgements(meta,p)) else p
}
fun page(o:JSONObject):List<Post> {
 val items=o.o("posts")
 return items.keys().asSequence().mapNotNull{items.optJSONObject(it)?.let(::post)}.sortedByDescending{it.time}.toList()
}
data class Team(val id:String,val name:String,val slug:String)
data class Session(val base:String,val key:String,val user:Person,val team:String,val embedded:Boolean=false) {
 val scope get()=java.security.MessageDigest.getInstance("SHA-256").digest(base.toByteArray()).joinToString(""){"%02x".format(it)}+"_"+user.id+"_"
 fun encoded()=obj("base" to base,"token" to key,"id" to user.id,"username" to user.login,"first_name" to user.first,"last_name" to user.last,"is_bot" to user.bot,"team" to team,"embedded_root" to embedded)
}
fun Api.loadRooms(team:String,me:String,flatDM:Boolean=true,sidebarNeeded:Boolean=true):Pair<List<Room>,List<Folder>?> {
 val url="users/me/teams/"+team.seg()+"/channels"
 val channels=array(url).filter{c->
  c.optLong("delete_at")==0L&&(c.s("type") in listOf("D","G")||c.s("team_id").ifBlank{team}==team)
 }.distinctBy{it.s("id")}
 val rows=array(url+"/members").filter{it.s("user_id")==me}
 val members=rows.associateBy{it.s("channel_id")}
 if(members.size!=rows.size)throw IOException("Ambiguous channel memberships")
 val rooms=channels.filter{members.containsKey(it.s("id"))}.map{room(it,members.getValue(it.s("id")),me,flatDM)}
 if(channels.size!=rooms.size)throw IOException("Missing channel memberships")
 val folders=if(sidebarNeeded)runCatching{sidebar(get(url+"/categories"),me,team)}.getOrNull()else null
 return rooms to folders
}
