package io.matterflow.mobile
import org.json.*
import org.junit.Assert.*
import org.junit.Test

class JiraParityTest{
 private fun item(id:Int,author:String,user:String,closed:Boolean=false)=obj("key" to "DEV-$id","fields" to obj(
  "updated" to "2026-02-0$id","reporter" to obj("name" to author),
  "customfield_2" to JSONArray().put(obj("name" to user)),
  "status" to obj("name" to "Sample","statusCategory" to obj("key" to if(closed)"done" else "new"))))
 @Test fun groupingAndRoleChanges(){
  val p=JiraSettings(true,"1, DEV=customfield_2")
  val a=item(1,"a","b");val b=item(2,"b","a");val c=item(3,"a","a")
  val m=mapOf("a" to "1","b" to "2")
  assertEquals(setOf("Автор","User"),c.roles(p)["a"])
  val items=listOf(a,a,b,c,item(4,"missing","missing"),item(5,"b","b",true))
  assertTrue(jiraGroups(items,p.copy(linkPeople=false),m).isEmpty())
  val groups=jiraGroups(items,p,m)
  assertEquals(2,groups.size)
  assertEquals(listOf("DEV-2","DEV-1"),groups.last().tickets.map{it.s("key")})
  assertEquals(1,jiraGroups(items,p,m-"b").size)
  assertEquals(1,jiraGroups(listOf(b,c).dropLast(1),p,m).size)
  assertTrue(jiraGroups(emptyList(),p,m).isEmpty())
  assertTrue(runCatching{p.copy(fields="1,2").mappings()}.isFailure)
  assertTrue(runCatching{p.copy(fields="DEV=1?key=x").mappings()}.isFailure)
 }
 @Test fun exactActiveLoginsOnly(){
  val raw=(1..5).map{obj("username" to "test$it","id" to it.toString().padStart(26,'a'),"is_bot" to (it==2),"delete_at" to if(it==3)1 else 0)}
  val names=raw.map{it.s("username")}.toSet()
  assertEquals(listOf("test1"),confirmedUsers(raw+listOf(raw[4]),names,raw[3].s("id")).map{it.login})
  assertTrue(confirmedUsers(raw,emptySet(),"").isEmpty())
 }
 @Test fun guardPartialResponses(){
  val pages=jiraPages("issues"){i->obj("total" to 3,"startAt" to i,"issues" to JSONArray().put(item(i+1,"a","b")))}
  assertEquals(3,pages.size)
  for(case in 0..3)assertTrue(runCatching{jiraPages("issues"){i->
   obj("total" to if(case==1&&i>0)2 else 3,"startAt" to if(case==2)0 else i,
    "issues" to if(case==3)JSONArray() else JSONArray().put(item(if(case==0)1 else i+1,"a","b")))
  }}.isFailure)
 }
 @Test fun secureFile(){
  val host="https://jira.example.test/app"
  val file=obj("id" to "17","content" to "$host/secure/attachment/17/report.pdf")
  assertNotNull(safeJiraFile(host,file))
  for(url in listOf("https://else.example.test/secure/attachment/17/a","$host/secure/attachment/17/..","$host/secure/attachment/17/%2Ftest","$host/secure/attachment/18/report.pdf","$host/secure/attachment/17/a?key=1"))
   assertNull(safeJiraFile(host,file.put("content",url)))
  assertEquals("@test 📎 sample.pdf",wikiLine("[~test] [^sample.pdf]"))
 }
}
