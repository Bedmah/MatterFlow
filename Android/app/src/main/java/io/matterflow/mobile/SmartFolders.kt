package io.matterflow.mobile

import org.json.JSONArray
import org.json.JSONObject

internal val builtIns=linkedMapOf("all" to "Все","new" to "Новые","mention" to "Упоминания","dm" to "Личные","groups" to "Группы","channels" to "Каналы","bots" to "Боты","muted" to "Без звука")
internal val optional=setOf("mention","bots","muted")
internal enum class Badge(val title:String){
 DEFAULT("По умолчанию"),COMPACT("Компактный"),SPLIT("Раздельный"),SUM("Общий"),DOT("Точка"),OFF("Скрытый")
}
internal enum class Delivery(val title:String){
 DEFAULT("По умолчанию"),ALL("Все сообщения"),MENTIONS("Только упоминания"),SILENT("Без звука"),OFF("Отключены")
}
internal data class HomeSlot(val id:String,val index:Int)
internal data class Smart(
 val order:List<String> = emptyList(),
 val hidden:Set<String> = optional,
 val pins:Map<String,List<String>> = emptyMap(),
 val home:Map<String,HomeSlot> = emptyMap(),
 val badges:Map<String,Badge> = emptyMap(),
 val notify:Map<String,Delivery> = emptyMap(),
 val muted:Boolean=false,val carry:Boolean=true,val foreground:Boolean=true,val current:Boolean=false,
 val bypass:Set<String> = emptySet(),val pauses:Map<String,Long> = emptyMap()
){
 fun encode():String{
  val data=obj("order" to JSONArray(order),"hidden" to JSONArray(hidden),"muted" to muted,"carry" to carry,
   "foreground" to foreground,"current" to current,"bypass" to JSONArray(bypass),"pauses" to JSONObject(pauses),
   "badges" to JSONObject(badges.mapValues{it.value.name}),"notify" to JSONObject(notify.mapValues{it.value.name}))
  data.put("pins",JSONObject(pins.mapValues{JSONArray(it.value)}))
  data.put("home",JSONObject(home.mapValues{obj("id" to it.value.id,"at" to it.value.index)}))
  return data.toString()
 }
 fun project(raw:List<Folder>):List<Folder>{
  if(home.isEmpty())return raw
  val fav=raw.favorites()?.ids?.toSet()?:return raw
  val saved=home.filterKeys{it in fav}.entries.groupBy{it.value.id}
  return raw.map{f->
   val items=saved[f.id]?:return@map f
   val ids=f.ids.toMutableList()
   for((id,slot) in items.sortedBy{it.value.index})if(id !in ids)ids.add(slot.index.coerceIn(0,ids.size),id)
   f.copy(ids=ids)
  }
 }
 fun pin(key:String,id:String):Smart{
  val list=pins[key].orEmpty()
  return copy(pins=pins+(key to if(id in list)list-id else list+id))
 }
 fun moved(key:String,id:String,to:String):Smart{
  val list=pins[key].orEmpty().toMutableList()
  val index=list.indexOf(to)
  if(index<0||!list.remove(id))return this
  list.add(index,id)
  return copy(pins=pins+(key to list))
 }
 fun withBadge(key:String,mode:Badge):Smart{
  // Preserve the effective QA2 row style on the first independent tab-style change.
  val before=if(key=="*"&&"rows" !in badges)badges+("rows" to this.mode("rows",true)) else badges
  return copy(badges=before+(key to mode))
 }
 fun mode(key:String,enabled:Boolean,compactDefault:Boolean=false):Badge{
  val value=badges[key]?.takeUnless{it==Badge.DEFAULT}?:badges["*"]?:Badge.DEFAULT
  return when{
   !enabled->Badge.OFF
   value!=Badge.DEFAULT->value
   compactDefault&&key!="rows"->Badge.COMPACT
   else->Badge.SPLIT
  }
 }
 fun delivery(room:Room,thread:Boolean,at:Boolean,folders:Set<String>,active:Boolean,here:Boolean,quiet:Boolean,now:Long):Delivery{
  if(room.muted||room.push=="none"||room.push=="mention"&&!at&&room.kind !in setOf("D","G")||active&&(!foreground||here&&!current)||(pauses[room.id]?:0)>now||quiet&&room.id !in bypass)return Delivery.OFF
  fun rule(key:String)=notify[key]?.takeUnless{it==Delivery.DEFAULT}
  val category=when(room.kind){"D"->"dm";"G"->"groups";else->"channels"}
  val chat=rule("chat."+room.id)
  val choice=chat?:folderPolicy(folders,notify,at)
   ?: (if(at)rule("mention")else null)?: (if(thread)rule("thread")else null)?:rule(category)?:Delivery.DEFAULT
  return if(choice==Delivery.MENTIONS&&!at)Delivery.OFF else choice
 }
 companion object{
  fun decode(raw:String):Smart{
   if(raw.isBlank())return Smart()
   val j=JSONObject(raw)
   fun <T> map(key:String,fn:(JSONObject,String)->T):Map<String,T>{
    val values=j.o(key)
    return values.keys().asSequence().associateWith{fn(values,it)}
   }
   return Smart(j.a("order").strings().distinct(),j.a("hidden").strings().toSet()-"all",
    map("pins"){o,k->o.a(k).strings().distinct()},map("home"){o,k->HomeSlot(o.o(k).s("id"),o.o(k).optInt("at"))},
    map("badges"){o,k->Badge.entries.find{it.name==o.s(k)}?:Badge.DEFAULT},
    map("notify"){o,k->Delivery.entries.find{it.name==o.s(k)}?:Delivery.DEFAULT},
    j.optBoolean("muted"),j.optBoolean("carry",true),j.optBoolean("foreground",true),j.optBoolean("current"),
    j.a("bypass").strings().toSet(),map("pauses"){o,k->o.optLong(k)})
  }
 }
}

