package io.matterflow.mobile

import org.json.JSONObject

// Mattermost may include extra roots outside order. They are context, not page cursors.
internal data class Window(val rows:List<Post>,val older:Boolean,val newer:Boolean,val redirected:String="",val before:String?=null,val after:String?=null,val verifiedTail:Boolean=false)

internal fun orderedPosts(data:JSONObject):List<Post> {
 val items=data.o("posts")
 if(!data.has("order")){
  require(data.optJSONObject("posts")!=null)
  return page(data)
 }
 val order=requireNotNull(data.optJSONArray("order"))
 return List(order.length()){i->
  val key=order.getString(i)
  val entry=items.getJSONObject(key)
  require(key.isNotBlank()&&entry.s("id")==key)
  post(entry)
 }.distinctBy{it.id}.sortedByDescending{it.time}
}

internal fun loadWindow(id:String,root:String,flat:Boolean,focus:String,around:Boolean,
 cursor:String?,after:Boolean,fetch:(String)->JSONObject):Window{
 if(root.isNotEmpty()){
  val data=fetch("posts/"+root.seg()+"/thread")
  return Window(page(data).filter{it.ch==id&&includesPost(false,root,it)},false,false)
 }
 val path="channels/"+id.seg()+"/posts?per_page=60&collapsedThreads="+!flat+"&skipFetchThreads=true"
 fun parse(data:JSONObject,forward:Boolean,back:Boolean):Window{
  val raw=orderedPosts(data)
  require(raw.all{it.ch==id})
  val list=raw.filter{includesPost(flat,"",it)}
  fun edge(field:String)=data.s(field).isNotBlank()||!data.has(field)&&raw.size>=60
  return Window(list,back&&edge("prev_post_id"),forward&&(edge("next_post_id")||data.optBoolean("has_next")),
   before=raw.lastOrNull()?.id,after=raw.firstOrNull()?.id,
   verifiedTail=!forward&&data.optJSONArray("order")?.length()==raw.size&&data.optJSONObject("posts")?.length()==raw.size&&
    data.has("prev_post_id")&&!data.isNull("prev_post_id")&&!data.optBoolean("has_next")&&data.s("next_post_id").isBlank())
 }
 // Servers without collapsed threads can return a whole page of replies.
 // Bound the work per interaction and return the raw cursor for a later continuation.
 fun slice(start:String?,forward:Boolean):Window{
  var edge=start
  val visited=hashSetOf<String>()
  for(i in 0..7){
   val token=edge
   if(token!=null&&!visited.add(token))throw java.io.IOException("Repeated page")
   val part=parse(fetch(if(token==null)path else path+(if(forward)"&after=" else "&before=")+token.seg()),forward,!forward)
   val next=if(forward)part.after else part.before
   if(next!=null&&next in visited)throw java.io.IOException("Cursor did not advance")
   if(part.rows.isNotEmpty()||(!part.newer&&!part.older)||i==7)return part
   edge=next?:throw java.io.IOException("Missing page cursor")
  }
  error("Invalid page")
 }
 if(focus.isNotEmpty()){
  val tail=slice(null,false)
  if(tail.rows.any{it.id==focus})return tail
  val target=post(fetch("posts/"+focus.seg()))
  require(target.ch==id&&target.id==focus)
  if(!flat&&target.root.isNotEmpty())return Window(emptyList(),false,false,target.root)
  val up=slice(focus,false)
  val down=slice(focus,true)
  return Window(merge(up.rows,down.rows+target),up.older,down.newer,before=up.before,after=down.after)
 }
 if(around){
  try{
   val data=fetch("users/me/channels/"+id.seg()+"/posts/unread?limit_after=40&limit_before=20&collapsedThreads="+!flat+"&skipFetchThreads=true")
   val part=parse(data,true,true)
   if(part.rows.isNotEmpty())return part
  }catch(e:Remote){if(e.status!=404)throw e}
 }
 return slice(cursor,after)
}

// Keep socket arrivals and edits received while HTTP was in flight.
internal fun reconcile(rows:List<Post>,before:List<Post>,current:List<Post>,replace:Boolean):List<Post>{
 val start=before.associateBy{it.id}
 val deleted=(current.asSequence()+rows.asSequence()).filter{it.deleted}.map{it.id}.toHashSet()
 val changed=current.filter{start[it.id]!=it&&it.id !in deleted}
 val result=merge(if(replace)rows else merge(current,rows),changed)
 return if(deleted.isEmpty())result else result.map{if(it.id in deleted)it.tombstone()else it}
}

internal fun threadBoundary(at:Long)=if(at in 1 until Long.MAX_VALUE)at+1 else at
internal fun canConfirm(room:Room,flat:Boolean,tail:Long,snapshot:Long):Boolean{
 val required=if(flat)room.time else room.rootTime
 return tail>0&&if(required>0)tail>=required else tail>=room.time
}