package io.matterflow.mobile

import android.app.NotificationManager
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class Sync006DeviceTest {
 private val runner=InstrumentationRegistry.getInstrumentation()
 private fun ui(action:()->Unit){
  var error:Throwable?=null
  runner.runOnMainSync{try{action()}catch(e:Throwable){error=e}}
  error?.let{throw it}
 }
 private fun await(label:String,ready:()->Boolean){
  repeat(180){var ok=false;ui{ok=ready()};if(ok)return;Thread.sleep(100)}
  fail(label)
 }
 @Test fun unattended(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  lateinit var f:Flow
  ui{f=app.flow;f.dismissAlerts()}
  val activity=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  val nm=app.getSystemService(NotificationManager::class.java)
  await("start"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  try{
   ui{if(f.account==null)f.login(Lab.base,"demo","demo","","",false)else check(f.account?.base==Lab.base)}
   await("session"){f.me==mock.me&&f.live&&f.rooms.isNotEmpty()}
   ui{f.alerts(true)}
   await("service"){f.background&&f.allowed&&f.live&&f.policyReady}
   ui{activity.moveTaskToBack(true)}
   await("app in background"){!f.foreground}
   mock.burst(true,1)
   await("new unread"){nm.activeNotifications.any{it.id==2}&&f.rooms.any{it.id==mock.id(101)&&it.unread==1}}
   Thread.sleep(8000)
   val start=mock.checkRequests
   mock.members[1].put("msg_count",mock.rooms[1].optInt("total_msg_count")).put("last_viewed_at",mock.rooms[1].optLong("last_post_at"))
   mock.burst(false,1,group=true)
   // No event, no resume and no manual refresh. Verify both directions at once.
   for(second in 1..160){
    Thread.sleep(1000)
    var ok=false
    ui{
     ok=!f.foreground&&f.rooms.any{it.id==mock.id(101)&&it.unread==0}&&f.rooms.any{it.id==mock.id(107)&&it.unread==1}&&
      nm.activeNotifications.filter{it.id==2}.singleOrNull()?.notification?.`when`==mock.rooms[7].optLong("last_post_at")
    }
    if(ok){
     assertTrue(mock.checkRequests-start in 1..2)
     return
    }
   }
   fail("Unattended check did not reconcile after a missed read and a missed post")
  }finally{ui{f.alerts(false);activity.finish()}}
 }
 @Test fun serviceRecovery(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  lateinit var f:Flow
  ui{f=app.flow;f.dismissAlerts()}
  val activity=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  val nm=app.getSystemService(NotificationManager::class.java)
  await("start"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  val intent=android.content.Intent(app,ConnectionService::class.java)
  try{
   ui{if(f.account==null)f.login(Lab.base,"demo","demo","","",false)else check(f.account?.base==Lab.base)}
   await("session"){f.me==mock.me&&f.live&&f.rooms.isNotEmpty()}
   ui{f.alerts(true)}
   await("service"){f.background&&f.policyReady}
   ui{app.stopService(intent)}
   await("stopped"){!f.background}
   // Invoke the receiver entry point only. Never reboot or force-idle the user's phone.
   ui{NoticeBoot().onReceive(app,android.content.Intent(android.content.Intent.ACTION_BOOT_COMPLETED))}
   await("restore"){f.background&&f.live&&NoticeBackup.scheduled(app)}
   ui{activity.moveTaskToBack(true)}
   await("background"){!f.foreground}
   ui{app.stopService(intent)}
   await("stopped with socket closed"){!f.background&&!f.live}
   mock.burst(false,1)
   kotlinx.coroutines.runBlocking{ kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main){ f.backupCheck() } }
   await("backup without socket"){!f.live&&nm.activeNotifications.any{it.id==2}}
   ui{
    f.alerts(false)
    NoticeBoot().onReceive(app,android.content.Intent(android.content.Intent.ACTION_MY_PACKAGE_REPLACED))
   }
   Thread.sleep(800)
   ui{assertFalse(f.background);assertFalse(NoticeBackup.scheduled(app))}
  }finally{ui{f.alerts(false);activity.finish()}}
 }
 @Test fun crossDevice(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  val nm=app.getSystemService(NotificationManager::class.java)
  fun visible()=nm.activeNotifications.filter{it.id==2}
  lateinit var f:Flow
  ui{f=app.flow;f.dismissAlerts()}
  val activity=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  await("start"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  val ch=mock.id(101)
  fun dm()=f.rooms.first{it.id==ch}
  fun remoteRead(index:Int){
   val r=mock.rooms[index]
   mock.members[index].put("msg_count",r.optInt("total_msg_count")).put("mention_count",0)
    .put("last_viewed_at",r.optLong("last_post_at"))
  }
  fun signal(event:String,data:org.json.JSONObject){
   assertTrue(mock.socket!!.send(obj("event" to event,"data" to data,"broadcast" to obj("user_id" to mock.me)).toString()))
  }
  try{
   ui{
    if(f.account==null)f.login(Lab.base,"demo","demo","","",false)else check(f.account?.base==Lab.base)
   }
   await("login"){f.me==mock.me&&f.live&&f.rooms.isNotEmpty()&&!f.guide}
   ui{f.alerts(true)}
   await("foreground service"){f.background&&f.allowed&&f.live&&f.policyReady&&NoticeBackup.scheduled(app)}
   ui{activity.moveTaskToBack(true)}
   Thread.sleep(1300)
   mock.burst(true,2)
   await("background notice"){visible().size==1}
   await("background badge"){dm().unread==2}
   remoteRead(1);remoteRead(0)
   mock.readFailures=1
   val at=mock.checkRequests
   repeat(10){signal("multiple_channels_viewed",obj("channel_times" to obj(ch to mock.rooms[1].optLong("last_post_at"),mock.id(100) to mock.now)))}
   await("retry after 503"){mock.checkRequests>=at+2&&dm().unread==0&&f.rooms.first{it.id==mock.id(100)}.unread==0&&visible().isEmpty()}
   assertTrue(mock.checkRequests-at<=3)
   mock.burst(false,1)
   ui{f.verifyConnection()}
   await("restore skipped post"){dm().unread==1&&visible().size==1}
   remoteRead(1)
   signal("channel_viewed",obj("user_id" to mock.me,"channel_id" to ch))
   await("single read"){dm().unread==0&&visible().isEmpty()}
   val recent=mock.burst(true,1).first()
   await("incoming after read"){visible().size==1}
   recent.put("message","edited")
   mock.event("post_edited","post",recent)
   await("edit"){visible().any{(it.notification.extras.getParcelableArray(android.app.Notification.EXTRA_MESSAGES)?.lastOrNull() as? android.os.Bundle)?.getCharSequence("text")?.toString()=="edited"}}
   recent.put("delete_at",System.currentTimeMillis())
   mock.event("post_deleted","post",recent)
   await("delete"){visible().isEmpty()}
   remoteRead(1)
   mock.socket!!.close(1000,"test")
   await("lost link"){!f.live}
   mock.burst(false,1)
   await("recovered socket"){f.live&&dm().unread==1&&visible().size==1}
   remoteRead(1)
   ui{f.verifyConnection()}
   await("missing read event"){dm().unread==0&&visible().isEmpty()}
   val root=mock.root.s("id")
   val row=obj("id" to root,"post" to mock.root,"reply_count" to 4,"last_reply_at" to mock.now,"unread_replies" to 2)
   mock.threadResult=obj("threads" to JSONArray().put(row))
   ui{f.discussions()}
   await("thread loaded"){f.topics.any{it.root.id==root&&it.unread==2}}
   ui{f.read(f.rooms.first{it.id==mock.id(102)})}
   await("channel view"){mock.collapsedView}
   ui{assertEquals(2,f.topics.first{it.root.id==root}.unread)}
   row.put("unread_replies",0).put("last_viewed_at",mock.now)
   signal("thread_read_changed",obj("thread_id" to root))
   await("thread read"){f.topics.first{it.root.id==root}.unread==0}
   // A reply was posted without a WebSocket notification while the channel itself is read.
   val parent=mock.posts.first{it.s("channel_id")==ch&&it.s("root_id").isEmpty()&&it.optLong("delete_at")==0L}
   val rid=parent.s("id")
   val time=System.currentTimeMillis()
   mock.posts.add(0,obj("id" to mock.id(800801),"channel_id" to ch,"root_id" to rid,
      "user_id" to mock.id(2),"message" to "reply","create_at" to time))
   val missing=obj("id" to rid,"post" to parent,"reply_count" to 1,"last_reply_at" to time,"unread_replies" to 1,"last_viewed_at" to (time-5000))
   mock.threadResult=obj("threads" to JSONArray().put(missing))
   ui{f.networkRestored()}
   await("missed thread notice"){visible().any{it.notification.`when`==time}}
   signal("channel_viewed",obj("channel_id" to ch))
   Thread.sleep(3900)
   assertTrue("channel must preserve the thread",visible().any{it.notification.`when`==time})
   missing.put("unread_replies",0).put("last_viewed_at",time+1)
   signal("thread_read_changed",obj("thread_id" to rid))
   await("thread notification dismissed"){visible().isEmpty()}
   ui{f.alerts(false)}
   await("disable"){!f.background&&!NoticeBackup.scheduled(app)&&visible().isEmpty()}
  }finally{ui{f.alerts(false);activity.finish()}}
 }
}
