package io.matterflow.mobile

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import kotlinx.coroutines.*

// Android chooses the execution window. No exact alarms, wake locks, Google SDK or
// network outside the selected account. This is a fallback, not a second socket.
internal object NoticeBackup {
 const val ID=6084
 private const val PERIOD=15*60*1000L
 fun enabled(ctx:Context)=ctx.getSharedPreferences("options",0).getBoolean("alerts",false)&&ctx.canNotify()
 fun scheduled(ctx:Context)=runCatching{ctx.getSystemService(JobScheduler::class.java).getPendingJob(ID)!=null}.getOrDefault(false)
 fun configure(ctx:Context,on:Boolean){
  runCatching{
   val scheduler=ctx.getSystemService(JobScheduler::class.java)
   val existing=scheduler.getPendingJob(ID)
   if(!on){if(existing!=null)scheduler.cancel(ID)}
   else if(existing==null){
    scheduler.schedule(JobInfo.Builder(ID,ComponentName(ctx,NoticeCheckService::class.java))
      .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPeriodic(PERIOD).setPersisted(true).build())
   }
  }
 }
}
class NoticeBoot:BroadcastReceiver(){
 override fun onReceive(context:Context,intent:Intent){
  if(intent.action!=Intent.ACTION_BOOT_COMPLETED&&intent.action!=Intent.ACTION_MY_PACKAGE_REPLACED)return
  if(!NoticeBackup.enabled(context))return
  NoticeBackup.configure(context,true)
  runCatching{context.startForegroundService(Intent(context,ConnectionService::class.java).setAction("restore"))}
 }
}
class NoticeCheckService:JobService(){
 private var check:Job?=null
 override fun onStartJob(params:JobParameters):Boolean{
  if(!NoticeBackup.enabled(this)){NoticeBackup.configure(this,false);return false}
  check=CoroutineScope(Dispatchers.Main).launch{
   try{withTimeoutOrNull(55000){(application as FlowApp).flow.backupCheck()}}
   finally{if(isActive)jobFinished(params,false)}
  }
  return true
 }
 override fun onStopJob(params:JobParameters):Boolean{check?.cancel();check=null;return false}
 override fun onDestroy(){check?.cancel();super.onDestroy()}
}
