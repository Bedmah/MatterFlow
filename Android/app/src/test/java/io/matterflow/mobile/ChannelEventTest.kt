package io.matterflow.mobile

import org.junit.Assert.*
import org.junit.Test
import org.json.JSONObject

class ChannelEventTest {
 private fun sample(kind:String,props:JSONObject=JSONObject(),msg:String="server event")=obj("id" to "a","user_id" to "owner","channel_id" to "r","type" to kind,"message" to msg,"props" to props)
 private val names=mapOf("owner" to Person("owner","mod","Игорь"),"new" to Person("new","test","Ева"))
 @Test fun noProseHeuristics(){
  for(kind in listOf("","custom_bot","system_auto_responder")){
   val msg=post(sample(kind,msg="Игорь присоединился к каналу"))
   assertNull(msg.event)
   assertEquals(msg.text,preview(msg,names))
  }
 }
 @Test fun incomingAndHistory(){
  val input=sample("system_join_channel",obj("username" to "mod"))
  val ws=post(JSONObject(input.toString()))
  val history=page(obj("order" to org.json.JSONArray().put("a"),"posts" to obj("a" to input))).single()
  assertEquals(ws,history)
  assertEquals("@mod теперь в канале",preview(ws))
  assertEquals("Игорь теперь в канале",preview(history,names))
  assertEquals("Игорь больше не в канале",preview(post(sample("system_leave_channel")),names))
 }
 @Test fun subjectIsNotOperator(){
  val removed=post(sample("system_remove_from_channel",obj("removedUserId" to "new","removedUsername" to "test")))
  assertEquals("Из канала удалили участника · Ева",preview(removed,names))
  assertTrue(preview(removed).endsWith("@test"))
  val guest=post(sample("system_add_guest_to_chan",obj("addedUserId" to "new")))
  assertEquals("Новый гость · Ева",preview(guest,names))
  assertEquals("server event",preview(post(sample("system_remove_from_channel")),names))
 }
 @Test fun eventBoundaryAndDeletion(){
  val chat=post(sample(""))
  val system=post(sample("system_displayname_change",obj("new_displayname" to "Проект")))
  assertEquals("Новое название канала «Проект»",preview(system,names))
  assertTrue(beginsGroup(system,chat))
  assertFalse(beginsGroup(chat,chat.copy(id="other")))
  assertNull(system.tombstone().event)
  assertEquals("Сообщение удалено",preview(system.tombstone()))
  assertEquals("server event",preview(post(sample("system_unknown"))))
 }
 @Test fun privateNotification(){
  val p=post(sample("system_join_channel"))
  val r=room(obj("id" to "r","type" to "O","display_name" to "Тест"),JSONObject(),"me")
  assertEquals(NoticeText("Тест","Игорь теперь в канале"),noticeText(NoticeMode.FULL,r,p,"Игорь",emptyMap(),names))
  for(m in listOf(NoticeMode.SENDER,NoticeMode.HIDDEN))assertEquals(NoticeText(),noticeText(m,r,p,"Игорь",emptyMap(),names))
 }
 @Test fun wallConstraints(){
  assertEquals(5,defaultOpacity(true));assertEquals(7,defaultOpacity(false))
  assertEquals(WallStyle(0,60),wallLimits(-2,1))
  assertEquals(WallStyle(35,160),wallLimits(55,200))
  assertEquals(648,tileWidth(1080,1260,60))
  assertEquals(1080,tileWidth(1080,1260,100))
  assertEquals(1728,tileWidth(1080,1260,160))
  assertEquals(432,tileDimensions(648,true).height)
 }
}
