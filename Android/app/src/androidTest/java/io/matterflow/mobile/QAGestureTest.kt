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

import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger
import org.json.JSONObject
internal class QAGestureTest:ReleaseLab(){
 fun visibleTexts():List<String>{
  val all=mutableListOf<String>()
  inspect{ n-> if(n.boundsInRoot.width>0)all+=n.config.getOrNull(SemanticsProperties.Text).orEmpty().map{it.text} }
  return all
 }
 fun activate(text:String,long:Boolean=false){
  waitFor("control "+text){
   var activated=false
   inspect{node->
    if(!activated&&node.config.getOrNull(SemanticsProperties.Text).orEmpty().any{it.text.contains(text)}){
     var n:SemanticsNode?=node
     while(n!=null&&!activated){
      val a=n.config.getOrNull(if(long)SemanticsActions.OnLongClick else SemanticsActions.OnClick)?.action
      if(a!=null)activated=a()
      n=n.parent
     }
    }
   }
   activated
  }
 }
 @Test fun motion(){
  login()
  val room=f.rooms.first{it.id==mock.id(100)}
  val dm=f.rooms.first{it.id==mock.id(101)}
  main{f.dismissGuide();f.open(room)}
  waitFor("feed"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(800)
  shot("native")
  val data=file("frames.tsv")
  data.writeText("step\tframe-ns\tdeadline-ns\tdrops\tintended\n")
  val metrics=ConcurrentLinkedQueue<String>()
  val th=HandlerThread("render-qa").apply{start()}
  var current=java.util.concurrent.atomic.AtomicReference("init")
  val recorder=android.view.Window.OnFrameMetricsAvailableListener{_,fm,drops->
   metrics.add(listOf(current.get(),fm.getMetric(FrameMetrics.TOTAL_DURATION),fm.getMetric(FrameMetrics.DEADLINE),drops,fm.getMetric(FrameMetrics.INTENDED_VSYNC_TIMESTAMP)).joinToString("\t"))
  }
  val steps=file("gestures.txt")
  fun result(label:String){main{steps.appendText(label+" page="+f.page+" thread="+(f.chat?.root?.isNotEmpty()==true)+"\n")}}
  main{ui.window.addOnFrameMetricsAvailableListener(recorder,Handler(th.looper))}
  try{
   current.set("idle-chat")
   Thread.sleep(2500)
   current.set("cancel")
   drag(.11f,.41f,.177f,ms=280)
   Thread.sleep(450);result("cancel")
   assertEquals("chat",f.page)
   current.set("scroll")
   drag(.42f,.24f,.46f,.77f,420L)
   Thread.sleep(700);shot("scrolled")
   result("scroll")
   assertEquals("chat",f.page)
   drag(.6f,.68f,.57f,.23f,384L)
   Thread.sleep(620)
   current.set("thread")
   main{f.open(room,mock.root.s("id"),push=true)}
   waitFor("thread"){!f.feedBusy&&f.chat?.root?.isNotEmpty()==true}
   Thread.sleep(500);shot("thread-native")
   drag(.12f,.4f,.78f)
   Thread.sleep(450);result("from-thread")
   assertTrue(f.page=="chat"&&f.chat?.root=="")
   drag(.12f,.4f,.78f)
   Thread.sleep(480);result("from-chat")
   assertEquals("home",f.page)
   current.set("idle-home")
   Thread.sleep(2500)
   for(motion in listOf(true,false)){
    main{f.motion=motion}
    for(i in 0..5){
     current.set("open-"+motion+"-"+i)
     main{f.open(if(i%2==1)room else dm)}
     waitFor("data"){!f.feedBusy&&f.posts.isNotEmpty()}
     Thread.sleep(430)
     current.set("back-"+motion+"-"+i)
     drag(.1f,.49f,.78f)
     Thread.sleep(400)
     result("back "+motion+" "+i)
     assertEquals("home",f.page)
    }
   }
   current.set("folders")
   main{f.motion=true}
   repeat(4){drag(.88f,.38f,.12f,ms=304);Thread.sleep(490);result("folder "+f.folder)}
   shot("folder-end")
   current.set("rapid")
   repeat(14){n->main{f.open(if(n%2==0)dm else room)};Thread.sleep(70)}
   waitFor("final feed"){!f.feedBusy&&f.posts.isNotEmpty()}
   Thread.sleep(480)
   main{
    assertEquals(room.id,f.chat?.room?.id)
    assertTrue(f.posts.all{it.ch==room.id})
    steps.appendText("all posts in final room after 14 changes\n")
   }
   shot("rapid")
  }finally{
   main{ui.window.removeOnFrameMetricsAvailableListener(recorder)}
   th.quitSafely()
   data.appendText(metrics.joinToString("\n"))
  }
 }
 @Test fun reminderDeletedThenNewPost(){
  login()
  val room=f.rooms.first{it.id==mock.id(100)}
  val root=mock.root
  root.put("message","qa-reminder-target")
  main{f.dismissGuide();f.open(room)}
  waitFor("chat"){!f.feedBusy&&f.posts.any{it.id==root.s("id")}}
  Thread.sleep(800)
  activate("qa-reminder-target",true)
  activate("Напомнить")
  waitFor("sheet"){visibleTexts().contains("Через час")}
  root.put("delete_at",System.currentTimeMillis()).put("message","")
  mock.event("post_deleted","post",root)
  waitFor("dismissed"){f.posts.any{it.id==root.s("id")&&it.deleted}&&!visibleTexts().contains("Через час")}
  Thread.sleep(900)
  val views=mock.views
  val msg=mock.burst(true,1,channel=true).first()
  waitFor("next post"){f.posts.any{it.id==msg.s("id")}}
  waitFor("reader unblocked"){mock.views>views}
 }
 @Test fun menuDeletion(){
  login()
  val room=f.rooms.first{it.id==mock.id(100)}
  val root=mock.root
  val marker="qa-before-delete"
  root.put("message",marker)
  main{f.dismissGuide();f.open(room)}
  waitFor("feed"){!f.feedBusy&&f.posts.any{it.id==root.s("id")&&it.text==marker}}
  Thread.sleep(700)
  shot("deletion-before")
  val stale=f.posts.first{it.id==root.s("id")}
  activate(marker,true)
  waitFor("menu"){visibleTexts().contains("Ответить")}
  val deleted=JSONObject(root.toString()).put("delete_at",System.currentTimeMillis()).put("message","")
  mock.event("post_deleted","post",deleted)
  waitFor("deleted"){f.posts.any{it.id==root.s("id")&&it.deleted}}
  Thread.sleep(520)
  val record=file("deleted.txt")
  main{
   val p=f.posts.first{it.id==root.s("id")}
   record.writeText("removed="+p.deleted+" text="+p.text+" count="+p.count+"\n")
   record.appendText("menu="+visibleTexts().contains("Ответить")+" tombstone label="+visibleTexts().any{it.contains("Сообщение удалено")}+"\n")
  }
  shot("deletion-during")
  main{
   assertFalse(visibleTexts().contains("Ответить"))
   check(visibleTexts().any{it.contains("Сообщение удалено")})
   f.editDraft(f.draft.copy(reply=stale))
   check(f.draft.reply==null)
  }
  Thread.sleep(420)
  shot("deletion-after")
  main{
   check(f.account!!.base==Lab.base)
   record.appendText("stale draft="+(f.draft.reply?.text==marker)+"\n")
   f.editDraft(f.draft.copy(text="qa-test-answer"));f.send()
  }
  waitFor("mock echo"){!f.sending&&mock.posts.any{it.s("message").contains("qa-test-answer")}}
  val copied=mock.posts.first{it.s("message").contains("qa-test-answer")}.s("message").contains(marker)
  record.appendText("mock POST contained deleted marker="+copied+"\n")
  assertFalse("deleted text sent in reply",copied)
 }
}
