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

internal class QATimelineTest:ReleaseLab(){
 fun page(race:Boolean){
  login()
  val room=f.rooms.first{it.id==mock.id(104)}
  val expected=mock.posts.filter{it.s("channel_id")==room.id&&it.s("root_id")==""}.map{it.s("id")}.toSet()
  val log=file("feed-"+race+".txt")
  main{f.dismissGuide();mock.lag=true;f.open(room.copy(unread=100))}
  waitFor("unread requested"){mock.inFlight}
  if(race){
   val msg=obj("channel_id" to room.id,"id" to mock.id(770001),"user_id" to mock.id(2),"message" to "Новый ответ сервера","create_at" to System.currentTimeMillis())
   synchronized(mock){mock.posts.add(0,msg)}
   mock.event("posted","post",msg)
   waitFor("WS"){f.latest[room.id]?.id==msg.s("id")}
   main{log.writeText("WS while feedBusy="+f.feedBusy+"\n")}
  }
  waitFor("loaded"){!f.feedBusy&&f.posts.isNotEmpty()}
  main{log.appendText("initial="+f.posts.size+" newer="+f.newer+" views="+mock.views+"\n")}
  for(i in 0..2){
   if(!f.newer||f.loadFailed)break
   main{f.reload(after=true)}
   waitFor("page"){!f.feedBusy}
  }
  Thread.sleep(640)
  val ids=f.posts.map{it.id}
  log.appendText("expected original="+expected.size+" missing="+(expected-ids.toSet()).size+" total="+ids.size+" duplicate="+(ids.size-ids.distinct().size)+" error="+f.feedError+" cursor="+mock.lastAfter.takeLast(6)+"\n")
  shot("feed-"+race)
  assertTrue("missing after page",ids.containsAll(expected))
  check(ids.distinct().size==ids.size&&ids.size==expected.size+(if(race)1 else 0))
  if(race)check(mock.id(770001) in ids)
 }
 @Test fun race(){page(true)}
 @Test fun control(){page(false)}
 @Test fun overlay(){
  login()
  val room=f.rooms.first{it.id==mock.id(101)}
  main{f.dismissGuide();f.open(room)}
  waitFor("room"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(1000)
  val first=mock.views
  var ok=false
  main{inspect{n->if(!ok&&n.config.getOrNull(SemanticsProperties.ContentDescription)?.contains("Прикрепить файл")==true)
    ok=n.parent?.config?.getOrNull(SemanticsActions.OnClick)?.action?.invoke()==true}}
  check(ok)
  Thread.sleep(660)
  mock.burst(true,1)
  Thread.sleep(1300)
  main{
   val windows=android.view.inspector.WindowInspector.getGlobalWindowViews().count{it.isShown}
   file("overlay.txt").writeText("windows="+windows+" before="+first+" after="+mock.views+"\n")
   assertEquals(first,mock.views)
  }
 }
 @Test fun empty(){
  mock.posts.removeAll{it.s("channel_id")==mock.id(101)}
  login()
  val room=f.rooms.first{it.id==mock.id(101)}
  main{f.dismissGuide();f.open(room)}
  waitFor("room"){!f.feedBusy&&f.chat?.loaded==true}
  Thread.sleep(650)
  val first=mock.views
  val msg=mock.burst(true,1).first()
  waitFor("first"){f.posts.any{it.id==msg.s("id")}}
  Thread.sleep(1280)
  main{
   file("empty.txt").writeText("count="+f.posts.size+" loaded="+f.chat?.loaded+" fetchedAt="+f.chat?.fetchedAt+" views_before="+first+" after="+mock.views+"\n")
   assertTrue("first unread unconfirmed",mock.views>first)
  }
 }
}
