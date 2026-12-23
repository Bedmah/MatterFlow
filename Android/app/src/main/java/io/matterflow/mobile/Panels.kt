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

@Composable fun Confirm(title:String,text:String,close:()->Unit,accept:()->Unit){
 AlertDialog(onDismissRequest=close,title={Text(title)},text={Text(text)},dismissButton={TextButton(close){Text("Отмена")}},confirmButton={TextButton(accept){Text("Подтвердить")}})
}
@Composable fun Section(title:String){Line(title,M.padding(start=16.dp,top=18.dp,bottom=5.dp),14,accent,true)}
@Composable fun Accounts(v:Flow,done:()->Unit){
 v.sessions.forEach{s->PersonRow(v,s.user,Uri.parse(s.base).host.orEmpty()){done();if(v.account!=s)v.select(s)}}
 RowItem(Icons.Outlined.Add,"Добавить аккаунт"){done();v.page="login"}
}
@Composable fun Choice(selected:Boolean,title:String,action:()->Unit){
 FilterChip(selected,action,{Text(title)},colors=FilterChipDefaults.filterChipColors(selectedContainerColor=colors.primaryContainer,selectedLabelColor=accent,labelColor=fg))
}
@Composable fun OptionGroup(title:String="",content:@Composable ColumnScope.()->Unit){
 if(title.isNotEmpty())Line(title,M.padding(start=22.dp,bottom=8.dp,top=16.dp),14,accent,true)
 Column(M.padding(horizontal=12.dp).fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(colors.surface),content=content)
}
@Composable fun SwitchLine(icon:ImageVector,name:String,detail:String,checked:Boolean,update:(Boolean)->Unit){
 Row(M.fillMaxWidth().clickable{update(!checked)}.padding(horizontal=16.dp,vertical=8.dp),verticalAlignment=Alignment.CenterVertically){
  Icon(icon,null,tint=accent,modifier=M.size(22.dp))
  Column(M.weight(1f).padding(horizontal=12.dp)){
   Line(name,size=16,n=4)
   if(detail.isNotEmpty())Line(detail,color=sub,size=13,n=9)
  }
  Switch(checked,null,colors=SwitchDefaults.colors(checkedTrackColor=blue,checkedThumbColor=Color.White,
    uncheckedTrackColor=colors.surfaceVariant,uncheckedThumbColor=sub,uncheckedBorderColor=Color.Transparent))
 }
}
@Composable fun AlertOffer(v:Flow){
 val permission=rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()){v.alerts(it)}
 AlertDialog(onDismissRequest=v::dismissAlerts,
  icon={Icon(Icons.Outlined.NotificationsActive,null,tint=accent)},
  title={Text("Уведомления в фоне")},
  text={Text("Чтобы получать сообщения при закрытом окне, MatterFlow будет поддерживать соединение. Служебное уведомление о связи можно скрыть в настройках Android. По умолчанию видны отправитель и текст. Это можно изменить в настройках.")},
  confirmButton={TextButton({
   v.dismissAlerts()
   if(android.os.Build.VERSION.SDK_INT>=33&&!v.allowed)permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
   else v.alerts(true)
  }){Text("Включить")}},
  dismissButton={TextButton(v::dismissAlerts){Text("Позже")}})
}
@Composable private fun RowScope.ProjectLink(icon:ImageVector?,label:String,detail:String,url:String,highlight:Boolean=false){
 val ctx=LocalContext.current
 val shape=RoundedCornerShape(14.dp)
 val gold=Color(0xFFFFBE30)
 val ink=if(fg.luminance()<.5f)Color(0xFF815000) else Color(0xFFFFCF5E)
 Row(M.weight(1f).clip(shape).background(if(highlight)lerp(colors.surface,gold,.14f)else colors.surfaceVariant)
  .then(if(highlight)M.border(1.dp,gold.copy(alpha=.65f),shape)else M)
  .clickable{browse(ctx,url)}.padding(horizontal=10.dp,vertical=9.dp),verticalAlignment=Alignment.CenterVertically){
  if(icon==null)Icon(painterResource(R.drawable.telegram_link),null,M.size(20.dp),tint=accent)
  else Icon(icon,null,M.size(20.dp),tint=if(highlight)ink else accent)
  Column(M.weight(1f).padding(start=8.dp)){
   Line(label,size=14,bold=true)
   Line(detail,size=12,color=if(highlight)ink else sub,bold=highlight,n=if(highlight)2 else 1)
  }
  if(LocalDensity.current.fontScale<=1.1f&&LocalConfiguration.current.screenWidthDp>=360)Icon(Icons.Outlined.NorthEast,null,M.size(14.dp),tint=sub)
 }
}
@Composable fun Settings(v:Flow){
 LaunchedEffect(v.appUpdates){v.appUpdates.onSettings()}
 val ctx=LocalContext.current
 var logout by remember{mutableStateOf(false)}
 var wallMenu by remember{mutableStateOf(false)}
 var noticeMenu by remember{mutableStateOf(false)}
 var statusMenu by remember{mutableStateOf(false)}
 var accounts by remember{mutableStateOf(false)}
 val permission=rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()){v.alerts(it)}
 Column(M.fillMaxSize().background(colors.background).verticalScroll(rememberScrollState()).padding(vertical=12.dp)){
  OptionGroup{
   val user=v.people[v.me]?:v.account?.user
   if(user!=null)Row(M.fillMaxWidth().clickable{accounts=true}.padding(16.dp),verticalAlignment=Alignment.CenterVertically){
    Avatar(v,user.id,user.name,52)
    Column(M.padding(horizontal=12.dp).weight(1f)){
     NameLine(v,user.name,user.id,18)
     Line("@"+user.login,size=14,color=accent)
     Line(Uri.parse(v.account?.base.orEmpty()).host.orEmpty(),size=13,color=sub)
    }
    Icon(Icons.Outlined.ExpandMore,"Аккаунты",tint=sub)
   }
   HorizontalDivider(M.padding(start=54.dp),color=colors.outline)
   RowItem(Icons.Outlined.AccountCircle,"Мой статус",v.presence[v.me]?.let(::status).orEmpty()){statusMenu=true}
   RowItem(Icons.Outlined.BookmarkBorder,"Сохранённые сообщения"){v.collection(true)}
   RowItem(Icons.Outlined.ScheduleSend,"Запланированные сообщения"){v.page="planned"}
   if(v.jiraHost.isNotBlank())RowItem(Icons.Outlined.Assignment,"Мои заявки Jira"){v.tickets()}
   if(v.express.isNotBlank())RowItem(Icons.Outlined.OpenInBrowser,"Открыть eXpress","В системном браузере"){browse(ctx,v.express)}
   RowItem(Icons.Outlined.Hub,"Подключения","Jira Data Center и eXpress"){v.page="connections"}
   HorizontalDivider(M.padding(horizontal=18.dp),color=colors.outline)
   BoxWithConstraints(M.fillMaxWidth().padding(10.dp)){
    val width=if(maxWidth.value<260f*LocalDensity.current.fontScale)maxWidth else (maxWidth-8.dp)/2
    FlowRow(M.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
     Row(M.width(width)){ProjectLink(null,"Telegram","@bebmah","https://t.me/bebmah")}
     val newer=v.appUpdates.available
     Row(M.width(width)){
      if(newer==null)ProjectLink(Icons.Outlined.Code,"GitHub","MatterFlow",PROJECT_URL)
      else ProjectLink(Icons.Outlined.SystemUpdate,"GitHub","Новая $newer",PROJECT_URL+"/releases",true)
     }
    }
   }
  }
  OptionGroup("Оформление"){
   BoxWithConstraints(M.padding(10.dp).fillMaxWidth().clip(round).background(colors.surfaceVariant).padding(4.dp)){
    val columns=when{maxWidth.value<155*LocalDensity.current.fontScale->1;maxWidth.value<320*LocalDensity.current.fontScale->2;else->4}
    Column{
     listOf("Система","Тёмная","Светлая","Графит").chunked(columns).forEachIndexed{row,options->
      Row(M.fillMaxWidth()){
       options.forEachIndexed{col,name->
        val i=row*columns+col;val selected=v.dark==i
        Box(M.weight(1f).clip(RoundedCornerShape(12.dp)).background(if(selected)colors.surface else Color.Transparent)
         .clickable{v.dark=i;v.prefs()}.heightIn(min=44.dp),contentAlignment=Alignment.Center){
         Line(name,size=14,bold=selected,color=if(selected)accent else sub)
        }
       }
      }
     }
    }
   }
   Box(M.padding(horizontal=12.dp).clip(round).fillMaxWidth().heightIn(min=112.dp)){
    Box(M.matchParentSize()){Backdrop(v)}
    Column(M.fillMaxWidth().padding(12.dp),verticalArrangement=Arrangement.spacedBy(4.dp)){
     Line("Как тебе новый цвет?",M.background(colors.secondaryContainer,RoundedCornerShape(14.dp,14.dp,14.dp,4.dp)).padding(horizontal=12.dp,vertical=6.dp),v.textSize,n=2)
     Row(M.align(Alignment.End).background(colors.tertiaryContainer,RoundedCornerShape(14.dp,14.dp,4.dp,14.dp)).padding(horizontal=12.dp,vertical=6.dp),verticalAlignment=Alignment.CenterVertically){
      Line("Оставим этот",size=v.textSize)
      Icon(Icons.Outlined.Check,null,M.padding(start=8.dp).size(16.dp),tint=accent)
     }
    }
   }
   Row(M.fillMaxWidth().padding(start=16.dp,end=16.dp,top=12.dp)){Line("Цвет акцента",M.weight(1f),15);Line(tones[v.selectedTone].name,color=accent,size=14)}
   TonePicker(v)
   HorizontalDivider(M.padding(horizontal=16.dp),color=colors.outline)
   Row(M.fillMaxWidth().padding(start=16.dp,end=16.dp,top=12.dp)){Line("Размер текста",M.weight(1f),15);Line(v.textSize.toString(),color=accent,size=14)}
   Slider(v.textSize.toFloat(),{v.textSize=it.toInt()},M.padding(horizontal=16.dp),valueRange=13f..22f,steps=8,onValueChangeFinished=v::prefs)
   val names=listOf("Связь","Коты","Природа","Космос","Техника","Рельеф","Без фона","Yadro")
   Row(M.fillMaxWidth().padding(horizontal=16.dp,vertical=6.dp)){
    Line("Фон переписки",M.weight(1f),15)
    Line(names.getOrNull(v.pattern).orEmpty(),color=accent,size=14)
   }
   FlowRow(M.padding(horizontal=16.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
    (listOf(0)+listOfNotNull(7.takeIf{v.hasLocalArt})+(1..6)).forEach{i->Choice(i==v.pattern,names[i]){v.pattern=i;v.prefs()}}
   }
   if(v.hasPattern){
    val style=v.wallStyle(fg.luminance()<.5)
    RowItem(Icons.Outlined.Tune,"Настроить узор","Заметность "+style.opacity+"%  ·  Размер "+style.scale+"%"){wallMenu=true}
   }
   SwitchLine(Icons.Outlined.Animation,"Анимации","",v.motion){v.motion=it;v.prefs()}
  }
  Spacer(M.height(12.dp))
  OptionGroup("Переписка"){
   SwitchLine(Icons.Outlined.Spellcheck,"Проверка орфографии","Русский и английский на устройстве. Коснитесь подчёркнутого слова для исправления.",v.checkWords,v::enableSpelling)
   SwitchLine(Icons.Outlined.QuestionAnswer,"Личные чаты без тредов","Показывать все ответы в основной переписке один на один",v.flatDM){v.setInline(it)}
  }
  OptionGroup("Уведомления"){
   SwitchLine(Icons.Outlined.Notifications,"Уведомления в фоне",when{
    !v.alerts->"Поддерживать связь при закрытом окне"
    !v.allowed->"Уведомления отключены в Android"
    !v.background->"Служба не запущена"
    !v.live->"Восстанавливаем соединение…"
    else->"На связи"
   },v.alerts){enable->
    if(enable&&android.os.Build.VERSION.SDK_INT>=33&&!v.allowed)permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
    else v.alerts(enable)
   }
   RowItem(Icons.Outlined.Visibility,"Содержимое уведомлений",if(v.limitedPreview)"Скрыто по настройкам сервера" else v.noticeMode.label){noticeMenu=true}
   if(v.alerts&&v.allowed){
    RowItem(Icons.Outlined.NotificationsActive,"Сообщения","Звук, вибрация и всплывающие уведомления в Android"){
     ctx.openNotificationChannel(CHAT_CHANNEL)
    }
    RowItem(if(v.connectionHidden)Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff,
     if(v.connectionHidden)"Показать уведомление о связи" else "Скрыть уведомление о связи",
     if(v.connectionHidden)"Включите «Фоновая связь» в Android" else "Отключите только «Фоновая связь». Уведомления чатов останутся включены."){
     ctx.openNotificationChannel(SERVICE_CHANNEL)
    }
   }
   if(!v.allowed)RowItem(Icons.Outlined.Settings,"Разрешить уведомления в Android","Проверьте разрешение и категорию «Сообщения»"){
    ctx.startActivity(Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,ctx.packageName))
   }
   if(v.alerts)RowItem(Icons.Outlined.BatteryStd,"Работа в фоне","Если уведомления задерживаются, проверьте ограничения батареи"){
    ctx.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,Uri.parse("package:"+ctx.packageName)))
   }
  }
  OptionGroup("Обновления"){
   val updates=v.appUpdates
   SwitchLine(Icons.Outlined.Update,"Автопроверка","Проверять версию на GitHub, когда приложение открыто",updates.automatic,updates::enable)
   HorizontalDivider(M.padding(horizontal=16.dp),color=colors.outline)
   Row(M.fillMaxWidth().clickable(enabled=!updates.checking){updates.checkNow()}.padding(horizontal=16.dp,vertical=12.dp),verticalAlignment=Alignment.CenterVertically){
    if(updates.checking)CircularProgressIndicator(M.size(22.dp),color=accent,strokeWidth=2.dp)
    else Icon(Icons.Outlined.Refresh,null,M.size(22.dp),tint=accent)
    Column(M.weight(1f).padding(start=12.dp)){
     Line("Проверить сейчас",size=16,color=accent,n=2)
     Line(updates.detail,size=13,color=sub,n=2)
     if(!updates.checking&&updates.checkedAt.isNotBlank())Line("Проверка · "+updates.checkedAt,size=12,color=sub)
    }
   }
  }
  Spacer(M.height(12.dp))
  OptionGroup{
   RowItem(Icons.Outlined.Logout,"Выйти из аккаунта",color=colors.error){logout=true}
  }
  Line("MatterFlow для Android · "+BuildConfig.VERSION_NAME,M.align(Alignment.CenterHorizontally).padding(16.dp),13,sub)
 }
 if(wallMenu&&v.hasPattern)WallpaperOptions(v){wallMenu=false}
 if(noticeMenu)ScrollingSheet({noticeMenu=false},colors.surface){
  Line("Содержимое уведомлений",M.padding(horizontal=20.dp,vertical=8.dp),18,bold=true,n=2)
  NoticeMode.entries.forEach{mode->
   val selected=v.noticeMode==mode
   Row(M.fillMaxWidth().clickable{v.configureNotices(mode);noticeMenu=false}.padding(horizontal=20.dp,vertical=13.dp),verticalAlignment=Alignment.CenterVertically){
    Line(mode.label,M.weight(1f),16,if(selected)accent else fg,selected,2)
    if(selected)Icon(Icons.Outlined.Check,"Выбрано",tint=accent)
   }
  }
  HorizontalDivider(color=colors.outline)
  Text(if(v.limitedPreview)"Сервер скрывает содержимое уведомлений." else "На экране блокировки действуют настройки конфиденциальности Android.",
   M.padding(horizontal=20.dp,vertical=14.dp),color=sub,fontSize=14.sp)
 }
 if(statusMenu)StatusMenu(v){statusMenu=false}
 if(accounts)ScrollingSheet({accounts=false},containerColor=colors.surface){Accounts(v){accounts=false}}
 if(logout)Confirm("Выйти из аккаунта?","Локальные данные этого аккаунта будут очищены.",{logout=false}){logout=false;v.logout()}
}
@Composable private fun WallpaperOptions(v:Flow,close:()->Unit){
 val light=fg.luminance()<.5
 var style by remember(v.pattern,light){mutableStateOf(v.wallStyle(light))}
 FlowSheet(close,colors.surface){
  Column(M.verticalScroll(rememberScrollState()).padding(horizontal=18.dp)){
   Row(verticalAlignment=Alignment.CenterVertically){
    Line("Узор переписки",M.weight(1f),18,bold=true,n=2)
    TextButton(onClick=close){Text("Готово")}
   }
   Box(M.fillMaxWidth().height(170.dp).clip(round)){
    Backdrop(v,style)
    Line("Так выглядит фон",M.align(Alignment.TopStart).padding(12.dp)
     .background(colors.secondaryContainer,RoundedCornerShape(14.dp,14.dp,14.dp,4.dp)).padding(horizontal=12.dp,vertical=7.dp),v.textSize)
    Line("Хорошо видно",M.align(Alignment.BottomEnd).padding(12.dp)
     .background(colors.tertiaryContainer,RoundedCornerShape(14.dp,14.dp,4.dp,14.dp)).padding(horizontal=12.dp,vertical=7.dp),v.textSize)
   }
   fun save()=v.setWallStyle(light,style)
   WallSlider("Заметность",style.opacity,0..35,{style=style.copy(opacity=it)},::save)
   WallSlider("Размер",style.scale,60..160,{style=style.copy(scale=it)},::save)
   TextButton(onClick={style=WallStyle(defaultOpacity(light),100);save()},modifier=M.align(Alignment.CenterHorizontally)){
    Text("Сбросить настройки узора")
   }
  }
 }
}
@Composable private fun WallSlider(label:String,value:Int,limits:IntRange,update:(Int)->Unit,save:()->Unit){
 Row(M.fillMaxWidth().padding(top=14.dp)){
  Line(label,M.weight(1f),15)
  Line("$value%",color=accent,size=15,bold=true)
 }
 Slider(value.toFloat(),{update(kotlin.math.round(it).toInt())},M.fillMaxWidth(),
  valueRange=limits.first.toFloat()..limits.last.toFloat(),onValueChangeFinished=save)
}
@Composable fun Services(v:Flow,section:String){
 var url by remember{mutableStateOf(v.jiraHost)};var token by remember{mutableStateOf("")};var ex by remember{mutableStateOf(v.express)}
 val ctx=LocalContext.current
 Column{
  Bar(when(section){"connections"->"Подключения";"jira"->"Мои заявки";else->v.issue?.s("key")?:"Заявка"},v::back)
  if(section=="connections")Column(M.verticalScroll(rememberScrollState()).padding(16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
   Line("Jira Data Center",bold=true);Line("Доступ только для чтения. Адрес и токен сохраняются зашифрованными.",color=sub,n=4)
   Field(url,"Сервер HTTPS"){url=it};Field(token,"Персональный токен Jira",true){token=it}
   Line("eXpress",bold=true);Field(ex,"Адрес веб-клиента HTTPS"){ex=it}
   Line("Веб-клиент откроется в браузере телефона.",color=sub,n=3)
   Primary("Сохранить"){runCatching{v.integrations(url,token,ex)}.onFailure{v.error="Проверьте адреса и токен Jira"}}
  }else if(section=="jira")LazyColumn{
   if(v.jiraLoading)item{LinearProgressIndicator(M.fillMaxWidth())}
   if(v.issues.isEmpty()&&!v.jiraLoading)item{Empty("Нет загруженных заявок")}
   if(v.truncated)item{RowItem(Icons.Outlined.OpenInBrowser,"Показаны первые 80 заявок","Открыть все в Jira"){browse(ctx,v.jiraHost+"/issues/?jql=assignee%3DcurrentUser%28%29")}}
   items(v.issues){j->val f=j.o("fields")
    Column(M.fillMaxWidth().clickable{v.ticket(j.s("key"))}.padding(16.dp)){
     Line(j.s("key")+" · "+f.o("status").s("name"),color=accent,bold=true)
     Line(f.s("summary"),n=3)
     Line(f.o("priority").s("name")+" · "+f.s("updated").take(10),size=13,color=sub)
    };HorizontalDivider(color=colors.outline)
   }
  }else v.issue?.let{issue->
   val f=issue.o("fields")
   Column(M.verticalScroll(rememberScrollState()).padding(16.dp),verticalArrangement=Arrangement.spacedBy(10.dp)){
    Line(f.s("summary"),size=19,bold=true,n=12)
    Line(f.o("status").s("name")+" · "+f.o("priority").s("name"),color=accent)
    Line(f.o("reporter").s("displayName"),color=sub)
    Text(f.s("description"),color=fg)
    TextButton({browse(ctx,v.jiraHost+"/browse/"+Uri.encode(issue.s("key")))}){Text("Открыть оригинал")}
    if(f.o("comment").optInt("total")>f.o("comment").a("comments").length())Text("Часть комментариев доступна в оригинале",color=sub)
    f.o("comment").a("comments").rows().forEach{c->HorizontalDivider(color=colors.outline);Line(c.o("author").s("displayName"),bold=true);Text(c.s("body"),color=fg)}
   }
  }
 }
}
@Composable fun ChannelInfo(v:Flow){
 val r=v.chat?.room?:return
 Column{Bar("О канале",v::back)
 LazyColumn{
  item{
   Column(M.padding(horizontal=16.dp),verticalArrangement=Arrangement.spacedBy(7.dp)){
    Line(v.title(r),size=20,bold=true,n=4)
    for((title,value)in listOf("Назначение" to r.purpose,"Заголовок" to r.header)){
     if(value.isNotBlank()){Line(title,size=13,color=sub);Rich(v,value)}
    }
   }
   if(r.kind in listOf("O","P"))RowItem(Icons.Outlined.PersonAdd,"Добавить людей"){v.page="invite"}
   RowItem(Icons.Outlined.PushPin,"Закреплённые сообщения"){v.collection(false)}
   HorizontalDivider(color=colors.outline)
  }
  if(v.admins.isNotEmpty()){
   item{Section("Администраторы")}
   items(v.members.filter{it.id in v.admins}){u->PersonRow(v,u){v.profile=u}}
  }
  item{Section("Участники"+if(v.memberCount>=0)" · "+v.memberCount else "")}
  items(v.members.filter{it.id !in v.admins}){u->PersonRow(v,u){v.profile=u}}
  if(v.moreMembers)item{RowItem(Icons.Outlined.ExpandMore,"Показать ещё"){v.info(v.members.size/100)}}
 }}
}
@Composable fun Invite(v:Flow,group:Boolean=false){
 var q by remember{mutableStateOf("")};val selected=remember{mutableStateListOf<Person>()}
 LaunchedEffect(q){v.search(q,!group,peopleOnly=true)}
 Column{
  Bar(if(group)"Групповой чат" else "Добавить людей",v::back);SearchBox(q,"Имя или логин"){q=it}
  if(v.searching)LinearProgressIndicator(M.fillMaxWidth())
  LazyColumn(M.weight(1f)){
   items((selected+v.results.users).distinctBy{it.id},key={it.id}){u->
    PersonRow(v,u,if(u in selected)"✓ Выбран" else "@"+u.login){if(u in selected)selected.remove(u)else selected.add(u)}
   }
  }
  Box(M.padding(12.dp)){
   if(group)Primary("Создать чат · "+selected.size+" из 7",selected.size in 2..7&&!v.busyAction){v.createGroup(selected.toList())}
   else Primary("Добавить · "+selected.size,selected.isNotEmpty()&&!v.searching){v.addPeople(selected.map{it.id})}
  }
 }
}
@Composable fun Find(v:Flow){
 var q by remember{mutableStateOf("")}
 LaunchedEffect(q){v.search(q,inside=v.chat?.room)}
 Column{Bar("Поиск в чате",v::back);SearchBox(q,"Текст сообщения"){q=it}
  if(v.searching)LinearProgressIndicator(M.fillMaxWidth())
  LazyColumn{items((v.results.posts+v.posts).filter{q.isNotBlank()&&it.ch==v.chat?.room?.id&&(it.text.contains(q,true)||it.event!=null&&it.eventLabel(v.people).contains(q,true))}.distinctBy{it.id}){p->PostRow(v,p)}}
 }
}

