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

internal class QAEdgeTest:ReleaseLab(){
 fun currentDialog():android.view.Window{
  fun scan(v:View):android.view.Window?{
   if(v is androidx.compose.ui.window.DialogWindowProvider)return v.window
   if(v is ViewGroup)for(n in 0 until v.childCount)scan(v.getChildAt(n))?.let{return it}
   return null
  }
  return android.view.inspector.WindowInspector.getGlobalWindowViews().asReversed().firstNotNullOfOrNull{scan(it)}?:ui.window
 }
 fun dialog():android.view.Window{
  var selected=ui.window
  main{
   fun scan(v:View):android.view.Window?{
    if(v is androidx.compose.ui.window.DialogWindowProvider)return v.window
    if(v is ViewGroup)for(n in 0 until v.childCount)scan(v.getChildAt(n))?.let{return it}
    return null
   }
   selected=android.view.inspector.WindowInspector.getGlobalWindowViews().asReversed().firstNotNullOfOrNull{scan(it)}?:ui.window
  }
  return selected
 }
 fun labels():List<String>{
  val win=if(Looper.myLooper()===Looper.getMainLooper())currentDialog() else dialog()
  if(win!==ui.window){
   val shown=mutableListOf<String>()
   fun descend(n:SemanticsNode){
    if(n.boundsInRoot.width>0){
     shown+=n.config.getOrNull(SemanticsProperties.Text).orEmpty().map{it.text}
     shown+=n.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
    }
    n.children.forEach(::descend)
   }
   fun visit(v:View){
    if(v is ViewRootForTest)descend(v.semanticsOwner.unmergedRootSemanticsNode)
    if(v is ViewGroup)for(i in 0 until v.childCount)visit(v.getChildAt(i))
   }
   visit(win.decorView)
   return shown
  }
  val out=mutableListOf<String>()
  inspect{n->if(n.boundsInRoot.width>0){
   out+=n.config.getOrNull(SemanticsProperties.Text).orEmpty().map{it.text}
   out+=n.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
  }}
  return out
 }
 fun press(label:String):Boolean{
  var clicked=false
  main{inspect{node->if(!clicked&&label in node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()){
    var n:SemanticsNode?=node
    while(n!=null&&!clicked){
     val action=n.config.getOrNull(SemanticsActions.OnClick)?.action
     if(action!=null)clicked=action()
     n=n.parent
    }
  }}}
  return clicked
 }
 fun open(){
  login()
  main{f.dismissGuide();f.open(f.rooms.first{it.id==mock.id(100)})}
  waitFor("chat"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(640)
 }
 @Test fun editorRecreate(){
  open()
  lateinit var capture:PendingAttachment
  main{capture=requireNotNull(f.beginAttachment(AttachmentKind.CAMERA))}
  val sample=Bitmap.createBitmap(380,240,Bitmap.Config.ARGB_8888)
  sample.eraseColor(android.graphics.Color.BLUE)
  app.contentResolver.openOutputStream(capture.output!!)!!.use{check(sample.compress(Bitmap.CompressFormat.JPEG,96,it))}
  sample.recycle()
  main{f.finishAttachment(AttachmentKind.CAMERA,captured=true)}
  waitFor("camera"){!f.preparingAttachment&&f.draft.files.size==1}
  val file=f.draft.files.single()
  main{f.chat!!.photoEditor=PhotoSession(file).apply{marks.add(PhotoMark(TURN))}}
  waitFor("editor"){labels().contains("Готово")}
  val old=ui
  main{old.recreate()}
  waitFor("different activity"){
   val resumed=androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry.getInstance()
    .getActivitiesInStage(androidx.test.runner.lifecycle.Stage.RESUMED).filterIsInstance<MainActivity>().firstOrNull{it!==old}
   if(resumed!=null)ui=resumed
   resumed!=null
  }
  waitFor("restored editor"){labels().contains("Готово")&&labels().none{it.contains("Не удалось открыть")}}
  Thread.sleep(950)
  main{
   check(f.chat!!.photoEditor?.marks?.single()?.tool==TURN)
   check(f.draft.files.single()===file)
  }
  shot("editor-restore",window=dialog())
 }
 @Test fun delayed(){
  open()
  val doc=android.net.Uri.parse("content://"+app.packageName+".slowdoc/one")
  main{
   f.editDraft(Draft("test-slow-file"))
   check(f.account!!.base==Lab.base)
  }
  Thread.sleep(360)
  main{
   check(f.beginAttachment(AttachmentKind.FILES)!=null)
   f.finishAttachment(AttachmentKind.FILES,listOf(doc))
  }
  waitFor("slow provider started"){SlowDocument.started}
  val tapped=press("Отправить")
  Thread.sleep(1950)
  waitFor("finish"){!f.sending&&SlowDocument.ended}
  main{
   val received=mock.posts.firstOrNull{it.s("message")=="test-slow-file"}
   file("slow.txt").writeText("send clicked="+tapped+" mock POST="+(received!=null)+" attached="+received?.a("file_ids")?.length()+" draft files="+f.draft.files.size+" draft length="+f.draft.text.length)
   assertFalse("text sent without selected file",received!=null&&received.a("file_ids").length()==0)
   check(received==null&&f.draft.files.size==1&&f.draft.text=="test-slow-file")
  }
 }
 @Test fun broken(){
  open()
  val log=file("broken.txt")
  for(id in listOf(9561,9562,9100)){
   val path="files/"+mock.id(id)
   main{f.picture=Pair(path,"Тест "+id+".png")}
   Thread.sleep(1350)
   if(id==9561) Thread.sleep(2450)
   main{log.appendText("file="+id+" labels="+labels().filter{it.contains("изображени",true)||it.contains("Уменьшить")||it.contains("Скачать оригинал")}.joinToString()+" error="+f.unavailable.keys.any{it.startsWith(path)}+" requests_bad="+mock.badPic+"\n")}
   shot("image-"+id,window=dialog())
   main{f.picture=null}
   Thread.sleep(420)
  }
  assertFalse(log.readText().contains("Загрузка изображения"))
 }
 @Test fun share(){
  login()
  val r=f.rooms.first{it.id==mock.id(100)}
  val log=file("share.txt")
  main{f.dismissGuide();f.sharing=SharedMaterial("Локальная заметка",emptyList())}
  Thread.sleep(820)
  var before=false;var after=false
  main{before=f.title(r) in labels();log.writeText("before="+before+"\n")}
  shot("share-before",window=dialog())
  main{f.hide(r)}
  Thread.sleep(660)
  main{after=f.title(r) in labels();log.appendText("after="+after+"\n")}
  shot("share-after",window=dialog())
  main{f.sharing=null;f.hide(r)}
  assertTrue("hidden from new also hidden from sharing",before&&after)
 }
 @Test fun dialogs(){
  login()
  main{f.guide=true}
  Thread.sleep(780);shot("setup-dialog",window=dialog())
  main{f.dismissGuide();f.profile=f.people[mock.id(2)]}
  Thread.sleep(950);shot("profile-dialog",window=dialog())
  main{f.profile=null;f.open(f.rooms.first{it.id==mock.id(100)})}
  waitFor("loaded"){f.posts.isNotEmpty()}
  Thread.sleep(750)
  check(press("Эмодзи"));Thread.sleep(740);shot("emoji",window=dialog())
  if(!press("Эмодзи"))main{ui.onBackPressedDispatcher.onBackPressed()}
  Thread.sleep(550)
  if(press("Прикрепить файл")){Thread.sleep(780);shot("attach-dialog",window=dialog())}
 }
}
