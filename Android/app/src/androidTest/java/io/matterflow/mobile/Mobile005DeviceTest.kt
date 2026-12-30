package io.matterflow.mobile
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Test
import org.junit.Assert.*
import org.json.JSONArray
class Mobile005DeviceTest {
 val runner=InstrumentationRegistry.getInstrumentation()
 fun main(block:()->Unit){
  var error:Throwable?=null
  runner.runOnMainSync{try{block()}catch(t:Throwable){error=t}}
  error?.let{throw it}
 }
 fun waitFor(label:String,ready:()->Boolean){
  repeat(100){var done=false;main{done=ready()};if(done)return;Thread.sleep(100)}
  fail(label)
 }
 @Test fun mobile005(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa" && Lab.testing)
  lateinit var f:Flow

  main{f=app.flow;f.dismissAlerts()}
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  runner.waitForIdleSync()
  waitFor("initialization"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  mock.parity=false
  mock.users[1].put("first_name","Artem").put("last_name","Kovalev")
  fun shot(label:String){
   Thread.sleep(800)
   if(app.packageName!="io.matterflow.mobile.parityqa"||f.account?.base!=Lab.base)return
   val latch=java.util.concurrent.CountDownLatch(1)
   val out=android.graphics.Bitmap.createBitmap(380,824,android.graphics.Bitmap.Config.ARGB_8888)
   main{
    val win=if(label=="meeting"||label=="ready"){
     fun dialog(view:android.view.View):android.view.Window?{
      (view as? androidx.compose.ui.window.DialogWindowProvider)?.let{return it.window}
      if(view is android.view.ViewGroup)for(n in 0 until view.childCount)dialog(view.getChildAt(n))?.let{return it}
      return null
     }
     android.view.inspector.WindowInspector.getGlobalWindowViews().firstNotNullOfOrNull{dialog(it)}?:ui.window
    }else ui.window
    val out=if(win===ui.window)out else android.graphics.Bitmap.createBitmap(380,(380f*win.decorView.height/win.decorView.width).toInt(),android.graphics.Bitmap.Config.ARGB_8888)
    android.view.PixelCopy.request(win,out,{code->
     if(code==0)app.openFileOutput("qa-$label.png",0).use{out.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}
     latch.countDown()
    },android.os.Handler(android.os.Looper.getMainLooper()))
   }
   latch.await(2,java.util.concurrent.TimeUnit.SECONDS)
  }
  fun login(){
   main{f.login(Lab.base,"demo","demo","","",false)}
   waitFor("login"){f.me==mock.me&&f.live&&f.rooms.isNotEmpty()}
  }
  if(f.account==null)login() else main{check(f.account?.base==Lab.base);f.backHome();f.tab=0}
  waitFor("config & team"){f.rooms.size>1&&f.allowTransfer}
  waitFor("plugin"){f.talkEnabled}
  val root=verifiedRoot(app.resources.openRawResource(R.raw.russian_trusted_root).use{it.readBytes()})
  assertEquals(2,bundledIssuers(app,root).size)
  val room=f.rooms.first{it.id==mock.id(100)}
  val dm=f.rooms.first{it.id==mock.id(101)}
  val clip=android.content.ClipData.newPlainText("test","Подпись")
  clip.addItem(android.content.ClipData.Item(android.net.Uri.parse("content://example.test/one")))
  val material=clipboardMaterial(clip,app.packageName)
  assertEquals("Подпись",material.text)
  assertEquals(1,material.items.size)
  assertTrue(runCatching{clipboardMaterial(android.content.ClipData.newRawUri("test",android.net.Uri.parse("file:///example.png")),app.packageName)}.isFailure)
  main{f.peekId=dm.id}
  waitFor("peek"){f.sideRows.any{it.ch==dm.id}}
  shot("peek")
  assertEquals(0,mock.views)
  main{f.setSide(dm.id);mock.failFeed=true;f.open(room)}
  waitFor("failed"){f.loadFailed}
  Thread.sleep(700)
  assertEquals(0,mock.views)
  main{mock.failFeed=false;f.reload()}
  waitFor("recovery"){!f.feedBusy&&f.posts.isNotEmpty()&&!f.loadFailed}
  waitFor("view"){mock.views>0}
  main{f.editDraft(Draft("Черновик канала"))}
  shot("pinned")
  assertNotNull(f.channelLink(room))
  val decor=ui.window.decorView as android.view.ViewGroup
  lateinit var expanded:androidx.compose.ui.platform.ComposeView
  main{
   expanded=androidx.compose.ui.platform.ComposeView(ui)
   expanded.setContent{
    androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(1.35f,1.05f)){
     androidx.compose.material3.MaterialTheme(colorScheme=flowColors(false,f.selectedTone,false)){
      androidx.compose.material3.Surface{ChatLayout(f)}
     }
    }
   }
   decor.addView(expanded,android.view.ViewGroup.LayoutParams(-1,1150))
  }
  waitFor("wide chat"){f.sideRows.any{it.ch==dm.id}}
  waitFor("second editor"){f.sideDraft(dm)!=null}
  main{f.writeSide(dm,"Ответ во втором чате")}
  Thread.sleep(700)
  val latch=java.util.concurrent.CountDownLatch(1)
  main{
   val out=android.graphics.Bitmap.createBitmap(800,852,android.graphics.Bitmap.Config.ARGB_8888)
   android.view.PixelCopy.request(ui.window,android.graphics.Rect(0,0,1080,1150),out,{code->
    if(code==0)app.openFileOutput("qa-wide.png",0).use{out.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}
    latch.countDown()
   },android.os.Handler(android.os.Looper.getMainLooper()))
  }
  latch.await(2,java.util.concurrent.TimeUnit.SECONDS)
  main{
   decor.removeView(expanded)
   assertEquals("Черновик канала",f.draft.text)
   assertEquals("Ответ во втором чате",f.sideDraft(dm)?.text)
   assertFalse(mock.posts.any{it.s("message")=="Ответ во втором чате"})
   f.sendSide(dm)
  }
  waitFor("send side only"){!f.sending&&f.sideDraft(dm)?.text==""}
  main{
   assertEquals(dm.id,mock.posts.single{it.s("message")=="Ответ во втором чате"}.s("channel_id"))
   assertEquals("Черновик канала",f.draft.text)
  }
  main{f.swapSide()}
  waitFor("swap"){f.chat?.room?.id==dm.id&&!f.feedBusy}
  main{assertEquals(room.id,f.sideId);assertEquals("",f.draft.text);f.swapSide()}
  waitFor("return"){f.chat?.room?.id==room.id&&!f.feedBusy}
  main{assertEquals("Черновик канала",f.draft.text);f.setSide("");f.open(room,mock.root.s("id"),push=true)}
  waitFor("thread"){!f.feedBusy&&f.posts.size>=2}
  waitFor("thread read"){mock.threadAt>0}
  main{
   assertEquals(f.posts.maxOf{it.time}+1,mock.threadAt)
   val state=f.chat!!
   assertTrue(f.canMeet(state))
   f.toggleThreadMute(state.root)
   assertTrue(state.root in f.mutedThreads)
   f.toggleThreadMute(state.root)
   f.meeting=Meeting(state)
  }
  shot("meeting")
  main{f.startMeeting(false);f.startMeeting(true)}
  waitFor("meeting created"){f.meeting?.url!=null}
  val payload=mock.meetingInput!!
  assertEquals(room.id,payload.s("channel_id"))
  assertEquals(mock.root.s("id"),payload.s("root_id"))
  assertFalse(payload.getBoolean("call_everyone"))
  shot("ready")
  main{f.meeting=null;f.backHome()}
  main{ui.finish()}
 }
}
