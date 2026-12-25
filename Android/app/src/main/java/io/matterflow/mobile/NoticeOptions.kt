package io.matterflow.mobile

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.*
import android.os.PowerManager
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import java.time.LocalTime
import java.time.format.DateTimeFormatter

internal fun quietMinute(start:Int,end:Int,minute:Int)=when{
 start==end->false
 start<end->minute in start until end
 else->minute>=start||minute<end
}
internal class QuietSettings(private val prefs:SharedPreferences,private val prefix:String=""){
 var until by mutableLongStateOf(prefs.getLong(prefix+"pause",prefs.getLong("pause",0)));private set
 var enabled by mutableStateOf(prefs.getBoolean(prefix+"quiet",prefs.getBoolean("quiet",false)));private set
 var start by mutableIntStateOf(prefs.getInt(prefix+"quiet.start",prefs.getInt("quiet.start",1320)));private set
 var end by mutableIntStateOf(prefs.getInt(prefix+"quiet.end",prefs.getInt("quiet.end",480)));private set
 fun pause(minutes:Int){
  until=if(minutes==0)0 else System.currentTimeMillis()+minutes*60000L
  prefs.edit().putLong(prefix+"pause",until).apply()
 }
 fun update(on:Boolean,from:Int=start,to:Int=end){
  enabled=on;start=from;end=to
  prefs.edit().putBoolean(prefix+"quiet",on).putInt(prefix+"quiet.start",start).putInt(prefix+"quiet.end",end).apply()
 }
 fun muted()=until>System.currentTimeMillis()||enabled&&quietMinute(start,end,LocalTime.now().toSecondOfDay()/60)
}
internal fun Context.simpleNotice(text:String,id:Int):Boolean{
 if(!canNotify())return false
 val open=PendingIntent.getActivity(this,id,Intent(this,MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP),PendingIntent.FLAG_IMMUTABLE)
 val n=Notification.Builder(this,CHAT_CHANNEL).setContentTitle("MatterFlow").setContentText(text)
  .setContentIntent(open).setSmallIcon(R.drawable.notice).setVisibility(Notification.VISIBILITY_PRIVATE)
  .setTimeoutAfter(if(id==5)30000L else 1800000L).setAutoCancel(true).setOnlyAlertOnce(true).build()
 return runCatching{getSystemService(NotificationManager::class.java).notify(id,n)}.isSuccess
}
class NoticeAction:BroadcastReceiver(){
 override fun onReceive(context:Context,intent:Intent){
  val flow=(context.applicationContext as FlowApp).flow
  val result=goAsync()
  CoroutineScope(Dispatchers.Main.immediate).launch{try{flow.notificationAction(intent)}finally{result.finish()}}
 }
}
@Composable internal fun NoticeOptions(v:Flow){
 val ctx=androidx.compose.ui.platform.LocalContext.current
 val q=v.quiet
 var pause by remember{mutableStateOf(false)}
 var now by remember{mutableLongStateOf(System.currentTimeMillis())}
 LaunchedEffect(q.until){now=System.currentTimeMillis();if(q.until>now){delay(q.until-now);now=System.currentTimeMillis()}}
 fun clock(n:Int)=LocalTime.of(n/60,n%60).format(DateTimeFormatter.ofPattern("HH:mm"))
 fun choose(first:Boolean){
  val n=if(first)q.start else q.end
  android.app.TimePickerDialog(ctx,{_,h,m->
   val next=h*60+m
   if(next==(if(first)q.end else q.start))v.error="Начало и конец должны отличаться"
   else if(first)q.update(true,from=next)else q.update(true,to=next)
  },n/60,n%60,true).show()
 }
 RowItem(Icons.Outlined.NotificationsOff,"Пауза уведомлений",if(q.until>now)"До "+stamp(q.until,"dd.MM HH:mm") else "Без паузы"){pause=!pause}
 if(pause)FlowRow(M.padding(horizontal=12.dp)){
  for((n,title) in listOf(15 to "15 мин",60 to "1 ч",240 to "4 ч",480 to "8 ч",0 to "Снять"))Choice(false,title){v.pauseAlerts(n);pause=false}
 }
 SwitchLine(Icons.Outlined.Bedtime,"Тишина по расписанию","Без уведомлений в эти часы по времени телефона",q.enabled){q.update(it)}
 if(q.enabled)Row(M.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceEvenly){
  TextButton({choose(true)}){Text("С "+clock(q.start))}
  TextButton({choose(false)}){Text("До "+clock(q.end))}
 }
 RowItem(Icons.Outlined.Tune,"Правила уведомлений","Чаты, обсуждения и категории Android"){v.page="rules"}
 RowItem(Icons.Outlined.Notifications,"Диагностика уведомлений","Разрешения, связь и проверка"){v.page="diagnostics"}
 RowItem(Icons.Outlined.Badge,"Значок на иконке","Настройки канала Android. Число или точка зависит от лаунчера"){ctx.openNotificationChannel(CHAT_CHANNEL)}
 HorizontalDivider(color=colors.outline)
}
