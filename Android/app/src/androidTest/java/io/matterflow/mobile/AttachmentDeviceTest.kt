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
   click("Далее");Thread.sleep(300);click("Далее");Thread.sleep(300)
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
  shot("guide19")
  click("Принудительный перевод")
  main{assertFalse(f.names.choice.force)}
  click("Далее");Thread.sleep(300);click("Далее");Thread.sleep(300);click("Готово")
  waitFor("saved guide"){!f.guide&&f.names.choice.force&&f.names.choice.translate}
  waitFor("guide detached"){android.view.inspector.WindowInspector.getGlobalWindowViews().none{it!==ui.window.decorView&&it.isShown}}
  main{f.guide=true}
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
  shot("draft19")
  click("Изменить фото")
  shot("editor19")
  click("Повернуть");Thread.sleep(500);click("Отменить");Thread.sleep(300);click("Повторить");Thread.sleep(300)
  click("Готово")
  waitFor("copy"){f.draft.files.first().mime=="image/png"&&!active.capture!!.exists()}
  val copy=f.draft.files.first().copyBytes!!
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
