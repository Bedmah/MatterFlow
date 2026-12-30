@file:OptIn(androidx.compose.ui.InternalComposeUiApi::class)
package io.matterflow.mobile
import android.content.*
import android.content.res.Configuration
import android.graphics.Bitmap
import android.os.*
import android.view.*
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.*
import org.junit.Assert.*
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.concurrent.CountDownLatch

internal class QARegexpTest:ReleaseLab(){
 @Test fun wiki(){
  check(wikiLine("* item *bold*")=="- item **bold**")
  check(wikiLine("{{x || y}} [~login]")=="`x || y` @login")
  check(wikiLine("||a||b||")==" | a | b | ")
 }
 @Test fun regex(){
  val list=listOf(
   "Conveniences.kt:119" to """(?:^|\s)@([\p{L}\d._-]{1,64})$""",
   "Chat.kt:117" to """(?m)\[([^\[\]\n]+)]\(((?:https?|mattermost)://[^\s)]+)\)|((?:https?|mattermost)://[^\s<>]+)|\*\*([^*]+)\*\*|\x60\x60\x60\n?([\s\S]*?)\n?\x60\x60\x60|\x60([^\x60]+)\x60|(?<![\p{L}\d_])(@[\w.-]+)|(?<![\p{L}\d_])_([^_]+)_(?![\p{L}\d_])|~~([^~]+)~~|^## ([^\n]+)|^> ([^\n]+)|^(- )""",
   "Chat.kt:626" to "/[a-zA-Z0-9_-]+(?: .*|)",
   "DeskTools.kt:41" to "[a-z0-9]{26}",
   "Extras.kt:70" to "[a-z0-9][a-z0-9_-]{1,63}",
   "Flow.kt:31" to """\s+""",
   "Flow.kt:1345" to "[a-zA-Z0-9_-]+",
   "Flow.kt:1346" to "[a-zA-Z0-9_-]+",
   "Flow.kt:2057" to "[a-z0-9][a-z0-9_-]{1,63}",
   "Glyphs.kt:48" to "[A-Za-z0-9_+-]{1,128}",
   "Glyphs.kt:49" to ":([A-Za-z0-9_+-]{1,128}):",
   "JiraBoard.kt:8" to "[A-Z][A-Z0-9_]*-[1-9][0-9]{0,15}",
   "JiraBoard.kt:9" to "customfield_[0-9]{1,10}",
   "JiraBoard.kt:26" to "[A-Z][A-Z0-9_]{0,39}",
   "JiraBoard.kt:54" to "[a-z0-9][a-z0-9._-]{0,63}",
   "JiraBoard.kt:76" to "[a-z0-9]{26}",
   "JiraBoard.kt:105" to "[0-9]{1,24}",
   "JiraBoard.kt:110" to "%(2f|5c|00|25)",
   "JiraUi.kt:208" to """\[~([a-zA-Z0-9._-]+)]""",
   "JiraUi.kt:209" to """\[([^|\]\n]{1,250})\|(https?://[^\s\]]+)]""",
   "JiraUi.kt:210" to """\[\^([^]\n]+)]""",
   "JiraUi.kt:211" to """\{\{([^}]+)\}\}""",
   "JiraUi.kt:212" to """(?<!\*)\*([^*\n]+)\*(?!\*)""",
   "JiraUi.kt:213" to """^h[1-6]\. """,
   "JiraUi.kt:213" to """^\* """,
   "JiraUi.kt:229" to """\[([^]\n]{1,250})]\((https?://[^\s)]+)\)|https?://[^\s<>]+|\b[A-Z][A-Z0-9_]*-\d+\b|\*\*([^*\n]+)\*\*|@[\w.-]+|_([^_\n]+)_|\x60([^\x60]+)\x60""",
   "LocalNames.kt:6" to "\\s+",
   "MediaPipe.kt:13" to """bytes\s+(\d+)-(\d+)/(\d+)""",
   "MobileAuth.kt:21" to "[a-zA-Z0-9._-]{3,128}",
   "MobileAuth.kt:43" to "[a-zA-Z0-9._~-]{1,2048}",
   "MobileLinks.kt:6" to "[a-zA-Z0-9_.-]{1,64}",
   "MobileLinks.kt:7" to "[a-z0-9]{26}",
   "MobileLinks.kt:9" to """(?i)%2e|%2f|%5c|/\.\.?(/|$)""",
   "Notice.kt:12" to """[\s\u202a-\u202e\u2066-\u2069]+""",
   "Notice.kt:13" to """:([+\w-]{1,64}):""",
   "PostCards.kt:7" to """\*\*([^*\n]+)\*\*""",
   "PostCards.kt:8" to """\[([^\[\]\n]+)]\(https?://[^\s)]+\)""",
   "ReadProgress.kt:6" to "[a-z0-9]{26}",
   "Updates.kt:16" to """([A-Za-z][A-Za-z0-9_]*)\s*-\s*"([0-9]+\.[0-9]+\.[0-9]+)"""",
   "Updates.kt:17" to """[0-9]+\.[0-9]+\.[0-9]+""",
   "Spelling.kt:31" to "\\s+",
   "Spelling.kt:94" to """(?m)^\s*/[a-zA-Z][^\n]*|\x60{3}[\s\S]*?(?:\x60{3}|\z)|\x60[^\x60\n]*(?:\x60|$)|(?:[a-zA-Z]+://|www\.|[a-zA-Z]:[\\/]|\\\\|/)\S+|[\w.+-]+@[\w.-]+|[@#~][\p{L}\d._-]+|:[\w+-]+:|[\p{L}\d_-]+(?:\.[\p{L}\d_-]+)+(?:/\S*)?|[\p{L}\d_]+(?:['’-][\p{L}\d_]+)*""",
   "Spelling.kt:95" to """(?:[А-Яа-яЁё]+|[a-zA-Z]+(?:['’][a-zA-Z]+)?)""",
   "Transport.kt:27" to "[A-Za-z0-9_+-]{1,128}",
   "Transport.kt:211" to "[\\\\/\r\n]"
  )
  val errors=mutableListOf<String>()
  for((location,pattern) in list){
   try{Regex(pattern)}catch(e:Exception){errors.add(location+" "+e.javaClass.simpleName)}
  }
  for(line in listOf("Обычный текст","Ссылка [название|https://example.test]","{{x || y}}","Описание *выделено*")){
   try{wikiLine(line)}catch(e:Exception){errors.add(line+" "+e.javaClass.simpleName)}
  }
  file("regex.txt").writeText("patterns="+list.size+"\n"+errors.joinToString("\n"))
  assertTrue(errors.toString(),errors.isEmpty())
 }
}