// Filtering and sound are independent restrictions. The enum order has no meaning.
internal fun folderPolicy(ids:Set<String>,rules:Map<String,Delivery>,mention:Boolean):Delivery?{
 var allowed=false
 var silent=false
 var mentions=false
 for(id in ids)when(rules["folder."+id]){
  Delivery.OFF->return Delivery.OFF
  Delivery.SILENT->silent=true
  Delivery.MENTIONS->mentions=true
  Delivery.ALL->allowed=true
  else->Unit
 }
 return when{
  mentions&&!mention->Delivery.OFF
  silent->Delivery.SILENT
  mentions->Delivery.MENTIONS
  allowed->Delivery.ALL
  else->null
 }
}

internal data class Tally(val red:Int=0,val blue:Int=0){val total get()=red+blue}
internal data class FolderStats(val count:Tally,val direct:Int,val mentions:Int,val ordinary:Int,val onlyMuted:Boolean)
internal fun tally(rows:List<Room>,messages:Boolean,muted:Boolean)=folderStats(rows,messages,muted).count
internal fun folderStats(rows:List<Room>,messages:Boolean,muted:Boolean):FolderStats{
 var red=0;var blue=0
 var direct=0;var mentions=0;var ordinary=0;var onlyMuted=true
 val seen=hashSetOf<String>()
 for(r in rows){
  if(r.unread<=0||!seen.add(r.id))continue
  val n=if(r.muted&&!muted)minOf(r.unread,r.mentions) else r.unread
  if(n<=0)continue
  val priority=if(r.kind=="D")n else r.mentions.coerceIn(0,n)
  if(!r.muted)onlyMuted=false
  if(r.kind=="D")direct+=n else mentions+=priority
  ordinary+=n-priority
  if(messages){red+=priority;blue+=n-priority}else if(priority>0)red++ else blue++
 }
 return FolderStats(Tally(red,blue),direct,mentions,ordinary,onlyMuted&&red+blue>0)
}

internal fun smartRows(id:String,rows:List<Room>,folders:List<Folder>,excluded:Set<String>,hideFiled:Boolean,
 muted:Boolean,keep:String?,bots:Set<String>,jira:Set<String>):List<Room> = when(id){
 "new"->rows.filter{it.id !in excluded&&(it.id==keep||it.unread>0&&(!it.muted||muted||it.mentions>0))}
 "mention"->rows.filter{it.kind!="D"&&it.mentions>0}
 "dm"->rows.filter{it.kind=="D"}
 "groups"->rows.filter{it.kind=="G"}
 "bots"->rows.filter{it.kind=="D"&&it.peer in bots}
 "muted"->rows.filter{it.muted}
 "jira"->rows.filter{it.kind=="D"&&it.peer in jira}
 "all"->if(!hideFiled)rows else {
  val filed=folders.filter{it.type=="custom"}.flatMapTo(hashSetOf()){it.ids}
  rows.filterNot{it.id in filed}
 }
 else->folderRows(id,rows,folders,excluded)
}

internal fun Flow.folderOptions():List<Pair<String,String>>{
 val items=builtIns.toList()+folders.filter{it.editable}.map{it.id to it.label}+
  if(!hideJira&&jira!=null&&board.options.linkPeople)listOf("jira" to "Jira")else emptyList()
 val rank=smart.order.withIndex().associate{it.value to it.index}
 return items.sortedBy{rank[it.first]?:Int.MAX_VALUE}
}
internal fun Flow.pinsFor(id:String)=if(id=="all") (smart.pins[id].orEmpty()+folders.favorites()?.ids.orEmpty()).distinct() else smart.pins[id].orEmpty()
internal fun Flow.sortedRows(id:String,rows:List<Room>):List<Room>{
 val projected=smart.project(folders)
 val sorted=if(id=="all")orderedRooms(id,rows,projected,sortMode(id),::title) else
  orderedRooms(id,rows,projected.filter{it.type!="favorites"||it.id==id},sortMode(id),::title)
 val pins=smart.pins[id].orEmpty()
 if(pins.isEmpty())return sorted
 val byId=sorted.associateBy{it.id}
 val set=pins.toSet()
 return pins.mapNotNull(byId::get)+sorted.filterNot{it.id in set}
}
