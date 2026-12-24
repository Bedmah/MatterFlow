package io.matterflow.mobile

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import org.json.JSONArray
import org.json.JSONObject

private val boldMarker=Regex("""\*\*([^*\n]+)\*\*""")
private val linkMarker=Regex("""\[([^\[\]\n]+)]\(https?://[^\s)]+\)""")
fun Post.summary(limit:Int):String{
 if(deleted)return ""
 if(cards.isEmpty())return text.take(limit)
 return buildString{
  append(text.take(limit))
  for(card in cards){
   if(length>=limit)break
   if(isNotBlank())append(' ')
   append(card.snippet.take(limit-length))
  }
 }
}
// Only display fields. Never interpret integration URLs, action payloads or remote image sources.
data class PostCard(val heading:String,val link:String,val body:String,val caption:String,val intro:String="",val openOriginal:Boolean=false){
 val snippet=plain().take(500).replace(boldMarker,"$1").replace(linkMarker,"$1")
 fun plain()=listOf(intro,heading,body,caption).filter(String::isNotBlank).joinToString("\n")
}
fun Post.visibleText():String=when{
 deleted->""
 cards.isEmpty()->text
 else->(listOf(text)+cards.map{it.plain()}).filter(String::isNotBlank).joinToString("\n")
}
private fun JSONObject.label(key:String)=when(val item=opt(key)){
 is String,is Number,is Boolean->item.toString().trim()
 else->""
}
private fun JSONObject.safeLink(key:String):String{
 val url=label(key).toHttpUrlOrNull()?:return ""
 return if(url.username.isEmpty()&&url.password.isEmpty())url.toString() else ""
}
private fun JSONObject.card():PostCard?{
 val link=safeLink("title_link")
 val title=label("title").ifBlank{link}
 val body=buildList{
  add(label("text"))
  for(f in a("fields").rows()){
   add(listOf(f.label("title"),f.label("value")).filter{it.isNotBlank()}.joinToString(" · "))
  }
 }.filter{it.isNotBlank()}.joinToString("\n")
 val detail=if(title.isBlank()&&body.isBlank())label("fallback") else body
 val caption=label("footer")
 val intro=listOf(label("pretext"),label("author_name")).filter{it.isNotBlank()}.joinToString("\n")
 if(intro.isBlank()&&title.isBlank()&&detail.isBlank()&&caption.isBlank())return null
 return PostCard(title,link,detail,caption,intro,(optJSONArray("actions")?.length()?:0)>0||label("image_url").isNotEmpty()||label("thumb_url").isNotEmpty())
}
internal fun postCards(o:JSONObject,empty:Boolean):List<PostCard>{
 val props=o.optJSONObject("props")
 val raw=props?.opt("attachments")?:o.opt("attachments")
 val embeds=o.optJSONObject("metadata")?.optJSONArray("embeds")
 if(!empty&&raw==null&&embeds==null&&props?.has("card")!=true)return emptyList()
 val attached=when(raw){
  is JSONArray->raw.rows()
  is JSONObject->listOf(raw)
  is String->if(raw.length<=65536&&raw.trimStart().startsWith("["))try{JSONArray(raw).rows()}catch(_:org.json.JSONException){emptyList()}else emptyList()
  else->emptyList()
 }
 val cards=attached.mapNotNull{it.card()}.toMutableList()
 if(cards.isEmpty()){
  embeds?.rows()?.forEach{e->
   if(e.s("type") in listOf("message_attachment","attachment"))e.optJSONObject("data")?.card()?.let{cards.add(it)}
  }
 }
 val extra=props?.label("card").orEmpty()
 if(extra.isNotBlank()&&extra!=o.s("message")&&cards.none{it.body==extra})cards.add(PostCard("","",extra,""))
 if(cards.isEmpty()&&(empty||attached.isNotEmpty())){
  val hint=props?.label("fallback").orEmpty().ifBlank{"Содержимое сообщения доступно в Mattermost"}
  cards.add(PostCard("","",hint,"",openOriginal=true))
 }
 return cards
}
