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

import androidx.compose.ui.Alignment
internal class QAResizeTest:ReleaseLab(){
 fun resize(long:Boolean,wide:Boolean){
  login()
  main{f.dismissGuide();f.open(f.rooms.first{it.id==mock.id(100)})}
  waitFor("chat"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(690)
  val root=ui.window.decorView
  val width=if(wide)640 else 360
  val top=if(wide)336 else 705
  val bottom=if(wide)136 else 270
  val density=(root.width-2f)/width
  var h by mutableIntStateOf(top)
  main{
   val files=(0..1).map{Pick(android.net.Uri.parse("content://example.test/one"+it),"Проект № "+it+".pdf",20480L,"application/pdf")}
   if(long)f.editDraft(Draft(("Тест с эмодзи 🥳 и длинным сообщением\n").repeat(12).trimEnd(),files=files,reply=f.posts.first{it.event==null&&!it.deleted}))
   ui.setContent{
    CompositionLocalProvider(LocalDensity provides Density(density,1f)){
     MaterialTheme(colorScheme=flowColors(true,f.selectedTone,false)){
      Box(Modifier.fillMaxSize(),contentAlignment=Alignment.TopStart){
       Surface(Modifier.requiredSize(width.dp,h.dp)){
        ChatLayout(f)
       }
      }
     }
    }
   }
  }
  Thread.sleep(800)
  val log=file("resize-"+long+"-"+wide+".txt")
  repeat(4){
   for(i in 0..28){
    val target=if(i<=14)top-(top-bottom)*i/14 else bottom+(top-bottom)*(i-14)/14
    main{h=target}
    Thread.sleep(33)
   }
   Thread.sleep(240)
   log.appendText("resized "+it+" ok\n")
  }
  main{assertEquals("chat",f.page)}
 }
 @Test fun wideFiles(){resize(true,true)}
 @Test fun wideEmpty(){resize(false,true)}
 @Test fun narrowFiles(){resize(true,false)}
 @Test fun narrowEmpty(){resize(false,false)}
}
