package io.matterflow.mobile

import androidx.compose.runtime.mutableStateMapOf
import org.json.JSONObject

private val mmId=Regex("[a-z0-9]{26}")
private fun JSONObject.number(key:String):Long?=when(val value=opt(key)){
 is Long->value
 is Int->value.toLong()
 else->null
}

enum class Receipt(val label:String){
 Sent("Отправлено"),
 Marked("У собеседника чат отмечен прочитанным"),
 Viewed("Отметка просмотра собеседника дошла до сообщения"),
 Confirmed("Собеседник подтвердил сообщение")
}

data class Direct(val me:String,val channel:String,val peer:String){
 private fun pair(name:String)=name==me+"__"+peer||name==peer+"__"+me
 fun matches(chat:JSONObject)=chat.s("type")=="D"&&chat.s("id")==channel&&pair(chat.s("name"))
 fun eligible(p:Post)=p.ch==channel&&p.uid==me&&p.time>0&&mmId.matches(p.id)&&!p.deleted&&p.kind.isEmpty()&&p.event==null
 fun roots(posts:List<Post>)=posts.asSequence().filter{it.root.isEmpty()&&eligible(it)}.associate{it.id to it.time}

 // The snapshot is taken before the peer request. A counter cannot cover later sends.
 fun resolve(chat:JSONObject,member:JSONObject):Boundary?{
  if(!matches(chat)||member.s("user_id")!=peer||member.s("channel_id")!=channel)return null
  val last=chat.number("last_post_at")?:return null
  val root=if(chat.isNull("last_root_post_at"))last else chat.number("last_root_post_at")?:return null
  if(root<=0||root>last)return null
  val suffix=if(chat.isNull("total_msg_count_root")&&member.isNull("msg_count_root"))"" else "_root"
  val total=chat.number("total_msg_count"+suffix)
  val count=member.number("msg_count"+suffix)
  val viewed=member.number("last_viewed_at")?.takeIf{it in 1..last}?:0L
  if(viewed==0L&&(total==null||total<=0||count==null||count !in 0..total))return null
  return Boundary(minOf(viewed,root),if(total!=null&&total>0&&total==count)root else 0)
 }
 fun plugin(data:JSONObject):Boundary?{
  if(data.s("reader_id")!=peer||data.has("channel_id")&&data.s("channel_id")!=channel)return null
  return data.number("last_viewed_at")?.takeIf{it>0}?.let{Boundary(it,0)}
 }
 companion object{
  fun of(r:Room,me:String):Direct?{
   if(r.kind!="D"||r.peer==me||!mmId.matches(me)||!mmId.matches(r.peer)||!mmId.matches(r.id))return null
   return Direct(me,r.id,r.peer).takeIf{it.pair(r.name)}
  }
 }
}
data class Boundary(val viewed:Long,val marked:Long){
 fun at(time:Long)=when{
  time<=0->Receipt.Sent
  time<=viewed->Receipt.Viewed
  time<=marked->Receipt.Marked
  else->Receipt.Sent
 }
}

fun acknowledgements(meta:JSONObject,p:Post)=meta.a("acknowledgements").rows().filter{
 it.s("post_id")==p.id&&it.s("channel_id")==p.ch&&(it.number("acknowledged_at")?:0)>=p.time
}.mapTo(mutableSetOf()){it.s("user_id")}

// Only minimal evidence in memory, scoped to this login. No text or message history.
class ReadProgress{
 private data class Key(val dm:Direct,val id:String)
 private data class Value(val time:Long,val base:Receipt=Receipt.Sent,val ack:Boolean?=null)
 private val known=mutableStateMapOf<Key,Value>()
 private val order=LinkedHashSet<Key>()
 private fun save(key:Key,value:Value){
  if(known[key]==value)return
  known[key]=value
  order.remove(key);order.add(key)
  if(order.size>4096){val first=order.first();order.remove(first);known.remove(first)}
 }
 fun clear(){known.clear();order.clear()}
 fun forget(channel:String,id:String?=null){
  order.removeAll{key->(key.dm.channel==channel&&(id==null||id==key.id)).also{if(it)known.remove(key)}}
 }
 fun status(dm:Direct,p:Post):Receipt{
  if(!dm.eligible(p))return Receipt.Sent
  val value=known[Key(dm,p.id)]?.takeIf{it.time==p.time}
  if(value?.ack?:(dm.peer in p.ack))return Receipt.Confirmed
  return if(p.root.isEmpty())value?.base?:Receipt.Sent else Receipt.Sent
 }
 fun apply(dm:Direct,cohort:Map<String,Long>,boundary:Boundary){
  for((id,time) in cohort){
   val level=boundary.at(time)
   if(level==Receipt.Sent)continue
   val key=Key(dm,id)
   val old=known[key]?.takeIf{it.time==time}?:Value(time)
   if(level>old.base)save(key,old.copy(base=level))
  }
 }
 fun event(dm:Direct,e:JSONObject,posts:List<Post>){
  val dest=e.o("broadcast");val data=e.o("data")
  if(dest.s("channel_id").let{it.isNotBlank()&&it!=dm.channel})return
  if(dest.s("user_id").let{it.isNotBlank()&&it!=dm.me})return
  when(val type=e.s("event")){
   "custom_io.github.686f6c61.read-receipts_read"->{
    if(dest.s("user_id")!=dm.me||data.s("channel_id")!=dm.channel)return
    val edge=dm.plugin(data)?:return
    apply(dm,dm.roots(posts),edge)
   }
   "post_acknowledgement_added","post_acknowledgement_removed"->{
    val a=runCatching{JSONObject(data.s("acknowledgement"))}.getOrNull()?:return
    if(a.s("channel_id")!=dm.channel||a.s("user_id")!=dm.peer)return
    val p=posts.firstOrNull{it.id==a.s("post_id")&&dm.eligible(it)}?:return
    val added=type=="post_acknowledgement_added"
    if(added&&(a.number("acknowledged_at")?:0)<p.time)return
    val key=Key(dm,p.id)
    save(key,(known[key]?.takeIf{it.time==p.time}?:Value(p.time)).copy(ack=added))
   }
  }
 }
}

