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
import java.time.*
import java.time.format.DateTimeFormatter

@Composable fun currentMood(v:Flow,id:String):Mood?{
 val value=v.people[id]?.mood?:return null
 if(value.end==0L)return value
 var visible by remember(value){mutableStateOf(value.end>System.currentTimeMillis())}
 LaunchedEffect(value){delay((value.end-System.currentTimeMillis()).coerceAtLeast(0));visible=false}
 return value.takeIf{visible}
}
@Composable fun MoodIcon(v:Flow,id:String){
 currentMood(v,id)?.let{m->
  Spacer(M.width(5.dp))
  Box(M.widthIn(max=26.dp)){Glyph(v,m.icon,16)}
 }
}
@Composable fun NameLine(v:Flow,name:String,id:String,size:Int,mod:Modifier=M){
 Row(mod,verticalAlignment=Alignment.CenterVertically){
  Line(name,M.weight(1f,false),size,fg,true)
  if(id.isNotBlank())MoodIcon(v,id)
 }
}
@Composable fun StatusMenu(v:Flow,close:()->Unit){
 val old=currentMood(v,v.me)
 var name by remember{mutableStateOf(old?.icon?:"speech_balloon")}
 var title by remember{mutableStateOf(old?.title.orEmpty())}
 var minutes by remember{mutableIntStateOf(if(old!=null&&old.end>0)-1 else 0)}
 var pick by remember{mutableStateOf(false)}
 if(pick){EmojiPicker(v,{pick=false}){name=it;pick=false};return}
 FlowSheet(close,colors.surface){
  Column(M.verticalScroll(rememberScrollState()).imePadding()){
   Line("Мой статус",M.padding(horizontal=18.dp,vertical=6.dp),19,fg,true)
   listOf("online","away","dnd","offline").forEach{state->
    Row(M.fillMaxWidth().clickable{v.changeStatus(state);close()}.padding(horizontal=20.dp,vertical=14.dp),verticalAlignment=Alignment.CenterVertically){
     Box(M.size(12.dp).background(when(state){"online"->Color(0xFF39B987);"away"->Color(0xFFEDB347);"dnd"->Color(0xFFEC6869);else->sub},CircleShape))
     Line(status(state),M.padding(start=14.dp).weight(1f),16)
     if(v.presence[v.me]==state)Icon(Icons.Outlined.Check,null,tint=accent)
    }
   }
   if(v.allowMood){
    HorizontalDivider(color=colors.outline)
    Section("Пользовательский статус")
    Row(M.padding(horizontal=12.dp),verticalAlignment=Alignment.CenterVertically){
     Box(M.size(48.dp).clip(CircleShape).clickable{pick=true},contentAlignment=Alignment.Center){Glyph(v,name,24)}
     OutlinedTextField(title,{title=it.take(100)},M.weight(1f),placeholder={Text("Чем занимаетесь?")},shape=round,singleLine=true)
    }
    LazyRow(contentPadding=PaddingValues(horizontal=16.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
     items(listOfNotNull(if(old!=null&&old.end>0)-1 to "До "+stamp(old.end,"d MMM HH:mm") else null,0 to "Без срока",30 to "30 мин",60 to "1 ч",240 to "4 ч")){(n,s)->Choice(minutes==n,s){minutes=n}}
    }
    Row(M.fillMaxWidth().padding(12.dp),horizontalArrangement=Arrangement.End){
     if(old!=null)TextButton({v.changeMood(null);close()}){Text("Сбросить")}
     Button({v.changeMood(Mood(name,title.trim(),when(minutes){-1->old?.end?:0L;0->0L;else->System.currentTimeMillis()+minutes*60000L}));close()}){Text("Сохранить")}
    }
   }
  }
 }
}
@Composable fun Profile(v:Flow,initial:Person){
 val ctx=LocalContext.current
 val id=initial.id;val a=v.api?:return
 val u=v.names.visible(initial)
 var extra by remember(id){mutableStateOf(listOf<Pair<String,String>>())}
 var loading by remember(id){mutableStateOf(true)}
 var issue by remember(id){mutableStateOf(false)}
 LaunchedEffect(id,a){
  v.watch(id,true)
  try{
   val full=withContext(Dispatchers.IO){person(a.get("users/"+id.seg()))}
   if(full.id==id&&v.api===a)v.names.accept(full)
  }catch(e:CancellationException){throw e}catch(_:Exception){issue=true}
  try{
   extra=withContext(Dispatchers.IO){
    val fields=a.array("custom_profile_attributes/fields")
    if(fields.isEmpty())emptyList() else profileRows(fields,a.get("users/"+id.seg()+"/custom_profile_attributes"))
   }
  }catch(e:CancellationException){throw e}catch(e:Remote){if(e.status !in listOf(403,404,501))issue=true}
  catch(_:Exception){issue=true}finally{loading=false}
 }
 val timezone by produceState("",u.zone){
  if(u.zone.isNotEmpty()){
   val zone=ZoneId.of(u.zone)
   while(true){
    val now=ZonedDateTime.now(zone)
    value=now.format(DateTimeFormatter.ofPattern("HH:mm"))+" · "+zone.id+" · UTC"+now.offset.id.replace("Z","+00:00")
    delay(60000L-System.currentTimeMillis()%60000L)
   }
  }
 }
 val mood=currentMood(v,id)
 FlowSheet({v.profile=null},colors.surface){
  Column(M.verticalScroll(rememberScrollState()).fillMaxWidth(),horizontalAlignment=Alignment.CenterHorizontally){
   Avatar(v,id,u.name,88){v.picture="users/"+id.seg()+"/image" to u.name}
   NameLine(v,u.name,id,21,M.padding(top=10.dp,start=16.dp,end=16.dp).clickable{copy(ctx,u.name)})
   if(u.position.isNotBlank())Line(u.position,M.padding(horizontal=16.dp,vertical=3.dp).clickable{copy(ctx,u.position)},15,sub,n=2)
   v.presence[id]?.let{Line(v.statusLabel(id),color=accent)}
   if(id!=v.me)Button({v.direct(u)},modifier=M.padding(vertical=10.dp),colors=ButtonDefaults.buttonColors(containerColor=blue,contentColor=Color.White)){
    Icon(Icons.Outlined.ChatBubbleOutline,null,M.size(18.dp));Spacer(M.width(8.dp));Text("Написать")
   }
   if(id!=v.me){
    var alias by remember(a,id){mutableStateOf<String?>(null)}
    TextButton(onClick={alias=v.names.aliases[id].orEmpty()}){
     Icon(Icons.Outlined.Edit,null,M.size(17.dp));Spacer(M.width(6.dp))
     Text(if(id in v.names.aliases)"Изменить подпись" else "Подписать для себя")
    }
    alias?.let{value->
     AlertDialog(onDismissRequest={alias=null},title={Text("Подпись на этом устройстве")},text={
      Column{
       Field(value,"Имя в списке чатов"){alias=it.take(80)}
       Text("Только для вашего аккаунта. Логин и профиль в Mattermost сохранятся. Очистите поле, чтобы вернуть обычное имя.",fontSize=13.sp,color=sub)
      }
     },confirmButton={TextButton({v.labelUser(id,value);alias=null}){Text("Сохранить")}},dismissButton={TextButton({alias=null}){Text("Отмена")}})
    }
   }
   if(!v.hideJira)v.board.links[id]?.let{list->
    Section("Активные заявки")
    for(ticket in list)IssueCard(v,ticket,id)
   }
   val rows=(listOf("Исходное написание" to v.names.policy.original(u).orEmpty(),"Логин" to u.login.takeIf{it.isNotBlank()}?.let{"@"+it}.orEmpty(),"Почта" to u.mail.takeIf{it.contains("@")&&!it.contains("*")}.orEmpty(),"Никнейм" to u.nick)+extra+listOf("Местное время" to timezone)).filter{it.second.isNotBlank()}
   HorizontalDivider(color=colors.outline)
   if(loading)LinearProgressIndicator(M.fillMaxWidth())
   rows.forEach{(n,s)->ContactField(n,s){copy(ctx,s)}}
   if(mood!=null)Row(M.fillMaxWidth().clickable{copy(ctx,mood.title.ifBlank{":"+mood.icon+":"})}.padding(horizontal=20.dp,vertical=10.dp),verticalAlignment=Alignment.CenterVertically){
    Glyph(v,mood.icon,24)
    Column(M.padding(start=12.dp)){Line("Статус",size=13,color=sub);if(mood.title.isNotBlank())Text(mood.title,color=fg,fontSize=16.sp)}
   }
   if(issue)Line("Часть данных профиля недоступна",M.padding(12.dp),13,sub)
   TextButton({copy(ctx,(listOf(u.name,u.position)+rows.map{it.second}).filter{it.isNotBlank()}.joinToString("\n"))}){Text("Копировать контакт")}
  }
 }
}
@Composable private fun ContactField(label:String,value:String,action:()->Unit){
 Row(M.fillMaxWidth().clickable(onClick=action).padding(horizontal=20.dp,vertical=8.dp),verticalAlignment=Alignment.CenterVertically){
  Column(M.weight(1f)){Line(label,size=13,color=sub);Text(value,color=fg,fontSize=16.sp,lineHeight=21.sp)}
  Icon(Icons.Outlined.ContentCopy,"Копировать",M.padding(start=12.dp).size(17.dp),tint=sub)
 }
}
