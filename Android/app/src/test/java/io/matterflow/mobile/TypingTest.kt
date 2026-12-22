package io.matterflow.mobile

import org.junit.Assert.*
import org.junit.Test

class TypingTest{
 private fun event(user:String="peer",root:String="",parent:String="",ch:String="room",dest:String="room")=
  obj("data" to obj("channel_id" to ch,"user_id" to user,"parent_id" to parent,"root_id" to root),
      "broadcast" to obj("channel_id" to dest))
 @Test fun threadDoesNotAppearInChannel(){
  for(e in listOf(event(root="one"),event(parent="one"),event(parent="one",ch=""),event(root="one",dest=""))){
   assertNull(typingSender(e,"me","room","",false))
   assertNull(typingSender(e,"me","room","two",false))
   assertEquals("peer",typingSender(e,"me","room","one",false))
  }
  assertNull(typingSender(event(),"me","room","one",false))
 }
 @Test fun scopeAndSender(){
  assertEquals("peer",typingSender(event(),"me","room","",false))
  assertNull(typingSender(event("me"),"me","room","",false))
  assertNull(typingSender(event(""),"me","room","",false))
  assertNull(typingSender(event(),"me","other","",true))
  assertNull(typingSender(event(dest="other"),"me","room","",false))
 }
 @Test fun inlineOnlyInDirect(){
  for(kind in listOf("D","G","P","O")){
   val sender=typingSender(event(root="one"),"me","room","",inlineEnabled(true,kind))
   assertEquals(kind=="D",sender=="peer")
  }
  assertNull(typingSender(event(root="one"),"me","room","",inlineEnabled(false,"D")))
 }
 @Test fun sendAndExpiryArePerParticipant(){
  val t=TypingRoster()
  t.note("a",0);t.note("b",400);t.note("c",1000);t.note("a",3000)
  assertEquals(listOf("a","b","c"),t.participants(3100))
  assertEquals(2300L,t.nextDelay(3100))
  t.remove("c")
  assertEquals(listOf("a","b"),t.participants(5399))
  assertEquals(listOf("a"),t.participants(5400))
  assertTrue(t.participants(8000).isEmpty())
  assertNull(t.nextDelay(8000))
  t.note("a",8100);t.clear()
  assertTrue(t.participants(8101).isEmpty())
 }
 @Test fun typingStaysVisibleAcrossHeartbeats(){
  val outbound=TypingThrottle()
  val received=TypingRoster()
  for(now in 0L..12000L step 100){
   val send=outbound.send("A","",now)
   assertEquals(now%3000L==0L,send)
   if(send)received.note("peer",now)
   assertEquals(listOf("peer"),received.participants(now))
  }
  assertTrue(outbound.send("A","thread",12100))
  assertTrue(outbound.send("B","",12200))
  outbound.reset()
  assertTrue(outbound.send("B","",12210))
 }
}

