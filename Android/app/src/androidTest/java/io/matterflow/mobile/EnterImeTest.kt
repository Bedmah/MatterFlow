@file:OptIn(androidx.compose.ui.InternalComposeUiApi::class)
package io.matterflow.mobile

import android.text.InputType
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.ui.semantics.*
import org.junit.Test

internal class EnterImeTest:ReleaseLab(){
 private val sentences=InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
 private fun focusEditor(){
  waitFor("editor"){
   var done=false
   inspect{n->if(!done&&n.config.contains(SemanticsActions.SetText))done=n.config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()==true}
   done
  }
  Thread.sleep(750)
 }
 private fun focus():Pair<EditorInfo,InputConnection>{
  focusEditor()
  val info=EditorInfo()
  lateinit var ime:InputConnection
  main{ime=checkNotNull(ui.currentFocus?.onCreateInputConnection(info))}
  return info to ime
 }
 private fun open(){
  login()
  main{f.dismissGuide();f.open(f.rooms.first{it.id==mock.id(100)})}
  waitFor("room"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(640)
 }
 @Test fun message(){
  open()
  check(f.capitalizeMessages)
  val (info,ime)=focus()
  check(info.inputType and sentences!=0)
  check(info.inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE!=0)
  fun type(s:String,expected:String){
   main{check(ime.commitText(s,1))}
   waitFor("text"){f.draft.text==expected}
   runner.waitForIdleSync()
  }
  fun caps(expected:Boolean){
   main{
    // Android TextUtils returns CAP_MODE_WORDS specifically at a paragraph boundary.
    val actual=ime.getCursorCapsMode(sentences)
    val context=f.draft.text
    val expectedMode=android.text.TextUtils.getCapsMode(context,context.length,sentences)
    check(actual==expectedMode&&(actual!=0)==expected){"wanted $expected, expectedMode $expectedMode, got $actual, length "+context.length}
    file("caps.txt").appendText("length="+context.length+" caps="+actual+"\n")
   }
  }
  caps(true)
  type("Привет","Привет")
  caps(false)
  type("\n","Привет\n")
  caps(true)
  type("Я","Привет\nЯ")
  caps(false)
  type("\n\n","Привет\nЯ\n\n")
  caps(true)
  val paste="lowercase\nuser@example.test 😎\n**one()**\nhttps://example.test/abc"
  type(paste,"Привет\nЯ\n\n"+paste)
  main{check(!f.sending);f.setCapitalization(false)}
  Thread.sleep(420)
  val (off,_)=focus()
  check(off.inputType and sentences==0)
  main{
   check(f.draft.text.endsWith(paste))
   check(!app.getSharedPreferences("options",0).getBoolean("messages.capitalize",true))
   f.setCapitalization(true)
  }
 }
 @Test fun thread(){
  open()
  main{f.open(f.rooms.first{it.id==mock.id(100)},mock.root.s("id"),push=true)}
  waitFor("thread"){!f.feedBusy&&f.posts.isNotEmpty()}
  Thread.sleep(520)
  val (info,ime)=focus()
  check(info.inputType and sentences!=0)
  main{check(ime.commitText("hello\n",1))}
  waitFor("raw text"){f.draft.text=="hello\n"}
  runner.waitForIdleSync()
  main{check(ime.getCursorCapsMode(sentences)==android.text.TextUtils.CAP_MODE_WORDS)}
 }
 @Test fun settings(){
  login()
  main{f.dismissGuide();f.tab=3}
  Thread.sleep(800)
  var visible=false
  for(step in 0..14){
   main{
    inspect{n->
     if(n.config.getOrNull(SemanticsProperties.Text)?.any{it.text=="Заглавная буква"}==true&&n.boundsInRoot.height>0f&&n.boundsInRoot.top<ui.window.decorView.height*.61f)visible=true
    }
    if(!visible){
     var moved=false
     inspect{n->if(!moved)moved=n.config.getOrNull(SemanticsActions.ScrollBy)?.action?.invoke(0f,ui.window.decorView.height*.25f)==true}
    }
   }
   if(visible)break
   Thread.sleep(420)
  }
  check(visible)
  shot("capital-setting")
  fun toggle(){
   var clicked=false
   main{inspect{n->
    if(!clicked&&n.config.getOrNull(SemanticsProperties.Text)?.any{it.text=="Заглавная буква"}==true){
     var parent:SemanticsNode?=n
     while(!clicked&&parent!=null){
      clicked=parent.config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()==true
      parent=parent.parent
     }
    }
   }}
   check(clicked)
  }
  fun rendered(expected:Boolean):Boolean{
   var seen=false
   inspect{n->
    if(n.config.getOrNull(SemanticsProperties.Text)?.any{it.text=="Заглавная буква"}==true){
     var parent:SemanticsNode?=n
     while(parent!=null){
      val value=parent.config.getOrNull(SemanticsProperties.ToggleableState)
      if(value!=null)seen=(value==androidx.compose.ui.state.ToggleableState.On)==expected
      parent=parent.parent
     }
    }
   }
   return seen&&f.capitalizeMessages==expected&&app.getSharedPreferences("options",0).getBoolean("messages.capitalize",!expected)==expected
  }
  toggle()
  waitFor("disabled in UI and preferences"){rendered(false)}
  toggle()
  waitFor("enabled in UI and preferences"){rendered(true)}
 }
 @Test fun mobilePolicy(){
  open()
  main{f.editDraft(Draft("сохранить текст"))}
  mock.clientConfig=obj("EnableMobileFileDownload" to "false","EnableMobileFileUpload" to "false","MaxFileSize" to "123456")
  mock.event("config_changed","config",obj())
  waitFor("forbidden"){f.policyReady&&f.maxFile==123456L}
  main{
   check(!f.canExportFile()&&!f.allowTransfer&&f.beginAttachment(AttachmentKind.FILES)==null)
   check(!f.sending&&f.draft.text=="сохранить текст")
  }
  mock.clientConfig=obj("MaxFileCount" to "3")
  mock.event("config_changed","config",obj())
  waitFor("old-server defaults"){f.policyReady&&f.maxFiles==3}
  main{check(f.canExportFile()&&f.allowTransfer&&f.draft.text=="сохранить текст")}
 }
 @Test fun gboard(){
  check(android.os.Build.HARDWARE.contains("ranchu")||android.os.Build.MODEL.contains("sdk"))
  open()
  focusEditor()
  main{ui.window.insetsController?.show(android.view.WindowInsets.Type.ime())}
  waitFor("ime"){ui.window.decorView.rootWindowInsets.isVisible(android.view.WindowInsets.Type.ime())}
  file("typing-ready.txt").writeText("ready")
  repeat(240){
   Thread.sleep(500)
   var success=false
   main{success=f.draft.text=="A\nB"}
   if(success){shot("capital");return}
  }
  error("Capitalization not confirmed")
 }
}