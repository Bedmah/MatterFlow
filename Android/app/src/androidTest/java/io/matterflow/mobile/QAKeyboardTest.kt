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

internal class QAKeyboardTest:ReleaseLab(){
 @Test fun realIme(){
  check(Build.HARDWARE.contains("ranchu")||Build.MODEL.contains("sdk"))
  login()
  main{f.dismissGuide();f.open(f.rooms.first{it.id==mock.id(100)})}
  waitFor("chat"){!f.feedBusy&&f.posts.isNotEmpty()}
  val sample=("Тест с эмодзи 🥳 и длинным сообщением\n").repeat(12).trimEnd()
  val files=(0..1).map{Pick(android.net.Uri.parse("content://example.test/one"+it),"Проект — длинное название файл № "+it+".pdf",20480L,"application/pdf")}
  main{f.editDraft(Draft(sample,files=files,reply=f.posts.first{it.event==null&&!it.deleted}))}
  Thread.sleep(1350)
  val log=file("real-ime.txt")
  fun info(label:String){
   main{
    val v=ui.window.decorView
    val insets=v.rootWindowInsets
    val ime=insets.getInsets(android.view.WindowInsets.Type.ime()).bottom
    val d=v.resources.displayMetrics.density
    val occupied=insets.getInsets(android.view.WindowInsets.Type.ime() or android.view.WindowInsets.Type.systemBars())
    log.appendText(label+" window="+v.width+"x"+v.height+" keyboard="+ime+" spaceDp="+((v.height-occupied.top-occupied.bottom)/d)+"\n")
    var hasEditor=false
    var hasSend=false
    inspect{n->
     val input=n.config.contains(SemanticsActions.SetText)
     val send=n.config.getOrNull(SemanticsProperties.ContentDescription)?.contains("Отправить")==true
     if(input||send){
      val bounds=n.boundsInRoot
      log.appendText((if(input)"editor " else "send ")+bounds.toString()+"\n")
      check(bounds.height>=16*d&&bounds.width>=16*d)
      check(bounds.bottom<=v.height-occupied.bottom+1f)
      if(input){
       hasEditor=true
       if(ime>0&&v.resources.configuration.fontScale>=1.5f&&v.width/d>=320f)check(bounds.width>=180*d)
      }
      if(send)hasSend=true
     }
    }
    check(hasEditor&&hasSend)
   }
  }
  info("before")
  shot("ime-before",width=720)
  var done=false
  main{inspect{n->if(!done&&n.config.contains(SemanticsActions.SetText))done=n.config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()==true}}
  Thread.sleep(1200)
  main{ui.window.insetsController?.show(android.view.WindowInsets.Type.ime())}
  Thread.sleep(2500)
  waitFor("visible IME"){ui.window.decorView.rootWindowInsets.isVisible(android.view.WindowInsets.Type.ime())}
  info("during")
  check(Build.HARDWARE.contains("ranchu")||Build.MODEL.contains("sdk"))
  val real=runner.uiAutomation.takeScreenshot()
  file("full-keyboard.png").outputStream().use{real.compress(Bitmap.CompressFormat.PNG,100,it)}
  real.recycle()
  shot("ime-active",width=720)
  main{ui.window.insetsController?.hide(android.view.WindowInsets.Type.ime())}
  Thread.sleep(1100)
  info("after")
  main{assertEquals(sample,f.draft.text);assertEquals(2,f.draft.files.size)}
 }
}
