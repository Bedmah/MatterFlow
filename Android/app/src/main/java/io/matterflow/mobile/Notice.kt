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
 val body=shortcode.replace(p.text.snippet(500)){emoji[it.groupValues[1]]?:it.value}.ifBlank{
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
