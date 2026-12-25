package io.matterflow.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*

import android.provider.Settings
import android.content.Intent
import androidx.compose.ui.draw.clip

@Composable private fun SampleNotice(v:Flow){
 val look=v.look
 val mode=v.effectiveMode
 val title=when{
  mode==NoticeMode.FULL&&look.title->"Анна · Студия"
  mode.identify->"Анна"
  else->"MatterFlow"
 }
 val body=if(!mode.textVisible)"Новое сообщение" else if(look.attachments)"Макет готов · Проект.pdf" else "Макет готов"
 Row(M.fillMaxWidth().padding(horizontal=14.dp,vertical=8.dp).clip(round).background(colors.surfaceVariant).padding(14.dp),verticalAlignment=Alignment.CenterVertically){
  if(mode.identify&&look.avatars){
   Box(M.size(40.dp).background(colors.primaryContainer,CircleShape),contentAlignment=Alignment.Center){Line("А",color=accent,bold=true)}
   Spacer(M.width(12.dp))
  }
  Column(M.weight(1f)){
   Line(if(mode.identify&&look.account&&v.sessions.size>1)"Пример · Демо" else "Пример",size=12,color=sub)
   Line(title,size=15,bold=true,n=2)
   Line(body,size=14,n=2)
   if(look.actions)Line(if(mode==NoticeMode.FULL)"Ответить     Прочитано" else "Прочитано",M.padding(top=6.dp),13,accent,true,2)
  }
 }
}
@Composable private fun <T> Picker(label:String,value:T,items:List<T>,caption:(T)->String,choose:(T)->Unit){
 var show by remember{mutableStateOf(false)}
 RowItem(Icons.Outlined.Tune,label,caption(value)){show=!show}
 if(show)for(item in items)RowItem(if(item==value)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,
  caption(item),color=if(item==value)accent else fg){choose(item);show=false}
}
@Composable internal fun AppearanceScreen(v:Flow)=NoticePage(v,"Вид уведомлений"){
 val a=v.look
 val s=v.smart
 val mode=v.effectiveMode
 val ctx=LocalContext.current
 SampleNotice(v)
 OptionGroup("Содержимое"){
  if(v.limitedPreview)Line("Сервер скрывает данные сообщений.",M.padding(16.dp),14,sub,n=3)
  else{
   Picker("Показывать",a.mode,NoticeMode.entries.toList(),{it.label}){v.appearance(a.copy(mode=it))}
   if(a.mode==NoticeMode.INHERIT)Picker("Общий режим команды",v.noticeMode,NoticeMode.entries.filterNot{it==NoticeMode.INHERIT},{it.label}){v.configureNotices(it)}
   if(mode.identify){
    SwitchLine(Icons.Outlined.AccountCircle,"Аватары","Фото отправителей",a.avatars){v.appearance(a.copy(avatars=it))}
    if(v.sessions.size>1)SwitchLine(Icons.Outlined.Badge,"Аккаунт","Логин активной учётной записи",a.account){v.appearance(a.copy(account=it))}
   }
   if(mode==NoticeMode.FULL)SwitchLine(Icons.Outlined.Groups,"Название чата","Для групп, каналов и обсуждений",a.title){v.appearance(a.copy(title=it))}
   if(mode.textVisible)SwitchLine(Icons.Outlined.AttachFile,"Описание вложений","Название файла или тип без скачивания",a.attachments){v.appearance(a.copy(attachments=it))}
  }
  SwitchLine(Icons.Outlined.DoneAll,"Быстрые действия","Отметка прочтения. Ответ доступен в полном режиме",a.actions){v.appearance(a.copy(actions=it))}
  SwitchLine(Icons.Outlined.Lock,"Скрывать на экране блокировки","Иначе видимость определяет Android",a.secret){v.appearance(a.copy(secret=it))}
 }
 OptionGroup("Группировка"){
  Picker("Объединять",a.grouping,Bundling.entries.toList(),{it.title}){v.appearance(a.copy(grouping=it))}
  Line(when(a.grouping){
   Bundling.DEFAULT->"Отдельная карточка для каждой переписки и обсуждения."
   Bundling.CHAT->"Обсуждения и основной чат под общим заголовком."
   Bundling.ACCOUNT->"Общая группа для активного аккаунта. При смене аккаунта уведомления очищаются."
   Bundling.SINGLE->"До восьми карточек. Android может объединить их автоматически."
  },M.padding(horizontal=16.dp,vertical=6.dp),13,sub,n=6)
 }
 OptionGroup("При открытом приложении"){
  SwitchLine(Icons.Outlined.Notifications,"Уведомления","Для других переписок",s.foreground){v.rules(s.copy(foreground=it))}
  if(s.foreground)SwitchLine(Icons.Outlined.Chat,"В текущем чате","Когда вы читаете переписку",s.current){v.rules(s.copy(current=it))}
 }
 OptionGroup("Категории Android"){
  RowItem(Icons.Outlined.NotificationsActive,"Сообщения","Звук, вибрация и баннеры"){ctx.openNotificationChannel(CHAT_CHANNEL)}
  RowItem(Icons.Outlined.NotificationsOff,"Без звука","Проверить настройки тихой категории"){ctx.openNotificationChannel(QUIET_CHANNEL)}
  RowItem(Icons.Outlined.Lock,"Заблокированный экран","Видимость и разрешения Android"){
   runCatching{ctx.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE,ctx.packageName))}.onFailure{ctx.openNotificationChannel(CHAT_CHANNEL)}
  }
 }
}
