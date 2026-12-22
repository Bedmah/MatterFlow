package io.matterflow.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReadProgressTest {
 private fun id(n:Int)=n.toString().padStart(26,'p')
 private val me=id(1)
 private val other=id(2)
 private val ch=id(3)
 private val dm=Direct(me,ch,other)
 private val tracker=ReadProgress()
 private fun snapshot()=obj("id" to ch,"type" to "D","name" to (other+"__"+me),"total_msg_count" to 20,"last_post_at" to 200L)
 private fun member()=obj("user_id" to other,"channel_id" to ch,"msg_count" to 20)
 private fun message(n:Int=4,at:Long=100)=obj("id" to id(n),"channel_id" to ch,"user_id" to me,"create_at" to at,"message" to "Demo")
 private val p=post(message())
 @Test fun exactIdentity(){
  val r=room(snapshot(),member(),me)
  assertEquals(dm,Direct.of(r,me))
  assertNull(Direct.of(r.copy(kind="G"),me))
  assertNull(Direct.of(r.copy(name=me+"__"+me,peer=me),me))
  assertNull(Direct.of(r.copy(name=me+"__"+other+"__"+id(9)),me))
  assertNull(dm.resolve(snapshot(),member().put("user_id",me)))
  assertNull(dm.resolve(snapshot(),member().put("channel_id",id(8))))
  assertNull(dm.resolve(snapshot().put("name",me+"__"+id(9)),member()))
  assertNull(dm.resolve(snapshot().put("type","P"),member()))
 }
 @Test fun noGuessFromUnreadCountOrTimeAfterLastPost(){
  val m=member().put("msg_count",19)
  assertEquals(Receipt.Sent,dm.resolve(snapshot(),m)!!.at(50))
  assertEquals(Receipt.Sent,dm.resolve(snapshot(),m.put("last_viewed_at",201))!!.at(100))
  val edge=dm.resolve(snapshot(),m.put("last_viewed_at",100))!!
  assertEquals(Receipt.Viewed,edge.at(100))
  assertEquals(Receipt.Sent,edge.at(101))
 }
 @Test fun rootCountersTakePrecedence(){
  val c=snapshot().put("total_msg_count_root",10).put("last_root_post_at",140)
  assertNull(dm.resolve(c,member()))
  assertNull(dm.resolve(snapshot(),member().put("msg_count_root",10)))
  val m=member().put("msg_count_root",9)
  assertEquals(Receipt.Sent,dm.resolve(c,m)!!.at(100))
  val edge=dm.resolve(c,m.put("msg_count_root",10))!!
  assertEquals(Receipt.Marked,edge.at(140))
  assertEquals(Receipt.Sent,edge.at(141))
  assertNull(dm.resolve(c.put("last_root_post_at",201),m))
  assertNull(dm.resolve(snapshot().put("total_msg_count",0),member().put("msg_count",0)))
  assertNull(dm.resolve(snapshot(),obj("user_id" to other,"channel_id" to ch)))
 }
 @Test fun onlyOriginalOwnRootsInSnapshot(){
  val others=listOf(p.copy(id=id(5),uid=other),p.copy(id=id(6),root=id(4)),p.copy(id=id(7),kind="system_join_channel"),p.copy(id=id(8),deleted=true))
  val group=dm.roots(others+p)
  assertEquals(mapOf(p.id to p.time),group)
  tracker.apply(dm,group,dm.resolve(snapshot(),member())!!)
  assertEquals(Receipt.Marked,tracker.status(dm,p))
  for(x in others+post(message(11))+p.copy(time=101)+p.tombstone())assertEquals(Receipt.Sent,tracker.status(dm,x))
  tracker.apply(dm,group,Boundary(200,0))
  tracker.apply(dm,group,Boundary(0,200))
  assertEquals(Receipt.Viewed,tracker.status(dm,p))
  assertEquals(Receipt.Sent,tracker.status(dm.copy(peer=id(10)),p))
  tracker.forget(ch)
  assertEquals(Receipt.Sent,tracker.status(dm,p))
 }
 @Test fun acknowledgementIsSpecificAndRetractable(){
  val ack=obj("post_id" to p.id,"channel_id" to ch,"user_id" to other,"acknowledged_at" to 120)
  fun reply()=post(message().put("root_id",id(10)).put("metadata",obj("acknowledgements" to JSONArray().put(ack))))
  val q=reply()
  assertEquals(Receipt.Confirmed,tracker.status(dm,q))
  fun event(kind:String)=obj("event" to "post_acknowledgement_"+kind,"data" to obj("acknowledgement" to ack.toString()))
  tracker.event(dm,event("removed"),listOf(q))
  assertEquals(Receipt.Sent,tracker.status(dm,q))
  tracker.event(dm,event("added"),listOf(q))
  assertEquals(Receipt.Confirmed,tracker.status(dm,q))
  tracker.clear()
  ack.put("acknowledged_at",99)
  assertEquals(Receipt.Sent,tracker.status(dm,reply()))
  ack.put("acknowledged_at",120).put("user_id",me)
  assertEquals(Receipt.Sent,tracker.status(dm,reply()))
 }
 @Test fun pluginRequiresMatchingRecipientAndReader(){
  val data=obj("reader_id" to other,"channel_id" to ch,"last_viewed_at" to 100)
  val dest=obj("user_id" to other)
  val e=obj("event" to "custom_io.github.686f6c61.read-receipts_read","broadcast" to dest,"data" to data)
  tracker.event(dm,e,listOf(p))
  assertEquals(Receipt.Sent,tracker.status(dm,p))
  dest.put("user_id",me);data.put("reader_id",me)
  tracker.event(dm,e,listOf(p))
  assertEquals(Receipt.Sent,tracker.status(dm,p))
  data.put("reader_id",other)
  tracker.event(dm,e,listOf(p))
  assertEquals(Receipt.Viewed,tracker.status(dm,p))
  tracker.clear()
  assertEquals(Receipt.Sent,tracker.status(dm,p))
 }
}

