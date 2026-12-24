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
internal fun validDictionaryWord(value:String)=value.length in 2..60&&value.all{it.isLetter()||it in "'-’"}&&value.any{it.isLetter()}
internal fun reactionsFor(pins:List<String>,recent:List<String>)=(pins+recent+emoji.keys).distinct().take(18)

@Composable internal fun Dictionary(v:Flow){
 var word by remember{mutableStateOf("")}
 Column{
  Bar("Личный словарь",v::back)
  Row(M.fillMaxWidth().padding(12.dp),verticalAlignment=Alignment.CenterVertically){
   Box(M.weight(1f)){Field(word,"Новое слово"){word=it.take(60)}}
   IconButton(enabled=validDictionaryWord(word.trim()),onClick={v.word(word.trim(),true);word=""}){Icon(Icons.Outlined.Add,"Добавить")}
  }
  Line("На этом устройстве · "+v.personal.size,M.padding(horizontal=16.dp),13,sub)
  LazyColumn{
   items(v.personal.sorted(),key={it}){value->
    Row(M.fillMaxWidth().padding(start=16.dp),verticalAlignment=Alignment.CenterVertically){
     Line(value,M.weight(1f),n=2)
     Ico(Icons.Outlined.RemoveCircleOutline,"Удалить"){v.word(value,false)}
    }
   }
  }
 }
}
@Composable internal fun ReactionSettings(v:Flow){
 var picking by remember{mutableStateOf(false)}
 Column{
  Bar("Быстрые реакции",v::back)
  Text("Избранные реакции показываются первыми. За ними идут недавно использованные на этом устройстве.",M.padding(16.dp),color=sub)
  if(v.favoriteEmoji.size<10)RowItem(Icons.Outlined.AddReaction,"Добавить в избранное"){picking=true}
  RowItem(Icons.Outlined.ClearAll,"Очистить недавние"){v.updateEmoji(emptyList(),v.favoriteEmoji)}
  LazyColumn{
   itemsIndexed(v.favoriteEmoji,key={_,item->item}){i,item->
    Row(M.padding(start=16.dp),verticalAlignment=Alignment.CenterVertically){
     Glyph(v,item,24);Line(item,M.padding(start=8.dp).weight(1f))
     if(i>0)Ico(Icons.Outlined.ArrowUpward,"Поднять"){v.updateEmoji(v.recentEmoji,v.favoriteEmoji.toMutableList().apply{add(i-1,removeAt(i))})}
     Ico(Icons.Outlined.Close,"Убрать"){v.updateEmoji(v.recentEmoji,v.favoriteEmoji-item)}
    }
   }
  }
 }
 if(picking)EmojiPicker(v,{picking=false}){name->v.updateEmoji(v.recentEmoji,(v.favoriteEmoji+name).distinct());picking=false}
}
@Composable internal fun FolderManager(v:Flow){
 var editing by remember{mutableStateOf<Folder?>(null)}
 var name by remember{mutableStateOf("")}
 var remove by remember{mutableStateOf<Folder?>(null)}
 Column{
  Bar("Папки",v::back)
  if(v.savingFolder)LinearProgressIndicator(M.fillMaxWidth())
  Row(M.padding(12.dp),verticalAlignment=Alignment.CenterVertically){
   Box(M.weight(1f)){Field(name,if(editing==null)"Новая папка" else "Название папки"){name=it.take(64)}}
   if(editing!=null)Ico(Icons.Outlined.Close,"Отмена"){editing=null;name=""}
   IconButton(enabled=name.isNotBlank()&&!v.savingFolder,onClick={v.editFolder(editing,name.trim());editing=null;name=""}){
    Icon(if(editing==null)Icons.Outlined.Add else Icons.Outlined.Check,"Сохранить")
   }
  }
  Text("Изменения синхронизируются с Mattermost. Порядок чатов внутри папок можно изменить кнопкой карандаша.",M.padding(horizontal=16.dp),color=sub,fontSize=13.sp)
  LazyColumn{
   val groups=v.folders.filter{it.type=="custom"}
   itemsIndexed(groups,key={_,f->f.id}){i,f->
    Row(M.fillMaxWidth().padding(start=16.dp),verticalAlignment=Alignment.CenterVertically){
     Column(M.weight(1f).clickable{editing=f;name=f.title}.padding(vertical=10.dp)){
      Line(f.title,bold=true,n=2);Line("Чатов · "+f.ids.size,size=13,color=sub)
     }
     if(i>0)Ico(Icons.Outlined.KeyboardArrowUp,"Переместить выше"){v.moveFolder(f,groups[i-1])}
     if(i<groups.lastIndex)Ico(Icons.Outlined.KeyboardArrowDown,"Переместить ниже"){v.moveFolder(f,groups[i+1])}
     Ico(Icons.Outlined.Edit,"Переименовать"){editing=f;name=f.title}
     Ico(Icons.Outlined.DeleteOutline,"Удалить"){remove=f}
    }
   }
  }
 }
 remove?.let{f->Confirm("Удалить «"+f.title+"»?","Переписки останутся в Mattermost.",{remove=null}){
  remove=null;editing=null;name="";v.editFolder(f,null)
 }}
}

internal fun mentionPrefix(input:TextFieldValue):String?{
 if(!input.selection.collapsed||input.composition!=null)return null
 val end=input.selection.end
 val part=input.text.substring((end-70).coerceAtLeast(0),end)
 return Regex("""(?:^|\s)@([\p{L}\d._-]{1,64})$""").find(part)?.groupValues?.get(1)
}
@Composable internal fun MentionSuggestions(v:Flow,input:TextFieldValue,update:(TextFieldValue)->Unit){
 val q=mentionPrefix(input)?:return
 val key=v.key
 var choices by remember(key,q){mutableStateOf(emptyList<Person>())}
 LaunchedEffect(key,q,v.names.policy){
  val initial=v.people.values.filter{it.id!=v.me&&v.names.policy.matches(it,q)}.sortedByDescending{it.login.startsWith(q,true)}.take(6)
  choices=initial
  if(q.length<2||initial.size>=6)return@LaunchedEffect
  delay(350)
  val api=v.api?:return@LaunchedEffect
  val t=v.team
  try{
   val remote=withContext(Dispatchers.IO){
    JSONArray(api.raw("users/search","POST",obj("team_id" to t,"term" to q,"limit" to 6,"allow_inactive" to false))).rows()
     .filter{it.optLong("delete_at")==0L}.map(::person)
   }
   if(api===v.api&&key==v.key){v.names.accept(remote);choices=(initial+remote).distinctBy{it.id}.take(6)}
  }catch(e:CancellationException){throw e}catch(_:Exception){}
 }
 if(choices.isNotEmpty())LazyRow(horizontalArrangement=Arrangement.spacedBy(6.dp)){
  items(choices,key={it.id}){u->
   val p=v.names.visible(u)
   Row(M.clip(round).background(colors.surfaceVariant).clickable{
    if(v.key==key&&input.text==v.draft.text){
     val start=input.selection.end-q.length
     val insert=p.login+" "
     update(TextFieldValue(input.text.replaceRange(start,input.selection.end,insert),TextRange(start+insert.length)))
    }
   }.padding(horizontal=10.dp,vertical=5.dp),verticalAlignment=Alignment.CenterVertically){
    Avatar(v,p.id,p.name,28)
    Column(M.padding(start=6.dp).widthIn(max=155.dp)){Line(p.name,size=13,bold=true);Line("@"+p.login,size=12,color=accent)}
   }
  }
 }
}
