package io.matterflow.mobile

import org.junit.Test
import org.junit.Assert.*
import org.json.JSONObject

class StageTwoTest {
 private val dm=room(obj("id" to "d","type" to "D","name" to "me__peer"),JSONObject(),"me").copy(unread=8,push="all")
 private val group=dm.copy(id="g",kind="G",mentions=2)
 private val other=group.copy(id="c",kind="O",mentions=0)
 private val folders=listOf(Folder("set","Папка",listOf("g","c"),"custom"),Folder("fav","★",listOf("d"),"favorites"))
 @Test fun projectedFavorite(){
  val state=Smart(home=mapOf("d" to HomeSlot("set",1)))
  assertEquals(listOf("g","d","c"),state.project(folders).first().ids)
  assertEquals(listOf("g","c"),folders.first().ids)
  assertEquals(listOf("g","c"),state.project(folders.take(1)).first().ids)
 }
 @Test fun localPinsSurvive(){
  val s=Smart().pin("dm","d").pin("set","d").pin("set","c").moved("set","c","d")
  assertEquals(listOf("c","d"),s.pins["set"])
  assertEquals(s,Smart.decode(s.encode()))
  assertEquals(listOf("d"),s.pin("set","d").pins["dm"])
 }
 @Test fun counts(){
  val rows=listOf(dm,group,dm,other.copy(muted=true))
  assertEquals(Tally(10,6),tally(rows,true,false))
  assertEquals(Tally(2,1),tally(rows,false,true))
  assertEquals(Tally(2,0),tally(listOf(group.copy(muted=true)),true,false))
  assertEquals(Badge.SPLIT,Smart().mode("dm",true))
  assertEquals(Badge.DOT,Smart(badges=mapOf("*" to Badge.SUM,"dm" to Badge.DOT)).mode("dm",true))
 }
 @Test fun folders(){
  fun ids(id:String,keep:String?=null)=smartRows(id,listOf(dm.copy(unread=0),group,other),folders,setOf("c"),true,false,keep,setOf(dm.peer),setOf(dm.peer)).map{it.id}
  for(id in listOf("all","dm","bots","jira"))assertEquals(listOf("d"),ids(id))
  for(id in listOf("groups","mention","new"))assertEquals(listOf("g"),ids(id))
  assertEquals(listOf("d","g"),ids("new","d"))
 }
 @Test fun precedence(){
  val base=Smart(notify=mapOf("channels" to Delivery.ALL,"thread" to Delivery.OFF,"mention" to Delivery.SILENT,"folder.set" to Delivery.OFF,"folder.alt" to Delivery.ALL))
  fun check(s:Smart,room:Room=other,at:Boolean=true,quiet:Boolean=false)=s.delivery(room,true,at,setOf("set","alt"),false,false,quiet,100)
  assertEquals(Delivery.OFF,check(base))
  assertEquals(Delivery.SILENT,base.delivery(other,true,true,emptySet(),false,false,false,100))
  val chat=base.copy(notify=base.notify+("chat.c" to Delivery.ALL))
  assertEquals(Delivery.ALL,check(chat))
  assertEquals(Delivery.OFF,check(chat,other.copy(push="none")))
  assertEquals(Delivery.OFF,check(chat,other.copy(push="mention"),false))
  assertEquals(Delivery.OFF,check(chat,quiet=true))
  val exception=chat.copy(bypass=setOf("c"),pauses=mapOf("c" to 90L))
  assertEquals(Delivery.ALL,check(Smart.decode(exception.encode()),quiet=true))
  assertEquals(Delivery.OFF,check(exception.copy(pauses=mapOf("c" to 120L))))
  assertEquals(Delivery.OFF,chat.delivery(other,false,false,emptySet(),true,true,false,100))
 }
}
