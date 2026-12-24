package io.matterflow.mobile
import java.io.IOException
import org.junit.Test
import org.junit.Assert.*

class MobileParityTest {
 @Test fun searchAndDrafts(){
  val id="a".repeat(26);val post="b".repeat(26)
  val order=org.json.JSONArray().put("invalid").put(id).put(id)
  val row=obj("id" to id,"post_id" to post,"name" to "Макет.png","mime_type" to "image/png","size" to 800)
  val results=obj("file_infos" to obj(id to row),"order" to order)
  assertEquals(post,filesFrom(results).single().post)
  assertTrue(filesFrom(results).single().file.image)
  row.put("delete_at",12345);assertTrue(filesFrom(results).isEmpty())
  val draft=obj("channel_id" to id,"root_id" to post,"message" to "черновик")
  assertEquals(post,remoteDrafts(listOf(draft,obj("channel_id" to "../","message" to "?" ))).single().root)
  assertEquals(1,namedRows("""{"groups":[{"id":"test"}]}""","groups").size)
  assertEquals(1,namedRows("""[{"id":"test"}]""","groups").size)
 }
 @Test fun browserLogin(){
  val a=AuthAttempt("https://chat.example.org/team","client-1",false,100)
  val url=a.requestUrl()
  assertEquals("/team/oauth/authorize",url.encodedPath)
  assertEquals("S256",url.queryParameter("code_challenge_method"))
  assertEquals(43,url.queryParameter("code_challenge")?.length)
  assertFalse(url.toString().contains(a.verifier))
  val state=url.queryParameter("state")!!
  val cb=APP_CALLBACK+"?code=demo&state="+state
  assertNull(a.takeCode(cb.replace("oauth/","other/"),101))
  assertNull(a.takeCode(cb.replace(state,"other"),101))
  assertNull(a.takeCode(cb+"&state="+state,101))
  assertNull(a.takeCode(cb,300101))
  assertEquals("demo",a.takeCode(cb,201))
  assertNull(a.takeCode(cb,202))
  assertThrows(IllegalArgumentException::class.java){AuthAttempt("http://server.invalid","test",false,0L)}
 }
 @Test fun siteLinks(){
  val server="https://chat.example.org/mm"
  val id="a".repeat(26)
  val root="mattermost://chat.example.org/mm"
  assertEquals(Destination("post",id,"studio"),destination(server,"$root/studio/pl/$id?test=1"))
  assertEquals(Destination("thread",id,"studio"),destination(server,"$server/studio/threads/$id"))
  assertEquals(Destination("post",id,"studio"),destination(server,"$server/studio/channels/qa/$id"))
  assertEquals(Destination("direct","tester","studio"),destination(server,"$root/studio/messages/%40tester"))
  assertEquals(Destination("channel","news",""),destination(server,"$root/_redirect/channel/news"))
  assertEquals(Destination("profile","alex",""),destination(server,"$root/profile/alex/"))
  for(link in listOf("https://chat.example.org:5443/mm","https://user@chat.example.org/mm","http://chat.example.org/mm","$server/..","https://chat.example.org/other","https://chat.example.org.evil.test/mm","https://chat.example.org/mm2","$root/%2e%2e"))assertNull(destination(server,"$link/studio/pl/$id"))
  assertNull(destination(server,"$root/studio/messages/%40john%2Fdoe"))
  assertNull(destination(server,"$root/studio/pl/1"))
 }
 @Test fun seekAndStop(){
  val file=FileRef("a","media",900000L,false)
  val bytes=ByteArray(file.size.toInt()){(it*7).toByte()}
  var requests=0
  val data=MediaReader(file){a,b->requests++;bytes.copyOfRange(a.toInt(),b.toInt()+1)}
  val dst=ByteArray(43)
  for(pos in listOf(0,104,761345,899990,4)){
   val size=minOf(37,bytes.size-pos)
   assertEquals(size,data.read(pos.toLong(),dst,3,37))
   assertArrayEquals(bytes.copyOfRange(pos,pos+size),dst.copyOfRange(3,3+size))
  }
  assertEquals(3,requests)
  assertEquals(-1,data.read(file.size,dst,0,3))
  data.stop();assertEquals(-1,data.read(1L,dst,0,3))
  val full=MediaReader(file){_,_->bytes}
  assertEquals(1,full.read(800000L,dst,0,1))
  assertEquals(bytes[800000],dst[0])
  assertThrows(IOException::class.java){MediaReader(file){_,_->ByteArray(11)}.read(1L,dst,0,3)}
 }
 @Test fun termsAndReactions(){
  assertTrue(validDictionaryWord("Слово"));assertTrue(validDictionaryWord("co-author"))
  assertFalse(validDictionaryWord("a"));assertFalse(validDictionaryWord("two words"));assertFalse(validDictionaryWord("@login"))
  assertEquals(listOf("rocket","heart","moon"),reactionsFor(listOf("rocket","heart"),listOf("rocket","moon")).take(3))
 }
}
