package io.matterflow.mobile

import android.app.*
import android.content.*
import android.net.*
import android.os.IBinder
import android.os.PowerManager
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.collectLatest

// One authenticated socket for the selected account. No activity reference or second login.
class FlowApp:Application(){
 private val instance=lazy{Flow(this)}
 val flow by instance
 override fun onTrimMemory(level:Int){
  super.onTrimMemory(level)
  if(instance.isInitialized())flow.trimMemory(level>=40||level in 10..19)
 }
 override fun onCreate(){
  super.onCreate()
  createNoticeChannels()
  if(!Lab.testing){
   val changes=object:BroadcastReceiver(){
    override fun onReceive(context:Context,intent:Intent){
     if(intent.action==Intent.ACTION_APPLICATION_RESTRICTIONS_CHANGED&&instance.isInitialized())flow.refreshTrustPolicy()
    }
   }
   val filter=IntentFilter(Intent.ACTION_APPLICATION_RESTRICTIONS_CHANGED)
   if(android.os.Build.VERSION.SDK_INT>=33)registerReceiver(changes,filter,Context.RECEIVER_NOT_EXPORTED)
   else registerReceiver(changes,filter)
  }
  // Camera files belong to in-memory drafts only. Discard leftovers from a killed process.
  val startup=System.currentTimeMillis()
  kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO).launch{
   captureFolder().listFiles()?.filter{it.isFile&&it.lastModified()<startup}?.forEach{it.delete()}
  }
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
 private val wake=object:BroadcastReceiver(){
  override fun onReceive(context:Context,intent:Intent){
   if(intent.action==PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED&&!getSystemService(PowerManager::class.java).isDeviceIdleMode)
    flow.networkRestored()
  }
 }
 private fun notification(online:Boolean):Notification {
  val open=PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java)
   .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP),PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  return Notification.Builder(this,SERVICE_CHANNEL).setCategory(Notification.CATEGORY_SERVICE).setSmallIcon(R.drawable.notice)
   .setContentTitle("MatterFlow").setContentText(if(online)"Уведомления подключены" else "Восстанавливаем соединение…")
   .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
   .setVisibility(Notification.VISIBILITY_SECRET).setContentIntent(open).build()
 }
 override fun onBind(intent:Intent?):IBinder?=null
 override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int{
  createNoticeChannels()
  try{startForeground(6001,notification(false))}catch(_:RuntimeException){
   flow.serviceFailed();stopSelf();return START_NOT_STICKY
  }
  if(!flow.alerts||!canNotify()){stopSelf();return START_NOT_STICKY}
  if(intent==null||intent.action=="restore")flow.resumeService()
  flow.serviceAttached(true)
  if(observer==null){
   runCatching{network.registerDefaultNetworkCallback(callback)}
   runCatching{
    val filter=IntentFilter(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
    if(android.os.Build.VERSION.SDK_INT>=33)registerReceiver(wake,filter,RECEIVER_NOT_EXPORTED)
    else registerReceiver(wake,filter)
   }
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
  runCatching{unregisterReceiver(wake)}
  runCatching{network.unregisterNetworkCallback(callback)}
  flow.serviceAttached(false)
  super.onDestroy()
 }
}
