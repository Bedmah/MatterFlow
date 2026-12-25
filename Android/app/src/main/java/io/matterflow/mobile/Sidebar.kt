package io.matterflow.mobile

import org.json.JSONArray
import org.json.JSONObject

data class Folder(val id:String,val title:String,val ids:List<String>,val type:String,val sorting:String=""){
 val editable get()=type=="custom"||type=="favorites"
 val label get()=if(type=="favorites")"Избранное" else title
 val mode get()=sorting.takeIf{it=="recent"||it=="alpha"}?:"manual"
}
class FolderConflict:Exception()
private fun ensureFolder(condition:Boolean){if(!condition)throw FolderConflict()}

fun sidebar(raw:JSONObject,uid:String,team:String):List<Folder>{
 val array=raw.getJSONArray("categories")
 val order=raw.a("order").strings().withIndex().associate{it.value to it.index}
 val rows=List(array.length()){array.getJSONObject(it)}
 ensureFolder(rows.map{it.s("id")}.distinct().size==rows.size)
 return rows.sortedWith(compareBy<JSONObject>{order[it.s("id")]?:Int.MAX_VALUE}.thenBy{it.optLong("sort_order")}).map{f->
  ensureFolder(f.s("team_id")==team&&f.s("user_id")==uid&&f.s("id").isNotBlank())
  Folder(f.s("id"),f.s("display_name"),f.a("channel_ids").strings().distinct(),f.s("type"),f.s("sorting"))
 }
}
fun List<Folder>.favorites()=firstOrNull{it.type=="favorites"}
fun List<Folder>.location(chat:String)=firstOrNull{it.editable&&chat in it.ids}
fun List<Folder>.managed(chat:String)=any{it.type=="managed"&&chat in it.ids}
fun List<Folder>.tabs(editing:Boolean=false)=listOf("all" to "Все","new" to "Новые","dm" to "Личные","channels" to "Каналы")+
 filter{it.type=="custom"||it.type=="favorites"&&(editing||it.ids.isNotEmpty())}.map{it.id to it.label}

fun orderedRooms(id:String,rows:List<Room>,folders:List<Folder>,local:String,title:(Room)->String):List<Room>{
 val favorite=folders.favorites()
 val rank=favorite?.ids.orEmpty().withIndex().associate{it.value to it.index}
 val folder=folders.find{it.id==id}
 fun order(mode:String,ids:List<String>,group:List<Room>):List<Room> = when(mode){
  "alpha"->group.sortedBy{title(it).lowercase()}
  "manual"->{val index=group.associateBy{it.id};ids.mapNotNull(index::get)}
  else->group.sortedWith(compareByDescending<Room>{id=="new"&&it.mentions>0}.thenByDescending{it.time})
 }
 val (pins,rest)=rows.partition{it.id in rank}
 return order(favorite?.mode?:"manual",favorite?.ids.orEmpty(),pins)+order(folder?.mode?:local,folder?.ids.orEmpty(),rest)
}

sealed interface SidebarEdit{
 data class Favorite(val room:Room,val expected:String?,val restore:String?,val position:Int=0):SidebarEdit
 data class Move(val room:Room,val source:String?,val target:String?):SidebarEdit
 data class Sort(val folder:Folder,val mode:String):SidebarEdit
 data class Order(val folder:Folder,val visible:List<String>):SidebarEdit
}

// Apply the user's intent to a fresh server snapshot. Leave unrelated settings and hidden IDs intact.
fun sidebarPatch(raw:JSONObject,uid:String,team:String,edit:SidebarEdit):JSONArray{
 val all=sidebar(raw,uid,team)
 val originals=raw.a("categories").rows().associateBy{it.s("id")}
 val patch=JSONArray()
 fun update(f:Folder,ids:List<String>,mode:String=f.sorting){
  if(ids==f.ids&&mode==f.sorting)return
  val data=JSONObject(originals.getValue(f.id).toString())
  patch.put(data.put("channel_ids",JSONArray(ids)).put("sorting",mode))
 }
 fun current(expected:Folder):Folder{
  val result=all.singleOrNull{it.id==expected.id&&it.type==expected.type&&it.editable}?:throw FolderConflict()
  ensureFolder(result.sorting==expected.sorting)
  return result
 }
 when(edit){
  is SidebarEdit.Favorite->{
   val id=edit.room.id
   val fav=all.favorites()?:throw FolderConflict()
   val default=if(edit.room.kind in setOf("D","G"))"direct_messages" else "channels"
   ensureFolder(!all.managed(id))
   val member=all.firstOrNull{it.type=="custom"&&id in it.ids}
   if(edit.expected!=fav.id){
    ensureFolder(id !in fav.ids&&member?.id==edit.expected)
    update(fav,fav.ids+id)
    all.filter{it.type==default||it==member}.forEach{if(id in it.ids)update(it,it.ids-id)}
   }else{
    ensureFolder(id in fav.ids)
    update(fav,fav.ids-id)
    if(member==null){
     val target=all.find{it.id==edit.restore&&it.type=="custom"}?:all.find{it.type==default}
     if(target!=null&&id !in target.ids)update(target,target.ids.toMutableList().apply{add(edit.position.coerceIn(0,size),id)})
    }
   }
  }
  is SidebarEdit.Move->{
   val id=edit.room.id
   ensureFolder(!all.managed(id)&&all.location(id)?.id==edit.source)
   val default=if(edit.room.kind in listOf("D","G"))"direct_messages" else "channels"
   val dest=if(edit.target==null)all.firstOrNull{it.type==default}
    else all.singleOrNull{it.id==edit.target&&it.editable}?:throw FolderConflict()
   if(dest?.id==edit.source&&edit.source!=null)return patch
   for(f in all){
    if(f==dest)update(f,(f.ids+id).distinct())
    else if((f.editable||f.type==default)&&id in f.ids)update(f,f.ids-id)
   }
  }
  is SidebarEdit.Sort->{
   val f=current(edit.folder)
   ensureFolder(edit.mode in listOf("manual","recent","alpha"))
   update(f,f.ids,edit.mode)
  }
  is SidebarEdit.Order->{
   val f=current(edit.folder)
   val subset=edit.visible.toSet()
   ensureFolder(subset.size==edit.visible.size&&subset.size>=2&&f.ids.containsAll(subset))
   ensureFolder(f.ids.filter{it in subset}==edit.folder.ids.filter{it in subset})
   val iter=edit.visible.iterator()
   update(f,f.ids.map{if(it in subset)iter.next()else it},"manual")
  }
 }
 return patch
}

fun Api.applySidebar(uid:String,team:String,edit:SidebarEdit):List<Folder>{
 val path="users/"+uid.seg()+"/teams/"+team.seg()+"/channels/categories"
 val snapshot=get(path)
 val changes=sidebarPatch(snapshot,uid,team,edit)
 if(changes.length()==0)return sidebar(snapshot,uid,team)
 val updated=JSONArray(raw(path,"PUT",changes)).rows().associateBy{it.s("id")}
 ensureFolder(updated.keys==changes.rows().map{it.s("id")}.toSet())
 val merged=snapshot.a("categories").rows().map{updated[it.s("id")]?:it}
 return sidebar(snapshot.put("categories",JSONArray(merged)),uid,team)
}
