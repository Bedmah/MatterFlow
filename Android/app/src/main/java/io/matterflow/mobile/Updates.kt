package io.matterflow.mobile

import android.content.SharedPreferences
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import okhttp3.*
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume

internal const val PROJECT_URL="https://github.com/Bedmah/MatterFlow"
internal const val VERSION_URL="https://raw.githubusercontent.com/Bedmah/MatterFlow/main/versionall.txt"
private const val LIMIT=4096
internal const val CONTENTS_URL="https://api.github.com/repos/Bedmah/MatterFlow/contents/versionall.txt?ref=main"
private const val MINUTE=60000L
private val entry=Regex("""([A-Za-z][A-Za-z0-9_]*)\s*-\s*"([0-9]+\.[0-9]+\.[0-9]+)"""")
private val numeric=Regex("""[0-9]+\.[0-9]+\.[0-9]+""")
private fun parts(s:String):List<UInt>?{
 if(!numeric.matches(s))return null
 return s.split('.').map{it.toUIntOrNull()?:return null}
}

internal fun androidVersion(raw:String):String?{
 if(raw.length>LIMIT)return null
 val platforms=mutableSetOf<String>()
 var version:String?=null
 for(line in raw.removePrefix("\uFEFF").lineSequence()){
  val text=line.trim()
  if(text.isEmpty()||text.startsWith('#'))continue
  val match=entry.matchEntire(text)?:return null
  val platform=match.groupValues[1].lowercase()
  val value=match.groupValues[2]
  if(!platforms.add(platform)||parts(value)==null)return null
  if(platform=="android")version=value
 }
 return version
}
internal fun newerVersion(remote:String,installed:String):Boolean{
 val a=parts(remote)?:return false
 val b=parts(installed)?:return false
 for(i in 0..2)if(a[i]!=b[i])return a[i]>b[i]
 return false
}

internal sealed interface VersionResult {
 data class Found(val version:String):VersionResult
 data object Missing:VersionResult
 data object Invalid:VersionResult
 data object Offline:VersionResult
}

// Isolated public request. No account headers, cookie jar, custom trust anchors or redirects.
private val publicClient by lazy{
 OkHttpClient.Builder().callTimeout(10,TimeUnit.SECONDS).followRedirects(false)
  .followSslRedirects(false).retryOnConnectionFailure(false).build()
}
internal fun readVersion(response:Response):VersionResult=response.use{
 if(it.code==404)return VersionResult.Missing
 if(it.code!=200)return VersionResult.Offline
 val body=it.body?:return VersionResult.Invalid
 if(body.contentLength()>LIMIT||body.source().request(LIMIT+1L))return VersionResult.Invalid
 val version=androidVersion(body.bytes().decodeToString())?:return VersionResult.Invalid
 VersionResult.Found(version)
}
internal fun versionRequest(contents:Boolean,fixture:String?=null):Request{
 val url=if(fixture!=null)fixture+"/versionall.txt" else if(contents)CONTENTS_URL else VERSION_URL
 return Request.Builder().url(url)
  .header("Accept",if(contents)"application/vnd.github.raw+json" else "text/plain")
  .header("User-Agent","MatterFlow")
  .header("Cache-Control","no-cache")
  .build()
}

private suspend fun requestVersion(request:Request):VersionResult=suspendCancellableCoroutine{continuation->
 val call=publicClient.newCall(request)
 continuation.invokeOnCancellation{publicClient.dispatcher.executorService.execute{call.cancel()}}
 call.enqueue(object:Callback{
  override fun onFailure(call:Call,e:IOException){continuation.resume(VersionResult.Offline)}
  override fun onResponse(call:Call,response:Response){
   val result=try{readVersion(response)}catch(_:IOException){VersionResult.Offline}
   continuation.resume(result)
  }
 })
}

// Do not let an older CDN response undo a newer confirmed result.
internal suspend fun fetchVersion(previous:String,request:suspend (Boolean)->VersionResult):VersionResult{
 val primary=request(true)
 if(primary!=VersionResult.Offline)return primary
 val backup=request(false)
 return if(backup is VersionResult.Found&&!newerVersion(previous,backup.version))backup else primary
}

internal fun nextVersionCheck(now:Long,last:Long,success:Boolean,foreground:Boolean=false):Long{
 val interval=if(foreground||!success)5*MINUTE else 15*MINUTE
 if(last<=0||last>now)return 0
 return (interval-(now-last)).coerceAtLeast(0)
}

class AppUpdates(app:android.app.Application,private val config:SharedPreferences,private val scope:CoroutineScope){
 internal val apk=AndroidUpgrade(app,config,scope)
 private var visible=false
 private var task:Job?=null
 var automatic by mutableStateOf(config.getBoolean("updates.auto",true))
  private set
 var checking by mutableStateOf(false)
  private set
 private var error by mutableStateOf(config.getString("updates.problem","").orEmpty())
 private var published by mutableStateOf(config.getString("updates.android","").orEmpty())
 private var last by mutableLongStateOf(if(config.getInt("updates.build",0)==BuildConfig.VERSION_CODE)
  config.getLong("updates.time",0) else 0L)
 val checkedAt get()=if(last>0)android.text.format.DateFormat.format("dd.MM, HH:mm",last).toString() else ""
 val available get()=published.takeIf{newerVersion(it,BuildConfig.VERSION_NAME)}
 val detail get()=when{
  checking->"Проверяем GitHub…"
  error.isNotEmpty()->error
  available!=null->"Доступна версия $published"
  published.isNotEmpty()&&last>0->"Android $published · обновлений нет"
  else->"Android · "+BuildConfig.VERSION_NAME
 }
 fun foreground(active:Boolean){
  if(visible==active)return
  visible=active
  if(active)apk.select(available)
  schedule()
 }
 fun enable(on:Boolean){
  automatic=on
  config.edit().putBoolean("updates.auto",on).apply()
  if(!on)apk.auto(false)
  schedule(on)
 }
 fun onSettings(){
  val now=System.currentTimeMillis()
  if(automatic&&visible&&!checking&&(last>now||now-last>=MINUTE))schedule(true)
 }
 fun checkNow(){if(!checking&&visible)schedule(true)}
 private fun schedule(manual:Boolean=false){
  task?.cancel()
  checking=false
  if(!visible||!manual&&!automatic)return
  task=scope.launch{
   if(!manual)delay(1200)
   var first=true
   do{
    val wait=nextVersionCheck(System.currentTimeMillis(),last,error.isEmpty(),first)
    if(!(manual&&first)&&wait>0)delay(wait)
    first=false
    checking=true
    val fixture=if(Lab.testing&&!BuildConfig.PUBLIC_VERSION_TEST)Lab.base else null
    val result=fetchVersion(published){requestVersion(versionRequest(it,fixture))}
    ensureActive()
    val edit=config.edit()
    error=when(result){
     is VersionResult.Found->{
      published=result.version
      edit.putString("updates.android",published)
      apk.select(available)
      if(automatic)apk.offerAutomatic()
      ""
     }
     VersionResult.Missing->"Файл версий недоступен на GitHub"
     VersionResult.Invalid->"Не удалось прочитать версию Android"
     VersionResult.Offline->"Не удалось связаться с GitHub"
    }
    last=System.currentTimeMillis()
    edit.putInt("updates.build",BuildConfig.VERSION_CODE).putString("updates.problem",error).putLong("updates.time",last).apply()
    checking=false
   }while(automatic&&visible)
  }
 }
}

