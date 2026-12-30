@file:OptIn(androidx.compose.ui.InternalComposeUiApi::class)
package io.matterflow.mobile
import android.content.*
import android.content.res.Configuration
import android.graphics.Bitmap
import android.os.*
import android.view.*
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.*
import org.junit.Assert.*
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.concurrent.CountDownLatch

internal open class ReleaseLab {
 val runner=InstrumentationRegistry.getInstrumentation()
 val app=runner.targetContext.applicationContext as FlowApp
 lateinit var f:Flow
 lateinit var ui:MainActivity
 lateinit var mock:Fixture
 fun main(block:()->Unit){
  var error:Throwable?=null
  runner.runOnMainSync{try{block()}catch(t:Throwable){error=t}}
  error?.let{throw it}
 }
 fun waitFor(label:String,ready:()->Boolean){
  repeat(200){var done=false;main{done=ready()};if(done)return;Thread.sleep(65)}
  fail(label)
 }
 @Before fun init(){
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  main{f=app.flow;f.dismissAlerts()}
  ui=runner.startActivitySync(Intent(app,MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as MainActivity
  runner.waitForIdleSync()
  waitFor("initialization"){Lab.fixture!=null&&!f.loading}
  mock=Lab.fixture!!
  check(f.account==null||f.account!!.base==Lab.base)
 }
 @After fun finish(){
  if(::ui.isInitialized)main{ui.finish()}
 }
 fun login(){
  if(f.account==null)main{f.login(Lab.base,"demo","demo","","",false)}
  waitFor("login"){f.me==mock.me&&f.live&&f.rooms.size>2&&f.policyReady}
  main{f.backHome();f.tab=0;f.motion=true;f.dismissAlerts()}
 }
 fun inspect(visit:(SemanticsNode)->Unit){
  fun scan(node:SemanticsNode){visit(node);node.children.forEach(::scan)}
  fun scanView(view:View){
   if(view is ViewRootForTest)scan(view.semanticsOwner.unmergedRootSemanticsNode)
   if(view is android.view.ViewGroup)for(i in 0 until view.childCount)scanView(view.getChildAt(i))
  }
  android.view.inspector.WindowInspector.getGlobalWindowViews().forEach{scanView(it)}
 }
 fun file(name:String)=File(app.filesDir,"check-"+name)
 fun shot(name:String,src:android.graphics.Rect?=null,window:android.view.Window=ui.window,width:Int=425){
  val latch=CountDownLatch(1)
  val height=if(src!=null)src.height()*width/src.width() else window.decorView.height*width/window.decorView.width
  val out=Bitmap.createBitmap(width,height,Bitmap.Config.ARGB_8888)
  var code=-1
  main{
   PixelCopy.request(window,src,out,{c->code=c;latch.countDown()},Handler(Looper.getMainLooper()))
  }
  check(latch.await(5,TimeUnit.SECONDS)&&code==0){"image "+name+" "+code}
  file(name+".png").outputStream().use{out.compress(Bitmap.CompressFormat.PNG,100,it)}
  out.recycle()
 }
 fun drag(x:Float,y:Float,to:Float,y2:Float=y,ms:Long=228L){
  val root=ui.window.decorView
  val t=SystemClock.uptimeMillis()
  for(i in 0..15){
   val elapsed=ms*i/15
   val delay=t+elapsed-SystemClock.uptimeMillis()
   if(delay>0)Thread.sleep(delay)
   main{
    val e=MotionEvent.obtain(t,SystemClock.uptimeMillis(),when(i){0->0;15->1;else->2},(x+(to-x)*i/15)*root.width,(y+(y2-y)*i/15)*root.height,0)
    e.source=InputDevice.SOURCE_TOUCHSCREEN
    root.dispatchTouchEvent(e);e.recycle()
   }
  }
 }
}
