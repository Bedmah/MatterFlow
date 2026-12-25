package io.matterflow.mobile

import org.junit.Test
import org.junit.Assert.*
import org.json.JSONObject

class StageThreeTest{
 private val channel=room(obj("id" to "c","type" to "O","display_name" to "Studio"),JSONObject(),"self")
  .copy(time=80,unread=110,mentions=3,push="all")
 private val dm=channel.copy(id="d",kind="D",unread=4,mentions=1)
 private val thread=channel.copy(id="r",kind="G",unread=2,mentions=0)
 private val mixed=Smart(notify=mapOf("folder.a" to Delivery.SILENT,"folder.b" to Delivery.MENTIONS,
  "channels" to Delivery.ALL,"thread" to Delivery.OFF,"groups" to Delivery.OFF,"mention" to Delivery.SILENT))
 private fun result(at:Boolean,r:Room=channel,s:Smart=mixed,ids:Set<String> = setOf("a","b"),reply:Boolean=false,quiet:Boolean=false)=
  s.delivery(r,reply,at,ids,false,false,quiet,100)
 @Test fun intersectInEitherOrder(){
  assertEquals(Delivery.OFF,result(false))
  assertEquals(Delivery.SILENT,result(true))
  assertEquals(Delivery.SILENT,result(true,ids=setOf("b","a")))
  assertEquals(Delivery.OFF,result(true,s=mixed.copy(notify=mixed.notify+("folder.b" to Delivery.OFF))))
  assertEquals(Delivery.OFF,result(true,quiet=true))
  assertEquals(Delivery.OFF,result(true,s=mixed.copy(pauses=mapOf("c" to 110L))))
 }
 @Test fun overridesAndLimits(){
  val chat=mixed.copy(notify=mixed.notify+("chat.c" to Delivery.ALL))
  assertEquals(Delivery.ALL,result(false,s=chat))
  assertEquals(Delivery.OFF,result(true,channel.copy(push="none"),chat))
  assertEquals(Delivery.OFF,result(false,channel.copy(push="mention"),chat))
  assertEquals(Delivery.OFF,result(true,channel.copy(muted=true),chat))
  assertEquals(Delivery.OFF,result(false,thread,ids=emptySet()))
  assertEquals(Delivery.OFF,result(false,ids=emptySet(),reply=true))
  assertEquals(Delivery.SILENT,result(true,ids=emptySet(),reply=true))
  assertEquals(Delivery.ALL,result(false,ids=emptySet()))
 }
 @Test fun unknownMention(){
  val old=channel.copy(time=50,mentions=2)
  assertTrue(needsMentionSummary(channel,old,"all",result(false),result(true)))
  assertFalse(needsMentionSummary(channel,old,"all",result(false),Delivery.OFF))
  assertFalse(needsMentionSummary(channel,old,"all",result(false),result(true),false))
  assertFalse(needsMentionSummary(channel.copy(seen=80),old,"all",result(false),result(true)))
  assertFalse(needsMentionSummary(channel,old.copy(mentions=3),"all",result(false),result(true)))
 }
 @Test fun compact(){
  val stats=folderStats(listOf(channel,dm,channel,thread),true,false)
  assertEquals(116,stats.count.total)
  assertEquals(4,stats.direct);assertEquals(3,stats.mentions);assertEquals(109,stats.ordinary)
  assertEquals(Tally(2,1),folderStats(listOf(dm,channel,thread),false,false).count)
  assertTrue(folderStats(listOf(channel.copy(muted=true)),true,true).onlyMuted)
  assertFalse(stats.onlyMuted)
  assertEquals(Badge.COMPACT,Smart().mode("all",true,true))
  assertEquals(Badge.SPLIT,Smart().mode("rows",true,true))
  assertEquals(Badge.SPLIT,Smart().mode("all",true,false))
  val custom=Smart(badges=mapOf("*" to Badge.SUM,"new" to Badge.OFF))
  assertEquals(Badge.SUM,custom.mode("all",true,true))
  assertEquals(Badge.SUM,custom.withBadge("*",Badge.COMPACT).mode("rows",true))
  assertEquals(Badge.SPLIT,Smart().withBadge("*",Badge.COMPACT).mode("rows",true))
  assertEquals(Badge.OFF,custom.mode("new",true,true))
 }
 @Test fun privacy(){
  val look=NoticeLook(avatars=false,title=false,actions=false,grouping=Bundling.ACCOUNT,secret=true)
  assertEquals(look,NoticeLook.decode(look.encode()))
  assertEquals(NoticeMode.HIDDEN,look.effective(NoticeMode.TEXT,true))
  assertEquals(NoticeMode.SENDER,look.effective(NoticeMode.SENDER,false))
  assertEquals(NoticeMode.HIDDEN,NoticeLook.decode("invalid").mode)
  val p=post(obj("id" to "p","message" to "Test","channel_id" to "c","user_id" to "u"))
  assertEquals(NoticeText("MatterFlow","Test"),noticeText(NoticeMode.TEXT,channel,p,"Private",emptyMap()))
  val withFile=p.copy(text="",files=listOf(FileRef("x","file.pdf",120,false)))
  assertEquals("Вложение",noticeText(NoticeMode.TEXT,channel,withFile,"Private",emptyMap(),attachment=false).body)
 }
 @Test fun separateActions(){
  assertNotEquals(Bundling.SINGLE.key("c","","1"),Bundling.SINGLE.key("c","","2"))
  assertEquals(Bundling.CHAT.key("c","","1"),Bundling.CHAT.key("c","","2"))
  assertNotEquals(Bundling.ACCOUNT.key("c","r","1"),Bundling.ACCOUNT.key("c","","2"))
 }
}
