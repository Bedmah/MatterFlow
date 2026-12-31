package io.matterflow.mobile

import androidx.compose.runtime.*
import kotlinx.coroutines.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.json.*
import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Offline JVM harness. No Android app, disk preferences, real tokens or network.
 * Build Flow without constructing Android services, initialize its relevant state.
 * Production Flow.reload/upsert/read, Api.get/raw and parsers run unmodified.
 * The OkHttp application interceptor always terminates before DNS/socket creation.
 */
class EnterRaceTest {
 private fun row(n:Int)=obj("id" to "p$n","channel_id" to "c","user_id" to "u","create_at" to n,"message" to "line$n")
 private fun data(vararg rows:JSONObject)=obj("order" to JSONArray(rows.map{it.s("id")}),"posts" to JSONObject(rows.associateBy{it.s("id")}))
 private fun page(lo:Int,hi:Int)=data(*(hi downTo lo).map{row(it)}.toTypedArray())
 private fun item(n:Int)=post(row(n))
 private fun ch(last:Int)=room(obj("id" to "c","type" to "O","last_post_at" to last,"last_root_post_at" to last),JSONObject(),"me")
 private fun Any.field(key:String)=javaClass.getDeclaredField(key).apply{isAccessible=true}
 private fun Any.inject(key:String,value:Any){field(key).set(this,value)}
 private fun Flow.state(key:String,value:Any?)=inject(key+"\$delegate",mutableStateOf(value))
 private fun api(serve:(String)->Any):Api{
  val api=Api("https://offline.invalid")
  val client=OkHttpClient.Builder().addInterceptor{chain->
   val request=chain.request()
   val result=serve(request.url.toString().substringAfter("/api/v4/"))
   Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(200).message("OK")
      .body(result.toString().toResponseBody()).build()
  }.build()
  api.inject("client",client)
  return api
 }
 private fun CoroutineScope.fixture(r:Room,serve:(String)->Any):Flow{
  val rf=Class.forName("sun.reflect.ReflectionFactory")
  val factory=rf.getMethod("getReflectionFactory").invoke(null)
  val ctor=rf.getMethod("newConstructorForSerialization",Class::class.java,java.lang.reflect.Constructor::class.java)
   .invoke(factory,Flow::class.java,Any::class.java.getDeclaredConstructor()) as java.lang.reflect.Constructor<*>
  val f=ctor.newInstance() as Flow
  f.inject("processScope",this)
  f.inject("sessionJob",SupervisorJob())
  f.inject("purgeFeedPost",{_:Post->Unit}) // Android caches are exercised by the device suite
  f.inject("tombstones",RecentIds(2048))
  f.inject("pendingUsers",mutableSetOf<String>())
  f.inject("draftMap",mutableStateMapOf<String,Draft>())
  f.inject("savedDraft",mutableMapOf<String,Draft>())
  f.inject("people",mutableStateMapOf("u" to Person("u","user","User")))
  f.inject("latest",mutableStateMapOf<String,Post>())
  f.inject("following",mutableStateMapOf<String,Boolean>())
  f.state("api",api(serve))
  f.state("account",Session("https://offline.invalid","",Person("me","me","Me"),"t"))
  f.state("chat",ChatState(r))
  f.state("rooms",listOf(r))
  f.state("posts",emptyList<Post>())
  f.state("topics",emptyList<Topic>())
  f.state("page","chat")
  f.state("started",true)
  f.state("sharing",null)
  for(key in listOf("sideId","peekId","jump","divider","feedError","error"))f.state(key,"")
  for(key in listOf("feedBusy","more","newer","flatDM","loadFailed"))f.state(key,false)
  for(key in listOf("eventMode","tailRequest"))f.inject(key+"\$delegate",mutableIntStateOf(0))
  f.inject("fence",ReadFence())
  f.state("sideRows",emptyList<Post>())
  return f
 }
 private fun Flow.event(event:String,data:JSONObject){
  if(event=="posted"){
   val prefs=android.content.SharedPreferences::class.java
   val defaults=java.lang.reflect.Proxy.newProxyInstance(prefs.classLoader,arrayOf(prefs)){_,_,args->args.last()} as android.content.SharedPreferences
   state("quiet",QuietSettings(defaults))
   state("alerts",false)
   state("background",false)
   state("typingUsers",emptyList<String>())
   inject("updates",Job()) // Suppress unrelated periodic refresh of the sidebar
  }
  val call=javaClass.getDeclaredMethod("receive",JSONObject::class.java)
  call.isAccessible=true
  call.invoke(this,obj("event" to event,"data" to data))
 }
 private fun Flow.deliver(n:Int)=event("posted",obj("post" to row(n).toString()))
 private suspend fun Flow.done(){
  withTimeout(6000){(this@done.field("feed").get(this@done) as Job).join()}
  assertFalse(error,feedBusy)
  assertTrue(error,error.isEmpty())
 }
 @Test fun delayedHttpCannotUndoNewerLiveEdit()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  val f=fixture(ch(75)){path->
   check("after=p60" in path)
   entered.complete(Unit)
   check(delayed.await(5,TimeUnit.SECONDS))
   page(61,75).put("next_post_id","")
  }
  f.posts=(60 downTo 1).map{item(it)}
  f.newer=true
  f.chat!!.loaded=true
  f.reload(after=true)
  withTimeout(6000){entered.await()}
  try{f.upsert(post(row(75).put("edit_at",77).put("message","latest revision")))}finally{delayed.countDown()}
  f.done()
  assertEquals("latest revision",f.posts.single{it.id=="p75"}.text)
  assertEquals("latest revision",f.latest["c"]?.text)
 }
 @Test fun liveBurstCannotSilentlySkipPosts()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  val f=fixture(ch(75)){path->
   val cursor=path.substringAfter("after=p").toInt()
   if(cursor==60){
    entered.complete(Unit)
    check(delayed.await(5,TimeUnit.SECONDS))
    page(61,75).put("next_post_id","")
   }else{
    val hi=minOf(205,cursor+60)
    page(cursor+1,hi).put("next_post_id",if(hi==205)"" else "p"+(hi+1))
   }
  }
  f.posts=(60 downTo 1).map{item(it)}
  f.newer=true
  f.chat!!.loaded=true
  f.reload(after=true)
  withTimeout(6000){entered.await()}
  try{for(n in 76..205)f.deliver(n)}finally{delayed.countDown()}
  f.done()
  repeat(4){
   if(f.newer){f.reload(after=true);f.done()}
  }
  val expected=(205 downTo 1).map{"p"+it}
  val got=f.posts.map{it.id}
  assertFalse("not drained",f.newer)
  assertEquals("missing posts "+(expected-got.toSet()),expected.size,got.size)
  assertEquals(expected,got)
 }
 @Test fun completeRefreshMustInvalidateStaleQuote()=runBlocking{
  val f=fixture(ch(3)){data(row(3),row(1)).put("prev_post_id","")}
  f.chat!!.loaded=true
  f.posts=listOf(item(2),item(1))
  f.inject("draftMap",mutableStateMapOf("c." to Draft(text="Keep this",reply=item(2))))
  f.inject("savedDraft",mutableMapOf<String,Draft>())
  f.reload()
  f.done()
  assertFalse(f.posts.any{it.id=="p2"&&!it.deleted})
  assertEquals("Keep this",f.draft.text)
  assertTrue("No plain text from the omitted post may be attached to a reply",f.draft.reply?.text.isNullOrEmpty())
 }
 @Test fun partialRefreshCannotInvalidateOlderQuote()=runBlocking{
  val f=fixture(ch(100)){page(41,100).put("prev_post_id","p40")}
  f.chat!!.loaded=true
  f.posts=(85 downTo 1).map{item(it)}
  f.inject("draftMap",mutableStateMapOf("c." to Draft(text="Keep this",reply=item(2))))
  f.reload()
  f.done()
  assertEquals(item(2),f.draft.reply)
  assertTrue(f.posts.any{it.id=="p2"&&!it.deleted})
 }
 @Test fun repliesNeverLeakToChannelOnEmptyTail()=runBlocking{
  val f=fixture(ch(65)){path->
   if(path.contains("before="))data(row(5)) else {
    val raws=(65 downTo 6).map{row(it).put("root_id","p5")}
    data(*raws.toTypedArray()).put("prev_post_id","p5")
   }
  }
  f.reload(initial=true)
  f.done()
  assertEquals(listOf(item(5)),f.posts)
 }
 @Test fun reconnectRoomAndDeletedPreviewOnly()=runBlocking{
  val f=fixture(ch(2)){data(row(1)).put("prev_post_id","")}
  f.chat!!.loaded=true
  f.posts=listOf(item(1))
  f.latest["c"]=item(2)
  f.reload()
  f.done()
  assertTrue("Refreshing a complete tail left a stale sender preview",f.latest["c"]?.id!="p2"||f.latest["c"]?.deleted==true)
 }
 @Test fun missingBoundaryIsNotEvidenceOfDeletion()=runBlocking{
  for(revision in listOf(
    data(row(3),row(1)),
    data(row(3),row(1)).put("prev_post_id",JSONObject.NULL),
    data(row(3),row(1)).put("prev_post_id","").put("has_next",true),
    data(row(3),row(1)).put("prev_post_id","").apply{remove("order")},
    data(row(3),row(1)).put("prev_post_id","").apply{o("posts").put("p2",row(2))}
  )){
   val f=fixture(ch(3)){revision}
   f.chat!!.loaded=true
   f.posts=listOf(item(2),item(1))
   f.inject("draftMap",mutableStateMapOf("c." to Draft(text="Keep",reply=item(2))))
   f.reload();f.done()
   assertTrue("unverified response lost a previously displayed message",f.posts.any{it.id=="p2"&&!it.deleted})
   assertEquals(item(2),f.draft.reply)
  }
 }
 @Test fun deletionStillWinsOverBufferedEdit()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  val f=fixture(ch(3)){
   entered.complete(Unit)
   check(delayed.await(5,TimeUnit.SECONDS))
   data(row(3).put("delete_at",4),row(2)).put("next_post_id","")
  }
  f.posts=listOf(item(1))
  f.newer=true
  f.chat!!.loaded=true
  f.reload(after=true)
  withTimeout(6000){entered.await()}
  try{f.upsert(item(3).copy(edited=true,text="edited"))}finally{delayed.countDown()}
  f.done()
  assertTrue(f.posts.first().deleted)
  assertTrue(f.posts.first().text.isEmpty())
 }
 @Test fun previewArrivingDuringRefreshSurvives()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  val f=fixture(ch(1)){
   entered.complete(Unit)
   check(delayed.await(5,TimeUnit.SECONDS))
   data(row(1)).put("prev_post_id","")
  }
  f.posts=listOf(item(1))
  f.latest["c"]=item(1)
  f.chat!!.loaded=true
  f.reload()
  withTimeout(6000){entered.await()}
  try{f.deliver(2)}finally{delayed.countDown()}
  f.done()
  assertEquals(item(2),f.latest["c"])
  assertEquals(listOf(item(2),item(1)),f.posts)
 }
 @Test fun stableBoundaryAcrossEqualTimestamps(){
  val items=data(row(3).put("create_at",5),row(2).put("create_at",5),row(1).put("create_at",5))
  val w=loadWindow("c","",false,"",false,null,false){items}
  assertEquals("p1",w.before)
  assertEquals("p3",w.after)
 }
 private fun Flow.filesPolicy(config:JSONObject){
  state("allowVideoFrame",false)
  state("allowTransfer",false)
  val call=javaClass.getDeclaredMethod("applyFilePolicy",JSONObject::class.java)
  call.isAccessible=true
  call.invoke(this,config)
 }
 @Test fun absentFileFlagsRemainCompatible()=runBlocking{
  val f=fixture(ch(0)){error("no network")}
  f.filesPolicy(obj())
  assertTrue(f.allowVideoFrame&&f.allowTransfer&&f.canExportFile())
  assertEquals(10,f.maxFiles)
  assertEquals(100L*1024*1024,f.maxFile)
 }
 @Test fun explicitNoDownloadRetainsIndependentUpload()=runBlocking{
  val f=fixture(ch(0)){error("no network")}
  f.filesPolicy(obj("EnableMobileFileDownload" to "false","MaxFileCount" to "4","MaxFileSize" to "5242880"))
  assertFalse(f.canExportFile())
  assertFalse(f.allowTransfer)
  assertFalse(f.allowVideoFrame)
  assertEquals(4,f.maxFiles)
  assertEquals(5242880L,f.maxFile)
 }
 @Test fun disabledUploadBlocksPickerWithoutDeletingText()=runBlocking{
  val f=fixture(ch(0)){error("no network")}
  f.state("sending",false)
  f.state("pendingAttachment",null)
  f.inject("draftMap",mutableStateMapOf("c." to Draft(text="Keep")))
  f.filesPolicy(obj("EnableMobileFileUpload" to false))
  assertFalse(f.allowTransfer)
  assertTrue(f.canExportFile())
  assertEquals(0,f.maxFiles)
  assertNull(f.beginAttachment(AttachmentKind.FILES))
  assertEquals("Keep",f.draft.text)
  f.filesPolicy(obj("EnableMobileFileUpload" to true,"MaxFileCount" to 3))
  assertEquals(3,f.maxFiles)
  assertNotNull(f.beginAttachment(AttachmentKind.FILES))
 }
 @Test fun disabledAllAndUpdatedConfiguration()=runBlocking{
  val f=fixture(ch(0)){error("no network")}
  f.filesPolicy(obj("EnableFileAttachments" to "false","EnableMobileFileUpload" to true,"EnableMobileFileDownload" to true))
  assertFalse(f.canExportFile())
  assertFalse(f.allowTransfer)
  assertFalse(f.allowVideoFrame)
  assertEquals(0,f.maxFiles)
  f.filesPolicy(obj("EnableFileAttachments" to true,"MaxFileCount" to 200,"MaxFileSize" to 12000))
  assertTrue(f.canExportFile())
  assertTrue(f.allowTransfer)
  assertEquals(100,f.maxFiles)
  assertEquals(12000L,f.maxFile)
 }
}