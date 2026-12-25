package io.matterflow.mobile

import org.junit.Test
import org.junit.Assert.*
import org.json.*

class BackgroundTest{
 private val dm=room(obj("id" to "d","type" to "D","name" to "me__peer"),JSONObject(),"me").copy(unread=8)
 private val other=dm.copy(id="g",kind="G")
 private val channel=dm.copy(id="o",kind="O",unread=1)
 private val muted=dm.copy(id="p",kind="P",muted=true)
 private val rows=listOf(dm,other,channel,muted,dm.copy(id="zero",unread=0))
 private val pins=listOf(Folder("set","Папка",listOf("g","g","o","p","zero"),"custom"))
 private fun count(id:String)=folderBadge(folderRows(id,rows,pins,setOf("g")))
 @Test fun uniqueUnreadRooms(){
  assertEquals(3,count("all"));assertEquals(2,count("new"))
  assertEquals(1,count("dm"));assertEquals(1,count("groups"));assertEquals(1,count("channels"))
  assertEquals(2,count("set"));assertEquals(1,folderBadge(listOf(muted.copy(mentions=1))))
 }
 private val post=post(obj("id" to "msg","channel_id" to "d","user_id" to "peer","message" to "synthetic"))
 @Test fun activeAndSilent(){
  assertTrue(shouldNotify(dm,post,"me",false,"online",false))
  assertFalse(shouldNotify(dm,post,"me",false,"online",true))
  assertFalse(shouldNotify(dm,post,"me",true,"dnd",false))
  assertFalse(shouldNotify(dm,post.copy(uid="me"),"me",true,"online",false))
  assertFalse(shouldNotify(dm,post.tombstone(),"me",false,"away",false))
  assertFalse(shouldNotify(dm.copy(push="none"),post,"me",true,"online",false))
  assertFalse(shouldNotify(dm.copy(muted=true),post,"me",true,"online",false))
 }
 @Test fun channelRules(){
  val p=post.copy(ch="o")
  assertFalse(shouldNotify(channel,p,"me",false,"online",false))
  assertTrue(shouldNotify(channel,p,"me",true,"online",false))
  assertTrue(shouldNotify(channel.copy(push="all"),p,"me",false,"away",false))
  assertFalse(shouldNotify(dm,p,"me",true,"online",false))
 }
 @Test fun proportions(){
  assertEquals(720,tileDimensions(1080,true).height)
  assertEquals(1080,tileDimensions(1080,false).height)
 }
}
