package io.matterflow.mobile
import org.junit.Test
import org.junit.Assert.*
import org.json.JSONObject

class ReadSync006Test {
 private val room=room(obj("id" to "a","type" to "O","last_post_at" to 125L,"total_msg_count" to 10),
  obj("user_id" to "self","msg_count" to 8,"last_viewed_at" to 82),"self")
 private val read=room.copy(unread=0,seen=125)
 @Test fun packetCanContainOneOrManyReadChannels(){
  fun batch(times:Any,target:String="self")=obj("event" to "multiple_channels_viewed",
    "data" to obj("channel_times" to times),"broadcast" to obj("user_id" to target))
  val times=obj("a" to 1,"b" to 2,"bogus" to -1)
  assertEquals(setOf("a","b"),readSignals(batch(times),"self"))
  assertEquals(setOf("a","b"),readSignals(batch(times.toString()),"self"))
  assertTrue(readSignals(batch(times,"peer"),"self").isEmpty())
  assertTrue(readSignals(batch("bad"),"self").isEmpty())
  assertEquals(setOf("a"),readSignals(obj("event" to "channel_viewed","broadcast" to obj("channel_id" to "a")),"self"))
  assertTrue(readSignals(obj("data" to obj("channel_id" to "a","user_id" to "peer")),"self").isEmpty())
 }
 @Test fun staleRefreshCannotReviveUnreadOrUndoPermissions(){
  val state=ReadFence()
  val stamp=state.version
  state.change("a")
  val merged=state.merge(read,room.copy(muted=true),stamp)
  assertTrue(merged.muted);assertEquals(0,merged.unread);assertEquals(125L,merged.seen)
 }
 @Test fun manualUnreadWithDroppedSocketNeedsTwoIndependentChecks(){
  val state=ReadFence()
  assertEquals(0,state.merge(read,room,state.version).unread)
  assertEquals(2,state.merge(read,room,state.version).unread)
  state.reset()
  state.change("a",true)
  assertEquals(2,state.merge(read,room,state.version).unread)
 }
 @Test fun interveningReadOrNewPostInvalidatesRollback(){
  val state=ReadFence();state.merge(read,room,state.version)
  val stamp=state.version
  state.change("a")
  assertEquals(0,state.merge(read,room,stamp).unread)
  assertEquals(0,state.merge(read,room,state.version).unread)
  val fresh=read.copy(time=150,unread=1)
  assertEquals(fresh,state.merge(read,fresh,state.version))
 }
 @Test fun oldReadCannotAcknowledgeAConcurrentMessage(){
  val state=ReadFence();val before=state.version
  state.change("a")
  val arrival=room.copy(time=160,unread=3)
  assertEquals(arrival,state.merge(arrival,read,before))
  assertFalse(room.samePosition(arrival))
  assertFalse(room.samePosition(room.copy(mentions=3)))
 }
 @Test fun socketAdvancingPreviewDoesNotTurnIncomingPostsIntoReads(){
  val state=ReadFence()
  val preview=read.copy(time=150)
  val batch=preview.copy(unread=2)
  state.posted("a",149);state.posted("a",150)
  assertTrue(state.unverified("a"))
  assertEquals(preview,state.merge(preview,read,state.version))
  assertTrue(state.unverified("a"))
  assertEquals(batch,state.merge(preview,batch,state.version))
  assertFalse(state.unverified("a"))
  state.posted("a",155)
  state.confirm("a")
  assertFalse(state.unverified("a"))
 }
 @Test fun threadAndChannelCountersAreSeparate(){
  val c=obj("id" to "d","type" to "D","total_msg_count" to 25,"total_msg_count_root" to 15,"last_post_at" to 550,"last_root_post_at" to 500)
  val m=obj("msg_count" to 21,"msg_count_root" to 15,"mention_count_root" to 0,"mention_count" to 2)
  assertEquals(0,room(c,m,"self",false).unread)
  assertEquals(4,room(c,m,"self",true).unread)
  assertEquals(0,room(c.put("type","G"),m,"self",true).unread)
  assertTrue(viewPayload("a",false).getBoolean("collapsed_threads_supported"))
  assertFalse(viewPayload("a",true).getBoolean("collapsed_threads_supported"))
 }
 @Test fun viewRequiresTheCorrectChannelAndAcceptsLegacyOK(){
  assertEquals(0L,viewConfirmation(obj("status" to "OK"),"a"))
  assertEquals(83L,viewConfirmation(obj("last_viewed_at_times" to obj("a" to 83)),"a"))
  for(response in listOf(JSONObject(),obj("status" to "FAIL"),obj("status" to "OK","last_viewed_at_times" to obj("b" to 123)),
   obj("last_viewed_at_times" to obj("a" to -1)))){
   assertTrue(runCatching{viewConfirmation(response,"a")}.isFailure)
  }
  assertEquals(125L,room.settled(Long.MAX_VALUE,false).seen)
 }
 @Test fun partialReadKeepsNewLines(){
  val w=NoticeWindow()
  listOf(20L,21L,23L).forEach{w.add(NoticeLine(it.toString(),"u",it,"",""))}
  assertTrue(w.through(21))
  assertFalse(w.through(21))
  assertEquals(listOf(23L),w.messages.map{it.time})
 }
 @Test fun recoveryAfterLongIdleIsBounded(){
  val day=86_400_000L
  assertEquals(day,recoveryStart(1L,day*2))
  assertEquals(day-3600000,recoveryStart(day-3600000,day))
  assertEquals(0L,recoveryStart(day+1,day))
  assertEquals(0L,recoveryStart(0L,day))
  assertEquals(120000L,checkInterval(false,true))
  assertTrue(checkInterval(false,false)>checkInterval(false,true))
  assertEquals(600000L,retryDelay(6,600000))
  assertTrue(retryDelay(10)<=180000)
 }
}
