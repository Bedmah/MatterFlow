package io.matterflow.mobile

import org.json.*
import org.junit.Assert.*
import org.junit.Test

class ParityTest {
 @Test fun ownPlanned(){
  fun row(id:String,time:Long,uid:String="me")=obj("id" to id,"channel_id" to "ch","user_id" to uid,"scheduled_at" to time)
  val response=obj("team" to JSONArray(listOf(row("b",400),row("x",100,"other"))),"directChannels" to JSONArray(listOf(row("a",200),row("b",400))))
  assertEquals(listOf("a","b"),plannedRows(response,"team","me").map{it.s("id")})
 }
 @Test fun hiddenActivity(){
  assertFalse(person(obj("id" to "u","props" to obj("show_last_active" to "false"))).showActivity)
  assertFalse(person(obj("id" to "u","is_bot" to true)).showActivity)
  assertEquals("Не в сети",activityLabel("offline",0))
 }
 @Test fun onlyDirectShowsReplies(){
  val root=post(obj("id" to "root","channel_id" to "c"))
  val answer=root.copy(id="reply",root="root")
  for(type in listOf("D","G","P","O",""))for(enabled in listOf(false,true)){
   val flat=inlineEnabled(enabled,type)
   assertEquals(type=="D"&&enabled,includesPost(flat,"",answer))
   assertTrue(includesPost(flat,"",root))
   assertTrue(includesPost(flat,"root",answer))
   assertFalse(includesPost(flat,"other",answer))
  }
 }
 @Test fun customFieldsRequireVisibleLabels(){
  val option=obj("id" to "a","name" to "Студия")
  val attr=obj("visibility" to "when_set","display_name" to "Компания","options" to JSONArray().put(option).put(obj("id" to "b","name" to "Удалено","delete_at" to 12)))
  val rows=listOf(obj("id" to "1","type" to "multiselect","attrs" to attr),obj("id" to "2","name" to "Скрыто","attrs" to obj("visibility" to "hidden")),obj("id" to "3","name" to "Удалено","delete_at" to 1))
  assertEquals(listOf("Компания" to "Студия"),profileRows(rows,obj("1" to JSONArray(listOf("unknown","b","a","a")),"2" to "private","3" to "gone")))
  assertTrue(profileRows(rows,JSONObject()).isEmpty())
 }
 @Test fun customStatusExpires(){
  val data=obj("emoji" to "lab_logo","text" to "На встрече","duration" to "one_hour","expires_at" to "2026-03-01T10:00:00Z")
  val t=java.time.Instant.parse("2026-03-01T10:00:00Z").toEpochMilli()
  val props=obj("customStatus" to data.toString())
  assertEquals("lab_logo",mood(props,t-1)?.icon)
  assertNull(mood(props,t));assertNull(mood(obj("customStatus" to "malformed")))
  assertNull(mood(obj("customStatus" to data.put("expires_at","").toString())))
 }
 @Test fun timezoneChoice(){
  val tz=obj("automaticTimezone" to "Europe/Moscow","manualTimezone" to "UTC","useAutomaticTimezone" to "false")
  assertEquals("UTC",userZone(tz))
  assertEquals("Europe/Moscow",userZone(tz.put("useAutomaticTimezone",true)))
  assertEquals("",userZone(tz.put("automaticTimezone","broken")))
 }
 @Test fun standardAliasesAndSkinTones(){
  val data=parseGlyphs(listOf("people-body\t👍\t+1\tthumbsup","people-body\t👍🏼\t+1_medium_light_skin_tone"))
  assertEquals("👍",data.table["thumbsup"]);assertEquals("👍🏼",data.table["+1_medium_light_skin_tone"])
  assertEquals(2,data.sections["people-body"]?.size)
 }
}
