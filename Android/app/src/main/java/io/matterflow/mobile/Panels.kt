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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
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
 v.sessions.forEach{s->PersonRow(v,s.user,Uri.parse(s.base).host.orEmpty(),s==v.account){done();if(v.account!=s)v.select(s)}}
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
 Row(M.fillMaxWidth().toggleable(value=checked,role=androidx.compose.ui.semantics.Role.Switch,onValueChange=update).padding(horizontal=16.dp,vertical=8.dp),verticalAlignment=Alignment.CenterVertically){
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
@Composable private fun UpdateOffer(v:Flow,version:String){
 val apk=v.appUpdates.apk
 val ctx=LocalContext.current
 val blocked=apk.access==InstallAccess.BLOCKED
 Column(M.fillMaxWidth().padding(16.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
  Line("MatterFlow "+BuildConfig.VERSION_NAME+" → "+version,size=17,bold=true,n=2)
  if(blocked)Line("Установка приложений ограничена настройками устройства.",color=sub,n=4)
  else when(apk.phase){
   ApkPhase.IDLE->Button({apk.download(version)},M.fillMaxWidth()){Text("Обновить в приложении")}
   ApkPhase.DOWNLOADING->{
    val pct=apk.progress
    if(pct<0)LinearProgressIndicator(M.fillMaxWidth())
    else LinearProgressIndicator(progress={pct/100f},modifier=M.fillMaxWidth())
    Row(verticalAlignment=Alignment.CenterVertically){
     Line(if(pct<0)"Загрузка APK…" else "Загрузка · $pct%",M.weight(1f),14,sub,n=2)
     TextButton({apk.cancel()}){Text("Отмена")}
    }
   }
   ApkPhase.CHECKING,ApkPhase.INSTALLING->{
    LinearProgressIndicator(M.fillMaxWidth())
    Line(if(apk.installing)"Ожидаем установщик Android…" else "Проверяем APK…",color=sub,n=2)
   }
   ApkPhase.READY,ApkPhase.CONFIRM->{
    if(apk.access==InstallAccess.ASK){
     Line("APK скачан. Разрешите MatterFlow запрашивать установку приложений в настройках Android, затем вернитесь сюда.",size=14,color=sub,n=8)
     Button({
      try{ctx.startActivity(Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,Uri.parse("package:"+ctx.packageName)))}
      catch(_:RuntimeException){v.error="Откройте настройки установки приложений в Android"}
     },M.fillMaxWidth()){Text("Открыть настройки Android")}
    }else{
     val reason=v.updateBlock()
     Line(reason?:"Версия и подпись проверены. Установку нужно подтвердить в Android.",size=14,color=sub,n=8)
     Button({apk.install(v,version)},M.fillMaxWidth(),enabled=reason==null){Text(if(apk.phase==ApkPhase.CONFIRM)"Продолжить" else "Установить обновление")}
    }
    if(!apk.installing)TextButton({apk.discard()}){Text("Удалить скачанный APK")}
   }
  }
  if(apk.problem.isNotEmpty())Line(apk.problem,size=14,color=colors.error,n=6)
  OutlinedButton({browse(ctx,PROJECT_URL+"/releases/tag/android-v"+version)},M.fillMaxWidth()){Text("Скачать с GitHub")}
 }
 HorizontalDivider(M.padding(horizontal=16.dp),color=colors.outline)
}
@Composable fun Settings(v:Flow){
 LaunchedEffect(v.appUpdates){v.appUpdates.onSettings()}
 val ctx=LocalContext.current
 var logout by remember{mutableStateOf(false)}
 var wallMenu by remember{mutableStateOf(false)}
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
   RowItem(Icons.Outlined.Tune,"Быстрая настройка"){v.guide=true}
   RowItem(Icons.Outlined.ManageAccounts,"Изменить профиль"){v.page="editProfile"}
   RowItem(Icons.Outlined.AccountCircle,"Мой статус",v.presence[v.me]?.let(::status).orEmpty()){statusMenu=true}
   RowItem(Icons.Outlined.BookmarkBorder,"Сохранённые сообщения"){v.collection(true)}
   RowItem(Icons.Outlined.Edit,"Черновики"){v.page="drafts"}
   RowItem(Icons.Outlined.ScheduleSend,"Запланированные сообщения"){v.page="planned"}
   if(!v.hideJira&&v.jiraHost.isNotBlank())RowItem(Icons.Outlined.Assignment,"Мои заявки Jira"){v.tickets()}
   v.webClients.forEach{site->
    RowItem(Icons.Outlined.OpenInBrowser,"Открыть eXpress",site.removePrefix("https://")){if(!secureTab(ctx,site))v.error="Не удалось открыть eXpress"}
   }
   RowItem(Icons.Outlined.Hub,"Подключения","Jira Data Center и eXpress"){v.page="connections"}
   HorizontalDivider(M.padding(horizontal=18.dp),color=colors.outline)
   BoxWithConstraints(M.fillMaxWidth().padding(10.dp)){
    val width=if(maxWidth.value<260f*LocalDensity.current.fontScale)maxWidth else (maxWidth-8.dp)/2
    FlowRow(M.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
     Row(M.width(width)){ProjectLink(null,"Telegram","@bebmah","https://t.me/bebmah")}
     val newer=v.appUpdates.available
     Row(M.width(width)){
      if(newer==null)ProjectLink(Icons.Outlined.Code,"GitHub","MatterFlow",PROJECT_URL)
      else ProjectLink(Icons.Outlined.SystemUpdate,"GitHub","Новая $newer",PROJECT_URL,true)
     }
    }
   }
  }
  OptionGroup("Обновления"){
   val updates=v.appUpdates
   updates.available?.let{UpdateOffer(v,it)}
   SwitchLine(Icons.Outlined.Update,"Автопроверка","Проверять версию на GitHub, когда приложение открыто",updates.automatic,updates::enable)
   if(updates.automatic)SwitchLine(Icons.Outlined.CloudDownload,"Автозагрузка по Wi-Fi","Только в безлимитной сети. Установку подтверждаете вы.",updates.apk.wifi,updates.apk::auto)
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
  ListSettings(v)
  OptionGroup("Папки и данные"){
   SwitchLine(Icons.Outlined.NetworkCell,"Медиа в платных сетях","Загружать превью фото и видео через мобильную сеть и лимитный Wi-Fi",v.mobileMedia,v::setMobileMediaPolicy)
   if(v.jiraHost.isNotBlank())SwitchLine(Icons.Outlined.Assignment,"Показывать Jira","Скрытие сохраняет подключение",!v.hideJira){v.jiraVisibility(!it)}
   SwitchLine(Icons.Outlined.Tune,"Настройка после обновления","Мастер всегда доступен в настройках",v.guideUpdates,v::guideOption)
   var kb by remember{mutableIntStateOf(v.cacheSize())}
   RowItem(Icons.Outlined.CleaningServices,"Очистить кэш","Изображения в памяти · "+bytes(kb*1024L)+" · также очистится кэш переписок"){
    v.trimMemory(true);kb=v.cacheSize();v.error="Кэш очищен. Черновики сохранены."
   }
  }
  OptionGroup("Имена сотрудников"){
   NameSettings(v)
   DirectoryNote()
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
   RowItem(Icons.Outlined.FolderOpen,"Управление папками"){v.page="manageFolders"}
   SwitchLine(Icons.Outlined.TextFields,"Заглавная буква","Предлагать заглавную букву после Enter и в начале предложения. Зависит от клавиатуры.",v.capitalizeMessages,v::setCapitalization)
   RowItem(Icons.Outlined.AddReaction,"Быстрые реакции"){v.page="quick"}
   if(v.checkWords)SwitchLine(Icons.Outlined.Code,"Игнорировать технические обозначения","Аббревиатуры и технические термины",v.technical,v::technicalOption)
   if(v.checkWords)RowItem(Icons.Outlined.MenuBook,"Личный словарь","Слов · "+v.personal.size){v.page="dictionary"}
   SwitchLine(Icons.Outlined.Spellcheck,"Проверка орфографии","Русский и английский на устройстве. Коснитесь подчёркнутого слова для исправления.",v.checkWords,v::enableSpelling)
   SwitchLine(Icons.Outlined.QuestionAnswer,"Личные чаты без тредов","Показывать все ответы в основной переписке один на один",v.flatDM){v.setInline(it)}
  }
  OptionGroup("Уведомления"){
   NoticeOptions(v)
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
   RowItem(Icons.Outlined.Visibility,"Внешний вид уведомлений",if(v.limitedPreview)"Содержимое скрыто сервером" else v.effectiveMode.label){v.page="appearance"}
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
  Spacer(M.height(12.dp))
  OptionGroup{
   RowItem(Icons.Outlined.Logout,"Выйти из аккаунта",color=colors.error){logout=true}
  }
  Line("MatterFlow для Android · "+BuildConfig.VERSION_NAME,M.align(Alignment.CenterHorizontally).padding(16.dp),13,sub)
 }
 if(wallMenu&&v.hasPattern)WallpaperOptions(v){wallMenu=false}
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
   ChannelLink(v,r){}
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
@Composable private fun NameSettings(v:Flow){
 val book=v.names
 val choice=book.choice
 var open by remember(v.account?.scope){mutableStateOf(false)}
 val modes=listOf("Как в Mattermost","Имя и фамилия","Никнейм или ФИО","Логин")
 RowItem(Icons.Outlined.Badge,"Отображение имён",if(book.locked)"Управляется сервером" else modes[choice.mode]){open=!open}
 AnimatedVisibility(open,
  enter=if(v.motion)expandVertically(tween(150))+fadeIn(tween(110))else EnterTransition.None,
  exit=if(v.motion)shrinkVertically(tween(130))+fadeOut(tween(90))else ExitTransition.None){
  Column(M.padding(bottom=10.dp)){
   if(book.locked){
    Text("Настройки сервера ещё загружаются или администратор зафиксировал формат имён.",M.padding(horizontal=16.dp),color=sub)
   }else{
    FlowRow(M.padding(horizontal=14.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
     modes.forEachIndexed{i,name->Choice(choice.mode==i,name){book.update(choice.copy(mode=i))}}
    }
    if(!book.policy.full||book.policy.mode==3){
     Text(if(!book.policy.full)"Сервер ограничил показ полных имён." else "Для перевода выберите «Имя и фамилия».",M.padding(16.dp),color=sub)
    }else{
     SwitchLine(Icons.Outlined.Translate,"Показывать русские ФИО кириллицей","На устройстве. Возможны ошибки, оригинал можно сверить в профиле.",choice.translate){book.update(choice.copy(translate=it))}
     if(choice.translate){
      SwitchLine(Icons.Outlined.Language,"Принудительная транслитерация","Включая незнакомые имена. Риск ошибок выше.",choice.force){book.update(choice.copy(force=it))}
      var sample by remember(v.account?.scope){mutableStateOf("")}
      val answer by produceState("",sample,choice.force){
       value=""
       if(sample.isNotBlank()){delay(150);value=book.preview(sample,choice.force)?:"Останется исходное написание"}
      }
      Column(M.padding(horizontal=16.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
       Field(sample,"Проверить написание"){sample=it.take(180)}
       if(answer.isNotEmpty())Text(answer,color=accent)
      }
     }
    }
   }
  }
 }
}

@Composable private fun DirectoryNote(){
 Row(M.fillMaxWidth().padding(horizontal=16.dp,vertical=12.dp),verticalAlignment=Alignment.CenterVertically){
  Icon(Icons.Outlined.Business,null,M.size(22.dp),tint=sub)
  Column(M.padding(start=12.dp)){Line("Active Directory",color=sub);Line("В разработке",size=13,color=sub)}
 }
}
@Composable internal fun SetupGuide(v:Flow){
 val book=v.names
 val canTranslate=!book.locked&&book.policy.full
 var compact by rememberSaveable{mutableStateOf(v.compactRows)}
 var avatars by rememberSaveable{mutableStateOf(v.showAvatars)}
 var motion by rememberSaveable{mutableStateOf(v.motion)}
 var mode by rememberSaveable{mutableIntStateOf(book.choice.mode)}
 var events by rememberSaveable{mutableIntStateOf(v.eventMode)}
 var badges by rememberSaveable{mutableStateOf(v.showBadges)}
 var counts by rememberSaveable{mutableStateOf(v.messageBadges)}
 var empty by rememberSaveable{mutableStateOf(v.hideEmpty)}
 var updates by rememberSaveable{mutableStateOf(v.guideUpdates)}
 var jira by rememberSaveable{mutableStateOf(!v.hideJira)}
 var step by rememberSaveable{mutableIntStateOf(0)}
 var translate by rememberSaveable{mutableStateOf(book.choice.cyrillic)}
 var force by rememberSaveable{mutableStateOf(book.choice.cyrillic&&book.choice.force)}
 var flat by rememberSaveable{mutableStateOf(v.flatDM)}
 var theme by rememberSaveable{mutableIntStateOf(v.dark)}
 var tone by rememberSaveable{mutableIntStateOf(v.selectedTone)}
 var spelling by rememberSaveable{mutableStateOf(v.checkWords)}
 var notify by rememberSaveable{mutableStateOf(v.alerts&&v.allowed)}
 var policy by rememberSaveable{mutableStateOf(v.noticeMode)}
 var waiting by rememberSaveable{mutableStateOf(false)}
 var openAfterGrant by rememberSaveable{mutableStateOf(false)}
 var visited by rememberSaveable{mutableStateOf(false)}
 var noticeError by rememberSaveable{mutableStateOf("")}
 val context=LocalContext.current
 fun openConnection(){
  noticeError=""
  try{
   context.createNoticeChannels()
   context.startActivity(context.channelSettingsIntent(SERVICE_CHANNEL))
   visited=true
  }catch(_:RuntimeException){
   noticeError="В настройках Android откройте уведомления MatterFlow и отключите только «Фоновая связь»."
  }
 }
 val permission=rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()){ok->
  waiting=false
  if(openAfterGrant){
   openAfterGrant=false
   v.checkPermission()
   if(ok&&v.allowed)openConnection()
   else{
    notify=false
    noticeError="Чтобы получать сообщения в фоне, разрешите уведомления MatterFlow и включите категорию «Сообщения» в Android."
   }
  }else{
   val enabled=ok&&context.canNotify()
   v.alerts(enabled)
   if(!enabled)v.error="Уведомления отключены. Разрешить их можно в настройках Android."
   v.dismissGuide()
  }
 }
 fun finish(){
  if(waiting)return
  if(canTranslate){
   val choice=book.choice.copy(mode=mode,translate=translate&&mode!=3,force=force&&translate&&mode!=3)
   if(choice!=book.choice)book.update(choice)
  }
  v.dark=theme;v.motion=motion;v.chooseTone(tone)
  v.setListOption("compact",compact);v.setListOption("avatars",avatars);v.setListOption("empty",empty)
  v.events(events);v.badgeStyle(badges,counts);v.guideOption(updates);v.jiraVisibility(!jira)
  if(spelling!=v.checkWords)v.enableSpelling(spelling)
  if(flat!=v.flatDM)v.setInline(flat)
  if(!v.limitedPreview&&policy!=v.noticeMode)v.configureNotices(policy)
  if(notify&&!v.allowed&&android.os.Build.VERSION.SDK_INT>=33){
   waiting=true;permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
  }else{
   if(notify!=(v.alerts&&v.allowed))v.alerts(notify)
   v.dismissGuide()
  }
 }
 val light=if(theme==0)isSystemInDarkTheme().not() else theme==2
 val scheme=remember(light,theme,tone){flowColors(light,tone,theme==GRAPHITE)}
 val short=LocalConfiguration.current.screenHeightDp<420
 val titles=listOf("Внешний вид","Переписка","Удобства","Папки и уведомления")
 androidx.compose.ui.window.Dialog({if(!waiting)v.dismissGuide()},properties=androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth=false,dismissOnClickOutside=false)){
  MaterialTheme(colorScheme=scheme){
   Box(M.fillMaxSize().safeDrawingPadding().padding(horizontal=14.dp,vertical=if(short)0.dp else 10.dp),contentAlignment=Alignment.Center){
    Column(M.widthIn(max=480.dp).fillMaxWidth().fillMaxHeight(if(short)1f else .95f).clip(RoundedCornerShape(if(short)14.dp else 26.dp)).background(colors.surface)){
     Row(M.fillMaxWidth().padding(start=18.dp,top=6.dp,end=6.dp),verticalAlignment=Alignment.CenterVertically){
      Icon(painterResource(R.drawable.mark),null,M.size(27.dp),tint=Color.Unspecified)
      Line(if(short)"${step+1}/4 · "+titles[step] else "MatterFlow · "+BuildConfig.VERSION_NAME,M.weight(1f).padding(start=9.dp),15,fg,true)
      Ico(Icons.Outlined.Close,"Пропустить"){if(!waiting)v.dismissGuide()}
     }
     Row(M.padding(horizontal=18.dp,vertical=4.dp),horizontalArrangement=Arrangement.spacedBy(5.dp)){
      repeat(4){i->
       val fill by animateColorAsState(if(i<=step)accent else colors.outline.copy(.45f),if(v.motion)tween(150)else snap(),label="step")
       Box(M.weight(1f).height(4.dp).background(fill,CircleShape))
      }
     }
     Column(M.weight(1f).fillMaxWidth().verticalScroll(key(step){rememberScrollState()})){
      if(!short)Line("Шаг "+(step+1)+" из 4",M.padding(start=18.dp,top=12.dp),13,accent,true)
      if(!short)Text(titles[step],M.padding(start=18.dp,end=14.dp,top=3.dp,bottom=12.dp),fontSize=23.sp,fontWeight=FontWeight.Bold,color=fg)
      when(step){
       0->{
        FlowRow(M.padding(horizontal=16.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
         listOf("Система","Тёмная","Светлая","Графит").forEachIndexed{i,t->Choice(theme==i,t){if(theme!=i){theme=i;tone=v.toneFor(i)}}}
        }
        TonePicker(v,tone){tone=it}
        SwitchLine(Icons.Outlined.ViewList,"Компактные строки","Меньше отступы в списке чатов",compact){compact=it}
        SwitchLine(Icons.Outlined.AccountCircle,"Аватары","Показывать рядом с чатами",avatars){avatars=it}
        SwitchLine(Icons.Outlined.MotionPhotosOn,"Анимации","Плавные переходы",motion){motion=it}
       }
       1->{
        SwitchLine(Icons.Outlined.Forum,"Личные чаты без тредов","Показывать ответы в основной переписке один на один",flat){flat=it}
        Section("Служебные сообщения")
        listOf("Показывать все","Скрыть вход и выход","Скрыть простые события").forEachIndexed{i,t->
         RowItem(if(events==i)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,t){events=i}
        }
       }
       2->{
        if(!book.locked){
         Section("Отображение имён")
         FlowRow(M.padding(horizontal=12.dp)){
          listOf("Как в Mattermost","Имя и фамилия","Никнейм или ФИО","Логин").forEachIndexed{i,t->Choice(mode==i,t){mode=i}}
         }
        }
        if(canTranslate&&mode!=3){
         SwitchLine(Icons.Outlined.Translate,"Имена кириллицей",if(translate)"Анна Соколова" else "Anna Sokolova",translate){translate=it;if(!it)force=false}
         SwitchLine(Icons.Outlined.Language,"Принудительный перевод","Включая незнакомые имена. Возможны ошибки.",force){force=it;if(it)translate=true}
        }else Line("Формат имени зависит от настроек сервера и выбранного режима",M.padding(16.dp),14,sub,n=4)
        SwitchLine(Icons.Outlined.Spellcheck,"Проверка орфографии","Русский и английский без автозамены",spelling){spelling=it}
        SwitchLine(Icons.Outlined.Assignment,"Показывать Jira","Подключить можно в настройках",jira){jira=it}
        DirectoryNote()
       }
       else->{
        SwitchLine(Icons.Outlined.Folder,"Скрывать пустые папки","Только на этом устройстве",empty){empty=it}
        SwitchLine(Icons.Outlined.MarkEmailUnread,"Счётчики папок","Показывать непрочитанные",badges){badges=it}
        if(badges)SwitchLine(Icons.Outlined.Numbers,"Считать сообщения","Если отключить, считаются чаты",counts){counts=it}
        SwitchLine(Icons.Outlined.Tune,"Показывать мастер после обновлений","Можно открыть вручную в настройках",updates){updates=it}
        SwitchLine(Icons.Outlined.NotificationsActive,"Уведомления в фоне","Получать сообщения, когда приложение свёрнуто.",notify){
         notify=it;noticeError=""
        }
        if(noticeError.isNotEmpty())Text(noticeError,M.padding(horizontal=16.dp,vertical=6.dp),color=colors.error,fontSize=13.sp)
        if(notify){
         val hidden=v.connectionHidden
         val blocked=visited&&!v.allowed
         val hint=when{
          blocked->"В Android отключены уведомления чатов. Включите «Сообщения» и разрешите уведомления MatterFlow."
          hidden->"Служебное уведомление скрыто. Сообщения чатов останутся включены."
          visited->"Уведомление пока видно. Отключите только «Фоновая связь» в Android."
          else->"В Android отключите только «Фоновая связь». Уведомления чатов останутся включены."
         }
         Box(M.padding(horizontal=14.dp,vertical=4.dp).clip(round).background(colors.background)){
          RowItem(if(hidden)Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff,
           if(hidden)"Показать уведомление о связи" else "Скрыть уведомление о связи",hint,accent){
           if(!waiting){
            if(!v.allowed&&android.os.Build.VERSION.SDK_INT>=33){
             openAfterGrant=true;waiting=true
             permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
            }else openConnection()
           }
          }
         }
         HorizontalDivider(M.padding(horizontal=16.dp,vertical=8.dp),color=colors.outline)
         if(v.limitedPreview)Text("Сервер скрывает текст уведомлений.",M.padding(horizontal=16.dp),color=sub)
         else for(mode in NoticeMode.entries.filterNot{it==NoticeMode.INHERIT})RowItem(if(policy==mode)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,mode.label,color=if(policy==mode)accent else fg){policy=mode}
        }
       }
      }
      Text("Изменить выбор можно в настройках.",M.padding(horizontal=18.dp,vertical=8.dp),color=sub,fontSize=13.sp)
     }
     Row(M.fillMaxWidth().padding(horizontal=16.dp,vertical=if(short)0.dp else 12.dp),verticalAlignment=Alignment.CenterVertically){
      TextButton({if(step>0)step-- else v.dismissGuide()},enabled=!waiting){Text(if(step==0)"Пропустить" else "Назад")}
      Spacer(M.weight(1f))
      Button(onClick={if(step<3)step++ else finish()},enabled=!waiting,colors=ButtonDefaults.buttonColors(containerColor=blue,contentColor=Color.White)){Text(if(step==3)"Готово" else "Далее")}
     }
    }
   }
  }
 }
}
