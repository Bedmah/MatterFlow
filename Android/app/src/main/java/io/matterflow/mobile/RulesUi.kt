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

import android.app.NotificationManager
import android.content.Intent
import android.provider.Settings
import android.os.PowerManager
import androidx.compose.ui.graphics.Color

@Composable internal fun RuleOption(v:Flow,key:String,title:String){
 var show by remember(key){mutableStateOf(false)}
 val s=v.smart
 val mode=s.notify[key]?:Delivery.DEFAULT
 RowItem(Icons.Outlined.Notifications,title,mode.title){show=!show}
 if(show)Delivery.entries.forEach{item->
  Row(M.fillMaxWidth().clickable{
   v.rules(s.copy(notify=if(item==Delivery.DEFAULT)s.notify-key else s.notify+(key to item)))
   show=false
  }.padding(horizontal=20.dp,vertical=10.dp),verticalAlignment=Alignment.CenterVertically){
   RadioButton(item==mode,null)
   Line(item.title,M.padding(start=12.dp),color=if(item==mode)accent else fg,n=2)
  }
 }
}
@Composable internal fun ChatRule(v:Flow,r:Room){
 val s=v.smart
 RuleOption(v,"chat."+r.id,"Уведомления на телефоне")
 val until=s.pauses[r.id]?:0
 var now by remember(until){mutableLongStateOf(System.currentTimeMillis())}
 LaunchedEffect(until){if(until>now){delay(until-now);now=System.currentTimeMillis()}}
 SwitchLine(Icons.Outlined.Bedtime,"Пауза на час",if(until>now)"До "+stamp(until,"HH:mm") else "Только для этой переписки",until>now){
  v.rules(s.copy(pauses=if(it)s.pauses+(r.id to System.currentTimeMillis()+3600000L) else s.pauses-r.id))
 }
 SwitchLine(Icons.Outlined.NotificationsActive,"Исключение из тишины","Даже во время общей паузы и по расписанию",r.id in s.bypass){
  v.rules(s.copy(bypass=if(it)s.bypass+r.id else s.bypass-r.id))
 }
 if(r.muted||r.push=="none")Line("В Mattermost чат заглушён. Местные правила не отменяют запрет.",M.padding(16.dp),13,sub,n=4)
}
@Composable internal fun NoticePage(v:Flow,title:String,body:@Composable ColumnScope.()->Unit){
 Column(M.fillMaxSize(),horizontalAlignment=Alignment.CenterHorizontally){
  Bar(title,v::back)
  Column(M.widthIn(max=640.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom=24.dp),content=body)
 }
}
@Composable internal fun RulesScreen(v:Flow)=NoticePage(v,"Правила уведомлений"){
 OptionGroup("На этом устройстве"){
  RuleOption(v,"dm","Личные сообщения")
  RuleOption(v,"groups","Группы")
  RuleOption(v,"channels","Каналы")
  RuleOption(v,"mention","Упоминания")
  RuleOption(v,"thread","Обсуждения")
  Line("Сначала действует правило чата, затем совместные ограничения папок, упоминания, обсуждения и тип чата. Ограничения сервера сохраняются.",M.padding(16.dp),13,sub,n=9)
 }
 RowItem(Icons.Outlined.Visibility,"Внешний вид уведомлений","Содержимое, группировка и категории Android"){v.page="appearance"}
}
@Composable private fun CheckLine(ok:Boolean,title:String,tip:String=""){
 Row(M.padding(horizontal=16.dp,vertical=7.dp),verticalAlignment=Alignment.CenterVertically){
  Box(M.size(8.dp).background(if(ok)Color(0xff32b78a) else Color(0xffe6a544),CircleShape))
  Column(M.padding(start=12.dp)){
   Line(title,n=3)
   if(!ok&&tip.isNotEmpty())Line(tip,size=13,color=sub,n=4)
  }
 }
}
@Composable internal fun Diagnostics(v:Flow)=NoticePage(v,"Диагностика"){
 val ctx=LocalContext.current
 val nm=ctx.getSystemService(NotificationManager::class.java)
 val pm=ctx.getSystemService(PowerManager::class.java)
 var now by remember{mutableLongStateOf(System.currentTimeMillis())}
 var result by remember{mutableStateOf("")}
 val allowed=nm.areNotificationsEnabled()
 val limited=ctx.getSystemService(android.app.ActivityManager::class.java).isBackgroundRestricted
 OptionGroup("Разрешения Android"){
  CheckLine(allowed,if(allowed)"Уведомления разрешены" else "Уведомления запрещены","Разрешите показ в настройках Android")
  for(id in listOf(CHAT_CHANNEL,QUIET_CHANNEL)){
   val on=(nm.getNotificationChannel(id)?.importance?:0)>0
   CheckLine(on,(if(id==CHAT_CHANNEL)"Сообщения" else "Без звука")+if(on)" · включены" else " · отключены")
  }
  TextButton({ctx.openNotificationChannel(CHAT_CHANNEL)}){Text("Настроить сообщения")}
 }
 OptionGroup("Фоновая работа"){
  CheckLine(v.alerts,if(v.alerts)"Фоновые уведомления включены" else "Уведомления в фоне выключены","Включите их в настройках MatterFlow")
  if(v.alerts)CheckLine(v.background,if(v.background)"Служба работает" else "Служба не запущена","Проверьте разрешения и ограничения Android")
  if(v.alerts){
   val scheduled=remember(now,v.background){NoticeBackup.scheduled(ctx)}
   CheckLine(scheduled,if(scheduled)"Резервная проверка включена" else "Резервная проверка недоступна","Проверьте разрешения и повторите проверку")
   Line("При перезагрузке телефона связь восстанавливается после разблокировки, если Android разрешает запуск.",M.padding(horizontal=16.dp,vertical=6.dp),13,sub,n=4)
  }
  Line(if(v.connectionHidden)"Уведомление о связи скрыто" else "Уведомление о связи включено",M.padding(16.dp),13,sub,n=2)
 }
 OptionGroup("Подключение MatterFlow"){
  val sync=if(v.syncAt>0)"Последняя сверка · "+stamp(v.syncAt,"dd.MM HH:mm:ss") else "Ожидаем первую сверку"
  Line(sync,M.padding(horizontal=16.dp,vertical=8.dp),14,sub,n=2)
  if(v.syncProblem)Line("Сверка отложена. Повторим при восстановлении связи.",M.padding(horizontal=16.dp),13,sub,n=3)
  CheckLine(v.live,if(v.live)"Есть связь с сервером" else "Нет постоянной связи","Проверьте сеть и доступность сервера")
 }
 OptionGroup("Энергосбережение"){
  CheckLine(!limited,if(limited)"Android ограничил работу в фоне" else "Нет запрета на работу в фоне")
  CheckLine(!pm.isPowerSaveMode,if(pm.isPowerSaveMode)"Включена экономия энергии" else "Обычный режим")
  val free=pm.isIgnoringBatteryOptimizations(ctx.packageName)
  CheckLine(free,if(free)"Без оптимизации батареи" else "Действует оптимизация батареи","При задержках проверьте настройки батареи")
  TextButton({runCatching{ctx.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,android.net.Uri.parse("package:"+ctx.packageName)))}}){Text("Настройки приложения")}
 }
 OptionGroup("Внутренние настройки"){
  val muted=v.quiet.muted()
  CheckLine(!muted,if(muted)"Действует тишина или пауза" else "Общей паузы нет")
  Line("Содержимое · "+if(v.limitedPreview)"скрыто сервером" else v.effectiveMode.label,M.padding(16.dp),14,sub,n=3)
 }
 OptionGroup("Последняя проверка · "+stamp(now,"HH:mm:ss")){
  TextButton({now=System.currentTimeMillis();result="";v.verifyConnection()}){Text("Проверить снова")}
  TextButton({now=System.currentTimeMillis();result=if(ctx.simpleNotice("Проверка уведомлений на этом устройстве",5))"Передано Android. Проверьте баннер или шторку." else "Не удалось передать. Проверьте разрешения Android."}){Text("Тестовое уведомление")}
  if(result.isNotEmpty())Line(result,M.padding(16.dp),14,sub,n=4)
 }
}
