package io.matterflow.mobile

import java.time.*
import java.time.format.DateTimeFormatter
import org.json.*

data class Mood(val icon:String,val title:String,val end:Long=0)
fun mood(props:JSONObject,now:Long=System.currentTimeMillis()):Mood?{
 val data=runCatching{JSONObject(props.s("customStatus"))}.getOrNull()?:return null
 val title=data.s("text").trim().take(256)
 val icon=data.s("emoji").trim(':').take(128)
 if(title.isEmpty()&&icon.isEmpty())return null
 val until=data.s("expires_at")
 if(data.s("duration").isNotBlank()&&(until.isBlank()||until.startsWith("0001-")))return null
 val end=if(until.isBlank()||until.startsWith("0001-"))0L else runCatching{Instant.parse(until).toEpochMilli()}.getOrNull()?:return null
 return Mood(icon.ifBlank{"speech_balloon"},title,end).takeIf{end==0L||end>now}
}
fun userZone(t:JSONObject):String{
 val key=if(t.optBoolean("useAutomaticTimezone",true))"automaticTimezone" else "manualTimezone"
 return t.s(key).takeIf{it.isNotBlank()&&runCatching{ZoneId.of(it)}.isSuccess}.orEmpty()
}
fun profileRows(fields:List<JSONObject>,values:JSONObject):List<Pair<String,String>> =
 fields.take(128).sortedBy{it.o("attrs").optDouble("sort_order",Double.MAX_VALUE)}.mapNotNull{f->
  val a=f.o("attrs")
  val title=a.s("display_name").trim().ifEmpty{f.s("name").trim()}
  val id=f.s("id")
  if(id.isBlank()||title.isBlank()||f.optLong("delete_at")!=0L||a.s("visibility") !in listOf("","always","when_set"))return@mapNotNull null
  val options=a.a("options").rows().filter{it.optLong("delete_at")==0L}.associate{it.s("id") to it.s("name")}
  val select=f.s("type") in listOf("select","multi_select","multiselect","ranked","hierarchical")
  val value=values.opt(id)
  val raw=if(value is JSONArray)(0 until minOf(value.length(),32)).map{value.opt(it)} else listOf(value)
  val text=raw.filterIsInstance<String>().mapNotNull{if(select)options[it] else it}.map{it.trim().take(512)}.filter{it.isNotBlank()}.distinct().joinToString(", ")
  if(text.isEmpty())null else title.take(128) to text
 }.take(32)

fun activityLabel(state:String?,last:Long,now:Long=System.currentTimeMillis()):String{
 if(state !in listOf("offline","away","dnd","ooo")||last<=0L||last>=now-60000L)return status(state)
 val zone=ZoneId.systemDefault()
 val then=Instant.ofEpochMilli(last).atZone(zone)
 val today=Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
 val day=when(then.toLocalDate()){
  today->"сегодня"
  today.minusDays(1)->"вчера"
  else->then.format(DateTimeFormatter.ofPattern("dd.MM.yyyy"))
 }
 return status(state)+" · "+day+" в "+then.format(DateTimeFormatter.ofPattern("HH:mm"))
}
fun inlineEnabled(enabled:Boolean,type:String)=enabled&&type=="D"
fun includesPost(flat:Boolean,root:String,p:Post)=if(root.isNotBlank())p.id==root||p.root==root else flat||p.root.isBlank()

