@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class,androidx.compose.foundation.ExperimentalFoundationApi::class)
package io.matterflow.mobile

import android.content.*
import android.net.Uri
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import okhttp3.HttpUrl.Companion.toHttpUrl

@Composable internal fun ChannelLink(v:Flow,r:Room,close:()->Unit){
 val ctx=LocalContext.current
 val link=v.channelLink(r)?:return
 RowItem(Icons.Outlined.Link,"Копировать ссылку на канал"){copy(ctx,link);close()}
}

@Composable internal fun MeetingLink(url:String){
 val ctx=LocalContext.current
 Row(M.clip(round).background(colors.surface.copy(.68f)).padding(6.dp),verticalAlignment=Alignment.CenterVertically){
  Column(M.weight(1f).clickable{browse(ctx,url)}.padding(6.dp)){
   Line("Контур.Толк",size=15,bold=true)
   Line(url.toHttpUrl().host,size=12,color=sub)
   Line("Присоединиться ↗",size=14,color=accent,bold=true)
  }
  Ico(Icons.Outlined.ContentCopy,"Копировать ссылку"){copy(ctx,url)}
 }
}
@Composable internal fun MeetingDialog(v:Flow,m:Meeting){
 var sound by remember(m.state){mutableStateOf(false)}
 fun dismiss(){v.meeting=null}
 AlertDialog(onDismissRequest={dismiss()},containerColor=colors.surface,
  title={Text("Контур.Толк")},icon={Icon(Icons.Outlined.Videocam,null,tint=accent)},
  text={Column(M.verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(10.dp)){
   Line(v.title(m.state.room)+if(m.state.root.isBlank())"" else " · Обсуждение",bold=true,n=2)
   when{
    m.failed->Text("Нет подтверждения от сервера. Проверьте переписку перед повтором.")
    m.url!=null->MeetingLink(m.url)
    m.done->Text("Сервер принял запрос. Ссылка появится в переписке.")
    m.pending->LinearProgressIndicator(M.fillMaxWidth())
    else->{
     Text("После создания встречи ссылка появится в этой переписке.")
     Row(M.fillMaxWidth().clickable{sound=!sound},verticalAlignment=Alignment.CenterVertically){
      Text("Позвонить всем",M.weight(1f))
      Switch(sound,{sound=it},colors=SwitchDefaults.colors(checkedTrackColor=blue,checkedThumbColor=androidx.compose.ui.graphics.Color.White,uncheckedTrackColor=colors.surfaceVariant,uncheckedThumbColor=sub,uncheckedBorderColor=colors.outline))
     }
    }
   }
  }},confirmButton={if(!m.pending&&!m.done)Button({v.startMeeting(sound)},enabled=v.canMeet(m.state)){Text("Создать")}},
  dismissButton={TextButton({dismiss()}){Text(if(m.pending||m.done)"Закрыть" else "Отмена")}})
}

@Composable internal fun SideAction(v:Flow,r:Room,close:()->Unit){
 val on=v.sideId==r.id
 RowItem(Icons.Outlined.ViewColumn,if(on)"Убрать второй чат" else "Сделать вторым чатом",
  if(on)"Закрыть дополнительную панель" else "Быстрый переход из других переписок"){
  close();v.setSide(if(on)"" else r.id)
  if(!on&&v.page=="chat")v.backHome()
 }
}

@Composable internal fun SideStrip(v:Flow,room:Room,home:Boolean=false){
 Row(M.fillMaxWidth().background(colors.primaryContainer).clickable{if(home)v.open(room)else v.swapSide()}
  .padding(start=12.dp),verticalAlignment=Alignment.CenterVertically){
  Icon(Icons.Outlined.ViewColumn,null,tint=accent,modifier=M.size(19.dp))
  Column(M.weight(1f).padding(horizontal=10.dp,vertical=4.dp)){
   Line("Второй чат",size=11,color=accent)
   Line(v.title(room),size=14,bold=true)
  }
  if(room.unread>0)Line(room.unread.coerceAtMost(999).toString(),color=accent,bold=true)
  Ico(Icons.Outlined.Close,"Убрать второй чат"){v.setSide("")}
 }
}

@Composable internal fun ChatLayout(v:Flow){
 val side=v.rooms.find{it.id==v.sideId&&it.id!=v.chat?.room?.id}
 BoxWithConstraints(M.fillMaxSize()){
  val wide=side!=null&&maxWidth>=680.dp
  var ratio by remember{mutableFloatStateOf(.54f)}
  val width=constraints.maxWidth.toFloat().coerceAtLeast(1f)
  val min=320.dp.value/maxWidth.value.coerceAtLeast(680f)
  val fraction=ratio.coerceIn(min,1f-min)
  Row(M.fillMaxSize()){
   Column(M.weight(if(wide)fraction else 1f).fillMaxHeight()){
    if(side!=null&&!wide&&this@BoxWithConstraints.maxHeight>345.dp)SideStrip(v,side)
    Box(M.weight(1f)){Chat(v)}
   }
   if(side!=null&&wide){
    Box(M.width(14.dp).fillMaxHeight().background(colors.background).draggable(
     rememberDraggableState{ratio=(fraction+it/width).coerceIn(min,1f-min)},Orientation.Horizontal),contentAlignment=Alignment.Center){
     Box(M.width(4.dp).height(44.dp).background(sub,CircleShape))
    }
    Column(M.weight(1f-fraction).fillMaxHeight().clipToBounds()){
     SideStrip(v,side)
     PeekFeed(v,side,false)
     key(side.id){SideComposer(v,side)}
    }
   }
  }
 }
}

