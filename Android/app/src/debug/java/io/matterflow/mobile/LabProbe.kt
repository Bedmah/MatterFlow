package io.matterflow.mobile

import android.app.*
import android.os.*
import android.util.Log

/** Shell-only, synthetic server. There is no receiver or probe in release builds. */
class LabProbe:Activity(){
 override fun onCreate(state:Bundle?){
  super.onCreate(state)
  val app=application as FlowApp
  val flow=app.flow
  val mode=intent.getStringExtra("mode")
  val timer=Handler(Looper.getMainLooper())
  if(mode in setOf("directEditor","longEditor","shortEditor","checkText","emptyEditor","formatEditor")){
   val fixture=Lab.fixture
   if(fixture!=null&&flow.account?.base==Lab.base){
    val room=flow.rooms.firstOrNull{it.id==fixture.id(101)}
    if(room!=null){
     val bulk=(1..90).joinToString("\n"){"Строка "+it+" · Проверка прокрутки текста 🙂"}+"\nПревет, helo!"
     if(mode=="directEditor")flow.open(room)
     else if(mode=="checkText"){
      val ok=fixture.posts.any{it.s("channel_id")==room.id&&it.s("user_id")==fixture.me&&it.s("message")==bulk}
      Log.i("MFLayout","long message exact=$ok length="+bulk.length+" cleared="+flow.draft.text.isEmpty())
     }else if(flow.chat?.room?.id==room.id){
      val text=when(mode){
       "longEditor"->bulk
       "shortEditor"->"Превет, мир! Hello, wrold!"
       "formatEditor"->"## План встречи\n**Пример** и _курсив_\n~~Старая версия~~\n- Проверка текста\n- [Ссылка](https://example.test)\n> Цитата\n\n1. Код в строке `text`\n```\nval a = 1\n```"
       else->""
      }
      flow.editDraft(Draft(text))
     }
    }
   }
   finish();return
  }
  val manager=getSystemService(NotificationManager::class.java)
  if(mode in setOf("addSecond","leaveSecond","sessionCheck")){
   val fixture=Lab.fixture
   val s=flow.account
   if(fixture!=null&&(s==null||s.base==Lab.base)){
    if(mode=="addSecond"&&s!=null&&s.user.id==fixture.me)
     flow.select(s.copy(user=person(fixture.users[1]),key="second"))
    if(mode=="leaveSecond"&&s?.key=="second")flow.logout()
    timer.postDelayed({
     val accounts=flow.sessions
     val snapshot=org.json.JSONArray(accounts.map{it.encoded()}).toString()
     val status="count="+accounts.size+" primary="+(flow.me==fixture.me)+" live="+flow.live+" service="+flow.background+" logoutPosts="+fixture.logoutCount
     kotlin.concurrent.thread{
      Log.i("MFNotice",status+" stored="+(flow.store.read("accounts")==snapshot))
     }
     finish()
    },1100)
   }else finish()
   return
  }
  if(mode=="noticeSetup"){
   if(flow.account==null&&!flow.loading)flow.login(Lab.base,"demo","demo","","",false)
   timer.postDelayed({
    if(flow.account?.base==Lab.base){
     flow.alerts(true)
     flow.configureNotices(NoticeMode.FULL)
     Log.i("MFNotice","ready="+flow.live+" rooms="+flow.rooms.size+" allowed="+flow.allowed)
    }
    finish()
   },1200)
   return
  }
  if(mode=="connectionChannel"){openNotificationChannel(SERVICE_CHANNEL);finish();return}
  if(mode in setOf("burst","offlineBurst","dismiss","redact","groupBurst","allChannel","mutedChannel","sender","erase","remoteRead","threadBurst")){
   val f=Lab.fixture
   if(f==null||flow.account?.base!=Lab.base){Log.i("MFNotice","lab unavailable");finish();return}
   val target=mode!!
   val before=flow.live
   flow.configureNotices(when(target){"redact"->NoticeMode.HIDDEN;"sender"->NoticeMode.SENDER;else->NoticeMode.FULL})
   moveTaskToBack(true);finish()
   timer.postDelayed({
    when(target){
     "allChannel","mutedChannel"->{
      f.socket?.send(obj("event" to "user_updated","data" to obj("user" to f.users.first().put("notify_props",obj("push" to if(target=="allChannel")"all" else "none")).toString())).toString())
      f.burst(true,2,channel=true)
     }
     "offlineBurst"->{
      f.socket?.close(1000,"simulation")
      timer.postDelayed({f.burst(false,3)},270)
     }
     "dismiss"->{
      manager.activeNotifications.filter{it.id==2}.forEach{it.notification.deleteIntent?.send();manager.cancel(it.tag,it.id)}
      timer.postDelayed({f.burst(true,1)},410)
     }
     "remoteRead"->f.socket?.send(obj("event" to "channel_viewed","data" to obj("channel_id" to f.id(101),"user_id" to f.me)).toString())
     "threadBurst"->f.burst(false,2).forEach{f.event("posted","post",it.put("root_id",f.id(9900)))}
     "erase"->{
      val list=f.burst(true)
      timer.postDelayed({f.event("post_deleted","post",list[1].put("delete_at",System.currentTimeMillis()))},600)
     }
     else->f.burst(true,4,target=="groupBurst")
    }
   },550)
   timer.postDelayed({
    val notices=manager.activeNotifications.filter{it.id==2}.map{it.notification}
    val report=notices.joinToString(";"){n->
     val style=Notification.MessagingStyle::class.java.name==n.extras.getString(Notification.EXTRA_TEMPLATE)
     val lines=n.extras.getParcelableArray(Notification.EXTRA_MESSAGES)?.mapNotNull{it as? Bundle}.orEmpty()
     val avatars=lines.count{(it.getParcelable("sender_person") as? android.app.Person)?.icon!=null}
     val safe=n.publicVersion?.extras
     val redacted=n.visibility==Notification.VISIBILITY_PRIVATE&&safe?.getCharSequence(Notification.EXTRA_TITLE)=="MatterFlow"&&safe.getCharSequence(Notification.EXTRA_TEXT)=="Новое сообщение"
     val order=lines.map{it.getLong("time")}.zipWithNext().all{it.first<=it.second}
     val hidden=if(target=="redact")lines.isEmpty()&&n.getLargeIcon()==null&&n.extras.getCharSequence(Notification.EXTRA_TEXT)=="Новое сообщение"
      else if(target=="sender")lines.all{it.getCharSequence("text")=="Новое сообщение"} else redacted
     "style=$style messages="+lines.size+" avatars=$avatars ordered=$order private=$redacted modeOK=$hidden"
    }
    Log.i("MFNotice","$target live=$before/"+flow.live+" service="+flow.background+" cards="+notices.size+" "+report)
   },if(target=="offlineBurst")5100 else 2550)
   return
  }
  if(mode in setOf("typing","typingGroup","typingThread","typingHere","typingKeyboard","typingLong")){
   val state=flow.chat
   val fixture=Lab.fixture
   if(state!=null&&fixture!=null){
    val channel=state.room.id
    val peer=state.room.peer.ifEmpty{fixture.id(2)}
    val root=if(mode=="typingThread")fixture.id(1003) else state.root
    val dataOnly=mode=="typingHere"
    fun send(id:String){
     val data=obj("user_id" to id,(if(mode=="typingThread"||dataOnly)"root_id" else "parent_id") to root)
     val broadcast=obj()
     if(dataOnly)data.put("channel_id",channel) else broadcast.put("channel_id",channel)
     fixture.socket?.send(obj("event" to "typing","data" to data,"broadcast" to broadcast).toString())
    }
    timer.postDelayed({
     if(mode=="typingLong")flow.people[peer]=Person(peer,"example","Александра Александровна Оченьдлиннаяфамилия Дополнительное имя")
     send(peer)
     if(mode=="typingGroup"){send(fixture.id(3));send(fixture.id(4))}
    },if(mode=="typingKeyboard")3500L else 350L)
   }
   finish();return
  }
  if(mode in setOf("updateReady","updateSame","updateMissing")){
   Lab.fixture?.apply{
    updateCode=if(mode=="updateMissing")404 else 200
    androidRelease=if(mode=="updateReady")"0.0.3" else BuildConfig.VERSION_NAME
   }
   finish();return
  }
  if(mode=="peerRead"){Lab.fixture?.peerRead=true;finish();return}
  if(mode=="remotePin"){Lab.fixture?.remotePin();finish();return}
  if(mode=="join"){Lab.fixture?.join();finish();return}
  if(mode=="tap"){
   manager.activeNotifications.firstOrNull{it.id==2}?.notification?.contentIntent?.send()
   finish();return
  }
  if(mode=="close")getSystemService(ActivityManager::class.java).appTasks.forEach{it.finishAndRemoveTask()} else {moveTaskToBack(true);finish()}
  if(mode=="reconnect")timer.postDelayed({Lab.fixture?.socket?.close(1000,"lab")},650)
  timer.postDelayed({
   val socket=Lab.fixture?.socket
   Log.i("MF_LAB_CHECK","mode="+mode+" online="+flow.live+" foregroundService="+flow.background+" socket="+(socket!=null)+" tasks="+app.getSystemService(ActivityManager::class.java).appTasks.size)
   Lab.fixture?.simulate()
  },if(mode=="reconnect")3200L else 1200L)
  timer.postDelayed({
   val n=manager.activeNotifications.singleOrNull{it.id==2}?.notification
   val title=if(flow.noticeMode==NoticeMode.HIDDEN)"MatterFlow" else "Ева Лесова"
   val body=if(flow.noticeMode==NoticeMode.FULL)"Фоновая проверка" else "Новое сообщение"
   val safe=n?.publicVersion?.extras
   val redacted=n?.visibility==Notification.VISIBILITY_PRIVATE&&safe?.getCharSequence(Notification.EXTRA_TITLE)=="MatterFlow"&&safe.getCharSequence(Notification.EXTRA_TEXT)=="Новое сообщение"
   val match=n?.extras?.getCharSequence(Notification.EXTRA_TITLE)==title&&n.extras.getCharSequence(Notification.EXTRA_TEXT)==body
   Log.i("MF_LAB_CHECK","preview="+flow.noticeMode+" contents="+match+" redacted="+redacted)
   Log.i("MF_LAB_CHECK","notices="+manager.activeNotifications.count{it.id==2}+" service="+manager.activeNotifications.count{it.id==6001})
  },if(mode=="reconnect")4800L else 2400L)
 }
}

