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
    androidRelease=if(mode=="updateReady")"0.0.2" else "0.0.1"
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
   val match=n?.extras?.getCharSequence(Notification.EXTRA_TITLE)==title&&n.extras.getCharSequence(Notification.EXTRA_TEXT)==body&&n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT)==body
   Log.i("MF_LAB_CHECK","preview="+flow.noticeMode+" contents="+match+" redacted="+redacted)
   Log.i("MF_LAB_CHECK","notices="+manager.activeNotifications.count{it.id==2}+" service="+manager.activeNotifications.count{it.id==6001})
  },if(mode=="reconnect")4800L else 2400L)
 }
}

