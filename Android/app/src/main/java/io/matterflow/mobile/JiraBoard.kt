package io.matterflow.mobile

import androidx.compose.runtime.*
import kotlinx.coroutines.*
import org.json.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

internal val issuePattern=Regex("[A-Z][A-Z0-9_]*-[1-9][0-9]{0,15}")
private val userField=Regex("customfield_[0-9]{1,10}")
internal data class JiraSettings(val linkPeople:Boolean=false,val fields:String="",val reporter:Boolean=true,val users:Boolean=true,val candidates:List<String> = emptyList()){
 fun populated(f:JSONObject)=candidates.filter{key->
  when(val v=f.opt(key)){
   is JSONObject->v.length()>0
   is JSONArray->v.length()>0
   else->!f.isNull(key)&&v.toString().isNotBlank()
  }
 }
 fun fieldFor(key:String,f:JSONObject):String?{
  val ids=mappings()
  return ids[key.substringBefore('-')]?:ids[""]?:populated(f).singleOrNull()
 }
 fun mappings():Map<String,String>{
  val out=mutableMapOf<String,String>()
  for(row in fields.split(',', ';','\n').filter{it.isNotBlank()}){
   val project=row.substringBefore('=',"").trim().uppercase()
   require(project.isBlank()||project.matches(Regex("[A-Z][A-Z0-9_]{0,39}")))
   val field=row.substringAfter('=').trim().removePrefix("customfield_").let{"customfield_"+it}
   require(field.matches(userField)&&project !in out&&out.size<16)
   out[project]=field
  }
  return out
 }
}
internal data class JiraField(val id:String,val name:String,val multi:Boolean)
internal fun pickerFields(fields:List<JSONObject>)=fields.mapNotNull{row->
 val schema=row.o("schema")
 val multi=schema.s("type")=="array"&&schema.s("items")=="user"
 val key=row.s("id")
 if(!key.matches(userField)||!multi&&schema.s("type")!="user")null else JiraField(key,row.s("name"),multi)
}
internal fun JSONObject.done():Boolean{
 val fields=o("fields")
 val cat=fields.o("status").o("statusCategory")
 return when(cat.s("key")){
  "done"->true
  "new","indeterminate"->false
  else->cat.optInt("id")==3||!fields.isNull("resolution")
 }
}
internal fun JSONObject.roles(settings:JiraSettings):Map<String,Set<String>>{
 val map=mutableMapOf<String,MutableSet<String>>()
 fun add(u:JSONObject,role:String){
  val login=u.s("name").lowercase()
  if(u.optBoolean("active",true)&&login.matches(Regex("[a-z0-9][a-z0-9._-]{0,63}")))map.getOrPut(login){linkedSetOf()}.add(role)
 }
 val f=o("fields")
 if(settings.reporter)add(f.o("reporter"),"Автор")
 val field=settings.fieldFor(s("key"),f)
 if(settings.users&&field!=null){
  f.optJSONObject(field)?.let{add(it,"User")}
  f.a(field).rows().forEach{add(it,"User")}
 }
 return map
}
internal data class JiraGroup(val people:List<String>,val tickets:List<JSONObject>)
internal fun jiraGroups(issues:List<JSONObject>,settings:JiraSettings,confirmed:Map<String,String>):List<JiraGroup>{
 if(!settings.linkPeople)return emptyList()
 val groups=linkedMapOf<List<String>,MutableList<JSONObject>>()
 for(ticket in issues.distinctBy{it.s("key")}.filterNot{it.done()}.sortedByDescending{it.o("fields").s("updated")}){
  val ids=ticket.roles(settings).keys.mapNotNull{confirmed[it]}.distinct().sorted()
  if(ids.isNotEmpty())groups.getOrPut(ids){mutableListOf()}.add(ticket)
 }
 return groups.map{JiraGroup(it.key,it.value)}
}
internal fun confirmedUsers(raw:List<JSONObject>,requested:Set<String>,me:String)=raw.filter{
 it.s("username").lowercase() in requested&&it.s("id").matches(Regex("[a-z0-9]{26}"))&&it.s("id")!=me&&it.optLong("delete_at")==0L&&!it.optBoolean("is_bot")
}.groupBy{it.s("username").lowercase()}.mapNotNull{(_,rows)->rows.singleOrNull()?.let(::person)}

internal fun jiraPages(key:String,start:Int=0,limit:Int=2000,fetch:(Int)->JSONObject):List<JSONObject>{
 val rows=mutableListOf<JSONObject>()
 val seen=hashSetOf<String>()
 var total=-1
 do{
  val offset=start+rows.size
  val obj=fetch(offset)
  require(obj.getInt("startAt")==offset)
  if(total<0)total=obj.getInt("total")
  require(total in start..limit&&obj.getInt("total")==total)
  val array=obj.getJSONArray(key)
  val page=array.rows()
  require(page.size==array.length()&&offset+page.size<=total&&(offset==total||page.isNotEmpty()))
  for(row in page){
   val id=if(key=="issues")row.s("key") else row.s("id")
   require(id.isNotBlank()&&seen.add(id))
   if(key=="issues")require(issuePattern.matches(id)&&row.getJSONObject("fields").o("status").s("name").isNotBlank())
   rows+=row
  }
 }while(start+rows.size<total)
 return rows
}

