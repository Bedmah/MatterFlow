package io.matterflow.mobile

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.junit.Assert.*
import org.junit.Test

class FormattingTest {
 @Test fun inline(){
  val start=TextFieldValue("👋 Слово!",TextRange(8,3))
  for(f in listOf(Format.Bold,Format.Italic,Format.Code,Format.Strike)){
   val r=formatDraft(start,f)
   assertEquals("👋 "+f.open+"Слово"+f.close+"!",r.text)
   assertEquals(start.text,formatDraft(r,f).text)
  }
  val link=formatDraft(start,Format.Link)
  assertEquals("👋 [Слово](https://)!",link.text)
  assertEquals("https://",link.text.substring(link.selection.min,link.selection.max))
 }
 @Test fun multiLine(){
  val draft=TextFieldValue("Начало\nстрока 1\nстрока 2\nконец",TextRange(8,22))
  for(f in listOf(Format.Quote,Format.Title,Format.Number,Format.List)){
   val result=formatDraft(draft,f)
   assertEquals("Начало\n"+f.prefix(1)+"строка 1\n"+f.prefix(2)+"строка 2\nконец",result.text)
   assertEquals(draft.text,formatDraft(result,f).text)
  }
  val block=formatDraft(TextFieldValue("val x",TextRange(0,5)),Format.Block)
  assertEquals("```\nval x\n```",block.text)
  assertEquals("val x",formatDraft(block,Format.Block).text)
 }
 @Test fun cursor(){
  for(op in Format.entries){
   val r=formatDraft(TextFieldValue(""),op)
   assertTrue(r.selection.collapsed)
   assertEquals(op.prefix(1).length+op.open.length,r.selection.start)
  }
  val words="Строка для проверки 🐯\n".repeat(300)
  val result=formatDraft(TextFieldValue(words,TextRange(0,words.length)),Format.Number)
  assertTrue(result.text.endsWith("300. Строка для проверки 🐯\n"))
  assertEquals(words,formatDraft(result,Format.Number).text)
 }
}