@Composable private fun SideComposer(v:Flow,room:Room){
 LaunchedEffect(room.id,v.api){
  try{v.prepareSide(room)}catch(e:CancellationException){throw e}
  catch(_:Exception){v.error="Не удалось загрузить второй черновик"}
 }
 val draft=v.sideDraft(room)
 if(draft==null||!draft.simple()||draft.text.startsWith('/')){
  TextButton({v.swapSide()},M.fillMaxWidth()){Text("Открыть полный редактор")}
  return
 }
 Row(M.fillMaxWidth().padding(8.dp),verticalAlignment=Alignment.CenterVertically){
  OutlinedTextField(draft.text,{v.writeSide(room,it)},M.weight(1f),shape=round,
   enabled=!v.sending,keyboardOptions=v.messageKeys(),placeholder={Line("Сообщение",color=sub)},maxLines=3,
   colors=OutlinedTextFieldDefaults.colors(unfocusedBorderColor=colors.outline,unfocusedContainerColor=colors.surfaceVariant))
  IconButton({v.sendSide(room)},enabled=!v.sending&&draft.text.isNotBlank()){
   Icon(Icons.Outlined.Send,"Отправить в "+v.title(room),tint=if(draft.text.isBlank())sub else accent)
  }
 }
}

@Composable internal fun PreviewOverlay(v:Flow){
 val r=v.rooms.find{it.id==v.peekId}?:return
 Box(M.fillMaxSize().background(Color.Black.copy(.55f)).clickable(indication=null,interactionSource=remember{androidx.compose.foundation.interaction.MutableInteractionSource()}){v.peekId=""}.padding(14.dp),contentAlignment=Alignment.Center){
  Surface(M.widthIn(max=530.dp).fillMaxHeight(.91f).clip(RoundedCornerShape(24.dp)),color=colors.surface){
   Column{
    Row(M.fillMaxWidth().padding(start=14.dp,top=4.dp,bottom=4.dp),verticalAlignment=Alignment.CenterVertically){
     Avatar(v,r.peer,v.title(r),38,r.kind)
     Column(M.weight(1f).padding(horizontal=10.dp)){
      Line(v.title(r),bold=true)
      Line("Без отметки о прочтении",size=12,color=accent)
     }
     Ico(Icons.Outlined.Close,"Закрыть"){v.peekId=""}
    }
    PeekFeed(v,r,true)
    Row(M.fillMaxWidth().padding(horizontal=10.dp),verticalAlignment=Alignment.CenterVertically){
     TextButton({v.setSide(r.id)}){Text("Второй чат")}
     Spacer(M.weight(1f))
     TextButton({v.open(r)}){Text("Открыть чат")}
    }
   }
  }
 }
}

@Composable private fun ColumnScope.PeekFeed(v:Flow,r:Room,peek:Boolean){
 val client=v.api?:return
 val flat=v.flat(r)
 var attempt by remember(r.id){mutableIntStateOf(0)}
 var failed by remember(r.id){mutableStateOf(false)}
 var loading by remember(r.id){mutableStateOf(true)}
 var saving by androidx.compose.runtime.saveable.rememberSaveable(v.api,r.id){mutableStateOf<String?>(null)}
 val destination=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")){uri->
  if(uri!=null&&v.api===client&&v.rooms.any{it.id==r.id})v.sideRows.asSequence().filter{it.ch==r.id&&!it.deleted}.flatMap{it.files}.firstOrNull{it.id==saving}?.let{v.download(it,uri)}?:run{v.error="Вложение недоступно"}
  saving=null
 }
 LaunchedEffect(client,r.id,flat,attempt,v.live,v.foreground){
  if(!v.foreground)return@LaunchedEffect
  loading=true;failed=false
  val before=v.sideRows.filter{it.ch==r.id}
  try{
   val data=withContext(Dispatchers.IO){loadWindow(r.id,"",flat,"",false,null,false,client::get)}
   if(v.api===client&&r.id==(if(peek)v.peekId else v.sideId)){
    v.acceptSide(r,before,data.rows)
   }
  }catch(e:CancellationException){throw e}
  catch(e:Exception){failed=true;if(e is Remote&&e.status in listOf(401,403,404))v.sideRows=emptyList()}
  finally{loading=false}
 }
 val rows=v.sideRows.filter{it.ch==r.id&&!it.hiddenEvent(v.eventMode)&&includesPost(flat,"",it)}
 Box(M.fillMaxWidth().weight(1f).clipToBounds()){
  Backdrop(v)
  key(r.id){
   LazyColumn(M.fillMaxSize(),reverseLayout=true,contentPadding=PaddingValues(vertical=6.dp)){
    itemsIndexed(rows,key={_,p->p.id}){index,p->
     Bubble(v,p,r,beginsGroup(rows.getOrNull(index+1),p),false,{}, {file->if(v.canExportFile()){saving=file.id;destination.launch(file.name)}},displayRoot=null,passive=true)
    }
   }
  }
  if(loading)LinearProgressIndicator(M.fillMaxWidth())
  else if(failed)TextButton({attempt++},M.align(Alignment.Center).background(colors.surface,round)){Text("Повторить загрузку")}
  else if(rows.isEmpty())Line("Нет сообщений",M.align(Alignment.Center),color=sub)
 }
}