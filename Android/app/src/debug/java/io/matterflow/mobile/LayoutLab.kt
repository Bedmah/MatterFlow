package io.matterflow.mobile

import android.content.res.Configuration
import android.graphics.Bitmap
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import java.io.File

// Debug only. Run the actual composables with synthetic data at independent densities.
// Never change Android display settings or capture other windows.
class LayoutLab:ComponentActivity(){
 data class Profile(val w:Int,val h:Int,val dpi:Int,val font:Float=1f,val ime:Int=0)
 private val profiles=listOf(
  Profile(320,568,240),Profile(360,800,320),Profile(384,832,450),
  Profile(390,844,480),Profile(393,873,440),Profile(360,780,480),
  Profile(414,896,420),Profile(412,915,560),Profile(320,640,320,1.35f),
  Profile(360,800,480,2f),Profile(800,360,360),Profile(780,360,480,1.15f,178),
  Profile(360,780,480,1f,305),Profile(600,960,320),Profile(320,568,320,1.5f,260)
 )
 override fun onStart(){super.onStart();(application as FlowApp).flow.active(true)}
 override fun onStop(){(application as FlowApp).flow.active(false);super.onStop()}
 override fun onCreate(state:Bundle?){
  super.onCreate(state)
  if(state!=null){finish();return}
  window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
  val v=(application as FlowApp).flow
  val out=File(getExternalFilesDir(null),"layout").apply{mkdirs()}
  val first=intent.getIntExtra("start",0)
  val last=intent.getIntExtra("last",profiles.lastIndex)
  val modes=intent.getStringExtra("modes")?.split(",")?:listOf("rooms","settings","search","topics","login","order","chat","reply","thread")
  setContent{
   var current by remember{mutableStateOf<Pair<Int,String>?>(null)}
   val layer=rememberGraphicsLayer()
   LaunchedEffect(Unit){
    while(v.loading||Lab.fixture==null)delay(100)
    if(v.account==null)v.login(Lab.base,"demo","demo","","",false)
    withTimeout(15000){while(v.rooms.isEmpty())delay(100)}
    val f=Lab.fixture!!
    for(mode in modes){
     val r=v.rooms.first{it.id==f.id(if(mode=="direct")101 else 100)}
     current=null
     if(mode in listOf("chat","reply","thread","long","direct")){
      v.open(r,if(mode=="thread")f.id(1003) else "")
      withTimeout(8000){while(v.posts.isEmpty()||v.feedBusy)delay(100)}
      val draft=if(mode=="long")"Проверка прокрутки текста. ".repeat(9)+"Превет, helo!" else "Превет, мир! Hello, wrold! 👋"
      v.editDraft(Draft(draft,reply=if(mode=="reply")v.posts.first() else null))
     }else{
      v.page="home"
      v.tab=when(mode){"settings"->3;"topics"->1;"search"->2;else->0}
     }
     for(i in first..last){
      val p=profiles[i]
      if(p.ime>0&&mode !in listOf("chat","reply","long","search","thread","direct"))continue
      current=i to mode
      delay(if(mode in listOf("chat","reply","thread","long","direct"))840 else 530)
      withFrameNanos{}
      val image=layer.toImageBitmap().asAndroidBitmap()
      withContext(Dispatchers.IO){
       File(out,"$mode-$i.png").outputStream().use{image.compress(Bitmap.CompressFormat.PNG,100,it)}
      }
      android.util.Log.i("MFLayout","$mode $i "+image.width+"x"+image.height)
     }
    }
    current=null
    android.util.Log.i("MFLayout","DONE")
    finish()
   }
   BoxWithConstraints(Modifier.fillMaxSize(),contentAlignment=Alignment.Center){
    val view=current?:return@BoxWithConstraints
    val p=profiles[view.first]
    val mode=view.second
    val density=Density(p.dpi/160f,p.font)
    val h=p.h-p.ime-if(p.ime>0)24 else 48
    val scale=minOf(constraints.maxWidth/(p.w*density.density),constraints.maxHeight/(h*density.density),1f)
    val config=Configuration(LocalConfiguration.current).apply{
     screenWidthDp=p.w;screenHeightDp=p.h;densityDpi=p.dpi;fontScale=p.font
     orientation=if(p.w>p.h)Configuration.ORIENTATION_LANDSCAPE else Configuration.ORIENTATION_PORTRAIT
    }
    key(view){
     CompositionLocalProvider(LocalDensity provides density,LocalConfiguration provides config){
      MaterialTheme(colorScheme=flowColors(view.first%3==1,v.selectedTone,view.first%3==2)){
       Box(Modifier.requiredSize(p.w.dp,h.dp).graphicsLayer(scaleX=scale,scaleY=scale)
        .drawWithContent{layer.record{this@drawWithContent.drawContent()};drawLayer(layer)}
        .background(colors.surface)){
         when(mode){
          "chat","reply","long","thread","direct"->Chat(v)
          "login"->Login(v)
          "order"->Organize(v){}
          else->Home(v)
         }
       }
      }
     }
    }
   }
  }
 }
}
