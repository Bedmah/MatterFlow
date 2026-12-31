package io.matterflow.mobile

import org.json.JSONObject
import java.io.IOException

// Socket events are hints. Only our authenticated membership may settle the unread count.
internal fun ownSignal(e:JSONObject,me:String):Boolean {
 val data=e.o("data").s("user_id")
 val target=e.o("broadcast").s("user_id")
 return me.isNotBlank()&&(target.isEmpty()||target==me)&&(data.isEmpty()||data==me)
}
internal fun readSignals(e:JSONObject,me:String):Set<String>{
 if(!ownSignal(e,me))return emptySet()
 val data=e.o("data")
 if(e.s("event")=="multiple_channels_viewed"){
  val raw=data.opt("channel_times")
  val map=when(raw){
   is JSONObject->raw
   is String->runCatching{JSONObject(raw)}.getOrNull()
   else->null
  }?:return emptySet()
  return map.keys().asSequence().filter{it.isNotBlank()&&map.optLong(it,-1)>=0}.take(4096).toSet()
 }
 val ch=data.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")}
 return setOfNotNull(ch.takeIf{it.isNotBlank()})
}

internal fun viewPayload(channel:String,flat:Boolean)=obj("channel_id" to channel.seg(),"collapsed_threads_supported" to !flat)
internal fun viewConfirmation(result:JSONObject,channel:String):Long {
 if(result.s("status").let{it.isNotBlank()&&it!="OK"})throw IOException("View rejected")
 if(!result.has("last_viewed_at_times")){
  if(result.s("status")=="OK")return 0
  throw IOException("Missing view result")
 }
 val amount=result.o("last_viewed_at_times").opt(channel)
 if(amount !is Long&&amount !is Int)throw IOException("Missing channel view")
 return (amount as Number).toLong().takeIf{it>=0}?:throw IOException("Invalid channel view")
}
internal fun Api.confirmChannel(channel:String,flat:Boolean,timeout:Long=8)=viewConfirmation(
 JSONObject(raw("channels/members/me/view","POST",viewPayload(channel,flat),timeout)),channel)

internal fun Room.mainTail(flat:Boolean)=if(!flat&&rootTime>0)rootTime else time
internal fun Room.settled(at:Long,flat:Boolean)=copy(unread=0,mentions=0,seen=maxOf(seen,mainTail(flat),at.coerceAtMost(time)))
internal fun Room.samePosition(other:Room)=id==other.id&&time==other.time&&rootTime==other.rootTime&&
 unread==other.unread&&mentions==other.mentions&&seen==other.seen

// A stale replica must not undo a successful view. A remote manual unread without
// a socket hint needs two separate snapshots of the same stable position.
internal class ReadFence{
 private var serial=0L
 private val revisions=mutableMapOf<String,Long>()
 private val rollback=mutableMapOf<String,Room>()
 private val manual=mutableSetOf<String>()
 private val arrivals=mutableMapOf<String,Long>()
 val version get()=serial
 fun token(id:String)=revisions[id]?:0L
 fun reset(){serial++;revisions.clear();rollback.clear();manual.clear();arrivals.clear()}
 fun change(id:String,unread:Boolean=false){
  revisions[id]=++serial
  rollback.remove(id)
  if(unread)manual.add(id) else manual.remove(id)
 }
 // The live feed may advance Room.time before REST updates the unread count.
 // Until the server catches up, a local zero is not proof of a read.
 fun posted(id:String,at:Long){
  change(id)
  if(at>0)arrivals[id]=maxOf(arrivals[id]?:0,at)
 }
 fun unverified(id:String)=id in arrivals||id in rollback
 fun confirm(id:String){change(id);arrivals.remove(id)}
 fun merge(old:Room?,incoming:Room,request:Long):Room{
  if(old==null)return incoming
  val id=old.id
  val stale=token(id)>request
  val arrival=arrivals[id]
  val rewind=incoming.seen<old.seen||arrival==null&&incoming.time<=old.time&&incoming.unread>old.unread
  val keep=when{
   stale||arrival!=null&&incoming.time<arrival->true
   !rewind||manual.contains(id)->false
   rollback[id]?.samePosition(incoming)==true->false
   else->{rollback[id]=incoming;true}
  }
  if(keep)return incoming.copy(time=old.time,rootTime=old.rootTime,seen=old.seen,unread=old.unread,mentions=old.mentions)
  rollback.remove(id)
  arrivals.remove(id)
  if(incoming.unread>0)manual.remove(id)
  if(!old.samePosition(incoming))revisions[id]=++serial
  return incoming
 }
 fun forget(id:String){revisions.remove(id);rollback.remove(id);manual.remove(id);arrivals.remove(id)}
}

internal fun retryDelay(failures:Int,serverMillis:Long=0L):Long =
 maxOf(serverMillis,(3000L shl failures.coerceIn(0,6)).coerceAtMost(180000L))
internal fun checkInterval(visible:Boolean,pending:Boolean)=when{
 visible&&pending->30_000L
 visible->60_000L
 pending->120_000L
 else->300_000L
}
internal fun recoveryStart(last:Long,now:Long)=if(last in 1 until now)maxOf(last,now-86_400_000L)else 0L
