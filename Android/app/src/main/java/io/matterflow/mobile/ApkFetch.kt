package io.matterflow.mobile

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import kotlinx.coroutines.*
import okhttp3.*
import okhttp3.HttpUrl.Companion.toHttpUrl
import java.io.*
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

internal const val APK_LIMIT=128L*1024*1024
internal class UpgradeProblem(val hint:String,val invalid:Boolean=false):IOException()
internal fun apkAddress(version:String):HttpUrl{
 require(version.length<=32&&newerVersion(version,BuildConfig.VERSION_NAME))
 return "$PROJECT_URL/releases/download/android-v$version/MatterFlow-$version.apk".toHttpUrl()
}
internal fun approvedAsset(url:HttpUrl)=url.isHttps&&url.port==443&&url.username.isEmpty()&&url.password.isEmpty()&&
 url.fragment==null&&url.host in setOf("release-assets.githubusercontent.com","objects.githubusercontent.com")&&
 url.encodedPath.startsWith("/github-production-release-asset")
internal fun apkRequest(url:HttpUrl)=Request.Builder().url(url)
 .header("User-Agent","MatterFlow")
 .header("Accept","application/octet-stream").header("Accept-Encoding","identity").build()

internal fun Context.updateWifi():Boolean{
 val manager=getSystemService(ConnectivityManager::class.java)
 val caps=manager.getNetworkCapabilities(manager.activeNetwork)?:return false
 return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)&&caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
}

// This client has no account headers, cookie jar, custom TLS roots or automatic redirects.
private val apkClient by lazy{
 OkHttpClient.Builder().connectTimeout(12,TimeUnit.SECONDS).readTimeout(30,TimeUnit.SECONDS)
  .callTimeout(10,TimeUnit.MINUTES).retryOnConnectionFailure(false).followRedirects(false).followSslRedirects(false).build()
}
internal class ApkFetch{
 private val current=AtomicReference<Call?>()
 fun cancel(){current.getAndSet(null)?.cancel()}
 suspend fun download(version:String,file:File,allowed:()->Boolean,progress:(Int)->Unit){
  val initial=apkAddress(version)
  var url=if(Lab.testing)(Lab.base+initial.encodedPath).toHttpUrl() else initial
  for(step in 0..2){
   currentCoroutineContext().ensureActive()
   if(!allowed())throw UpgradeProblem("Автозагрузка остановлена. Дождитесь Wi-Fi или скачайте вручную.")
   val request=apkClient.newCall(apkRequest(url))
   current.set(request)
   currentCoroutineContext().ensureActive()
   request.execute().use{response->
    if(response.code in listOf(301,302,303,307,308)){
     val target=response.header("Location")?.let{url.resolve(it)}
     if(target==null||!approvedAsset(target)||Lab.testing)throw UpgradeProblem("Недопустимый адрес загрузки.")
     url=target
    }else{
     if(response.code!=200)throw UpgradeProblem("Файл выпуска недоступен. Повторите позже.")
     val body=response.body?:throw IOException()
     val size=body.contentLength()
     if(size==0L||size>APK_LIMIT||!response.header("Content-Encoding","identity").equals("identity",true))throw UpgradeProblem("Неверный размер или формат APK.")
     if(size>0&&file.parentFile!!.usableSpace<size*2+8L*1024*1024)throw UpgradeProblem("Освободите место для обновления.")
     var total=0L
     var nextCheck=0L
     var last=-1
     val buffer=ByteArray(65536)
     val input=body.byteStream()
     file.outputStream().buffered().use{output->
      while(true){
       currentCoroutineContext().ensureActive()
       val n=input.read(buffer)
       if(n<0)break
       total+=n
       if(total>APK_LIMIT)throw UpgradeProblem("Превышен размер APK.")
       if(total>=nextCheck){
        if(!allowed())throw UpgradeProblem("Загрузка прервана. Проверьте Wi-Fi.")
        nextCheck=total+256*1024
       }
       output.write(buffer,0,n)
       if(size>0){
        val pct=(total*100/size).toInt().coerceIn(0,100)
        if(pct!=last){last=pct;progress(pct)}
       }
      }
     }
     if(total==0L||size>0&&size!=total)throw IOException()
     return
    }
   }
  }
  throw UpgradeProblem("Слишком много перенаправлений.")
 }
}

@Suppress("DEPRECATION")
internal fun Context.checkUpdateFile(file:File,version:String){
 fun reject():Nothing=throw UpgradeProblem("APK не соответствует версии или подписи MatterFlow. Установка заблокирована.",true)
 if(!file.isFile||file.length() !in 1..APK_LIMIT||!newerVersion(version,BuildConfig.VERSION_NAME))reject()
 val flags=PackageManager.GET_SIGNING_CERTIFICATES
 val installed=packageManager.getPackageInfo(packageName,flags)
 val apk=packageManager.getPackageArchiveInfo(file.absolutePath,flags)?:reject()
 if(apk.packageName!=packageName||apk.versionName!=version||apk.longVersionCode<=installed.longVersionCode)reject()
 val info=apk.applicationInfo?:reject()
 if(info.minSdkVersion>android.os.Build.VERSION.SDK_INT)throw UpgradeProblem("Для этой версии нужен более новый Android.")
 if(!BuildConfig.DEBUG&&info.flags and ApplicationInfo.FLAG_DEBUGGABLE!=0)reject()
 // Compare the current signer, not a certificate supplied by the release site.
 // PackageInstaller performs final cryptographic verification of the committed bytes.
 val local=installed.signingInfo?.apkContentsSigners?.singleOrNull()?:reject()
 val remote=apk.signingInfo?.apkContentsSigners?.singleOrNull()?:reject()
 if(local!=remote)reject()
}
