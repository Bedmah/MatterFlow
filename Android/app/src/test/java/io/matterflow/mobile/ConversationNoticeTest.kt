package io.matterflow.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationNoticeTest {
 private val dm=room(obj("id" to "a","type" to "D","name" to "me__peer"),JSONObject(),"me")
   .copy(time=150,seen=100,unread=5)
 private val chan=dm.copy(kind="P")
 private fun line(i:Int)=NoticeLine("p$i","u",i.toLong(),"Имя","Текст $i")
 private fun postAt(i:Int)=post(obj("id" to "p$i","channel_id" to "a","user_id" to "peer","create_at" to i,"message" to "Текст"))
 @Test fun rapidPostsAreBoundedOrderedAndDeduplicated(){
  val w=NoticeWindow()
  for(i in 0..15){assertTrue(w.add(line(i)));assertFalse(w.add(line(i)))}
  assertFalse(w.add(line(2)))
  assertEquals((8..15).map(::line),w.messages)
  assertTrue(w.remove("p12"))
  assertEquals(7,w.messages.size)
  assertFalse(w.remove("p12"))
  assertTrue(w.add(line(12)))
  assertEquals((8..15).map(::line),w.messages)
 }
 @Test fun separateSendersAndThreads(){
  val w=NoticeWindow()
  w.add(line(2).copy(uid="u2"));w.add(line(1));w.author("u","Анна")
  assertEquals(listOf("Анна","Имя"),w.messages.map{it.name})
  assertNotEquals(Conversation("a",""),Conversation("a","root"))
  assertNotEquals(Conversation("b","r"),Conversation("a","r"))
 }
 @Test fun preferencesUseChannelThenAccount(){
  assertEquals("all",noticeRule(chan.copy(push="default"),"all"))
  assertEquals("none",noticeRule(dm.copy(push="none"),"all"))
  assertEquals("all",noticeRule(chan.copy(push="all"),"mention"))
  assertFalse(canRecover(dm,105,"none"))
  assertFalse(canRecover(dm.copy(muted=true),105,"all"))
  assertTrue(canRecover(chan,105,"all"))
  assertFalse(canRecover(chan,105,"mention"))
  assertTrue(canRecover(chan.copy(mentions=1),105,"mention"))
  assertFalse(canRecover(dm.copy(unread=0),105,"all"))
  assertFalse(canRecover(dm,151,"all"))
 }
 @Test fun aggregateMentionIsNeverAttributedToTheLastSender(){
  val room=chan.copy(mentions=3)
  val old=chan.copy(time=104,mentions=2)
  assertTrue(needsMentionSummary(room,old,"mention"))
  assertFalse(needsMentionSummary(room,old,"all"))
  assertFalse(needsMentionSummary(room.copy(muted=true),old,"mention"))
  assertFalse(needsMentionSummary(room,old.copy(mentions=3),"mention"))
  assertFalse(needsMentionSummary(room,old,"none"))
 }
 @Test fun reconnectDoesNotRepostReadDeletedForeignOrOwnMessages(){
  val items=(99..109).map(::postAt).reversed()+listOf(postAt(110).tombstone(),postAt(111).copy(ch="b"),postAt(112).copy(uid="me"),postAt(109))
  assertEquals((106..109).map(::postAt),recoveredPosts(dm,105,"me",items))
  assertEquals((105..109).map(::postAt),recoveredPosts(dm,20,"me",items))
  assertEquals((107..109).map(::postAt),recoveredPosts(dm.copy(seen=106),93,"me",items))
  assertEquals(8,recoveredPosts(dm.copy(unread=100),20,"me",items).size)
 }
}
