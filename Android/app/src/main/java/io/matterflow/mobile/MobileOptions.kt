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
internal fun Post.hiddenEvent(mode:Int):Boolean{
 val e=event?:return false
 if(deleted||count>0||files.isNotEmpty()||reacts.isNotEmpty())return false
 return mode==2||mode==1&&e.kind in setOf("system_join_channel","system_guest_join_channel","system_leave_channel","system_join_team","system_leave_team")
}

internal fun Flow.rowsFor(id:String,source:List<Room>):List<Room>{
 val bots=if(id=="bots")source.mapNotNullTo(hashSetOf()){it.peer.takeIf{uid->people[uid]?.bot==true}}else emptySet()
 return smartRows(id,source,smart.project(folders),hidden,hideFiled,smart.muted,keepNew,bots,board.links.keys)
}

@Composable internal fun ListSettings(v:Flow){
 OptionGroup("Список чатов"){
  RowItem(Icons.Outlined.Folder,"Папки и счётчики","Видимость, порядок и непрочитанные"){v.page="smart"}
  SwitchLine(Icons.Outlined.ViewList,"Компактные строки","Меньше отступы и аватары",v.compactRows){v.setListOption("compact",it)}
  SwitchLine(Icons.Outlined.AccountCircle,"Аватары","В списке переписок",v.showAvatars){v.setListOption("avatars",it)}
  SwitchLine(Icons.Outlined.FolderOff,"Скрывать чаты из папок в «Все»","В «Новых» и поиске останутся все переписки",v.hideFiled){v.setListOption("filed",it)}
  SwitchLine(Icons.Outlined.FolderOpen,"Скрывать пустые папки","Их можно найти в редакторе папок",v.hideEmpty){v.setListOption("empty",it)}
 }
}
@Composable internal fun RoomSettings(v:Flow,initial:Room){
 val r=v.rooms.firstOrNull{it.id==initial.id}?:return
 var leave by remember(r.id){mutableStateOf(false)}
 Column(M.fillMaxSize()){
  Bar("Настройки чата",v::back)
  Column(M.verticalScroll(rememberScrollState()).padding(bottom=18.dp)){
   Line(v.title(r),M.padding(16.dp),19,bold=true,n=2)
   OptionGroup("На этом устройстве"){ChatRule(v,r)}
   OptionGroup("В Mattermost"){
    val options=mapOf("default" to "Как в Mattermost","all" to "Все сообщения","mention" to "Только упоминания","none" to "Выключить")
    for((key,name) in options){
     val active=key==r.push.ifBlank{"default"}
     RowItem(if(active)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,name){if(!active)v.setPush(r,key)}
    }
    HorizontalDivider(color=colors.outline)
    SwitchLine(Icons.Outlined.NotificationsOff,"Заглушить чат","Отключает оповещения и оставляет отметки упоминаний в Mattermost",r.muted){v.mute(r)}
    SwitchLine(Icons.Outlined.Inbox,"Показывать в «Новых»","На этом устройстве",r.id !in v.hidden){v.hide(r)}
   }
   OptionGroup("Служебные сообщения"){
    listOf("Показывать все","Скрыть вход и выход","Скрыть простые события").forEachIndexed{i,title->
     RowItem(if(v.eventMode==i)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,title){v.events(i)}
    }
    Text("Настройка действует во всех чатах этой команды. События с ответами и реакциями остаются видимыми.",M.padding(16.dp),fontSize=13.sp,color=sub)
   }
   if(r.kind in listOf("O","P"))RowItem(Icons.Outlined.Logout,"Выйти из канала",color=colors.error){leave=true}
  }
 }
 if(leave)Confirm("Выйти из канала?",if(r.kind=="P")"Для возврата понадобится приглашение." else "История останется в канале.",{leave=false}){leave=false;v.leave(r)}
}
@Composable internal fun EditProfile(v:Flow){
 val u=v.people[v.me]?:return
 var first by remember{mutableStateOf(u.first)}
 var last by remember{mutableStateOf(u.last)}
 var nick by remember{mutableStateOf(u.nick)}
 var position by remember{mutableStateOf(u.position)}
 Column{
  Bar("Мой профиль",v::back)
  Column(M.verticalScroll(rememberScrollState()).padding(16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
   Line("@"+u.login,color=accent,bold=true)
   if(v.names.policy.full){
    Field(first,"Имя"){first=it.take(64)}
    Field(last,"Фамилия"){last=it.take(64)}
   }
   Field(nick,"Никнейм"){nick=it.take(64)}
   Field(position,"Должность"){position=it.take(128)}
   Text("Изменения сохраняются в Mattermost. Сервер может ограничивать редактирование отдельных полей.",color=sub,fontSize=14.sp)
   Primary("Сохранить",!v.busyAction){
    val body=obj("nickname" to nick.trim(),"position" to position.trim())
    if(v.names.policy.full)body.put("first_name",first.trim()).put("last_name",last.trim())
    v.editProfile(body)
   }
  }
 }
}
@Composable internal fun Reminder(v:Flow,p:Post,done:()->Unit){
 ScrollingSheet(done,containerColor=colors.surface){
  Section("Напомнить о сообщении")
  for((minutes,label) in listOf(20 to "Через 20 минут",60 to "Через час",180 to "Через 3 часа",1440 to "Через сутки")){
   RowItem(Icons.Outlined.Schedule,label){done();v.remind(p,minutes)}
  }
 }
}
