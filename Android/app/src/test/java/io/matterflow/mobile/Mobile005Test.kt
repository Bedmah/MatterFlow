package io.matterflow.mobile
import org.json.*
import org.junit.Assert.*
import org.junit.Test

class Mobile005Test {
 private fun row(id:String,time:Long,root:String="")=obj("id" to id,"channel_id" to "c","user_id" to "u","root_id" to root,"create_at" to time,"message" to id)
 private fun data(vararg rows:JSONObject)=obj("order" to JSONArray(rows.map{it.s("id")}),"posts" to JSONObject(rows.associateBy{it.s("id")}))
 @Test fun orderExcludesExtraRoots(){
  val page=data(row("r",2,"root"))
  page.o("posts").put("root",row("root",1))
  assertEquals(listOf("r"),orderedPosts(page).map{it.id})
 }
 @Test fun pagingSkipsReplies(){
  val paths=mutableListOf<String>()
  val loaded=loadWindow("c","",false,"",false,"z",false){path->
   paths.add(path)
   if("before=z" in path)data(row("a",6,"x")).put("prev_post_id","b")else data(row("b",5))
  }
  assertEquals("b",loaded.rows.single().id)
  assertTrue(paths.last().endsWith("before=a"))
 }
 @Test fun threadTargetRedirect(){
  val window=loadWindow("c","",false,"x",false,null,false){if(it=="posts/x")row("x",2,"y")else data(row("y",1))}
  assertEquals("y",window.redirected)
  assertTrue(window.rows.isEmpty())
 }
 @Test fun emptyUnreadFallsBackToTail(){
  val window=loadWindow("c","",false,"",true,null,false){if("unread" in it)data()else data(row("y",1))}
  assertEquals("y",window.rows.single().id)
 }
 @Test fun preserveSocketChanges(){
  val p=post(row("one",1));val newer=post(row("two",2))
  val merged=reconcile(listOf(p),listOf(p),listOf(newer,p.tombstone()),true)
  assertEquals(listOf(newer,p.tombstone()),merged)
 }
 @Test fun visibleReadBoundaries(){
  val r=room(obj("id" to "c","last_post_at" to 45,"last_root_post_at" to 35),JSONObject(),"me")
  assertFalse(canConfirm(r,false,34,45))
  assertTrue(canConfirm(r,false,35,45))
  assertFalse(canConfirm(r,true,35,45))
  assertFalse(canConfirm(r.copy(rootTime=0),false,35,40))
  assertEquals(46L,threadBoundary(45))
  assertEquals(Long.MAX_VALUE,threadBoundary(Long.MAX_VALUE))
 }
 @Test fun ambiguousFieldsRequireManualSelection(){
  val options=JiraSettings(linkPeople=true,candidates=listOf("customfield_1","customfield_2"))
  val f=obj("customfield_1" to JSONArray(),"customfield_2" to JSONArray().put(obj("name" to "alex")).put(obj("name" to "demo")))
  val ticket=obj("key" to "T-1","fields" to f)
  assertEquals(setOf("alex","demo"),ticket.roles(options).keys)
  f.put("customfield_1",obj("name" to "other"))
  assertTrue(ticket.roles(options).isEmpty())
  assertEquals(setOf("other"),ticket.roles(options.copy(fields="T=1")).keys)
 }
 @Test fun meetingLinks(){
  listOf("https://127.0.0.1/room","https://u@talk.example/a","https://talk.example/","http://talk.example/a","https://talk.example/a\n","javascript:alert(1)").forEach{assertNull(meetingLink(it))}
  val url="https://talk.example/room"
  assertEquals(url,meetingResponse(obj("meeting_url" to url).toString()))
  assertTrue(runCatching{meetingResponse(obj("meeting_url" to url,"error" to "blocked").toString())}.isFailure)
  val props=obj("meeting_link" to url)
  val card=row("a",1).put("type","custom_ktalk_meeting").put("props",props)
  assertEquals(url,post(card).meeting)
  assertNull(post(card).tombstone().meeting)
  props.put("is_sensitive",true)
  assertNull(post(card).meeting)
 }
 @Test fun clientsAreSeparateHttpsOrigins(){
  assertEquals(listOf("https://one.example","https://two.example"),webClientsInput("one.example/\ntwo.example\nhttps://one.example"))
  assertTrue(runCatching{webClientsInput("http://one.example")}.isFailure)
  assertTrue(runCatching{webClientsInput("https://pw@one.example")}.isFailure)
 }
 @Test fun androidUpdateOnly(){
  assertEquals("0.0.6",BuildConfig.VERSION_NAME)
  assertEquals(26,BuildConfig.VERSION_CODE)
  assertTrue(newerVersion(BuildConfig.VERSION_NAME,"0.0.5"))
  assertFalse(newerVersion("0.0.5",BuildConfig.VERSION_NAME))
  assertTrue(newerVersion("0.0.5","0.0.4"))
  assertFalse(newerVersion("0.0.4","0.0.5"))
  assertEquals("0.0.5",androidVersion("windows - \"0.2.6\"\nandroid - \"0.0.5\""))
 }
}
