package io.matterflow.mobile

import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class BotPostTest{
 private val room=Room("ch","D","","Test",1,"bot",0,0,0,false,false,"","","")
 private val card=obj("title" to "Deploy","title_link" to "https://example.test/1","text" to "Done",
  "fields" to JSONArray(listOf(obj("title" to "Tests","value" to 12),obj("value" to false))),
  "fallback" to "backup","footer" to "Lab","image_url" to "https://example.test/private")
 private fun raw()=obj("id" to "p","type" to "slack_attachment","message" to "","channel_id" to "ch",
  "user_id" to "bot","props" to obj("attachments" to JSONArray(listOf(card))))
 @Test fun attachmentOnly(){
  val p=post(raw())
  assertEquals("Deploy Done Tests · 12 false Lab",preview(p))
  assertEquals("https://example.test/1",p.cards.single().link)
  assertEquals(preview(p),noticeText(NoticeMode.FULL,room,p,"Sender",emptyMap()).body)
  for(mode in listOf(NoticeMode.SENDER,NoticeMode.HIDDEN))
   assertEquals("Новое сообщение",noticeText(mode,room,p,"Sender",emptyMap()).body)
 }
 @Test fun concisePreview(){
  val p=post(raw().put("props",obj("card" to "**Ready** [Report](https://example.test/1)")))
  assertEquals("Ready Report",preview(p))
  assertTrue(p.visibleText().startsWith("**Ready**"))
 }
 @Test fun historyThreadAndEdits(){
  val record=raw().put("root_id","root").put("message","Intro").put("type","custom_report")
  record.o("props").a("attachments").put(obj("fallback" to "Second"))
  val p=page(obj("posts" to obj("p" to record))).single()
  assertEquals("root",p.root)
  assertEquals(2,p.cards.size)
  assertEquals("Intro Deploy Done Tests · 12 false Lab Second",preview(p))
  val edited=post(raw().put("props",obj("card" to "Updated")))
  assertEquals("Updated",merge(listOf(p),listOf(edited)).single().visibleText())
 }
 @Test fun deletedClearsCards(){
  for(p in listOf(post(raw()).tombstone(),post(raw().put("delete_at",123)))){
   assertEquals("",p.visibleText());assertTrue(p.cards.isEmpty())
   assertEquals("Сообщение удалено",preview(p))
   assertEquals(NoticeText(),noticeText(NoticeMode.FULL,room,p,"Test",emptyMap()))
  }
 }
 @Test fun malformedAndActions(){
  card.put("title_link","javascript:alert(1)")
  assertEquals("",post(raw()).cards.single().link)
  val action=obj("actions" to JSONArray(listOf(obj("integration" to obj("url" to "private")))))
  val p=post(raw().put("props",obj("attachments" to action)))
  assertTrue(p.cards.single().openOriginal)
  assertFalse(p.visibleText().contains("private"));assertTrue(preview(p).isNotBlank())
  assertTrue(preview(post(raw().put("props",obj("attachments" to "[invalid")))).isNotBlank())
 }
 @Test fun noDuplicateAndNoEmptyFileLabel(){
  val data=raw().put("metadata",obj("embeds" to JSONArray(listOf(obj("type" to "message_attachment","data" to card)))))
  assertEquals(1,post(data).cards.size)
  data.remove("props")
  assertEquals(1,post(data).cards.size)
  assertTrue(post(raw().put("props",null).put("file_ids",JSONArray(listOf("f")))).cards.isEmpty())
  assertEquals("Hello",post(raw().put("props",null).put("message","Hello")).visibleText())
 }
}
