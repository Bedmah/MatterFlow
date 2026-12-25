package io.matterflow.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.*
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.geometry.Offset
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Test
import org.junit.Assert.*
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class AttachmentDeviceTest{
 private val runner=InstrumentationRegistry.getInstrumentation()
 private fun main(block:()->Unit){
  var error:Throwable?=null
  runner.runOnMainSync{try{block()}catch(t:Throwable){error=t}}
  error?.let{throw it}
 }
 private fun waitFor(label:String,predicate:()->Boolean){
  repeat(80){var ok=false;main{ok=predicate()};if(ok)return;Thread.sleep(100)}
  fail(label)
 }
 @OptIn(androidx.compose.ui.InternalComposeUiApi::class)
 private fun click(label:String){
  repeat(25){
   Thread.sleep(120)
   var clicked=false
   main{
    fun find(node:androidx.compose.ui.semantics.SemanticsNode):Boolean{
     val config=node.config
     val texts=config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text).orEmpty().map{it.text}
     val desc=config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.ContentDescription).orEmpty()
     if(label in texts||label in desc){
      val action=config.getOrNull(androidx.compose.ui.semantics.SemanticsActions.OnClick)?.action
      if(action!=null&&action())return true
     }
     return node.children.any{find(it)}
    }
    fun visit(view:android.view.View):Boolean{
     if(view is androidx.compose.ui.platform.ViewRootForTest&&find(view.semanticsOwner.rootSemanticsNode))return true
     if(view is android.view.ViewGroup)for(i in 0 until view.childCount)if(visit(view.getChildAt(i)))return true
     return false
    }
    clicked=android.view.inspector.WindowInspector.getGlobalWindowViews().asReversed().any{visit(it)}
   }
   if(clicked)return
  }
  fail("UI: "+label)
 }
 @Test fun optics(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  val f=app.flow
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  fun shot(label:String){
   Thread.sleep(1100)
   check(f.account?.base==Lab.base)
   val latch=CountDownLatch(1)
   main{
    val decor=ui.window.decorView
    val out=Bitmap.createBitmap(decor.width,decor.height,Bitmap.Config.ARGB_8888)
    android.view.PixelCopy.request(ui.window,out,{code->
     if(code==0)app.openFileOutput("qa-$label.png",0).use{out.compress(Bitmap.CompressFormat.PNG,100,it)}
     latch.countDown()
    },Handler(Looper.getMainLooper()))
   }
   assertTrue(latch.await(5,TimeUnit.SECONDS))
   assertTrue(app.getFileStreamPath("qa-$label.png").length()>1000)
  }
  waitFor("lab"){Lab.fixture!=null&&!f.loading}
  main{f.dismissAlerts();f.login(Lab.base,"demo","demo","","",false)}
  waitFor("synthetic chats"){f.rooms.size>=10&&f.policyReady}
  main{
   f.dark=2;f.badgeStyle(true,true)
   f.rules(f.smart.copy(badges=mapOf("*" to Badge.SPLIT)))
  }
  Thread.sleep(1000)
  shot("split")
  main{f.rules(f.smart.copy(badges=emptyMap()))}
  check(f.compactDefault&&f.smart.mode("all",true,f.compactDefault)==Badge.COMPACT)
  shot("compact")
  main{
   f.dark=1
   val long=Folder("long","Планирование и координация проекта на следующий квартал",f.rooms.map{it.id},"custom")
   f.folders=f.folders+long
   f.rules(f.smart.copy(order=listOf("all","long","new")))
  }
  shot("long")
  main{f.page="appearance"}
  shot("look")
  main{
   f.dark=GRAPHITE
   f.appearance(f.look.copy(mode=NoticeMode.TEXT,grouping=Bundling.SINGLE,actions=false))
  }
  shot("text")
  main{f.page="smart"}
  shot("options")
  main{ui.finish()}
 }
 @Test fun isolatedPreferences(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  val f=app.flow
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  waitFor("lab"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  app.getSharedPreferences("options",0).edit().putBoolean("folder.badge",false).putBoolean("folder.messages",true).putString("noticeMode","SENDER").apply()
  main{f.dismissAlerts();f.login(Lab.base,"demo","demo","","",false)}
  waitFor("rooms"){f.rooms.isNotEmpty()&&f.folders.any{it.type=="custom"}}
  main{
   val first=f.account!!
   assertFalse(f.showBadges);assertTrue(f.messageBadges);assertEquals(NoticeMode.SENDER,f.effectiveMode)
   f.badgeStyle(true,false)
   f.appearance(f.look.copy(mode=NoticeMode.HIDDEN))
   f.quiet.pause(15)
   val home=f.folders.first{it.type=="custom"}
   val r=f.rooms.first{it.id in home.ids}
   val original=f.folders
   f.togglePin(r,"all");f.togglePin(r,home.id)
   assertFalse(f.savingFolder)
   assertEquals(original,f.folders)
   assertEquals(r.id,f.sortedRows("all",f.rooms).first().id)
   assertEquals(1,f.sortedRows("all",f.rooms).count{it.id==r.id})
   f.askFavorite(r);assertNotNull(f.favoritePrompt);f.favoritePrompt=null
   for(next in listOf(first.copy(user=person(mock.users[1]),key="second"),first.copy(team=mock.id(501)))){
    f.select(next)
    assertFalse(f.showBadges);assertTrue(f.messageBadges)
    assertEquals(NoticeMode.SENDER,f.effectiveMode)
    assertFalse(f.quiet.muted());assertTrue(f.smart.pins.isEmpty())
    f.select(first)
    assertTrue(f.showBadges);assertFalse(f.messageBadges)
    assertEquals(NoticeMode.HIDDEN,f.effectiveMode)
    assertTrue(f.quiet.muted());assertEquals(listOf(r.id),f.smart.pins["all"])
    assertEquals(listOf(r.id),f.smart.pins[home.id])
   }
   ui.finish()
  }
 }
 @Test fun recoveringMentions(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  if(Build.VERSION.SDK_INT>=33)runner.uiAutomation.grantRuntimePermission(app.packageName,android.Manifest.permission.POST_NOTIFICATIONS)
  val nm=app.getSystemService(android.app.NotificationManager::class.java)
  val f=app.flow
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  fun notices()=nm.activeNotifications.filter{it.id==2}.map{it.notification}
  waitFor("lab"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  mock.users.first().put("notify_props",obj("push" to "all"))
  main{f.dismissAlerts();f.login(Lab.base,"demo","demo","","",false)}
  waitFor("online"){f.live&&f.policyReady&&f.rooms.isNotEmpty()}
  main{
   f.alerts(true)
   f.rules(f.smart.copy(notify=mapOf("channels" to Delivery.MENTIONS)))
  }
  waitFor("service"){f.allowed&&f.background}
  mock.socket!!.close(1000,"gap")
  waitFor("offline"){!f.live}
  synchronized(mock){
   mock.burst(false,3,channel=true)
   mock.members[0].put("mention_count",1)
  }
  waitFor("mention after reconnect"){f.live&&notices().size==1}
  val card=notices().single()
  val style=android.app.Notification.Builder.recoverBuilder(app,card).style as android.app.Notification.MessagingStyle
  assertEquals(listOf("Есть непрочитанные упоминания"),style.messages.map{it.text.toString()})
  assertEquals(listOf("Прочитано"),card.actions.map{it.title.toString()})
  main{f.appearance(f.look.copy(avatars=false,actions=false,secret=true,grouping=Bundling.SINGLE))}
  mock.burst(true,2)
  waitFor("two unique cards"){notices().size==2}
  for(n in notices()){
   assertTrue(n.actions==null||n.actions.isEmpty())
   assertNull(n.getLargeIcon())
   assertEquals(android.app.Notification.VISIBILITY_SECRET,n.visibility)
   val m=(android.app.Notification.Builder.recoverBuilder(app,n).style as android.app.Notification.MessagingStyle).messages.single()
   assertNull(m.senderPerson?.icon)
  }
  main{f.appearance(f.look.copy(grouping=Bundling.ACCOUNT,mode=NoticeMode.TEXT))}
  mock.burst(true,1);mock.burst(true,1,group=true)
  waitFor("grouped chats"){notices().size==2&&nm.activeNotifications.any{it.id==6}}
  assertEquals(1,notices().map{it.group}.distinct().size)
  for(n in notices()){
   val m=(android.app.Notification.Builder.recoverBuilder(app,n).style as android.app.Notification.MessagingStyle).messages.single()
   assertEquals("MatterFlow",m.senderPerson!!.name.toString())
  }
  main{f.alerts(false);ui.finish()}
 }
 @Test fun notificationActions(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  if(Build.VERSION.SDK_INT>=33)runner.uiAutomation.grantRuntimePermission(app.packageName,android.Manifest.permission.POST_NOTIFICATIONS)
  val nm=app.getSystemService(android.app.NotificationManager::class.java)
  val f=app.flow
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  fun notice()=nm.activeNotifications.singleOrNull{it.id==2}?.notification
  try{
   waitFor("lab"){Lab.fixture!=null&&!f.loading}
   val mock=Lab.fixture!!
   main{f.dismissAlerts();f.login(Lab.base,"demo","demo","","",false)}
   waitFor("session"){f.live&&f.policyReady&&f.rooms.isNotEmpty()}
   main{f.configureNotices(NoticeMode.FULL);f.alerts(true)}
   waitFor("service"){f.allowed&&f.background}
   mock.burst(true,2)
   waitFor("single card"){notice()?.actions?.size==2}
   val card=notice()!!
   val style=android.app.Notification.Builder.recoverBuilder(app,card).style as android.app.Notification.MessagingStyle
   assertEquals(2,style.messages.size)
   val reply=card.actions.single{it.title=="Ответить"}
   val data=android.content.Intent()
   android.app.RemoteInput.addResultsToIntent(reply.remoteInputs,data,Bundle().apply{putCharSequence("answer","local reply")})
   reply.actionIntent.send(app,0,data)
   waitFor("reply once"){synchronized(mock){mock.posts.count{it.s("message")=="local reply"}==1}&&notice()==null}
   val posts=mock.burst(true,1)
   val channel=posts.first().s("channel_id")
   waitFor("new card"){notice()!=null}
   notice()!!.actions.single{it.title=="Прочитано"}.actionIntent.send()
   waitFor("read on server"){notice()==null&&synchronized(mock){
    mock.members.first{it.s("channel_id")==channel}.optInt("msg_count")==mock.rooms.first{it.s("id")==channel}.optInt("total_msg_count")
   }}
   main{f.quiet.pause(15)}
   mock.burst(true,1);Thread.sleep(1500)
   assertNull(notice())
  }finally{main{f.quiet.pause(0);f.alerts(false);f.logout(expired=true);ui.finish()}}
 }
 @Test fun connectionGuide(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  if(Build.VERSION.SDK_INT>=33)runner.uiAutomation.grantRuntimePermission(app.packageName,android.Manifest.permission.POST_NOTIFICATIONS)
  val expected=app.channelSettingsIntent(SERVICE_CHANNEL)
  assertEquals(android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS,expected.action)
  assertEquals(app.packageName,expected.getStringExtra(android.provider.Settings.EXTRA_APP_PACKAGE))
  assertEquals("connection",expected.getStringExtra(android.provider.Settings.EXTRA_CHANNEL_ID))
  assertNotEquals(CHAT_CHANNEL,SERVICE_CHANNEL)
  val manager=app.getSystemService(android.app.NotificationManager::class.java)
  val chatImportance=manager.getNotificationChannel(CHAT_CHANNEL).importance
  val f=app.flow
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  val captured=java.util.concurrent.atomic.AtomicReference<android.content.Intent>()
  val monitor=object:android.app.Instrumentation.ActivityMonitor(){
   override fun onStartActivity(intent:android.content.Intent):android.app.Instrumentation.ActivityResult?{
    if(intent.action!=android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)return null
    captured.set(intent)
    return android.app.Instrumentation.ActivityResult(android.app.Activity.RESULT_CANCELED,null)
   }
  }
  runner.addMonitor(monitor)
  try{
   waitFor("lab"){Lab.fixture!=null&&!f.loading&&f.allowed}
   main{f.dismissAlerts();f.login(Lab.base,"demo","demo","","",false)}
   waitFor("login"){f.rooms.isNotEmpty()&&f.policyReady}
   main{assertFalse(f.alerts);f.guide=true}
   repeat(3){click("Далее");Thread.sleep(500)}
   click("Уведомления в фоне")
   click("Скрыть уведомление о связи")
   waitFor("channel settings"){captured.get()!=null}
   val target=captured.get()
   assertEquals(app.packageName,target.getStringExtra(android.provider.Settings.EXTRA_APP_PACKAGE))
   assertEquals(SERVICE_CHANNEL,target.getStringExtra(android.provider.Settings.EXTRA_CHANNEL_ID))
   main{f.checkPermission();assertTrue(f.guide);assertTrue(f.allowed);assertFalse(f.alerts);assertFalse(f.connectionHidden)}
   // Simulate a hidden service channel exclusively in the disposable test package.
   manager.createNotificationChannel(android.app.NotificationChannel(SERVICE_CHANNEL,"Фоновая связь",android.app.NotificationManager.IMPORTANCE_NONE))
   main{f.checkPermission();assertTrue(f.connectionHidden);assertTrue(f.allowed)}
   assertEquals(chatImportance,manager.getNotificationChannel(CHAT_CHANNEL).importance)
   click("Показать уведомление о связи")
   click("Готово")
   waitFor("background enabled"){!f.guide&&f.alerts&&f.allowed&&f.background}
   assertTrue(app.canNotify())
  }finally{
   runner.removeMonitor(monitor)
   main{f.alerts(false);f.logout(expired=true);ui.finish()}
  }
 }
 @Test fun attachmentFlow(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  lateinit var f:Flow
  main{f=app.flow;f.dismissAlerts()}
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  waitFor("lab"){Lab.fixture!=null&&!f.loading}
  fun shot(label:String){
   Thread.sleep(650)
   check(f.account?.base==Lab.base)
   val latch=CountDownLatch(1)
   val out=Bitmap.createBitmap(380,824,Bitmap.Config.ARGB_8888)
   main{
    android.view.PixelCopy.request(ui.window,out,{code->
     if(code==0)app.openFileOutput("qa-$label.png",0).use{out.compress(Bitmap.CompressFormat.PNG,100,it)}
     latch.countDown()
    },Handler(Looper.getMainLooper()))
   }
   latch.await(2,TimeUnit.SECONDS)
  }
  main{f.login(Lab.base,"demo","demo","","",false)}
  waitFor("login"){f.rooms.isNotEmpty()&&f.policyReady&&!f.names.locked}
  main{f.guide=true}
  repeat(2){click("Далее");Thread.sleep(450)}
  shot("guide19")
  click("Принудительный перевод")
  main{assertFalse(f.names.choice.force)}
  click("Далее");Thread.sleep(500);click("Готово")
  waitFor("saved guide"){!f.guide&&f.names.choice.force&&f.names.choice.translate}
  waitFor("guide detached"){android.view.inspector.WindowInspector.getGlobalWindowViews().none{it!==ui.window.decorView&&it.isShown}}
  main{f.guide=true}
  repeat(2){click("Далее");Thread.sleep(450)}
  click("Принудительный перевод");Thread.sleep(200);click("Пропустить")
  waitFor("skip"){!f.guide&&f.names.choice.force}
  val text=(1..9).joinToString("\n"){"Строка "+it+" · проект"}
  main{f.open(f.rooms.first());f.editDraft(Draft(text))}
  waitFor("chat"){f.posts.isNotEmpty()&&f.draft.text==text}
  val before=f.posts.map{it.id}
  val photo=Bitmap.createBitmap(720,520,Bitmap.Config.ARGB_8888)
  photo.eraseColor(Color.rgb(34,75,136))
  val canvas=Canvas(photo)
  val paint=Paint(Paint.ANTI_ALIAS_FLAG)
  paint.color=Color.rgb(83,170,235)
  canvas.drawCircle(305f,220f,163f,paint)
  paint.color=Color.WHITE;paint.textSize=54f
  canvas.drawText("MatterFlow",208f,264f,paint)
  // Inspect the actual Android notification objects without posting to the personal shade.
  val portraits=Bitmap.createBitmap(384,96,Bitmap.Config.ARGB_8888)
  for((i,kind) in listOf("D","G","O","P").withIndex()){
   val face=noticePortrait(photo,kind,"u","Тест")
   val styleTitle=if(kind=="D")"Обсуждение" else "Команда"
   val line=NoticeLine("p","u",1,"Тест","Проверка")
   val builder=android.app.Notification.Builder(app,CHAT_CHANNEL).setSmallIcon(R.drawable.notice)
   val notice=messageNotice(builder,kind,styleTitle,"local",listOf(line)){face}
   val style=android.app.Notification.Builder.recoverBuilder(app,notice).style as android.app.Notification.MessagingStyle
   val person=style.messages.single().senderPerson!!
   for(icon in listOf(notice.getLargeIcon(),person.icon)){
    val image=(icon!!.loadDrawable(app) as android.graphics.drawable.BitmapDrawable).bitmap
    assertEquals(0,Color.alpha(image.getPixel(0,0)))
    assertEquals(if(kind=="D")0 else 255,Color.alpha(image.getPixel(9,9)))
    assertEquals(255,Color.alpha(image.getPixel(48,48)))
   }
   Canvas(portraits).drawBitmap(face,i*96f,0f,null)
   val fallback=noticePortrait(null,kind,"u","Тест")
   assertEquals(if(kind=="D")0 else 255,Color.alpha(fallback.getPixel(9,9)))
  }
  app.openFileOutput("qa-icons19.png",0).use{portraits.compress(Bitmap.CompressFormat.PNG,100,it)}
  val sample=listOf(
   PhotoMark(PEN,Offset(10f,40f),path=listOf(Offset(80f,70f),Offset(85f,120f))),
   PhotoMark(OVAL,Offset(28f,50f),Offset(312f,412f)),
   PhotoMark(ARROW,Offset(200f,50f),Offset(310f,120f)),
   PhotoMark(BOX,Offset(100f,20f),Offset(220f,210f)),
   PhotoMark(LABEL,Offset(225f,70f),text="Текст",size=5f),
   PhotoMark(MASK,Offset(182f,180f),Offset(490f,320f),size=10f),
   PhotoMark(CROP,Offset(40f,20f),Offset(640f,460f)),
   PhotoMark(TURN),PhotoMark(FLIP_X),PhotoMark(FLIP_Y))
  val original=photo.copy(Bitmap.Config.ARGB_8888,false)
  val result=annotatedCopy(photo,sample)
  val bitmap=BitmapFactory.decodeByteArray(result,0,result.size)
  assertEquals(440,bitmap.width);assertEquals(600,bitmap.height)
  assertTrue(photo.sameAs(original))
  fun start():PendingAttachment{
   lateinit var req:PendingAttachment
   main{req=requireNotNull(f.beginAttachment(AttachmentKind.CAMERA))}
   app.contentResolver.openOutputStream(req.output!!)!!.use{check(photo.compress(Bitmap.CompressFormat.JPEG,96,it))}
   return req
  }
  val cancelled=start()
  main{f.finishAttachment(AttachmentKind.CAMERA)}
  waitFor("cancel"){!cancelled.capture!!.exists()&&f.draft.files.isEmpty()}
  val active=start()
  main{f.finishAttachment(AttachmentKind.CAMERA,captured=true)}
  waitFor("camera"){f.draft.files.size==1}
  val pick=f.draft.files.single()
  assertTrue(pick.editable());assertEquals("JPG",pick.formatName())
  assertEquals(192,pick.localPreview(app,false)!!.width)
  val dir=java.io.File(app.cacheDir,"picker-fixture").apply{mkdirs()}
  fun uri(file:java.io.File)=androidx.core.content.FileProvider.getUriForFile(app,app.packageName+".fixture",file)
  val pdf=java.io.File(dir,"Инструкция.pdf")
  val doc=android.graphics.pdf.PdfDocument()
  try{
   val page=doc.startPage(android.graphics.pdf.PdfDocument.PageInfo.Builder(360,480,1).create())
   page.canvas.drawBitmap(photo,null,android.graphics.Rect(0,0,360,260),paint)
   doc.finishPage(page)
   pdf.outputStream().use{doc.writeTo(it)}
  }finally{doc.close()}
  main{check(f.beginAttachment(AttachmentKind.FILES)!=null);f.finishAttachment(AttachmentKind.FILES,listOf(uri(pdf)))}
  waitFor("document"){f.draft.files.size==2}
  assertEquals("PDF",f.draft.files.last().formatName())
  assertEquals(1280,f.draft.files.last().localPreview(app,true)!!.height)
  val shared=android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
   .putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM,arrayListOf(uri(pdf),uri(pdf)))
   .putExtra(android.content.Intent.EXTRA_TEXT,"Добавить")
  val payload=shared.shared(app.packageName)
  assertEquals(1,payload.items.size)
  assertTrue(runCatching{android.content.Intent(android.content.Intent.ACTION_SEND)
   .putExtra(android.content.Intent.EXTRA_STREAM,android.net.Uri.parse("file:///private")).shared(app.packageName)}.isFailure)
  assertTrue(runCatching{android.content.Intent(android.content.Intent.ACTION_SEND)
   .putExtra(android.content.Intent.EXTRA_STREAM,pick.uri).shared(app.packageName)}.isFailure)
  val draftId=f.account!!.scope+"draft."+f.key
  fun restore()=f.store.read(draftId).decodeDraft(app.readGrants(),app.vault,draftId)
  waitFor("camera survives storage"){restore().files.size==2}
  val recovered=restore()
  assertTrue(recovered.files.first().stored!=null)
  assertEquals(192,recovered.files.first().localPreview(app,false)!!.width)
  assertEquals(1280,recovered.files.last().localPreview(app,true)!!.height)
  val lost=f.store.read(draftId).decodeDraft(emptySet(),app.vault,draftId+"other")
  assertTrue(lost.missing)
  assertTrue(lost.encodeDraft(emptySet()).decodeDraft(emptySet()).missing)
  val old=f.draft
  main{f.sharing=payload;f.importShared(f.chat!!.room,payload)}
  waitFor("shared draft"){f.sharing==null&&f.draft.text==text+"\nДобавить"&&f.draft.files.size==3}
  assertEquals(before,f.posts.map{it.id})
  main{f.editDraft(old)}
  shot("draft19")
  click("Изменить фото")
  shot("editor19")
  click("Повернуть");Thread.sleep(500);click("Отменить");Thread.sleep(300);click("Повторить");Thread.sleep(300)
  click("Готово")
  waitFor("copy"){f.draft.files.first().mime=="image/png"&&!active.capture!!.exists()}
  val copy=f.draft.files.first().copyBytes!!
  waitFor("edited bytes persisted"){restore().files.firstOrNull()?.mime=="image/png"}
  assertArrayEquals(copy,restore().files.first().mediaBytes(app))
  assertEquals(520,BitmapFactory.decodeByteArray(copy,0,copy.size).width)
  assertEquals(text,f.draft.text);assertEquals(before,f.posts.map{it.id})
  val uris=listOf("Рисунок 1.png","Тест 2.png").map{name->uri(java.io.File(dir,name).apply{writeBytes(result)})}
  main{check(f.beginAttachment(AttachmentKind.GALLERY)!=null);f.finishAttachment(AttachmentKind.GALLERY,uris+uris.first())}
  waitFor("gallery"){f.draft.files.size==4}
  assertEquals(uris,f.draft.files.takeLast(2).map{it.uri})
  assertEquals(text,f.draft.text);assertEquals(before,f.posts.map{it.id})
  main{check(f.beginAttachment(AttachmentKind.GALLERY)!=null);f.finishAttachment(AttachmentKind.GALLERY)}
  assertEquals(4,f.draft.files.size)
  click("Прикрепить файл")
  shot("sheet19")
  Thread.sleep(2000)
  main{f.logout(expired=true);ui.finish()}
 }
}
