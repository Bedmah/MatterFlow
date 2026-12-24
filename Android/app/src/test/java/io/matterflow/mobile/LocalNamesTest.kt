package io.matterflow.mobile
import java.io.File
import org.json.JSONObject
import org.junit.Test
import org.junit.Assert.*
class LocalNamesTest {
 @Test fun reference(){
  val engine=LocalNames{File("src/main/assets/names",it).readBytes()}
  val lines=javaClass.getResourceAsStream("/spellings.tsv")!!.bufferedReader().readLines()
  assertEquals(33,lines.size)
  val failures=mutableListOf<String>()
  for(line in lines){
   val (first,last,regular,forced)=line.split('\t')
   for(mode in listOf(false,true)){
    val actual=engine.local(first,last,mode)?:("$first $last").trim()
    if(actual!=(if(mode)forced else regular))failures+="$first $last $mode $actual"
   }
  }
  assertTrue(failures.toString(),failures.isEmpty())
  assertEquals("Ярославский",engine.decode("iaroslavskii"))
  assertEquals("Щербаков",engine.decode("shcherbakov"))
  for(value in listOf("a.surname","b@mail.org","dept:one","id_1","Ivan 42","https://test","A".repeat(513)))assertNull(engine.local(value,"",true))
  val user=person(JSONObject("""{"id":"u","username":"alpha","first_name":"Artem","last_name":"Kovalev","nickname":"Art"}"""))
  val local=NameChoice(1,true,true)
  val policy=namePolicy(JSONObject(),"",local)
  val shown=user.copy(name=policy.label(user,engine))
  assertEquals("Артём Ковалёв",shown.name)
  for(query in listOf("@alpha","артем ковалев","Ковалёв   АРТЁМ","Artem Kovalev","alpha ковале"))assertTrue(policy.matches(shown,query))
  assertEquals("Artem Kovalev",policy.original(shown))
  assertEquals("Artem Kovalev",policy.label(user.copy(bot=true),engine))
  for(config in listOf(null,JSONObject().put("ShowFullName","false"),JSONObject().put("LockTeammateNameDisplay",true))){
   val hidden=namePolicy(config,"full_name",local)
   assertEquals("alpha",hidden.label(user,engine))
   assertNull(hidden.original(shown))
   assertFalse(hidden.matches(user.copy(name="alpha"),"Artem"))
  }
  assertEquals("Art",namePolicy(JSONObject(),"nickname",local.copy(mode=0)).label(user,engine))
  assertEquals("Artem Kovalev",namePolicy(JSONObject().put("LockTeammateNameDisplay","true").put("TeammateNameDisplay","full_name"),"",local).label(user,engine))
 }
 @Test fun guideCanEnableForceWithoutChangingUnrelatedPreferences(){
  val login=NameChoice(3,false,false)
  assertEquals(login,login.fromGuide(false,false))
  assertEquals(NameChoice(1,true,true),login.fromGuide(true,true))
  val nick=NameChoice(2,true,false)
  assertEquals(nick.copy(force=true),nick.fromGuide(true,true))
  assertEquals(nick,nick.copy(force=true).fromGuide(true,false))
  assertEquals(NameChoice(2,false,false),nick.copy(force=true).fromGuide(false,true))
  val forced=login.fromGuide(true,true)
  assertFalse(namePolicy(JSONObject().put("LockTeammateNameDisplay",true),"",forced).translate)
  assertFalse(namePolicy(JSONObject().put("ShowFullName",false),"",forced).translate)
 }
}
