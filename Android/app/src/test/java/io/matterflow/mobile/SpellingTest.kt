package io.matterflow.mobile

import kotlinx.coroutines.runBlocking
import java.io.File
import org.junit.Assert.*
import org.junit.Test

class SpellingTest{
 private val checker=Spelling{File("src/main/assets/spell",it).inputStream()}
 @Test fun bothDictionaries()=runBlocking{
  assertEquals(emptyList<String>(),checker.check("Привет! Проверяем сообщения и обсуждения. Ёлка, ещё, кошки. Hello friends, running quickly, don't worry!").map{it.word})
 }
 @Test fun typoAndOffsets()=runBlocking{
  val draft="😄 **Превет**! Helo, проверка."
  val errors=checker.check(draft)
  assertEquals(listOf("Превет","Helo"),errors.map{draft.substring(it.start,it.end)})
  assertEquals("Привет",checker.suggest("Превет").first())
  assertEquals("Hello",checker.suggest("Helo").first())
  assertEquals("world",checker.suggest("wrold").first())
  assertEquals(listOf(Mark(1,6,"wrold")),checker.check("_wrold_"))
  assertEquals("привет",checker.suggest("првиет").first())
 }
 @Test fun syntax()=runBlocking{
  val draft="""@ошыбка ~helo #oopsie test@wrold.test https://helo.test/превет 
ABC-123 :helo: 192.0.2.1 C:\exampel\helo \\exampel\helo 
`helo` ```
Превет
```
/command helo
[Превет](https://exampel.test) Android SQL WiFi Mattermost"""
  assertEquals(listOf("Превет"),checker.check(draft).map{it.word})
 }
 @Test fun largeDraft()=runBlocking{
  assertEquals(500,checker.check("Сообщения в чате. Превет! ".repeat(500)).size)
  assertTrue(checker.check("x".repeat(16000)).isEmpty())
 }
}
