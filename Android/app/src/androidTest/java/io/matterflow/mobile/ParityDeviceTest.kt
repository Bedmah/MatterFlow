package io.matterflow.mobile
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Test
import org.junit.Assert.*
import org.json.JSONArray
class ParityDeviceTest {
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
 @Test fun mobileParity(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa" && Lab.testing)
  lateinit var f:Flow

  main{f=app.flow;f.dismissAlerts()}
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  runner.waitForIdleSync()
  waitFor("initialization"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  mock.parity=true
  mock.users[1].put("first_name","Artem").put("last_name","Kovalev")
  fun shot(label:String){
   Thread.sleep(800)
   if(app.packageName!="io.matterflow.mobile.parityqa"||f.account?.base!=Lab.base)return
   val latch=java.util.concurrent.CountDownLatch(1)
   val out=android.graphics.Bitmap.createBitmap(380,824,android.graphics.Bitmap.Config.ARGB_8888)
   main{
    android.view.PixelCopy.request(ui.window,out,{code->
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
  login()
  waitFor("config & team"){f.rooms.size>1&&f.allowTransfer}
  val original=android.graphics.Bitmap.createBitmap(320,480,android.graphics.Bitmap.Config.ARGB_8888)
  original.eraseColor(android.graphics.Color.WHITE)
  val result=annotatedCopy(original,listOf(
   PhotoMark(0,androidx.compose.ui.geometry.Offset(10f,40f),androidx.compose.ui.geometry.Offset(110f,240f)),
   PhotoMark(2,androidx.compose.ui.geometry.Offset(24f,44f),androidx.compose.ui.geometry.Offset(46f,80f))))
  val copy=android.graphics.BitmapFactory.decodeByteArray(result,0,result.size)
  assertEquals(100,copy.width);assertEquals(200,copy.height);assertEquals(android.graphics.Color.WHITE,original.getPixel(24,44))
  assertNotEquals(android.graphics.Color.WHITE,copy.getPixel(14,4))
  main{f.names.update(NameChoice(1,true,true));f.discussions()}
  waitFor("60 discussions"){f.topics.size==60&&f.topicCursor.isNotEmpty()&&!f.topicBusy}
  main{f.discussions(true)}
  waitFor("61 discussions"){f.topics.size==61&&f.topicCursor.isEmpty()}
  main{f.collection(true)}
  waitFor("80 bookmarks"){f.pins.size==80&&f.savedNext==1&&!f.collectionBusy}
  main{f.collection(true,true)}
  waitFor("81 bookmarks"){f.pins.size==81&&f.savedNext==0}
  main{f.backHome()}
  val demo=mock.id(777)
  main{
   f.names.update(NameChoice(1,true,true))
   f.names.accept(person(obj("id" to demo,"username" to "test777","first_name" to "Artem","last_name" to "Kovalev")))
   f.tab=3
  }
  waitFor("off-thread Cyrillic"){f.people[demo]?.name=="Артём Ковалёв"}
  main{f.names.server(obj("ShowFullName" to false));assertEquals("test777",f.people[demo]?.name);f.names.server(obj("ShowFullName" to true))}
  waitFor("policy restore"){f.people[demo]?.name=="Артём Ковалёв"}
  main{f.tab=0}
  waitFor("chat list name"){f.people[mock.id(2)]?.name=="Артём Ковалёв"}
  main{f.labelUser(demo,"Мой контакт");assertEquals("Мой контакт",f.people[demo]?.name);f.labelUser(demo,"")}
  waitFor("alias cleared"){f.people[demo]?.name=="Артём Ковалёв"}
  main{f.guide=true}
  Thread.sleep(800)
  main{f.dismissGuide()}
  shot("name")
  main{f.profile=f.people[demo]}
  Thread.sleep(800)
  main{
   f.profile=null;f.tab=0
   f.jiraHost=Lab.base;f.jira=Api(Lab.base,"fake",true)
   f.board.restore(obj("link" to true,"fields" to "customfield_2"))
  }
  waitFor("two synthetic issues"){f.issues.size==2&&f.board.issueGroups.singleOrNull()?.tickets?.size==2&&f.board.links[mock.id(2)]?.size==2}
  main{f.folder="jira"}
  Thread.sleep(450)
  shot("jira")
  Thread.sleep(800)
  main{assertEquals("jira",f.folder);f.board.filters(groups=false)}
  Thread.sleep(500)
  main{
   f.board.reset();f.jira?.close();f.jira=null;f.jiraHost="";f.folder="all"
   f.open(f.rooms.first())
  }
  waitFor("chat loaded"){f.posts.isNotEmpty()}
  main{f.mention("lab_group")}
  waitFor("group mention"){f.tag?.s("id")==mock.id(771)}
  Thread.sleep(400)
  main{f.tag=null}
  val posts=mock.posts.size
  main{f.notice(android.content.Intent(android.content.Intent.ACTION_VIEW,android.net.Uri.parse(Lab.base.replace("http://","mattermost://")+"/studio/pl/"+mock.id(23))))
   assertEquals(mock.id(23),f.externalLink?.value);f.externalLink=null}
  main{
   val from=f.posts.first{!it.deleted}
   f.editDraft(Draft(text="source"))
   val dest=f.rooms.first{it.id!=from.ch}
   f.open(dest);f.editDraft(Draft(text="Посмотрите, пожалуйста"))
   f.forward=from.copy(files=listOf(FileRef(mock.id(123456),"Тест 1.gif",10L,true,"image/gif")));f.forwardFiles=true
   f.forwardTo(dest)
  }
  waitFor("attachment draft"){f.draft.text=="Посмотрите, пожалуйста"&&f.draft.files.singleOrNull()?.name=="Тест 1.gif"}
  shot("draft")
  main{assertTrue(f.localDrafts().size>=2);f.importText(Working(f.chat!!.room.id,"","из Mattermost",0,1,false))}
  waitFor("server draft appended"){f.draft.text.endsWith("из Mattermost")&&f.draft.files.size==1}
  Thread.sleep(3200);main{assertEquals(posts,mock.posts.size);f.backHome()}
  main{val s=f.account!!;f.select(s.copy(user=person(mock.users[1]),key="second"))}
  waitFor("second"){f.sessions.size==2&&f.live&&f.me==mock.id(2)}
  main{assertTrue(f.names.aliases.isEmpty());assertFalse(f.names.choice.translate);f.tab=2}
  Thread.sleep(500)
  main{f.logout()}
  Thread.sleep(500)
  runner.waitForIdleSync()
  main{assertFalse(ui.isDestroyed || ui.isFinishing)}
  waitFor("return to primary"){f.me==mock.me&&f.live&&f.sessions.size==1&&mock.logoutCount==1}
  waitFor("primary persisted"){JSONArray(f.store.read("accounts")).length()==1}
  main{f.tab=2}
  Thread.sleep(500)
  main{f.logout()}
  Thread.sleep(500)
  runner.waitForIdleSync()
  main{assertFalse(ui.isDestroyed || ui.isFinishing)}
  waitFor("last account"){f.account==null&&f.sessions.isEmpty()&&!f.live&&!f.background&&f.api==null&&mock.logoutCount==2}
  waitFor("store cleared"){f.store.read("accounts")=="[]"}
  lateinit var restored:Flow
  main{restored=Flow(app)}
  waitFor("restart"){!restored.loading&&restored.account==null&&restored.sessions.isEmpty()}
  login()
  main{f.logout(expired=true)}
  waitFor("session expired"){f.sessions.isEmpty()&&!f.live&&f.store.read("accounts")=="[]"}
  Thread.sleep(800)
  assertEquals(2,mock.logoutCount)
  main{ui.finish()}
 }
}
