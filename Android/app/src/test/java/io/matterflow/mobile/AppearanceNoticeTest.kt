package io.matterflow.mobile

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Test
import org.junit.Assert.*

class AppearanceNoticeTest {
 private val dm=Room("d","D","raw","",0,"peer",2,0,0,false,false,"","","")
 private val p=Post("p","d","peer",1,"Привет\n:wave:", "",0,false,false,false,emptyList(),emptyMap())
 private fun render(mode:NoticeMode,room:Room=dm,msg:Post=p)=noticeText(mode,room,msg,"Ева",mapOf("wave" to "👋"))
 @Test fun defaultsAndPrivacy(){
  assertEquals(NoticeMode.FULL,NoticeMode.restore(null))
  assertEquals(NoticeText("Ева","Привет 👋"),render(NoticeMode.FULL))
  val ch=dm.copy(kind="O",title="Команда")
  assertEquals("Ева · Команда",render(NoticeMode.FULL,ch).title)
  assertEquals(NoticeText("Ева"),render(NoticeMode.SENDER,ch))
  assertEquals(NoticeText(),render(NoticeMode.HIDDEN,ch))
  assertEquals(NoticeText(),render(NoticeMode.FULL,dm,p.copy(deleted=true)))
  for(mode in NoticeMode.entries)assertEquals(mode,NoticeMode.restore(mode.name))
 }
 @Test fun fileAndLimit(){
  val file=p.copy(text="",files=listOf(FileRef("id","пример.txt",4,false)))
  assertEquals("пример.txt",render(NoticeMode.FULL,dm,file).body)
  assertEquals("Фото",render(NoticeMode.FULL,dm,file.copy(files=listOf(file.files.first().copy(image=true)))).body)
  assertEquals(NoticeText(),render(NoticeMode.HIDDEN,dm,file))
  assertEquals(499,render(NoticeMode.FULL,dm,p.copy(text="я".repeat(499)+"👋")).body.length)
 }
 @Test fun graphiteMigration(){
  assertEquals(GRAPHITE,restoredTheme(1,5,true))
  assertEquals(1,restoredTheme(1,5,false))
  assertEquals(0,restoredTheme(0,5,true))
  assertEquals(2,restoredTheme(2,5,true))
  assertNotEquals(flowColors(false,SKY).background,flowColors(false,SKY,true).background)
 }
 @Test fun graphiteContrast(){
  fun ratio(a:Color,b:Color)=(a.luminance()+.05f)/(b.luminance()+.05f)
  for(i in tones.indices){
   val c=flowColors(false,i,true)
   assertEquals(c.background.red,c.background.blue,0.001f)
   for(s in listOf(c.background,c.surface,c.surfaceVariant,c.secondaryContainer,c.tertiaryContainer,c.primaryContainer)){
    assertTrue(ratio(c.onSurface,s)>=4.5f)
    assertTrue(ratio(c.primary,s)>=4.5f)
    assertTrue(ratio(c.onSurfaceVariant,s)>=4.5f)
   }
   assertTrue(ratio(Color.White,c.secondary)>=4.5f)
  }
 }
}
