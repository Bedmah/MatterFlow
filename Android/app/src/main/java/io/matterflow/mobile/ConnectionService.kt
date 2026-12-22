package io.matterflow.mobile

import android.app.*
import android.content.*
import android.net.*
import android.os.IBinder
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.collectLatest

// One authenticated socket for the selected account. No activity reference or second login.
class FlowApp:Application(){
 val flow by lazy{Flow(this)}
 override fun onCreate(){
  super.onCreate()
  if(Lab.testing)Lab.start(this)
 }
}

fun Context.canNotify():Boolean{
 val manager=getSystemService(NotificationManager::class.java)
 return manager.areNotificationsEnabled() && manager.getNotificationChannel("chat")?.importance!=NotificationManager.IMPORTANCE_NONE
}

class ConnectionService:Service(){
 private val flow get()=(application as FlowApp).flow
 private val tasks=CoroutineScope(SupervisorJob()+Dispatchers.Main.immediate)
 private val nm by lazy{getSystemService(NotificationManager::class.java)}
 private val network by lazy{getSystemService(ConnectivityManager::class.java)}
 private var observer:Job?=null
 private val callback=object:ConnectivityManager.NetworkCallback(){
  private var last:Network?=null
  private var seen=false
  override fun onAvailable(current:Network){
   if(seen&&last!=current)tasks.launch{flow.networkRestored()}
   seen=true;last=current
  }
  override fun onLost(current:Network){if(last==current)last=null}
 }
 private fun notification(online:Boolean):Notification {
  val open=PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java)
   .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP),PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  return Notification.Builder(this,"connection").setSmallIcon(R.drawable.notice)
   .setContentTitle("MatterFlow").setContentText(if(online)"Уведомления подключены" else "Восстанавливаем соединение…")
   .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
   .setVisibility(Notification.VISIBILITY_SECRET).setContentIntent(open).build()
 }
 override fun onBind(intent:Intent?):IBinder?=null
 override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int{
  nm.createNotificationChannel(NotificationChannel("connection","Фоновая связь",NotificationManager.IMPORTANCE_LOW))
  try{startForeground(6001,notification(false))}catch(_:RuntimeException){
   flow.serviceFailed();stopSelf();return START_NOT_STICKY
  }
  if(!flow.alerts||!canNotify()){stopSelf();return START_NOT_STICKY}
  flow.serviceAttached(true)
  if(observer==null){
   runCatching{network.registerDefaultNetworkCallback(callback)}
   observer=tasks.launch{
    snapshotFlow{Triple(flow.alerts,flow.loading||flow.account!=null,flow.live)}.collectLatest{(allowed,ready,live)->
     if(!allowed||!ready||!canNotify())stopSelf()
     else nm.notify(6001,notification(live))
    }
   }
  }else nm.notify(6001,notification(flow.live))
  return START_STICKY
 }
 override fun onDestroy(){
  tasks.cancel()
  runCatching{network.unregisterNetworkCallback(callback)}
  flow.serviceAttached(false)
  super.onDestroy()
 }
}

