package io.matterflow.mobile

import org.junit.Test
import org.junit.Assert.*
import org.json.*

class ProtocolTest {
 @Test fun serverBoundary(){
  assertEquals("https://example.org/mm",origin("Example.org/mm/"))
  for(value in listOf("http://example.org","https://user:pass@example.org","example.org?token=q","example.org/#a","http://127.0.0.1:18081"))
   assertThrows(IllegalArgumentException::class.java){origin(value)}
  for(id in listOf("../me","x/y","x%2fy","x?d"))assertThrows(IllegalArgumentException::class.java){id.seg()}
 }
 @Test fun sessionScope(){
  val s=Session("https://example.org","",Person("a","u","User"),"t")
  assertNotEquals(s.scope,s.copy(base="https://example.net").scope)
  assertNotEquals(s.scope,s.copy(user=s.user.copy(id="b")).scope)
  assertEquals(s.scope,s.copy(key="new").scope)
 }
 @Test fun channelType(){
  val c=obj("id" to "r","name" to "u__me","type" to "D","total_msg_count" to 12,"total_msg_count_root" to 6)
  val m=obj("msg_count" to 8,"msg_count_root" to 5,"roles" to "channel_admin channel_user")
  val d=room(c,m,"me")
  assertEquals("u",d.peer);assertEquals(4,d.unread);assertTrue(d.admin)
  for(kind in listOf("O","P","G")){
   val r=room(c.put("type",kind),m,"me")
   assertEquals("",r.peer);assertEquals(1,r.unread)
  }
  assertFalse(room(c,m.put("roles","not_channel_admin"),"me").admin)
 }
 private fun item(id:String,t:Int)=obj("id" to id,"channel_id" to "ch","user_id" to "u","create_at" to t,"message" to "abc")
 @Test fun deletedContent(){
  val p=post(item("a",1).put("delete_at",10).put("file_ids",JSONArray(listOf("f"))).put("metadata",obj("reactions" to JSONArray(listOf(obj("emoji_name" to "smile","user_id" to "u"))))))
  assertTrue(p.deleted&&p.text.isEmpty()&&p.files.isEmpty()&&p.reacts.isEmpty())
  assertEquals("u",p.uid);assertEquals(1L,p.time)
 }
 @Test fun overlap(){
  val first=page(obj("posts" to obj("a" to item("a",1),"b" to item("b",2))))
  assertEquals(listOf("b","a"),first.map{it.id})
  val both=merge(first,listOf(post(item("a",1).put("message","updated")),post(item("c",3))))
  assertEquals(listOf("c","b","a"),both.map{it.id});assertEquals("updated",both.last().text)
 }
}

