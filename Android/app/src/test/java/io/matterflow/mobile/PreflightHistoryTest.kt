package io.matterflow.mobile
import org.json.*
import org.junit.Assert.*
import org.junit.Test

class PreflightHistoryTest {
 private fun row(n:Int,root:String="")=obj("id" to "p$n","channel_id" to "c","user_id" to "u","root_id" to root,"create_at" to n,"message" to "line$n")
 private fun data(vararg rows:JSONObject)=obj("order" to JSONArray(rows.map{it.s("id")}),"posts" to JSONObject(rows.associateBy{it.s("id")}))
 private fun page(lo:Int,hi:Int,root:String="")=data(*(hi downTo lo).map{row(it,root)}.toTypedArray())
 private fun item(n:Int)=post(row(n))
 private fun ch(last:Int)=room(obj("id" to "c","type" to "O","last_post_at" to last),JSONObject(),"me")
 @Test fun oldServerTailHasOnlyReplies(){
  val w=loadWindow("c","",false,"",false,null,false){path->
   if("before=" in path) data(row(1)) else page(2,61,"p1").put("prev_post_id","p1")
  }
  assertEquals("Without any visible record the UI disables further pagination",listOf("p1"),w.rows.map{it.id})
 }
 @Test fun longDiscussionBeforeOlderRoot(){
  val w=loadWindow("c","",false,"",false,"p362",false){path->
   val cursor=path.substringAfter("before=p").toInt()
   if(cursor<=2)data(row(1)) else page(cursor-60,cursor-1,"p1").put("prev_post_id","p"+(cursor-61))
  }
  assertEquals(listOf("p1"),w.rows.map{it.id})
 }
 @Test fun flatDMPreservesAllReplies(){
  val w=loadWindow("c","",true,"",false,null,false){page(2,61,"p1").put("prev_post_id","p1")}
  assertEquals(60,w.rows.size);assertTrue(w.older)
 }
 @Test fun narrowThread(){
  val w=loadWindow("c","p1",false,"",false,null,false){
   data(row(10,"p1").put("channel_id","different"),row(9,"someoneElse"),row(2,"p1"),row(1))
  }
  assertEquals(listOf("p2","p1"),w.rows.map{it.id})
 }
 @Test fun longUnreadSocketInterleave(){
  val first=loadWindow("c","",false,"",true,null,false){page(1,60).put("next_post_id","p61")}
  assertTrue(first.newer)
  // Flow.upsert accepts arrivals while the initial unread request is pending.
  val posts=reconcile(first.rows,emptyList(),listOf(item(1001)),true)
  assertEquals("p1001",posts.first().id)
  val next=loadWindow("c","",false,"",false,first.after,true){path->
   val boundary=path.substringAfter("after=p").toInt()
   page(boundary+1,minOf(boundary+60,1001))
  }
  assertTrue("after="+first.after+" skipped the 61..1000 gap",next.rows.any{it.id=="p61"})
 }
 @Test fun unreadWithNoOverlapAndNoSocket(){
  val first=loadWindow("c","",false,"",true,null,false){page(1,60).put("next_post_id","p61")}
  var posts=first.rows
  repeat(16){
   val next=loadWindow("c","",false,"",false,posts.first().id,true){path->
    val boundary=path.substringAfter("after=p").toInt()
    page(boundary+1,minOf(boundary+60,1001))
   }
   posts=reconcile(next.rows,posts,posts,false)
  }
  assertEquals((1001 downTo 1).map{it.toLong()},posts.map{it.time})
 }
 @Test fun deletionBeatsEdit(){
  val p=item(6)
  val rows=reconcile(listOf(p.tombstone()),listOf(p),listOf(p.copy(text="edited",edited=true)),true)
  assertTrue("an edit must never resurrect a deleted post",rows.single().deleted&&rows.single().text.isEmpty())
 }
 @Test fun socketDeleteWinsOverOldPage(){
  val p=item(6)
  val rows=reconcile(listOf(p),listOf(p),listOf(p.tombstone()),false)
  assertTrue(rows.single().deleted&&rows.single().text.isEmpty())
 }
 @Test fun staleLastWithNoRootMetadata(){
  val room=ch(45).copy(unread=2)
  assertFalse("metadata snapshot cannot confirm that post 45 was returned",canConfirm(room,false,30,room.time))
 }
 @Test fun staleLastFlatAndWithRootMetadata(){
  val room=ch(45).copy(rootTime=40,unread=2)
  assertFalse(canConfirm(room,false,30,room.time))
  assertFalse(canConfirm(room,true,40,room.time))
  assertTrue(canConfirm(room,false,40,room.time))
 }
 @Test fun malformedOrderMustNotSilentlyEnableRead(){
  val incomplete=page(1,3)
  incomplete.o("posts").remove("p2")
  val rows=runCatching{loadWindow("c","",false,"",false,null,false){incomplete}}.getOrNull()?:return
  assertFalse("cannot confirm a missing ordered post",rows.rows.size<3&&canConfirm(ch(3).copy(rootTime=3),false,rows.rows.first().time,3))
 }
 @Test fun recoveryMissedNotificationScope(){
  val r=ch(20).copy(unread=2,seen=10)
  val latest=listOf(item(19),item(18),item(19),item(20).tombstone(),item(14),item(20).copy(uid="me"),item(20).copy(ch="other"))
  assertEquals(listOf(item(18),item(19)),recoveredPosts(r,10,"me",latest))
  assertFalse(canRecover(r.copy(muted=true),12,"all"))
  assertFalse(canRecover(r.copy(push="none"),12,"all"))
 }
 @Test fun receiptsStayInScope(){
  val a=Direct("me","c","u")
  val p=item(8).copy(id="x".repeat(26),uid="me")
  val tracker=ReadProgress()
  tracker.apply(a,a.roots(listOf(p)),Boundary(9,0))
  assertEquals(Receipt.Viewed,tracker.status(a,p))
  assertEquals(Receipt.Sent,tracker.status(a.copy(peer="another"),p))
  assertEquals(Receipt.Sent,tracker.status(a,p.copy(root="thread")))
  tracker.clear()
  assertEquals(Receipt.Sent,tracker.status(a,p))
 }
 @Test fun deferredReadDoesNotCoverLaterSends(){
  val a=Direct("me","c","u")
  val old=item(8).copy(id="x".repeat(26),uid="me")
  val next=item(9).copy(id="y".repeat(26),uid="me")
  val tracker=ReadProgress()
  tracker.apply(a,a.roots(listOf(old)),Boundary(900,0))
  assertEquals(Receipt.Sent,tracker.status(a,next))
 }
}