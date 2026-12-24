package io.matterflow.mobile

import android.app.Application
import android.app.PendingIntent
import android.content.*
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.UserManager
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import java.io.File
import java.io.IOException

internal enum class InstallAccess{BLOCKED,ASK,ALLOWED}
internal fun Context.installAccess():InstallAccess{
 val users=getSystemService(UserManager::class.java)
 if(users.hasUserRestriction(UserManager.DISALLOW_INSTALL_APPS)||
    users.hasUserRestriction(UserManager.DISALLOW_INSTALL_UNKNOWN_SOURCES)||
    Build.VERSION.SDK_INT>=29&&users.hasUserRestriction(UserManager.DISALLOW_INSTALL_UNKNOWN_SOURCES_GLOBALLY))
  return InstallAccess.BLOCKED
 return try{if(packageManager.canRequestPackageInstalls())InstallAccess.ALLOWED else InstallAccess.ASK}
 catch(_:SecurityException){InstallAccess.BLOCKED}
}

internal enum class ApkPhase{IDLE,DOWNLOADING,CHECKING,READY,INSTALLING,CONFIRM}
internal class AndroidUpgrade(private val app:Application,private val prefs:SharedPreferences,private val scope:CoroutineScope){
 private val installer get()=app.packageManager.packageInstaller
 private val folder get()=File(app.cacheDir,"android-updates")
 private fun file(v:String)=File(folder,"MatterFlow-$v.apk")
 private val worker=Dispatchers.IO.limitedParallelism(1)
 private var initialized=false
 private var target:String?=null
 private var job:Job?=null
 private var fetch:ApkFetch?=null
 private var activeHost:MainActivity?=null
 private var confirmation:Intent?=null
 private var attempt=""
 private var session=-1
 private var generation=0L
 private var deferred=false
 private var autoRunning=false
 var phase by mutableStateOf(ApkPhase.IDLE)
  private set
 var progress by mutableIntStateOf(-1)
  private set
 var problem by mutableStateOf("")
  private set
 var access by mutableStateOf(InstallAccess.ASK)
  private set
 var wifi by mutableStateOf(prefs.getBoolean("updates.wifi",false))
  private set
 val installing get()=phase==ApkPhase.INSTALLING||phase==ApkPhase.CONFIRM

 fun resumed(host:MainActivity){
  activeHost=host
  access=app.installAccess()
 }
 fun paused(host:MainActivity){if(activeHost===host)activeHost=null}

 fun select(version:String?){
  if(installing||initialized&&target==version)return
  initialized=true
  cancel()
  target=version
  attempt=""
  val token=generation
  phase=if(version==null)ApkPhase.IDLE else ApkPhase.CHECKING
  job=scope.launch{
   val ready=withContext(worker){
    val keep=version?.let{file(it)}
    folder.listFiles()?.filter{it.isFile&&it!=keep}?.forEach{it.delete()}
    if(keep!=null&&keep.isFile){
     try{app.checkUpdateFile(keep,version);true}catch(_:Exception){keep.delete();false}
    }else false
   }
   if(token==generation){
    phase=if(ready)ApkPhase.READY else ApkPhase.IDLE
    if(deferred){deferred=false;offerAutomatic()}
   }
  }
 }
 fun auto(on:Boolean){
  wifi=on;prefs.edit().putBoolean("updates.wifi",on).apply()
  if(on){attempt="";offerAutomatic()}else if(autoRunning)cancel()
 }
 fun offerAutomatic(){
  val version=target?:return
  if(!wifi||attempt==version||Lab.testing||app.installAccess()==InstallAccess.BLOCKED)return
  if(phase==ApkPhase.CHECKING){deferred=true;return}
  if(phase==ApkPhase.IDLE&&app.updateWifi())download(version,true)
 }
 fun cancel(){
  if(installing)return
  generation++
  job?.cancel();job=null
  fetch?.let{scope.launch(Dispatchers.IO){it.cancel()}};fetch=null
  deferred=false;autoRunning=false
  phase=ApkPhase.IDLE;problem="";progress=-1
 }
 fun discard(){
  if(installing)return
  val old=target?:return
  cancel()
  attempt=old
  scope.launch(worker){file(old).delete()}
 }
 fun download(version:String,automatic:Boolean=false){
  if(version!=target||phase!=ApkPhase.IDLE||!newerVersion(version,BuildConfig.VERSION_NAME))return
  if(app.installAccess()==InstallAccess.BLOCKED){access=InstallAccess.BLOCKED;return}
  val token=++generation
  val loader=ApkFetch()
  attempt=version;autoRunning=automatic;fetch=loader
  phase=ApkPhase.DOWNLOADING;problem="";progress=-1
  job=scope.launch{
   try{
    withContext(worker){
     if(!folder.isDirectory&&!folder.mkdirs())throw IOException()
     val partial=File.createTempFile("update-",".part",folder)
     try{
      loader.download(version,partial,{!automatic||app.updateWifi()}){pct->
       scope.launch{if(token==generation&&phase==ApkPhase.DOWNLOADING)progress=pct}
      }
      withContext(Dispatchers.Main){if(token==generation)phase=ApkPhase.CHECKING}
      app.checkUpdateFile(partial,version)
      ensureActive()
      if(!partial.renameTo(file(version)))throw IOException()
     }finally{partial.delete()}
    }
    if(token==generation)phase=ApkPhase.READY
   }catch(e:CancellationException){throw e}
   catch(e:Exception){
    if(token==generation){
     phase=ApkPhase.IDLE
     problem=(e as? UpgradeProblem)?.hint?:"Не удалось скачать обновление. Проверьте сеть и свободное место."
    }
   }finally{if(token==generation){fetch=null;autoRunning=false}}
  }
 }

