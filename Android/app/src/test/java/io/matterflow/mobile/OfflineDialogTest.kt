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
class OfflineDialogTest {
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
 @Test fun liveDeliveryWhilstOpeningUnread()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  var nextCursor=0
  val f=fixture(ch(1000).copy(unread=1000)){path->
   if("/unread?" in path){
    entered.complete(Unit)
    check(delayed.await(5,TimeUnit.SECONDS))
    page(1,60).put("next_post_id","p61")
   }else{
    nextCursor=path.substringAfter("after=p").toInt()
    page(nextCursor+1,minOf(nextCursor+60,1001))
   }
  }
  f.reload(initial=true)
  withTimeout(6000){entered.await()}
  try{f.deliver(1001)}finally{delayed.countDown()}
  f.done()
  assertTrue(f.newer)
  assertEquals("p1",f.divider)
  f.jump=""
  f.reload(after=true)
  f.done()
  assertEquals("after=p$nextCursor, feedError="+f.feedError+", returned="+f.posts.size,60,nextCursor)
  assertTrue(f.posts.any{it.id=="p61"})
 }
 @Test fun openingEmptyRoomThenFirstDelivery()=runBlocking{
  val f=fixture(ch(0)){path->
   require(path.startsWith("channels/c/posts") || path=="channels/members/me/view")
   data()
  }
  f.reload(initial=true)
  f.done()
  assertTrue(f.chat!!.loaded)
  assertTrue(f.posts.isEmpty())
  f.deliver(1)
  assertEquals("p1",f.posts.single().id)
  f.read(f.rooms.single(),automatic=true)
  assertEquals("First post is visible but fetchedAt="+f.chat!!.fetchedAt,1L,f.chat!!.readThrough)
 }
 @Test fun olderEventsCannotResurrectDeletedText()=runBlocking{
  val entered=CompletableDeferred<Unit>()
  val delayed=CountDownLatch(1)
  val f=fixture(ch(1)){
   entered.complete(Unit)
   check(delayed.await(5,TimeUnit.SECONDS))
   data(row(1).put("delete_at",3))
  }
  f.posts=listOf(item(1))
  f.reload(initial=true)
  withTimeout(6000){entered.await()}
  try{f.upsert(post(row(1).put("edit_at",2).put("message","edited")))}finally{delayed.countDown()}
  f.done()
  assertTrue("The deletion was lost after a delayed edit",f.posts.single().deleted&&f.posts.single().text.isEmpty())
 }
 @Test fun reconnectWithGapWithinReturnedPage()=runBlocking{
  val f=fixture(ch(3)){data(row(3),row(1)).put("prev_post_id","")}
  f.chat!!.loaded=true
  f.posts=listOf(item(2),item(1))
  f.reload()
  f.done()
  assertEquals("Post 2 was deleted offline, full current page does not include it",listOf("p3","p1"),f.posts.filterNot{it.deleted}.map{it.id})
 }
 @Test fun validSessionAndTeamSelection(){
  val c=Session("https://a.invalid","",Person("me","me","Me"),"team1")
  assertEquals(c.scope,c.copy(team="team2").scope)
  assertNotEquals(c.scope,c.copy(user=Person("other","other","Other")).scope)
  assertNotEquals(c.scope,c.copy(base="https://b.invalid").scope)
  api{path->when{
   path.endsWith("members")->JSONArray(listOf("c","d","other").map{obj("channel_id" to it,"user_id" to "me")})
   path.endsWith("categories")->obj()
   else->JSONArray().put(obj("id" to "c","team_id" to "team1","type" to "O"))
     .put(obj("id" to "other","type" to "P","team_id" to "team2"))
     .put(obj("id" to "d","type" to "D","name" to "u__me"))
  }}.use{a->assertEquals(listOf("c","d"),a.loadRooms("team1","me").first.map{it.id})}
 }
 @Test fun partialMembershipCannotBeTrustedAsRevocation(){
  api{path->when{
   path.endsWith("members")->JSONArray().put(obj("channel_id" to "c","user_id" to "me"))
   path.endsWith("categories")->obj()
   else->JSONArray().put(obj("id" to "c","type" to "O")).put(obj("id" to "d","type" to "D","name" to "u__me"))
  }}.use{a->
   val result=runCatching{a.loadRooms("team1","me")}.getOrNull()
   assertTrue("A partial membership page is treated as complete and can cause draft deletion",result==null||result.first.size==2)
  }
 }
 @Test fun secondChatComposerDoesNotChangeMainDraft()=runBlocking{
  val f=fixture(ch(0)){error("no request expected")}
  val other=ch(1).copy(id="d")
  f.rooms=f.rooms+other
  f.sideId=other.id
  val map=mutableStateMapOf("c." to Draft(text="Main"),"d." to Draft(text="Side"))
  f.inject("draftMap",map)
  f.state("sending",false)
  f.writeSide(other,"Changed")
  assertEquals("Main",map["c."]?.text)
  assertEquals("Changed",map["d."]?.text)
  f.writeSide(f.rooms.first(),"Wrong")
  assertEquals("Main",map["c."]?.text)
  (f.field("sessionJob").get(f) as Job).cancel()
 }
 @Test fun arrivalWhileFetchingLastPage()=runBlocking{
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
  try{f.deliver(76)}finally{delayed.countDown()}
  f.done()
  assertTrue("WS #76 got into the preview only, newer=false",f.posts.any{it.id=="p76"}||f.newer)
 }
 @Test fun sideAndPreviewReactions()=runBlocking{
  val f=fixture(ch(4)){error("no request expected")}
  val other=ch(1).copy(id="d")
  f.rooms=f.rooms+other
  f.sideId=other.id
  f.sideRows=listOf(item(1).copy(ch="d"))
  f.posts=listOf(item(4))
  for(id in listOf("p4","p1"))f.event("reaction_added",obj("reaction" to obj("post_id" to id,"user_id" to "u","emoji_name" to "ok").toString()))
  assertEquals(listOf("u"),f.posts.single().reacts["ok"])
  assertEquals(listOf("u"),f.sideRows.single().reacts["ok"])
 }
 @Test fun sideChatKeepsConcurrentArrivalsAndNoMixing()=runBlocking{
  val f=fixture(ch(1)){error("no request expected")}
  val other=ch(1).copy(id="d")
  f.rooms=f.rooms+other
  f.sideId=other.id
  f.posts=listOf(item(1))
  f.upsert(item(7).copy(ch="d"))
  f.upsert(item(10).copy(ch="foreign"))
  f.acceptSide(other,emptyList(),listOf(item(6).copy(ch="d")))
  assertEquals(listOf("p7","p6"),f.sideRows.map{it.id})
  assertEquals(listOf("p1"),f.posts.map{it.id})
 }
 @Test fun privacyModesAndNoticeGrouping(){
  val room=ch(1).copy(title="Example")
  val deleted=item(1).tombstone()
  for(mode in NoticeMode.entries)assertEquals(NoticeText(),noticeText(mode,room,deleted,"User",emptyMap()))
  assertEquals(NoticeText(),noticeText(NoticeMode.HIDDEN,room,item(1),"User",emptyMap()))
  assertFalse(noticeText(NoticeMode.SENDER,room,item(1),"User",emptyMap()).body.contains("line1"))
  assertFalse(noticeText(NoticeMode.TEXT,room,item(1),"User",emptyMap()).title.contains("User"))
  for(mode in Bundling.entries)assertNotEquals(mode.key("c","thread","p1"),mode.key("c","","p1"))
 }
 @Test fun serverAndLocalMuteWin(){
  val room=ch(1).copy(push="all")
  val smart=Smart(notify=mapOf("thread" to Delivery.OFF))
  assertEquals(Delivery.OFF,smart.delivery(room,true,false,emptySet(),false,false,false,0))
  assertFalse(shouldNotify(room.copy(muted=true),item(1),"me",true,"online",false))
  assertFalse(shouldNotify(room.copy(push="none"),item(1),"me",true,"online",false))
  assertFalse(shouldNotify(room,item(1),"me",true,"dnd",false))
  assertTrue(shouldNotify(room,item(1),"me",true,"online",false))
 }
 @Test fun draftsDoNotPersistRepliedText(){
  val draft=Draft("Draft \n🙂",reply=item(20))
  val encoded=draft.encodeDraft(emptySet())
  assertFalse(encoded.contains("line20"))
  val restored=encoded.decodeDraft(emptySet())
  assertEquals(draft.text,restored.text)
  assertEquals("p20",restored.pending)
  assertFalse(restored.simple())
 }
}