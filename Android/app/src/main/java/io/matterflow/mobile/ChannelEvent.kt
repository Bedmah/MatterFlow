package io.matterflow.mobile

import org.json.JSONObject

// Only Mattermost's post type determines whether this is an event. Never infer it from prose.
data class ChannelEvent(
 val kind:String,val login:String,val targetId:String,val targetLogin:String,val value:String
)
fun channelEvent(o:JSONObject):ChannelEvent?{
 val type=o.s("type")
 if(!type.startsWith("system_")||type=="system_auto_responder")return null
 val props=o.o("props")
 val key=when(type){
  "system_add_to_channel","system_add_guest_to_chan","system_add_to_team","system_team_abac_addition"->"added"
  "system_remove_from_channel","system_remove_from_team","system_team_abac_removal"->"removed"
  else->""
 }
 val attr=when(type){
  "system_displayname_change"->"new_displayname"
  "system_header_change"->"new_header"
  "system_purpose_change"->"new_purpose"
  "system_autotranslation"->"enabled"
  else->""
 }
 return ChannelEvent(type,props.s("username").take(128),
  if(key.isEmpty())"" else props.s(key+"UserId").take(128),
  if(key.isEmpty())"" else props.s(key+"Username").take(128),
  if(attr.isEmpty())"" else props.s(attr))
}
private fun String.singleLine()=replace('\n',' ').replace('\r',' ').trim()
fun Post.eventLabel(people:Map<String,Person>):String{
 if(deleted)return "Сообщение удалено"
 val e=event?:return text
 fun name(id:String,login:String)=people[id]?.name.orEmpty().singleLine().ifBlank{
  login.singleLine().trimStart('@').takeIf{it.isNotBlank()}?.let{"@"+it}.orEmpty()
 }
 val who=name(uid,e.login)
 val target=name(e.targetId,e.targetLogin)
 fun fallback(label:String)=text.trim().ifBlank{label}
 fun actor(action:String)=if(who.isNotBlank())"$who $action" else fallback("Изменился состав участников")
 fun change(label:String)=if(e.value.isBlank())label else "$label «"+e.value.singleLine()+"»"
 fun member(label:String)=if(target.isBlank())fallback(label) else "$label · $target"
 return when(e.kind){
  "system_join_channel"->actor("теперь в канале")
  "system_guest_join_channel"->actor("теперь в канале как гость")
  "system_leave_channel"->actor("больше не в канале")
  "system_join_team"->actor("теперь в команде")
  "system_leave_team"->actor("больше не в команде")
  "system_add_to_channel"->member("Новый участник")
  "system_add_guest_to_chan"->member("Новый гость")
  "system_remove_from_channel"->member("Из канала удалили участника")
  "system_add_to_team","system_team_abac_addition"->member("Новый участник команды")
  "system_remove_from_team","system_team_abac_removal"->member("Из команды удалили участника")
  "system_displayname_change"->change("Новое название канала")
  "system_header_change"->change("Обновлён заголовок канала")
  "system_purpose_change"->change("Изменено назначение канала")
  "system_channel_deleted"->"Канал архивирован"
  "system_channel_restored"->"Канал восстановлен"
  "system_gm_to_channel"->"Групповой чат преобразован в канал"
  "system_autotranslation"->when(e.value){"true"->"Автоперевод включён";"false"->"Автоперевод отключён";else->fallback("Изменены настройки автоперевода")}
  else->fallback("Системное событие")
 }
}

// Include the affected account in the same batched lookup as the sender.
fun Post.participants():List<String> = listOfNotNull(uid,event?.targetId?.takeIf{it.length==26&&it.all{ch->ch in 'a'..'z'||ch in '0'..'9'}})

fun beginsGroup(prev:Post?,p:Post)=prev==null||prev.event!=null||p.event!=null||
 prev.uid!=p.uid||prev.root!=p.root||prev.time+300000<p.time

