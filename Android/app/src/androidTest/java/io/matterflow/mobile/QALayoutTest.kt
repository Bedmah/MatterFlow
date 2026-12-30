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

import kotlin.math.roundToInt
import androidx.compose.ui.Alignment
internal class QALayoutTest:ReleaseLab(){
 data class Spec(val page:String,val w:Int,val h:Int,val scale:Float,val theme:Int,val name:String)
 @Test fun panels(){
  mock.parity=true
  login()
  val room=f.rooms.first{it.id==mock.id(100)}
  val dm=f.rooms.first{it.id==mock.id(101)}
  main{f.dismissGuide();f.open(room)}
  waitFor("chat"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(800)
  val root=ui.window.decorView
  val ww=root.width;val hh=root.height
  var spec by mutableStateOf<Spec?>(null)
  fun dp(c:Spec)=minOf((ww-1f)/c.w,(hh-1f)/c.h)
  main{
   ui.setContent{
    val c=spec
    if(c!=null)key(c){
     val density=dp(c)
     val configuration=Configuration(ui.resources.configuration).apply{
      screenWidthDp=c.w;screenHeightDp=c.h;smallestScreenWidthDp=minOf(c.w,c.h);fontScale=c.scale;densityDpi=(density*160).roundToInt()
      orientation=if(c.w>c.h)Configuration.ORIENTATION_LANDSCAPE else Configuration.ORIENTATION_PORTRAIT
     }
     CompositionLocalProvider(LocalDensity provides Density(density,c.scale),LocalConfiguration provides configuration){
      MaterialTheme(colorScheme=flowColors(c.theme==2,f.selectedTone,c.theme==3)){
       Box(Modifier.fillMaxSize(),contentAlignment=Alignment.TopStart){
        Surface(Modifier.requiredSize(c.w.dp,c.h.dp)){
         when(c.page){
          "home","topics","search","settings","folder"->Home(f)
          "chat","draft","wide","thread","dm"->ChatLayout(f)
          "rules"->RulesScreen(f)
          "appearance"->AppearanceScreen(f)
          "options"->RoomSettings(f,room)
          "smart"->SmartManager(f)
          "manager"->FolderManager(f)
          "quick"->ReactionSettings(f)
          "diagnostics"->Diagnostics(f)
          "dictionary"->Dictionary(f)
          "planned"->Planned(f)
          "files"->FileSearch(f)
          "info"->ChannelInfo(f)
          "invite"->Invite(f,false)
          "channel"->NewChannel(f)
          "find"->Find(f)
          "connections","jira","issue"->Services(f,c.page)
         }
        }
       }
      }
     }
    }
   }
  }
  val log=file("layout.tsv")
  fun capture(page:String,w:Int,h:Int,zoom:Float=1f,theme:Int=1){
   val name=listOf(page,w,h,(zoom*100).roundToInt(),theme).joinToString("-")
   val c=Spec(page,w,h,zoom,theme,name)
   main{
    f.tab=when(page){"topics"->1;"search"->2;"settings"->3;else->0}
    f.textSize=if(zoom>=1.5f)20 else 16
    f.dark=theme
    spec=c
   }
   Thread.sleep(480)
   val d=dp(c)
   val rows=mutableListOf<String>()
   main{
    inspect{node->
     val cfg=node.config
     val label=(cfg.getOrNull(SemanticsProperties.ContentDescription)?.joinToString()?:cfg.getOrNull(SemanticsProperties.Text)?.joinToString{it.text}?:"").take(40).replace("\n"," ")
     val b=node.boundsInRoot
     val act=when{cfg.contains(SemanticsActions.SetText)->"input";cfg.contains(SemanticsActions.OnClick)->"button";else->"label"}
     if(label.isNotBlank()||act!="label")rows+=listOf(name,act,label,(b.left/d).roundToInt(),(b.top/d).roundToInt(),(b.width/d).roundToInt(),(b.height/d).roundToInt(),(node.size.width/d).roundToInt(),(node.size.height/d).roundToInt()).joinToString("\t")
    }
   }
   log.appendText(rows.joinToString("\n",postfix="\n"))
   shot(name,android.graphics.Rect(0,0,(d*w).roundToInt(),(d*h).roundToInt()),width=if(w>600)730 else 400)
  }
  for(page in listOf("home","chat","topics","search","settings")){
   capture(page,360,705)
   capture(page,320,530,1.3f,2)
   capture(page,320,520,2f,3)
   capture(page,740,305,1.15f)
  }
  for(page in listOf("rules","appearance","options","smart","manager","quick","diagnostics","dictionary","planned","files","find","invite","channel","connections")){
   capture(page,320,552,1.5f,if(page.length%2==0)1 else 2)
  }
  main{ f.info() }
  Thread.sleep(450)
  capture("info",320,552,1.5f,2)
  main{
   f.page="chat"
   f.setSide(dm.id)
  }
  capture("wide",800,890,1.15f,3)
  capture("wide",695,412,1.5f,1)
  main{
   f.setSide("")
   val files=(0..1).map{Pick(android.net.Uri.parse("content://example.test/one"+it),"Проект — длинное название файл № "+it+".pdf",20480L,"application/pdf")}
   f.editDraft(Draft(("Тест с эмодзи 🥳, длинным сообщением и ссылкой https://example.test/\n").repeat(12),files=files,reply=f.posts.first()))
  }
  capture("draft",393,780,1.15f)
  capture("draft",430,850,1f,3)
  capture("draft",320,530,2f,2)
  for(h in listOf(320,286,240,200,180,150,130))capture("draft",710,h,1.3f,1)
  capture("draft",320,285,1.5f,2)
  main{f.open(dm)}
  waitFor("dm"){!f.feedBusy}
  capture("dm",320,530,1.5f,2)
  main{f.open(room,mock.root.s("id"),push=true)}
  waitFor("thread"){!f.feedBusy}
  capture("thread",360,605)
  main{
   f.backHome();f.tab=0
   f.jiraHost=Lab.base;f.jira=Api(Lab.base,"fake",true)
   f.board.restore(obj("link" to true,"fields" to "customfield_2"))
  }
  waitFor("issues"){f.issues.size==2}
  main{f.folder="jira"}
  capture("folder",360,705)
  capture("folder",320,530,1.5f,3)
  capture("jira",360,705)
  capture("jira",320,530,1.5f,2)
  main{f.board.open(f.issues.first().s("key"))}
  capture("issue",360,705)
  capture("issue",320,530,1.5f,2)
 }
}
