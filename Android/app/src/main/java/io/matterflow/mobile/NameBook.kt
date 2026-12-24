package io.matterflow.mobile

import android.app.Application
import android.content.SharedPreferences
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import org.json.JSONObject

/** All mutable state belongs to one active session. Only the read-only lexicon is shared. */
internal class NameBook(private val app:Application,private val prefs:SharedPreferences,private val clearNotices:()->Unit){
 val entries=mutableStateMapOf<String,Person>()
 private var session:CoroutineScope?=null
 private var key=""
 private var config:JSONObject?=null
 private var pref=""
 var choice by mutableStateOf(NameChoice())
  private set
 var policy by mutableStateOf(DisplayPolicy())
  private set
 var locked by mutableStateOf(true)
  private set
 private val model by lazy{LocalNames{file->app.assets.open("names/"+file).use{it.readBytes()}}}
 var aliases by mutableStateOf<Map<String,String>>(emptyMap())
  private set
 fun labels(values:Map<String,String>){
  if(aliases==values)return
  val changed=(aliases.keys+values.keys).filter{aliases[it]!=values[it]}
  aliases=values
  clearNotices()
  accept(changed.mapNotNull{entries[it]})
 }
 private var revision=0
 private val worker=Dispatchers.Default.limitedParallelism(1)

 fun reset(account:Session?,scope:CoroutineScope){
  revision++;entries.clear();aliases=emptyMap();session=scope
  config=null;pref="";locked=true;policy=DisplayPolicy()
  key=account?.scope.orEmpty()+"names."
  choice=NameChoice(prefs.getInt(key+"mode",1).coerceIn(0,3),prefs.getBoolean(key+"local",false),prefs.getBoolean(key+"force",false))
 }
 fun server(cfg:JSONObject?){
  config=cfg;locked=cfg==null||cfg.optBoolean("LockTeammateNameDisplay");refresh()
 }
 fun preference(value:String){pref=value;refresh()}
 fun update(value:NameChoice){
  choice=value
  prefs.edit().putInt(key+"mode",value.mode).putBoolean(key+"local",value.translate).putBoolean(key+"force",value.force).apply()
  refresh()
 }
 private fun refresh(){
  val next=namePolicy(config,pref,choice)
  if(next==policy)return
  revision++;policy=next
  clearNotices()
  accept(entries.values.toList())
 }
 fun visible(p:Person)=entries[p.id]?:p.copy(name=aliases[p.id]?:policy.label(p,null))
 fun accept(p:Person)=accept(listOf(p))
 fun accept(all:List<Person>){
  val rules=policy
  val work=mutableListOf<Person>()
  for(p in all){
   val fallback=p.copy(name=aliases[p.id]?:rules.label(p,null))
   val old=entries[p.id]
   if(old!=null&&old.copy(name=fallback.name)==fallback&&p!==old)continue
   entries[p.id]=fallback
   if(p.id !in aliases&&rules.translate&&rules.allowed(p)&&!p.bot&&p.original.any{it in 'A'..'Z'||it in 'a'..'z'})work+=fallback
  }
  if(work.isEmpty())return
  val stamp=revision
  session?.launch{
   for(batch in work.chunked(40)){
    val translated=withContext(worker){batch.map{rules.label(it,model)}}
    if(stamp!=revision)return@launch
    for((i,p) in batch.withIndex()){
     val current=entries[p.id]?:continue
     if(p.id !in aliases&&current.first==p.first&&current.last==p.last&&current.nick==p.nick&&current.bot==p.bot)
      entries[p.id]=current.copy(name=translated[i])
    }
   }
  }
 }
 suspend fun preview(value:String,force:Boolean)=withContext(worker){model.local(value,"",force)}
 fun resolver():(Person)->String{
  val rules=policy
  val local=aliases
  return {p->local[p.id]?:rules.label(p,if(rules.translate)model else null)}
 }
}
