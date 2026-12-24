@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class,androidx.compose.foundation.ExperimentalFoundationApi::class)
package io.matterflow.mobile

import android.content.*
import android.net.Uri
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import java.util.*
import java.text.SimpleDateFormat
import org.json.*

internal data class FileHit(val post:String,val file:FileRef)
private val mmID=Regex("[a-z0-9]{26}")
internal fun filesFrom(data:JSONObject):List<FileHit>{
 val files=data.getJSONObject("file_infos")
 return data.getJSONArray("order").strings().distinct().mapNotNull{key->
  val row=files.optJSONObject(key)?:return@mapNotNull null
  val name=row.s("name")
  val post=row.s("post_id")
  if(!mmID.matches(key)||key!=row.s("id")||!mmID.matches(post)||name.isBlank()||row.optLong("delete_at")>0)return@mapNotNull null
  val type=row.s("mime_type")
  FileHit(post,FileRef(key,name,row.optLong("size"),type.startsWith("image/"),type))
 }
}
@Composable internal fun FileSearch(v:Flow){
 val a=v.api?:return
 var term by remember(a){mutableStateOf("")}
 var items by remember(a){mutableStateOf(emptyList<FileHit>())}
 var label by remember(a){mutableStateOf("")}
 var busy by remember(a){mutableStateOf(false)}
 LaunchedEffect(a,term){
  items=emptyList();label="";busy=false
  val q=term.trim()
  if(q.isBlank())return@LaunchedEffect
  val team=v.team
  delay(380);busy=true
  try{
   items=withContext(Dispatchers.IO){filesFrom(a.post("teams/"+team.seg()+"/files/search",obj("terms" to q,"is_or_search" to false)))}
   label=if(items.isEmpty())"Ничего не найдено" else "Результаты Mattermost · "+items.size
  }catch(e:CancellationException){throw e}catch(_:Exception){label="Поиск файлов недоступен. Проверьте соединение и права."}
  finally{busy=false}
 }
 Column{
  Bar("Файлы",v::back)
  SearchBox(term,"Имя или содержимое файла"){term=it.take(256)}
  if(busy)LinearProgressIndicator(M.fillMaxWidth())
  if(label.isNotBlank())Section(label)
  LazyColumn{
   items(items,key={it.file.id}){hit->
    val file=hit.file
    RowItem(if(file.image)Icons.Outlined.Image else Icons.Outlined.Description,file.name,bytes(file.size)+" · Перейти к сообщению"){
     v.follow(Destination("post",hit.post,""))
    }
   }
  }
 }
}

internal data class Working(val room:String,val root:String,val text:String,val files:Int,val changed:Long,val local:Boolean)
internal fun remoteDrafts(rows:List<JSONObject>)=rows.mapNotNull{it->
 val channel=it.s("channel_id");val root=it.s("root_id");val message=it.s("message");val n=it.a("file_ids").length()
 if(!mmID.matches(channel)||root.isNotBlank()&&!mmID.matches(root)||message.isBlank()&&n==0)return@mapNotNull null
 Working(channel,root,message,n,it.optLong("update_at"),false)
}.sortedByDescending{it.changed}

@Composable internal fun Drafts(v:Flow){
 val a=v.api?:return
 val team=v.team
 var remote by remember(a){mutableStateOf<List<Working>?>(null)}
 var message by remember(a){mutableStateOf("")}
 var selected by remember(a){mutableStateOf<Working?>(null)}
 val rooms=v.rooms
 val local=remember(a,rooms){v.localDrafts()}
 LaunchedEffect(a,team){
  try{
   remote=withContext(Dispatchers.IO){remoteDrafts(a.array("users/me/teams/"+team.seg()+"/drafts"))}
  }catch(e:CancellationException){throw e}catch(_:Exception){message="Серверные черновики недоступны"}
 }
 Column{
  Bar("Черновики",v::back)
  LazyColumn{
   for((title,entries) in listOf("Открытые на телефоне" to local,"Mattermost" to remote)){
    item{Section(title)}
    if(entries==null)item{if(message.isEmpty())LinearProgressIndicator(M.fillMaxWidth())else Text(message,M.padding(16.dp),color=sub)}
    else{
     val visible=entries.filter{d->rooms.any{it.id==d.room}}
     if(visible.isEmpty())item{Line("Нет доступных черновиков",M.padding(16.dp),14,sub)}
     items(visible){d->
      val room=rooms.firstOrNull{it.id==d.room}?:return@items
      val subtitle=(if(d.root.isBlank())"" else "Обсуждение · ")+(if(d.files==0)"" else "Вложений "+d.files+" · ")+d.text.take(160)
      RowItem(Icons.Outlined.Edit,v.title(room),subtitle){if(d.local)v.open(room,d.root)else selected=d}
     }
    }
   }
  }
 }
 selected?.let{d->
  Confirm("Открыть черновик?",(if(d.files>0)"Вложения остаются на сервере. " else "")+"Текст будет добавлен к местному черновику без отправки. Серверный оригинал останется без изменений.",{selected=null}){
   selected=null;v.importText(d)
  }
 }
}
internal fun namedRows(text:String,key:String)=if(text.trimStart().startsWith("["))JSONArray(text).rows()else JSONObject(text).getJSONArray(key).rows()
internal fun Api.mentionGroup(name:String):JSONObject?{
 for(i in 0..4){
  val rows=namedRows(raw("groups?filter_allow_reference=true&include_member_count=true&per_page=100&page=$i"),"groups")
  rows.firstOrNull{it.optBoolean("allow_reference")&&it.s("name").equals(name,true)&&mmID.matches(it.s("id"))}?.let{return it}
  if(rows.size<100)break
 }
 return null
}
@Composable internal fun MentionGroup(v:Flow,g:JSONObject){
 val a=v.api?:return
 val key=g.s("id")
 var rows by remember(a,key){mutableStateOf(emptyList<Person>())}
 var page by remember(a,key){mutableIntStateOf(0)}
 var more by remember(a,key){mutableStateOf(false)}
 var busy by remember(a,key){mutableStateOf(true)}
 var error by remember(a,key){mutableStateOf("")}
 var term by remember(a,key){mutableStateOf("")}
 LaunchedEffect(a,key,page){
  busy=true
  try{
   val batch=withContext(Dispatchers.IO){namedRows(a.raw("groups/"+key.seg()+"/members?per_page=60&page=$page"),"members").map(::person)}
   v.names.accept(batch)
   val next=(rows+batch).distinctBy{it.id}
   more=batch.size>=60&&rows.size!=next.size;rows=next
  }catch(e:CancellationException){throw e}catch(_:Exception){error="Не удалось загрузить участников";more=false}
  finally{busy=false}
 }
 FlowSheet({v.tag=null},colors.surface){
  Column(M.fillMaxWidth().heightIn(max=530.dp)){
   Bar("@"+g.s("name"),{v.tag=null})
   Line(g.s("display_name")+" · Участники "+g.optInt("member_count",rows.size),M.padding(horizontal=16.dp),14,sub,n=2)
   if(rows.size>8)SearchBox(term,"Поиск среди загруженных"){term=it}
   if(busy)LinearProgressIndicator(M.fillMaxWidth())
   if(error.isNotBlank())Line(error,M.padding(12.dp),14,sub)
   LazyColumn{
    items(rows.filter{term.isBlank()||v.names.policy.matches(v.names.visible(it),term)},key={it.id}){u->
     PersonRow(v,u){v.tag=null;v.profile=u}
    }
    if(!busy&&more)item{RowItem(Icons.Outlined.ExpandMore,"Показать ещё"){page++}}
   }
  }
 }
}