 private fun abandon(id:Int){if(id>=0)scope.launch(worker){runCatching{installer.abandonSession(id)}}}
 private fun finish(message:String,remove:Boolean=false){
  val old=session
  session=-1;confirmation=null
  problem=message
  if(remove)target?.let{scope.launch(worker){file(it).delete()}}
  phase=if(remove)ApkPhase.IDLE else ApkPhase.READY
  if(message.isNotEmpty())abandon(old)
 }
 private fun showConfirmation(){
  val host=activeHost?:return
  val intent=confirmation?:return
  val blocked=host.updateBlock()
  if(blocked!=null){problem=blocked;return}
  try{
   problem=""
   host.startActivity(intent)
   phase=ApkPhase.INSTALLING;confirmation=null
  }catch(_:RuntimeException){finish("Не удалось открыть установщик Android.")}
 }
 fun install(v:Flow,version:String){
  if(version!=target||version!=v.appUpdates.available)return
  if(phase==ApkPhase.CONFIRM){showConfirmation();return}
  if(phase!=ApkPhase.READY||activeHost==null)return
  access=app.installAccess()
  if(access!=InstallAccess.ALLOWED)return
  v.updateBlock()?.let{problem=it;return}
  phase=ApkPhase.INSTALLING;problem=""
  scope.launch{
   try{
    v.prepareUpdate()
    val staged=file(version)
    val pi=installer
    withContext(worker){
     app.checkUpdateFile(staged,version)
     val params=PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply{
      setAppPackageName(app.packageName)
      setSize(staged.length())
      if(Build.VERSION.SDK_INT>=31)setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
     }
     val id=pi.createSession(params)
     try{
      pi.openSession(id).use{opened->
       opened.openWrite("base.apk",0,staged.length()).use{sink->
        staged.inputStream().use{input->if(input.copyTo(sink)!=staged.length())throw IOException()}
        opened.fsync(sink)
       }
       withContext(Dispatchers.Main){
        if(activeHost==null||version!=v.appUpdates.available)throw UpgradeProblem("Вернитесь в MatterFlow и повторите установку.")
        v.updateBlock()?.let{throw UpgradeProblem(it)}
        session=id
       }
       val callback=Intent(app,UpdateReceiver::class.java).setAction(app.packageName+".install."+id)
       val flags=PendingIntent.FLAG_UPDATE_CURRENT or (if(Build.VERSION.SDK_INT>=31)PendingIntent.FLAG_MUTABLE else 0)
       opened.commit(PendingIntent.getBroadcast(app,id,callback,flags).intentSender)
      }
     }catch(e:Exception){runCatching{pi.abandonSession(id)};throw e}
    }
   }catch(e:Exception){
    val message=(e as? UpgradeProblem)?.hint?:"Установка недоступна. Проверьте разрешение и свободное место."
    finish(message,e is UpgradeProblem&&e.invalid)
   }
  }
 }
 @Suppress("DEPRECATION")
 fun status(result:Intent){
  if(session<0||result.action!=app.packageName+".install."+session||
   result.getIntExtra(PackageInstaller.EXTRA_SESSION_ID,-1)!=session)return
  when(result.getIntExtra(PackageInstaller.EXTRA_STATUS,PackageInstaller.STATUS_FAILURE)){
   PackageInstaller.STATUS_PENDING_USER_ACTION->{
    confirmation=result.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
    if(confirmation==null){finish("Android не предоставил окно подтверждения.");return}
    phase=ApkPhase.CONFIRM
    showConfirmation()
   }
   PackageInstaller.STATUS_SUCCESS->finish("",true)
   PackageInstaller.STATUS_FAILURE_ABORTED->finish("Установка отменена. Можно повторить.")
   PackageInstaller.STATUS_FAILURE_BLOCKED->finish("Установка заблокирована настройками Android.")
   PackageInstaller.STATUS_FAILURE_STORAGE->finish("Освободите место для установки.")
   PackageInstaller.STATUS_FAILURE_INVALID,PackageInstaller.STATUS_FAILURE_CONFLICT->
    finish("Android отклонил APK. Проверьте версию и подпись.",true)
   else->finish("Android не смог установить обновление.")
  }
 }
}

// Explicit, non-exported target for PackageInstaller. Ignore unrelated or obsolete sessions.
class UpdateReceiver:BroadcastReceiver(){
 override fun onReceive(context:Context,intent:Intent){
  (context.applicationContext as FlowApp).flow.appUpdates.apk.status(intent)
 }
}
