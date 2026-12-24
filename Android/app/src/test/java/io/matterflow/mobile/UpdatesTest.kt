package io.matterflow.mobile

import okhttp3.*
import kotlinx.coroutines.runBlocking
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.*
import org.junit.Test

class UpdatesTest{
 private val current="windows - \"0.2.1\"\nandroid - \"0.0.1\""
 private fun reply(code:Int,body:String)=readVersion(Response.Builder()
  .request(Request.Builder().url(VERSION_URL).build()).code(code).protocol(Protocol.HTTP_1_1)
  .message("test").body(body.toResponseBody()).build())

 @Test fun apkLocation(){
  val version="42.11.3"
  val uri=apkAddress(version)
  assertEquals("https://github.com/Bedmah/MatterFlow/releases/download/android-v42.11.3/MatterFlow-42.11.3.apk",uri.toString())
  for(headers in listOf("Authorization","Cookie","Referer"))assertNull(apkRequest(uri).header(headers))
  for(invalid in listOf("0.0.0",BuildConfig.VERSION_NAME,"0.0.4/..","3.4.5?test","1.2.3#test"))assertThrows(IllegalArgumentException::class.java){apkAddress(invalid)}
 }
 @Test fun assetHosts(){
  val asset="https://release-assets.githubusercontent.com/github-production-release-asset/1/2?test=1"
  fun ok(url:String)=approvedAsset(Request.Builder().url(url).build().url)
  assertTrue(ok(asset))
  for(invalid in listOf(asset.replace("https:","http:"),asset.replace(".com/",".com.test/"),asset.replace(".com/",".com:8443/"),asset.replace("://","://name@"),asset.replace("github-production-","other-")))assertFalse(ok(invalid))
 }
 @Test fun platformSelection(){
  assertEquals("0.0.1",androidVersion(current))
  assertFalse(newerVersion(androidVersion(current.replace("0.2.1","99.0.0"))!!,"0.0.1"))
  assertEquals("1.10.0",androidVersion("\uFEFF# comment\r\n Android-\"1.10.0\"  \r\nwindows - \"9.9.9\"\r\nios - \"1.0.0\"\r\n"))
 }
 @Test fun upgradeFromAndroid002(){
  val offered=androidVersion("windows - \"0.2.2\"\nandroid - \"0.0.3\"\nmacos - \"0.0.1\"")!!
  assertTrue(newerVersion(offered,"0.0.2"))
  assertFalse(newerVersion("0.0.2",offered))
  assertFalse(newerVersion(offered,offered))
 }
 @Test fun numericalOrder(){
  assertTrue(newerVersion("0.0.10","0.0.9"))
  assertTrue(newerVersion("0.10.0","0.9.90"))
  assertTrue(newerVersion("1.0.0","0.99.99"))
  assertFalse(newerVersion("0.0.1","0.0.1"))
  assertFalse(newerVersion("0.0.0","0.0.1"))
  assertFalse(newerVersion("0.0.01","0.0.1"))
  assertFalse(newerVersion("1.0.0","dev"))
 }
 @Test fun invalidDataCannotNameRelease(){
  for(s in listOf("windows - \"5.0.1\"","$current\nAndroid - \"9.9.9\"",
    "android - \"https://example.test/\"","android - \"0.0.2\"; url=abc",
    "android - \"0.0.3-beta\"","android - \"0.0\"","android - \"0.0.-1\"",
    "android - \"0.0.4294967296\"","android - \"0.0.3.4\"","android - 0.1.0","<html>")){
   assertNull(s,androidVersion(s))
  }
 }
 @Test fun httpStatusAndSize(){
  assertEquals(VersionResult.Found("0.0.1"),reply(200,current))
  assertEquals(VersionResult.Missing,reply(404,current))
  assertEquals(VersionResult.Invalid,reply(200," ".repeat(4100)+current))
  assertEquals(VersionResult.Invalid,reply(200,"# "+"а".repeat(2200)+"\n"+current))
  assertEquals(VersionResult.Invalid,reply(200,"windows - \"0.1.0\""))
  for(code in listOf(301,302,307,401,403,429,500))assertEquals(VersionResult.Offline,reply(code,current))
 }
 @Test fun actualRequestIsAnonymousAndTargetsMain(){
  val req=versionRequest(true)
  assertEquals("https://api.github.com/repos/Bedmah/MatterFlow/contents/versionall.txt?ref=main",req.url.toString())
  assertEquals("application/vnd.github.raw+json",req.header("Accept"))
  for(r in listOf(req,versionRequest(false))){
   assertEquals("GET",r.method)
   assertNull(r.body)
   assertNull(r.header("Authorization"))
   assertNull(r.header("Cookie"))
   assertEquals("no-cache",r.header("Cache-Control"))
  }
 }
 @Test fun freshMainWinsOverStaleRaw()=runBlocking{
  val calls=mutableListOf<Boolean>()
  val version=fetchVersion("0.0.1"){api->
   calls+=api
   reply(200,if(api)current.replace("0.0.1","0.0.2")else current)
  }
  assertEquals(VersionResult.Found("0.0.2"),version)
  assertEquals(listOf(true),calls)
 }
 @Test fun rateLimitFallbackNeverLosesAlert()=runBlocking{
  val calls=mutableListOf<Boolean>()
  suspend fun read(old:String)=fetchVersion(old){api->
   calls+=api
   if(api)reply(429,"") else reply(200,current)
  }
  assertEquals(VersionResult.Offline,read("0.0.2"))
  assertEquals(listOf(true,false),calls)
  assertEquals(VersionResult.Found("0.0.1"),read(""))
  assertEquals(VersionResult.Missing,fetchVersion("0.0.1"){api->if(api)reply(404,"")else error("stale fallback")})
 }
 @Test fun checkInterval(){
  assertEquals(0L,nextVersionCheck(301000L,1000L,true,true))
  assertEquals(600000L,nextVersionCheck(301000L,1000L,true,false))
  assertEquals(0L,nextVersionCheck(100,0,true))
  assertEquals(0L,nextVersionCheck(100,101,false))
  assertEquals(900000L-200,nextVersionCheck(300,100,true))
  assertEquals(300000L-200,nextVersionCheck(300,100,false))
  assertEquals(0L,nextVersionCheck(900000L+100,100,true))
 }
}