internal fun safeJiraFile(host:String,row:JSONObject):String?{
 val id=row.s("id")
 val link=row.s("content")
 if(!id.matches(Regex("[0-9]{1,24}"))||link.any{it=='\\'||it.isISOControl()})return null
 val url=link.toHttpUrlOrNull()?:return null
 val prefix="$host/secure/attachment/$id/"
 if(!url.isHttps||url.username.isNotEmpty()||url.password.isNotEmpty()||url.query!=null||url.fragment!=null||!url.toString().startsWith(prefix))return null
 val tail=url.toString().removePrefix(prefix)
 return url.toString().takeIf{tail.isNotBlank()&&'/' !in tail&&!Regex("%(2f|5c|00|25)",RegexOption.IGNORE_CASE).containsMatchIn(tail)}
}

internal class JiraBoard(private val flow:Flow){
 var options by mutableStateOf(JiraSettings())
 var available by mutableStateOf(emptyList<JiraField>())
 var issueGroups by mutableStateOf(emptyList<JiraGroup>())
 var links by mutableStateOf(emptyMap<String,List<JSONObject>>())
 var confirmed by mutableStateOf(emptyMap<String,String>())
 var message by mutableStateOf("")
 var byTicket by mutableStateOf(true)
 var statuses by mutableStateOf(emptySet<String>())
 var bucket by mutableIntStateOf(0)
 var query by mutableStateOf("")
 var collapsed by mutableStateOf(emptySet<String>())
 var selectedKey by mutableStateOf("")
 var detailError by mutableStateOf("")
 var ready by mutableStateOf(false)
 var verified by mutableStateOf("")
 var checking by mutableStateOf(false)
 private var job:Job?=null
 private var detail:Job?=null
 private var epoch=0L
 var successAt by mutableStateOf(0L)
 private var mappedAt=0L
 private var lookedUp=setOf<String>()
 private var lastSync=0L
 private var failures=0
 private var key=""
 private var ticketReturn="jira"
 private var picked=0
 private val prefs=flow.app.getSharedPreferences("options",0)
 fun reset(){
  epoch++;picked++;job?.cancel();detail?.cancel();job=null
  effective=JiraSettings();ready=false;checking=false;verified="";available=emptyList();message="";query="";detailError="";collapsed=emptySet()
  confirmed=emptyMap();issueGroups=emptyList();links=emptyMap();options=JiraSettings()
  flow.jiraLoading=false;flow.issue=null;flow.issues=emptyList();flow.truncated=false
  lastSync=0;failures=0;successAt=0L;mappedAt=0;lookedUp=emptySet()
 }
 fun restore(o:JSONObject){
  reset()
  val account=flow.account?:return
  key=account.scope+"jira."+java.security.MessageDigest.getInstance("SHA-256").digest(flow.jiraHost.toByteArray()).take(12).joinToString(""){"%02x".format(it)}
  byTicket=prefs.getBoolean(key+"group",true)
  statuses=prefs.getStringSet(key+"status",emptySet()).orEmpty().toSet()
  bucket=prefs.getInt(key+"state",0)
  options=JiraSettings(o.optBoolean("link"),o.s("fields"),o.optBoolean("reporter",true),o.optBoolean("users",true))
  ready=true
  if(options.linkPeople&&flow.jira!=null)sync()
 }
 fun filters(mode:Int=bucket,labels:Set<String> = statuses,groups:Boolean=byTicket){
  bucket=mode;statuses=labels;byTicket=groups
  prefs.edit().putBoolean(key+"group",groups).putStringSet(key+"status",labels).putInt(key+"state",mode).apply()
 }
 fun check(url:String,token:String){
  val own=++picked
  checking=true;verified="";available=emptyList()
  flow.runTask{
   try{
    val host=origin(url)
    val existing=flow.jira?.takeIf{it.base==host&&token.isEmpty()}
    require(existing!=null||token.isNotBlank())
    val client=existing?:Api(host,token,true)
    val pair=withContext(Dispatchers.IO){
     try{
      val user=client.get("myself")
      val fields=try{pickerFields(client.array("field"))}catch(e:Remote){if(e.status==403)emptyList()else throw e}
      user.s("displayName") to fields
     }finally{if(existing==null)client.close()}
    }
    if(own==picked){verified="Подключено · "+pair.first;available=pair.second}
   }finally{if(own==picked)checking=false}
  }
 }
 fun invalidate(){picked++;verified="";checking=false;available=emptyList()}
 fun sync(manual:Boolean=false){
  if(flow.hideJira)return
  val j=flow.jira?:return
  val mm=flow.api?:return
  val me=flow.me
  val time=android.os.SystemClock.elapsedRealtime()
  if(job?.isActive==true||!manual&&lastSync>0&&time-lastSync<(if(failures==0)120000L else 30000L))return
  val stamp=epoch
  lastSync=time;flow.jiraLoading=true;message=""
  job=flow.runTask{
   try{
    val mode=options
    val (items,resolved)=withContext(Dispatchers.IO){
     var selection=mode
     if(mode.linkPeople&&mode.users&&mode.fields.isBlank()){
      val fields=try{pickerFields(j.array("field"))}catch(e:Remote){if(e.status==403)emptyList()else throw e}
      val choices=fields.filter{it.name.trim().equals("User",true)}.map{it.id}.distinct()
      // Never truncate candidates and mistake the first match for a unique field.
      if(choices.size in 1..16)selection=mode.copy(candidates=choices)
     }
     val fields=(listOf("summary","status","priority","updated","created","resolution","reporter","assignee")+selection.mappings().values+selection.candidates).distinct().joinToString(",")
     val all=jiraPages("issues"){offset->
      coroutineContext.ensureActive()
      j.get("search?jql=assignee%20%3D%20currentUser%28%29%20ORDER%20BY%20key%20ASC&startAt=$offset&maxResults=100&fields=$fields")
     }
     all.sortedByDescending{it.o("fields").s("updated")} to selection
    }
    if(j!==flow.jira||stamp!=epoch)return@runTask
    if(mode.linkPeople&&mode.users&&resolved.fields.isBlank()){
     if(resolved.candidates.isEmpty())message="Выберите поле User в подключениях. Сейчас доступны связи по автору."
     else if(items.any{!it.done()&&resolved.populated(it.o("fields")).size>1})
      message="В некоторых заявках заполнено несколько полей User. Для них учтён только автор. Уточните ID поля в подключениях."
    }
    val required=if(!mode.linkPeople)emptySet() else items.filterNot{it.done()}.flatMap{it.roles(resolved).keys}.toSet()
    val reuse=!manual&&required==lookedUp&&mappedAt>0&&time-mappedAt<300000&&confirmed.all{(login,id)->flow.people[id]?.let{!it.inactive&&!it.bot&&it.login.lowercase()==login}==true}
    val persons=if(reuse)emptyList()else withContext(Dispatchers.IO){
     required.chunked(30).flatMapIndexed{i,chunk->
      if(i>0)delay(500)
      confirmedUsers(JSONArray(mm.raw("users/usernames","POST",JSONArray(chunk))).rows(),chunk.toSet(),me)
     }
    }
    if(j!==flow.jira||stamp!=epoch)return@runTask
    if(!reuse){
     flow.names.accept(persons)
     confirmed=persons.associate{it.login.lowercase() to it.id}
     mappedAt=time;lookedUp=required
    }
    issueGroups=jiraGroups(items,resolved,confirmed)
    links=issueGroups.flatMap{group->group.people.flatMap{id->group.tickets.map{id to it}}}.groupBy({it.first},{it.second})
    flow.issues=items;failures=0;successAt=System.currentTimeMillis()
    effective=resolved
   }catch(e:CancellationException){throw e}
   catch(e:Exception){if(stamp==epoch){failures++;message="Не удалось полностью обновить Jira. "+problem(e)+" Предыдущий список сохранён."}}
   finally{if(stamp==epoch)flow.jiraLoading=false}
  }
 }
 var effective by mutableStateOf(JiraSettings())
 fun returnFromIssue()=if(ticketReturn=="chat"&&flow.chat==null)"home" else ticketReturn
 fun open(id:String){
  if(!id.matches(issuePattern))return
  val j=flow.jira?:return
  if(flow.page!="issue")ticketReturn=flow.page
  flow.profile=null;selectedKey=id;flow.page="issue";flow.issue=null;detailError=""
  detail?.cancel()
  detail=flow.runTask{
   try{
    val data=withContext(Dispatchers.IO){
     val ticket=j.get("issue/"+id.seg()+"?fields=*all&expand=names,schema")
     require(ticket.s("key")==id)
     ticket
    }
    if(j!==flow.jira||flow.page!="issue")return@runTask
    flow.issue=data
    val comments=data.o("fields").o("comment")
    if(!comments.has("total")||comments.optInt("total")>comments.a("comments").length()){
     val rows=withContext(Dispatchers.IO){
      jiraPages("comments",limit=5000){offset->
       coroutineContext.ensureActive()
       j.get("issue/"+id.seg()+"/comment?startAt=$offset&maxResults=100")
      }
     }
     if(j===flow.jira&&flow.issue===data){
      val copy=JSONObject(data.toString())
      copy.o("fields").put("comment",obj("comments" to JSONArray(rows),"total" to rows.size))
      flow.issue=copy
     }
    }
   }catch(e:CancellationException){throw e}catch(e:Exception){detailError=problem(e)+" Данные могут быть неполными. Откройте оригинал в Jira."}
  }
 }
}
