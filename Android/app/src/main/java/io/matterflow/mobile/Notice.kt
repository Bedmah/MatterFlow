package io.matterflow.mobile

enum class NoticeMode(val label:String){
 FULL("Отправитель и текст"), SENDER("Только отправитель"), HIDDEN("Скрыть содержимое");
 companion object {
  fun restore(saved:String?)=entries.firstOrNull{it.name==saved}?:FULL
 }
}
data class NoticeText(val title:String="MatterFlow",val body:String="Новое сообщение")
private val whiteSpace=Regex("""[\s\u202a-\u202e\u2066-\u2069]+""")
private val shortcode=Regex(""":([+\w-]{1,64}):""")
private fun String.snippet(limit:Int)=take(limit).dropLastWhile{it.isHighSurrogate()}.replace(whiteSpace," ").trim()

fun noticeText(mode:NoticeMode,room:Room,p:Post,sender:String,emoji:Map<String,String>,people:Map<String,Person> = emptyMap()):NoticeText{
 if(mode==NoticeMode.HIDDEN||p.deleted)return NoticeText()
 val name=sender.snippet(80)
 val chat=if(room.kind=="D")"" else room.title.snippet(80)
 if(p.event!=null)return if(mode==NoticeMode.FULL)
  NoticeText(chat.ifBlank{"MatterFlow"},p.eventLabel(people).snippet(500)) else NoticeText()
 val title=listOf(name,chat).filter{it.isNotBlank()}.joinToString(" · ").ifEmpty{"MatterFlow"}
 if(mode==NoticeMode.SENDER)return NoticeText(name.ifEmpty{"MatterFlow"})
 val body=shortcode.replace(p.summary(500).snippet(500)){emoji[it.groupValues[1]]?:it.value}.ifBlank{
  val f=p.files.firstOrNull()
  when{
   f==null->"Новое сообщение"
   p.files.size>1->"Вложения"
   f.image->"Фото"
   else->f.name.snippet(120).ifBlank{"Вложение"}
  }
 }
 return NoticeText(title,body)
}

internal data class Conversation(val channel:String,val root:String)
internal data class NoticeLine(val id:String,val uid:String,val time:Long,val name:String,val body:String)

// Retain only the redacted lines that Android may display, never Post or attachment objects.
internal class NoticeWindow {
 private val lines=mutableListOf<NoticeLine>()
 val messages get()=lines.toList()
 fun add(item:NoticeLine):Boolean{
  if(lines.any{it.id==item.id})return false
  lines.add(item)
  lines.sortBy{it.time}
  if(lines.size>8)lines.removeAt(0)
  return item in lines
 }
 fun remove(id:String)=lines.removeAll{it.id==id}
 fun author(id:String,name:String){
  if(name.isNotBlank())lines.replaceAll{if(it.uid==id)it.copy(name=name.snippet(80))else it}
 }
}

internal fun noticeRule(room:Room,global:String)=room.push.takeIf{it in setOf("all","none","mention")}?:global
internal fun canRecover(room:Room,oldTime:Long,global:String):Boolean{
 val rule=noticeRule(room,global)
 return !room.muted&&rule!="none"&&room.time>maxOf(oldTime,room.seen)&&room.unread>0&&
  (room.kind in setOf("D","G")||rule=="all"||room.mentions>0)
}
internal fun recoveredPosts(room:Room,after:Long,me:String,items:List<Post>)=
 items.asSequence().filter{it.ch==room.id&&!it.deleted&&it.time>maxOf(after,room.seen)&&it.uid!=me&&it.id.isNotBlank()}
  .distinctBy{it.id}.sortedByDescending{it.time}.take(room.unread.coerceIn(0,8)).toList().asReversed()

internal fun needsMentionSummary(room:Room,old:Room,global:String):Boolean{
 return room.kind !in setOf("D","G")&&room.mentions>old.mentions&&
  noticeRule(room,global)!="all"&&canRecover(room,old.time,global)
}
