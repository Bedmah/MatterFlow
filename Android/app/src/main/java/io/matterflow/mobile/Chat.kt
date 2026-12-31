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
import java.util.*
import java.text.SimpleDateFormat
import org.json.*

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.caverock.androidsvg.SVG
import kotlin.math.*
val emoji=linkedMapOf("+1" to "👍","heart" to "❤️","joy" to "😂","fire" to "🔥","tada" to "🎉","eyes" to "👀","smile" to "😄","clap" to "👏","ok_hand" to "👌","white_check_mark" to "✅","thinking" to "🤔","-1" to "👎","pray" to "🙏","wave" to "👋","rocket" to "🚀","sob" to "😭","slightly_smiling_face" to "🙂","100" to "💯")
val backgrounds=listOf("online","cats","nature","space","tech","relief","","yadro")
private val patterns=listOf(
 listOf(0x121823,0x142131,0xa6cef2,0xf6f8fc,0xe9f2fe,0x254e80),
 listOf(0x18182d,0x101829,0xc6b6ff,0xf4f3fc,0xeceffc,0x614a93),
 listOf(0x0d2027,0x12212c,0x80d7c9,0xedf7f6,0xedf5fb,0x106353),
 listOf(0x161d26,0x141d31,0xb8cedf,0xf3f6fa,0xe7eff6,0x36516c),
 listOf(0x211a28,0x1e1b30,0xefbde4,0xfcf5f8,0xf5eff9,0x884b76),
 listOf(0x112322,0x162227,0xa4dfbd,0xf2f9f4,0xe9f5ef,0x307758)
)
data class WallStyle(val opacity:Int,val scale:Int)
fun defaultOpacity(light:Boolean)=if(light)5 else 7
fun wallLimits(opacity:Int,scale:Int)=WallStyle(opacity.coerceIn(0,35),scale.coerceIn(60,160))
fun tileWidth(width:Int,baseline:Int,scale:Int):Int{
 val columns=(width.toFloat()/baseline.coerceAtLeast(1)).roundToInt().coerceAtLeast(1)
 return (width.toFloat()/columns*scale/100f).roundToInt().coerceAtLeast(3)
}
fun tileDimensions(width:Int,local:Boolean)=IntSize(width,if(local)width*2/3 else width)
private fun renderWallpaper(ctx:Context,index:Int):android.graphics.Bitmap{
 if(index==7){
  val data=ctx.assets.open("yadro.a8").use{it.readBytes()}
  require(data.size==1536*1024)
  return android.graphics.Bitmap.createBitmap(1536,1024,android.graphics.Bitmap.Config.ALPHA_8).apply{
   copyPixelsFromBuffer(java.nio.ByteBuffer.wrap(data))
  }
 }
 val svg=ctx.assets.open(backgrounds[index]+".svg").use{SVG.getFromInputStream(it)}
 val bmp=android.graphics.Bitmap.createBitmap(1024,1024,android.graphics.Bitmap.Config.ARGB_8888)
 svg.setDocumentWidth(1024f);svg.setDocumentHeight(1024f)
 svg.renderToCanvas(android.graphics.Canvas(bmp))
 return bmp.extractAlpha().also{bmp.recycle()}
}
@Composable fun Backdrop(v:Flow,preview:WallStyle?=null){
 val ctx=LocalContext.current.applicationContext
 val light=fg.luminance()<.5
 val ix=v.pattern
 val wall=v.hasPattern
 val style=preview?:v.wallStyle(light)
 val tileKey="theme_"+ix
 val tile by produceState<ImageBitmap?>(null,ix){
  value=null
  if(!wall)return@produceState
  value=v.images.get(tileKey)?.asImageBitmap()?:withContext(Dispatchers.Default){
   runCatching{renderWallpaper(ctx,ix).also{v.images.put(tileKey,it)}.asImageBitmap()}.getOrNull()
  }
 }
 val base=patterns.getOrElse(ix){patterns.first()}
 val offset=if(light)3 else 0
 fun rgb(i:Int)=Color(0xFF000000L+base[offset+i])
 val neutral=v.dark==GRAPHITE
 val top=if(neutral||!wall)colors.background else rgb(0)
 val bottom=if(neutral||!wall)colors.background else rgb(1)
 val tint=if(neutral)sub else rgb(2)
 val alpha=style.opacity/100f
 Canvas(M.fillMaxSize().clipToBounds().background(Brush.verticalGradient(listOf(top,bottom)))){
  val image=tile?:return@Canvas
  if(style.opacity==0)return@Canvas
  val step=tileDimensions(tileWidth(size.width.roundToInt(),420.dp.roundToPx(),style.scale),ix==7)
  val cols=ceil(size.width/step.width).toInt()
  val filter=ColorFilter.tint(tint)
  for(x in 0 until cols)for(y in 0 until size.height.toInt() step step.height)
   drawImage(image,dstOffset=IntOffset(x*step.width,y),dstSize=step,alpha=alpha,colorFilter=filter,filterQuality=FilterQuality.Medium)
 }
}
private val markup=Regex("""(?m)\[([^\[\]\n]+)]\(((?:https?|mattermost)://[^\s)]+)\)|((?:https?|mattermost)://[^\s<>]+)|\*\*([^*]+)\*\*|\x60\x60\x60\n?([\s\S]*?)\n?\x60\x60\x60|\x60([^\x60]+)\x60|(?<![\p{L}\d_])(@[\w.-]+)|(?<![\p{L}\d_])_([^_]+)_(?![\p{L}\d_])|~~([^~]+)~~|^## ([^\n]+)|^> ([^\n]+)|^(- )""")
@Composable fun Rich(v:Flow,text:String,size:Int=16){
 val context=LocalContext.current
 val link=accent;val code=colors.background
 val inline=remember(text,link,code,v.standard,v.custom){InlineIcons(v)}
 val body=remember(inline){buildAnnotatedString{
  fun render(value:String,depth:Int){
  if(depth>4){inline.appendTo(this,value);return}
  var start=0
  markup.findAll(value).forEach{m->
   inline.appendTo(this,value.substring(start,m.range.first))
   val g=m.groupValues
   when{
    g[2].isNotEmpty()||g[3].isNotEmpty()->{
     val target=g[2].ifBlank{g[3]}
     withLink(LinkAnnotation.Clickable(target,TextLinkStyles(SpanStyle(color=link))){v.navigateLink(context,target)}){append(g[1].ifBlank{target})}
    }
    g[4].isNotEmpty()->withStyle(SpanStyle(fontWeight=FontWeight.Bold)){render(g[4],depth+1)}
    m.groups[5]!=null||m.groups[6]!=null->withStyle(SpanStyle(fontFamily=androidx.compose.ui.text.font.FontFamily.Monospace,background=code)){append(g[5]+g[6])}
    g[7].isNotEmpty()->withLink(LinkAnnotation.Clickable(g[7],TextLinkStyles(SpanStyle(color=link,background=link.copy(.1f)))){v.mention(g[7].drop(1))}){append(g[7])}
    g[8].isNotEmpty()->withStyle(SpanStyle(fontStyle=androidx.compose.ui.text.font.FontStyle.Italic)){render(g[8],depth+1)}
    g[9].isNotEmpty()->withStyle(SpanStyle(textDecoration=TextDecoration.LineThrough)){render(g[9],depth+1)}
    g[10].isNotEmpty()->withStyle(SpanStyle(fontWeight=FontWeight.Bold,fontSize=1.16.em)){render(g[10],depth+1)}
    g[11].isNotEmpty()->withStyle(SpanStyle(color=link)){append("│ ");render(g[11],depth+1)}
    else->append("• ")
   };start=m.range.last+1
  };inline.appendTo(this,value.substring(start))
  }
  render(text,0)
 }}
 Text(body,inlineContent=inline.content,color=fg,fontSize=size.sp,lineHeight=(size+5).sp)
}
// The last row owns the space even while idle. It scrolls out with the message.
@Composable private fun TypingFooter(v:Flow,state:ChatState,list:LazyListState){
 val slot=with(LocalDensity.current){17.sp.toDp()}+9.dp
 Box(M.fillMaxWidth().height(slot).clipToBounds().padding(horizontal=12.dp),contentAlignment=Alignment.CenterStart){
  val ids=v.typingUsers
  if(ids.isEmpty()||!v.live||v.chat!==state||v.newer||v.jump.isNotBlank()||list.canScrollBackward)return@Box
  val names=ids.take(2).map{v.people[it]?.name?.replace('\n',' ')?.trim().orEmpty()}
  val label=when{
   ids.size==1->names.first().ifBlank{if(state.room.kind=="D")v.title(state.room) else "Участник"}
   names.any{it.isBlank()}->"Участники"
   ids.size==2->names.joinToString(" и "){it.substringBefore(' ')}
   else->names.first().substringBefore(' ')+" и ещё "+(ids.size-1)
  }
  Row(M.background(colors.surface,CircleShape).padding(horizontal=10.dp,vertical=2.dp),verticalAlignment=Alignment.CenterVertically){
   Line(label,M.weight(1f,false),12,accent)
   Line(if(ids.size==1)" печатает…" else " печатают…",size=12,color=accent)
  }
 }
}

@Composable fun Chat(v:Flow){
 val state=v.chat?:return;val r=v.rooms.find{it.id==state.room.id}?:state.room
 val thread=state.root.isNotEmpty()
 val direct=remember(r.id,r.name,r.peer,r.kind,v.me){Direct.of(r,v.me)}
 if(!thread&&direct!=null&&v.canProbe){
  val newest=remember(direct,v.posts){v.posts.firstOrNull{it.root.isEmpty()&&it.uid==direct.me&&direct.eligible(it)}}
  if(newest!=null)LaunchedEffect(state,direct,newest.id,v.posts.lastOrNull()?.id,v.live){v.watchRead(state,direct)}
 }
 val visible=remember(v.posts,v.eventMode,state.root,v.jump){v.posts.filterNot{it.id!=v.jump&&it.id!=state.root&&it.hiddenEvent(v.eventMode)}}
 val index=remember(state){visible.indexOfFirst{it.id==state.anchor}}
 val list=rememberLazyListState(index.coerceAtLeast(0),if(index>=0)state.offset else 0)
 val co=rememberCoroutineScope()
 DisposableEffect(state,list){
  onDispose{
   val current=list.firstVisibleItemIndex
   val visible=list.layoutInfo.visibleItemsInfo.firstOrNull{it.index==current}
   state.anchor=if(current==0&&list.firstVisibleItemScrollOffset<40)null else visible?.key as? String
   state.offset=list.firstVisibleItemScrollOffset
  }
 }
 var reactTo by remember(state){mutableStateOf<String?>(null)}
 var chosen by remember(state){mutableStateOf<String?>(null)}
 var more by remember{mutableStateOf(false)}
 var reminder by remember(state){mutableStateOf<String?>(null)}
 var del by remember(state){mutableStateOf<String?>(null)}
 var focus by remember{mutableStateOf("")}
 var save by androidx.compose.runtime.saveable.rememberSaveable(v.api,state.room.id){mutableStateOf<String?>(null)}
 val destination=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")){uri->if(uri!=null)v.posts.asSequence().filter{it.ch==state.room.id&&!it.deleted}.flatMap{it.files}.firstOrNull{it.id==save}?.let{v.download(it,uri)}?:run{v.error="Вложение недоступно"};save=null}
 val bottom by remember{derivedStateOf{list.firstVisibleItemIndex==0&&list.firstVisibleItemScrollOffset<40}}
 val end by remember{derivedStateOf{list.layoutInfo.visibleItemsInfo.lastOrNull()?.index?:0}}
 LaunchedEffect(bottom){v.followTail=bottom}
 var handled by remember{mutableIntStateOf(v.tailRequest)}
 LaunchedEffect(v.tailRequest){
  if(v.tailRequest!=handled&&v.chat==state){handled=v.tailRequest;list.requestScrollToItem(0)}
 }
 LaunchedEffect(bottom,v.newer,v.loadFailed,v.jump,v.feedBusy,v.posts.firstOrNull()?.id){if(!v.loadFailed&&bottom&&v.newer&&v.jump.isEmpty()&&!v.feedBusy){delay(180);if(v.chat===state&&bottom&&v.newer&&v.jump.isEmpty()&&!v.feedBusy)v.reload(after=true)}}
 LaunchedEffect(end,v.more,v.feedBusy,visible.size){if(!v.loadFailed&&v.more&&visible.isNotEmpty()&&end>=visible.size-5&&!v.feedBusy)v.reload(older=true)}
 // Use a single composition snapshot. A fast response can arrive between
 // composing an empty list and starting its effect.
 val target=v.jump
 val busy=v.feedBusy
 LaunchedEffect(state,target,busy,visible){
  if(target.isEmpty()||busy||v.jump!=target||v.chat!==state||v.feedBusy)return@LaunchedEffect
  val i=visible.indexOfFirst{it.id==target}
  if(i<0){if(v.posts.isNotEmpty()&&v.posts.none{it.id==target})v.jump="";return@LaunchedEffect}
  snapshotFlow{list.layoutInfo}.first{it.totalItemsCount==visible.size&&it.viewportSize.height>0}
  if(v.jump!=target||v.chat!==state)return@LaunchedEffect
  if(list.layoutInfo.visibleItemsInfo.none{it.key==target})list.scrollToItem(i)
  val size=list.layoutInfo.visibleItemsInfo.firstOrNull{it.key==target}?.size?:0
  val h=list.layoutInfo.viewportSize.height
  if(v.chat===state&&v.jump==target&&!v.feedBusy){
   list.scrollToItem(i,if(size>h)size-h else -(h-size)/2)
   v.jump=""
   if(target!=v.divider)focus=target
  }
 }
 LaunchedEffect(focus){if(focus.isNotEmpty()){delay(1550);focus=""}}
 val focusedWindow=LocalWindowInfo.current
 val selected=chosen?.let(v::actionPost)
 val reactionTarget=reactTo?.let(v::actionPost)
 val reminderTarget=reminder?.let(v::actionPost)
 val deleteTarget=del?.let(v::actionPost)
 LaunchedEffect(chosen,reactTo,reminder,del,selected?.id,reactionTarget?.id,reminderTarget?.id,deleteTarget?.id){
  if(selected==null)chosen=null
  if(reactionTarget==null)reactTo=null
  if(reminderTarget==null)reminder=null
  if(deleteTarget==null)del=null
 }
 val canRead=focusedWindow.isWindowFocused&&!more&&selected==null&&reactionTarget==null&&reminderTarget==null&&deleteTarget==null&&v.forward==null
 LaunchedEffect(state,canRead,visible.firstOrNull()?.id,bottom,v.syncAt,v.foreground,v.meeting,v.feedBusy,v.jump,v.newer,v.profile,v.picture,v.playback,v.sharing,v.page){
  if(canRead&&v.foreground&&v.meeting==null&&!v.feedBusy&&visible.isNotEmpty()&&bottom&&v.jump.isEmpty()&&!v.newer){
   delay(400)
   if(focusedWindow.isWindowFocused&&v.page=="chat"&&v.chat===state&&v.profile==null&&v.picture==null&&v.playback==null&&v.sharing==null&&!v.feedBusy&&
     list.layoutInfo.visibleItemsInfo.any{it.key==visible.first().id}&&(thread||r.unread>0||visible.first().time>r.seen))v.read(r,state.root,automatic=true)
  }
 }
 BoxWithConstraints(M.fillMaxSize()){
 val compact=maxHeight<320.dp
 val fontScale=LocalDensity.current.fontScale
 val dense=fontScale>1.3f
 val extra=(if(v.draft.missing)48 else 0)+(if(v.draft.pending.isNotEmpty()||v.draft.reply!=null||v.draft.edit.isNotEmpty())56 else 0)+(if(v.draft.files.isNotEmpty())48 else 0)
 // Narrow phone with enlarged text: preserve the entire text column above the toolbar.
 val narrowEditor=fontScale>1.2f&&maxWidth<380.dp&&maxHeight>=218.dp&&maxHeight<364.dp
 val tight=maxHeight<(extra+116+(if(dense)36 else 0)).dp||narrowEditor&&extra>0
 val showHeader=!tight&&!narrowEditor&&maxHeight>=(182+extra).dp
 val editorLines=if(narrowEditor){if(maxHeight>=280.dp)3 else 2}else ((maxHeight.value-extra-145f)/(21f*fontScale)).toInt().coerceIn(1,5)
 Column(M.fillMaxSize()){
  if(showHeader)Row(M.fillMaxWidth().heightIn(min=if(compact)48.dp else 60.dp),verticalAlignment=Alignment.CenterVertically){
   Ico(Icons.Outlined.ArrowBack,"Назад",click=v::back)
   Avatar(v,r.peer,v.title(r),38,r.kind){v.info()}
   Column(M.weight(1f).clickable{v.info()}.padding(start=9.dp)){
    NameLine(v,if(thread){if(dense)"Тред" else "Обсуждение"} else v.title(r),r.peer,16)
    if(!thread&&r.kind=="D"){
     val presence=v.presence[r.peer]
     val mood=currentMood(v,r.peer)
     val status=if(v.live)v.statusLabel(r.peer)else "Подключение…"
     val title=mood?.title.orEmpty().replace('\n',' ').trim()
     Row(verticalAlignment=Alignment.CenterVertically){
      val dot=when(presence){"online"->Color(0xFF55D1A8);"away"->Color(0xFFEDB347);"dnd","ooo"->Color(0xFFEC6869);else->sub}
      if(v.live&&presence!=null)Box(M.padding(end=5.dp).size(7.dp).background(dot,CircleShape))
      Line(if(title.isBlank())status else "$status · $title",size=12,color=sub,n=if(compact||title.isBlank())1 else 2)
     }
    }else Line(when{thread->v.title(r);!v.live->"Подключение…";r.kind=="G"->"Групповой чат";r.kind=="P"->"Закрытый канал";else->"Канал"},size=12,color=sub)
   }
   Ico(Icons.Outlined.PushPin,"Закреплённые"){v.collection(false)}
   Ico(Icons.Outlined.MoreVert,"Меню чата"){more=true}
  }
  HorizontalDivider(color=colors.outline)
  Box(M.weight(1f)){
   Backdrop(v)
   LazyColumn(state=list,reverseLayout=true,modifier=M.fillMaxSize(),contentPadding=PaddingValues(top=8.dp)){
    itemsIndexed(visible,key={_,p->p.id}){i,p->
     val prev=visible.getOrNull(i+1)
     Column{
      if(prev==null||stamp(p.time,"ddMMyyyy")!=stamp(prev.time,"ddMMyyyy")) Box(M.fillMaxWidth().padding(6.dp),contentAlignment=Alignment.Center){
       Line(stamp(p.time,"d MMMM"),M.background(colors.surface,CircleShape).padding(horizontal=12.dp,vertical=4.dp),12,sub,true)
      }
      if(p.id==v.divider)Row(M.fillMaxWidth().padding(horizontal=12.dp,vertical=6.dp),verticalAlignment=Alignment.CenterVertically){
       HorizontalDivider(M.weight(1f),color=accent.copy(.4f))
       Line(if(dense)"Непрочитанные" else "Непрочитанные сообщения",M.background(colors.primaryContainer,CircleShape).padding(horizontal=10.dp,vertical=3.dp),12,accent,true)
       HorizontalDivider(M.weight(1f),color=accent.copy(.4f))
      }
      Bubble(v,p,r,beginsGroup(prev,p)||p.id==v.divider,focus==p.id,
       {chosen=p.id},{f->if(v.canExportFile()){save=f.id;destination.launch(f.name)}})
      if(i==0)TypingFooter(v,state,list)
     }
    }
    if(v.feedBusy)item{Box(M.fillMaxWidth().padding(14.dp),contentAlignment=Alignment.Center){CircularProgressIndicator(M.size(24.dp))}}
    if(!v.feedBusy&&visible.isEmpty()&&!v.loadFailed)item{Column{Empty(if(v.posts.isEmpty())"Здесь пока нет сообщений" else "Скрыты служебные сообщения")
     if(v.more)TextButton({v.reload(older=true)}){Text("Загрузить ещё")}
     TypingFooter(v,state,list)}}
   }
   if(v.loadFailed&&!v.feedBusy)TextButton({v.retryPage()},M.align(Alignment.TopCenter).padding(6.dp).background(colors.surface,round)){Text(v.feedError+" · Повторить",maxLines=2)}
   if(!bottom||v.newer)SmallFloatingActionButton({if(v.newer)v.reload(tail=true) else co.launch{if(v.motion&&list.firstVisibleItemIndex<20)list.animateScrollToItem(0)else list.scrollToItem(0)}},M.align(Alignment.BottomEnd).padding(10.dp),containerColor=colors.surface,shape=CircleShape){Icon(Icons.Outlined.KeyboardArrowDown,"Вниз",tint=accent)}
  }
  Composer(v,editorLines,compact,tight,narrowEditor)
 }
 }
 if(more)ScrollingSheet({more=false},containerColor=colors.surface){
  RowItem(Icons.Outlined.Info,if(r.kind=="D")"Профиль" else "О канале"){more=false;v.info()}
  RowItem(Icons.Outlined.Tune,"Настройки чата","Уведомления и служебные сообщения"){more=false;v.page="roomOptions"}
  if(thread){
   val quiet=state.root in v.mutedThreads
   RowItem(Icons.Outlined.NotificationsOff,if(quiet)"Включить уведомления треда" else "Заглушить обсуждение","Только на этом телефоне"){more=false;v.toggleThreadMute(state.root)}
   val follows=v.following[state.root]?:v.topics.any{it.root.id==state.root}
   RowItem(Icons.Outlined.Notifications,if(follows)"Отписаться от обсуждения" else "Подписаться на обсуждение"){more=false;v.follow(state.root,!follows)}
  }
  if(v.canMeet(state)&&!v.talkBusy)RowItem(Icons.Outlined.Videocam,"Создать встречу","Контур.Толк"){more=false;v.meeting=Meeting(state)}
  ChannelLink(v,r){more=false}
  SideAction(v,r){more=false}
  RowItem(Icons.Outlined.Search,"Поиск в переписке"){more=false;v.page="find"}
  RowItem(Icons.Outlined.Refresh,"Обновить"){more=false;v.reload()}
  RoomOptions(v,r){more=false}
  RowItem(Icons.Outlined.MarkChatUnread,"Отметить непрочитанным"){more=false;v.unread(r);v.backHome()}
 }
 reactionTarget?.let{p->EmojiPicker(v,{reactTo=null}){name->
  v.posts.find{it.id==p.id&&!it.deleted}?.let{v.react(it,name)}
  reactTo=null
 }}


 selected?.let{p->
  val ctx=LocalContext.current
  FlowSheet({chosen=null},containerColor=colors.surface){
   if(p.event==null)LazyRow(contentPadding=PaddingValues(horizontal=10.dp)){item{Ico(Icons.Outlined.Add,"Все реакции",accent){chosen=null;reactTo=p.id}};items(reactionsFor(v.favoriteEmoji,v.recentEmoji)){name->
    Box(M.clip(CircleShape).background(if(v.me in p.reacts[name].orEmpty())colors.primaryContainer else Color.Transparent).clickable{chosen=null;v.react(p,name)}.padding(9.dp)){Glyph(v,name,25)}
   }}
   if(p.event==null)HorizontalDivider(color=colors.outline)
   Column(M.verticalScroll(rememberScrollState())){
    if(p.event!=null){
     Line("Системное событие · "+stamp(p.time,"dd.MM HH:mm"),M.padding(horizontal=18.dp,vertical=8.dp),14,accent,true)
     val description=p.eventLabel(v.people)
     androidx.compose.foundation.text.selection.SelectionContainer{
      Column(M.padding(horizontal=18.dp,vertical=8.dp)){
       Text(description,color=fg,fontSize=16.sp)
       if(p.text.isNotBlank()&&p.text!=description)Text(p.text,M.padding(top=6.dp),color=sub,fontSize=14.sp)
      }
     }
     HorizontalDivider(color=colors.outline)
    }
    if(direct!=null&&direct.eligible(p)){
     val level=v.receipt(p)
     Row(M.padding(horizontal=18.dp,vertical=10.dp),verticalAlignment=Alignment.CenterVertically){
      Icon(if(level==Receipt.Sent)Icons.Outlined.Check else Icons.Outlined.DoneAll,null,M.size(18.dp),tint=accent)
      Line(level.label,M.padding(start=8.dp),13,sub,n=2)
     }
    }
    if(p.event==null)RowItem(Icons.Outlined.Reply,"Ответить"){chosen=null;v.actionPost(p.id)?.let{v.editDraft(v.draft.copy(pending="",reply=it,edit=""))}}
    if(!thread&&!v.flat(r)&&(p.event==null||p.count>0))RowItem(Icons.Outlined.QuestionAnswer,"Обсуждение"){chosen=null;v.open(r,p.root.ifBlank{p.id},push=true)}
    RowItem(Icons.Outlined.Alarm,"Напомнить"){chosen=null;reminder=p.id}
    RowItem(Icons.Outlined.Forward,"Переслать"){chosen=null;v.forwardFiles=false;v.forward=v.actionPost(p.id)}
    if(v.allowTransfer&&p.files.isNotEmpty())RowItem(Icons.Outlined.AttachFile,"Переслать файлы","Оригиналы · "+p.files.size){chosen=null;v.forwardFiles=true;v.forward=v.actionPost(p.id)}
    RowItem(Icons.Outlined.ContentCopy,"Копировать текст"){v.actionPost(p.id)?.let{copy(ctx,it.visibleText().ifBlank{it.eventLabel(v.people)})};chosen=null}
    RowItem(Icons.Outlined.Link,"Копировать ссылку"){copy(ctx,v.permalink(p));chosen=null}
    RowItem(Icons.Outlined.BookmarkBorder,if(p.id in v.saved)"Убрать из сохранённых" else "Сохранить"){v.save(p);chosen=null}
    RowItem(Icons.Outlined.PushPin,if(p.pinned)"Открепить" else "Закрепить"){v.pin(p);chosen=null}
    if(p.event==null&&p.uid==v.me)RowItem(Icons.Outlined.Edit,"Изменить"){chosen=null;v.beginEdit(p)}
    if(p.event==null&&(p.uid==v.me||r.admin))RowItem(Icons.Outlined.Delete,"Удалить",color=colors.error){chosen=null;del=p.id}
   }
  }
 }
 reminderTarget?.let{p->Reminder(v,p){reminder=null}}
 deleteTarget?.let{p->Confirm("Удалить сообщение?","Сообщение будет удалено в Mattermost.",{del=null}){del=null;v.actionPost(p.id)?.let{v.delete(it)}}}
}
@Composable private fun TimeMark(v:Flow,p:Post,own:Boolean){
 val tint=if(own)lerp(sub,accent,.38f)else sub
 Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(3.dp)){
  if(p.pinned)Icon(Icons.Outlined.PushPin,"Закреплено",M.size(13.dp),tint=tint)
  Line((if(p.edited)"изм. " else "")+stamp(p.time),size=11,color=tint)
  if(own&&!p.deleted){
   val level=v.receipt(p)
   Icon(if(level==Receipt.Sent)Icons.Outlined.Check else Icons.Outlined.DoneAll,level.label,M.size(17.dp),tint=accent)
  }
 }
}
@Composable private fun TimedText(v:Flow,p:Post,own:Boolean){
 androidx.compose.ui.layout.Layout(content={
  Box{if(p.deleted)Row(verticalAlignment=Alignment.CenterVertically){
   Icon(Icons.Outlined.DeleteOutline,null,M.size(16.dp),tint=sub);Spacer(M.width(5.dp));Line("Сообщение удалено",size=14,color=sub,n=2)
  }else Rich(v,p.text,v.textSize)}
  TimeMark(v,p,own)
 }){items,bounds->
  val loose=bounds.copy(minWidth=0,minHeight=0)
  val body=items[0].measure(loose);val time=items[1].measure(loose)
  val gap=8.dp.roundToPx();val row=body.width+gap+time.width<=bounds.maxWidth
  val w=if(row)body.width+gap+time.width else max(body.width,time.width)
  val h=if(row)max(body.height,time.height)else body.height+time.height
  layout(w,h){body.placeRelative(0,0);time.placeRelative(w-time.width,h-time.height)}
 }
}
@Composable private fun EventRow(v:Flow,p:Post,focus:Boolean,options:()->Unit,replies:Boolean,open:()->Unit){
 val icon=when(p.event?.kind){
  "system_join_channel","system_guest_join_channel","system_add_to_channel","system_add_guest_to_chan",
  "system_join_team","system_add_to_team","system_team_abac_addition"->Icons.Outlined.PersonAdd
  "system_leave_channel","system_remove_from_channel","system_leave_team","system_remove_from_team",
  "system_team_abac_removal"->Icons.Outlined.PersonRemove
  "system_displayname_change","system_header_change","system_purpose_change"->Icons.Outlined.Edit
  else->Icons.Outlined.Info
 }
 Column(M.fillMaxWidth().background(if(focus)accent.copy(.18f)else Color.Transparent)
  .padding(horizontal=16.dp,vertical=5.dp),horizontalAlignment=Alignment.CenterHorizontally){
  Row(M.widthIn(max=450.dp).clip(RoundedCornerShape(17.dp)).background(colors.surface.copy(.94f))
   .combinedClickable(onClick={
    val e=p.event
    val id=e?.targetId?.ifBlank{p.uid}?:p.uid
    val person=v.people[id]
    if(person!=null)v.profile=person else if(!e?.targetLogin.isNullOrBlank())v.mention(e!!.targetLogin) else options()
   },onLongClick=options).padding(horizontal=11.dp,vertical=6.dp),
   verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(7.dp)){
   Icon(icon,null,M.size(16.dp),tint=sub)
   Text(p.eventLabel(v.people),M.weight(1f,false),color=fg.copy(.80f),textAlign=TextAlign.Center,
    fontSize=(v.textSize-3).coerceIn(12,16).sp,lineHeight=(v.textSize+1).coerceIn(16,21).sp,
    maxLines=8,overflow=TextOverflow.Ellipsis)
   TimeMark(v,p,false)
  }
  if(replies)Line(replyLabel(p.count),M.clip(round).background(colors.surface)
    .clickable(onClick=open).padding(horizontal=12.dp,vertical=5.dp),13,accent,true)
 }
}
@Composable private fun MessageCard(v:Flow,card:PostCard){
 val ctx=LocalContext.current
 val tint=accent
 Column(M.padding(vertical=3.dp).clip(RoundedCornerShape(8.dp))
  .background(tint.copy(.075f)).drawBehind{drawRect(tint,size=Size(3.dp.toPx(),size.height))}
  .padding(start=12.dp,end=10.dp,top=8.dp,bottom=8.dp),verticalArrangement=Arrangement.spacedBy(4.dp)){
  if(card.intro.isNotBlank())Rich(v,card.intro,14)
  if(card.heading.isNotBlank()){
   if(card.link.isEmpty())Rich(v,card.heading,v.textSize)
   else Text(card.heading+" ↗",M.clickable{v.navigateLink(ctx,card.link)},color=tint,fontSize=v.textSize.sp,fontWeight=FontWeight.SemiBold)
  }
  if(card.body.isNotBlank())Rich(v,card.body,v.textSize)
  if(card.caption.isNotBlank())Rich(v,card.caption,13)
 }
}
@Composable fun Bubble(v:Flow,p:Post,r:Room,first:Boolean,focus:Boolean,options:()->Unit,save:(FileRef)->Unit,displayRoot:String?=v.chat?.root,passive:Boolean=false){
 if(p.event!=null&&!p.deleted){
  EventRow(v,p,focus,options,p.count>0&&!v.flat(r)&&displayRoot==""){v.open(r,p.id,push=true)}
  return
 }
 val own=p.uid==v.me
 val group=r.kind!="D"&&!own
 val person=v.people[p.uid]
 val threshold=with(LocalDensity.current){56.dp.toPx()}
 var dx by remember{mutableFloatStateOf(0f)}
 val current by rememberUpdatedState(p)
 val co=rememberCoroutineScope()
 var release by remember{mutableStateOf<Job?>(null)}
 val haptic=LocalHapticFeedback.current
 val ready by remember(threshold){derivedStateOf{dx>=threshold}}
 Box(M.fillMaxWidth().background(if(focus)accent.copy(.18f)else Color.Transparent)){
  if(dx>0)Box(M.align(Alignment.CenterEnd).padding(end=12.dp).size(32.dp)
   .background(if(ready)blue else colors.surface,CircleShape),contentAlignment=Alignment.Center){
   Icon(Icons.Outlined.Reply,null,M.size(20.dp),tint=if(ready)Color.White else sub)
  }
  Row(M.fillMaxWidth().padding(horizontal=10.dp,vertical=if(first)4.dp else 2.dp)
    .then(if(p.deleted||passive)M else M.sideDrag(p.id,-1,{x->release?.cancel();dx=x.coerceAtMost(threshold*1.35f)},{x,_->
      if(x>=threshold&&v.chat?.room?.id==current.ch&&v.draft.edit.isEmpty()){
       v.editDraft(v.draft.copy(pending="",reply=current))
       haptic.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.TextHandleMove)
      }
      if(v.motion)release=co.launch{animate(dx,0f,animationSpec=tween(138)){value,_->dx=value}}else dx=0f
    })).graphicsLayer{translationX=-dx},
    horizontalArrangement=if(own)Arrangement.End else Arrangement.Start){
   if(group){if(first)Avatar(v,p.uid,v.author(p),32){v.profile=person}else Spacer(M.width(32.dp));Spacer(M.width(6.dp))}
   val bubble=RoundedCornerShape(17.dp,17.dp,if(own)4.dp else 17.dp,if(own)17.dp else 4.dp)
   val bubbleWidth=minOf(420.dp,LocalConfiguration.current.screenWidthDp.dp*(if(group).76f else .80f))
   Column(M.widthIn(max=bubbleWidth).clip(bubble).background(if(own)colors.tertiaryContainer else colors.secondaryContainer)
    .combinedClickable(enabled=!p.deleted&&!passive,onClick=options,onLongClick=options).padding(horizontal=11.dp,vertical=7.dp)){
    if(group&&first){
     val personColor=avatarColors[(p.uid.hashCode() and Int.MAX_VALUE)%avatarColors.size]
     Row(verticalAlignment=Alignment.CenterVertically){Line(v.author(p),M.weight(1f,false).clickable{v.profile=person}.padding(bottom=2.dp),14,
      if(fg.luminance()>.5f)lerp(personColor,Color.White,.57f) else lerp(personColor,Color.Black,.22f),true);MoodIcon(v,p.uid)}
    }
    val quote=p.text.startsWith("> ")&&p.text.contains("\n\n")
    p.meeting?.let{MeetingLink(it)}
    val inlineTime=p.meeting==null&&p.cards.isEmpty()&&!quote&&p.files.isEmpty()&&p.reacts.isEmpty()&&(p.count==0||v.flat(r)||displayRoot!="")
    if(inlineTime)TimedText(v,p,own)
    else if(p.deleted)Row(verticalAlignment=Alignment.CenterVertically){
     Icon(Icons.Outlined.DeleteOutline,null,M.size(16.dp),tint=sub);Spacer(M.width(5.dp));Line("Сообщение удалено",size=14,color=sub,n=3)
    }else if(p.text.isNotBlank()){
     val linkTint=accent
     if(quote)Column(M.clip(RoundedCornerShape(8.dp)).background(accent.copy(.1f)).drawBehind{drawRect(linkTint, size=Size(3.dp.toPx(),size.height))}.padding(start=10.dp,end=8.dp,top=6.dp,bottom=6.dp)){
      Rich(v,p.text.substringBefore("\n\n").drop(2),13)
     }
     Rich(v,if(quote)p.text.substringAfter("\n\n")else p.text,v.textSize)
    }
    p.cards.forEach{card->MessageCard(v,card)}
    if(p.cards.any{it.openOriginal}){
     val ctx=LocalContext.current
     TextButton({if(v.account!=null)browse(ctx,v.permalink(p))}){Text("Открыть в Mattermost ↗")}
    }
    p.files.forEach{raw->
     val f=resolveAttachment(v,raw)
     if(f.playable()){
      Box(M.width(228.dp).height(if(f.video())134.dp else 62.dp).clip(round).background(colors.background).clickable{v.playback=f},contentAlignment=Alignment.Center){
       if(f.video())VideoCover(v,f)
       Icon(Icons.Outlined.PlayArrow,"Воспроизвести",M.size(46.dp).clip(CircleShape).background(if(f.video())Color.Black.copy(.55f) else blue).padding(7.dp),tint=Color.White)
      }
     }else if(f.image){
      val path="files/"+f.id.seg()
      val image=networkImage(v,path+"/preview",900)
      Box(M.width(228.dp).height(148.dp).clip(round).background(colors.background).clickable{v.picture=path to f.name},contentAlignment=Alignment.Center){
       if(image!=null)Image(image,f.name,M.fillMaxSize(),contentScale=ContentScale.Crop)else Icon(Icons.Outlined.Image,f.name,tint=accent)
      }
     }
     Row(M.widthIn(max=240.dp).clickable{save(f)}.padding(vertical=6.dp),verticalAlignment=Alignment.CenterVertically){
      Icon(Icons.Outlined.FileDownload,"Скачать",tint=accent);Spacer(M.width(6.dp));Column(M.weight(1f,false)){Line(f.name,size=14,color=accent,n=2);if(f.size>0)Line(bytes(f.size),size=12,color=sub)}
     }
    }
    if(p.reacts.isNotEmpty())FlowRow(horizontalArrangement=Arrangement.spacedBy(4.dp)){
     p.reacts.forEach{(name,ids)->Row(M.padding(top=4.dp).clip(CircleShape)
      .background(if(v.me in ids)colors.primaryContainer else colors.background.copy(.6f)).clickable(enabled=!passive){v.react(p,name)}.padding(horizontal=8.dp,vertical=4.dp),verticalAlignment=Alignment.CenterVertically){Glyph(v,name,16);Line(" "+ids.distinct().size,size=13,color=if(v.me in ids)accent else fg)}}
    }
    if(!inlineTime){
     FlowRow(M.align(Alignment.End).padding(top=3.dp),horizontalArrangement=Arrangement.End){
      if(p.count>0&&!v.flat(r)&&displayRoot==""){
       Row(M.clickable{v.open(r,p.id,push=true)}.padding(end=16.dp,top=3.dp,bottom=3.dp),verticalAlignment=Alignment.CenterVertically){
        Icon(Icons.Outlined.QuestionAnswer,null,M.size(15.dp),tint=accent)
        Line(replyLabel(p.count),M.padding(start=5.dp),13,accent,true)
       }
      }
      TimeMark(v,p,own)
     }
    }
   }
  }
 }
}
@Composable fun Composer(v:Flow,editorLines:Int=5,compact:Boolean=false,tight:Boolean=false,narrowEditor:Boolean=false){
 val d=v.draft;val owner=v.key;val context=LocalContext.current
 var schedule by remember{mutableStateOf(false)}
 var editor by remember(owner){mutableStateOf(TextFieldValue(d.text,TextRange(d.text.length)))}
 val input=if(editor.text==d.text)editor else TextFieldValue(d.text,TextRange(d.text.length))
 SideEffect{if(editor.text!=d.text)editor=input}
 var tools by remember(owner){mutableStateOf(false)}
 var format by remember(owner){mutableStateOf<TextFieldValue?>(null)}
 var editing by remember(owner){mutableStateOf(false)}
 val focus=remember(owner){FocusRequester()}
 val keyboard=LocalSoftwareKeyboardController.current
 val focusManager=LocalFocusManager.current
 var restoreFocus by remember(owner){mutableStateOf(false)}
 LaunchedEffect(restoreFocus){
  if(restoreFocus){
   withFrameNanos{}
   focus.requestFocus()
   keyboard?.show()
   restoreFocus=false
  }
 }
 fun update(next:TextFieldValue){
  if(v.key==owner&&!v.sending&&v.draft.edit==d.edit){
   editor=next
   if(next.text!=d.text)v.editDraft(v.draft.copy(text=next.text),true)
  }
 }
 var attachMenu by remember(owner,v.api){mutableStateOf(false)}
 if(attachMenu&&d.edit.isEmpty()&&!v.sending){
  ScrollingSheet({attachMenu=false},colors.surface){
   Line("Прикрепить",M.padding(start=18.dp,bottom=8.dp),18,fg,true)
   fun choose(kind:AttachmentKind){
    attachMenu=false
    if(v.key==owner){
     val host=generateSequence(context){(it as? ContextWrapper)?.baseContext}.filterIsInstance<MainActivity>().firstOrNull()
     if(host==null)v.error="Не удалось открыть выбор вложения" else host.attachments.open(kind)
    }
   }
   RowItem(Icons.Outlined.PhotoCamera,"Камера","Сделать снимок"){choose(AttachmentKind.CAMERA)}
   RowItem(Icons.Outlined.PhotoLibrary,"Галерея","Фото и видео"){choose(AttachmentKind.GALLERY)}
   RowItem(Icons.Outlined.FolderOpen,"Файлы","Документы и другие вложения"){choose(AttachmentKind.FILES)}
   RowItem(Icons.Outlined.ContentPaste,"Из буфера обмена","Вставить текст и файлы вместе"){
    attachMenu=false
    if(v.key==owner&&!v.sending&&v.draft.edit==d.edit){
     runCatching{
      // Only inspect the clipboard after an explicit tap. Do not resolve URIs as text.
      val clip=context.getSystemService(android.content.ClipboardManager::class.java).primaryClip?:error("empty")
      val material=clipboardMaterial(clip,context.packageName)
      if(material.items.isNotEmpty()){
       require(material.items.size+v.draft.files.size<=v.maxFiles)
       if(v.beginAttachment(AttachmentKind.FILES)==null)return@RowItem
       v.finishAttachment(AttachmentKind.FILES,material.items)
      }
      if(material.text.isNotEmpty()){
       val start=input.selection.min
       val result=input.text.replaceRange(start,input.selection.max,material.text)
       update(TextFieldValue(result,TextRange(start+material.text.length)))
      }
     }.onFailure{v.error="В буфере нет доступных данных или превышен лимит вложений"}
    }
   }
  }
 }
 Column(M.fillMaxWidth().background(colors.surface).padding(horizontal=8.dp,vertical=if(compact)2.dp else 8.dp)){
  if(!compact)MentionSuggestions(v,input,::update)
  val active=v.chat
  active?.photoEditor?.let{session->
   if(d.files.any{it===session.file})key(session){PhotoMarkup(v,session){active.photoEditor=null}}
   else LaunchedEffect(session){if(active.photoEditor===session)active.photoEditor=null}
  }
  val hasExtras=d.reply!=null||d.pending.isNotEmpty()||d.edit.isNotEmpty()||d.files.isNotEmpty()||d.missing
  var details by remember(owner){mutableStateOf(false)}
  val extras:@Composable ()->Unit={
  if(d.pending.isNotEmpty()||d.reply!=null||d.edit.isNotEmpty())Row(M.padding(start=8.dp,bottom=if(compact)0.dp else 8.dp),verticalAlignment=Alignment.CenterVertically){
   Box(M.size(3.dp,36.dp).background(accent,CircleShape))
   Column(M.weight(1f).padding(start=12.dp)){
    Line(if(d.pending.isNotEmpty())"Ответ пока недоступен" else d.reply?.let{v.author(it)+(if(compact)" · "+preview(it,v.people) else "")}?:"Редактирование",color=accent,bold=true)
    if(!compact)d.reply?.let{Line(preview(it,v.people),size=13,color=sub)}
   }
   Ico(Icons.Outlined.Close,"Отмена"){if(d.edit.isNotEmpty())v.cancelEdit()else v.editDraft(d.copy(pending="",reply=null))}
  }
  if(d.missing){
   Column(M.fillMaxWidth().padding(horizontal=14.dp)){
    Line("Вложение недоступно. Прикрепите его заново или продолжите без него.",size=13,color=colors.error,n=4)
    TextButton({v.editDraft(d.copy(missing=false))}){Text(if(d.files.isEmpty())"Продолжить без вложения" else "Оставить только эти файлы")}
   }
  }
  if(d.files.isNotEmpty())DraftFiles(v,d.files){active?.photoEditor=PhotoSession(it)}
  }
  if(tight&&hasExtras){
   val title=listOfNotNull(
    when{d.edit.isNotEmpty()->"Правка";d.reply!=null||d.pending.isNotEmpty()->"Ответ";else->null},
    if(d.files.isNotEmpty())"Вложений · "+d.files.size else null,if(d.missing)"Файл недоступен" else null
   ).joinToString("   ")
   Row(M.fillMaxWidth().height(36.dp).clip(round).clickable{keyboard?.hide();details=true}.padding(horizontal=10.dp),verticalAlignment=Alignment.CenterVertically){
    Line(title,M.weight(1f),13,if(d.missing)colors.error else accent,true)
    Icon(Icons.Outlined.ExpandLess,"Показать детали",M.size(20.dp),tint=accent)
   }
  }else extras()
  if(details&&hasExtras)ScrollingSheet({details=false},colors.surface){
   Row(M.fillMaxWidth().padding(start=12.dp),verticalAlignment=Alignment.CenterVertically){
    Line("Черновик",M.weight(1f),16,fg,true);Ico(Icons.Outlined.Close,"Закрыть"){details=false}
   }
   extras()
  }
  if(!hasExtras&&details)LaunchedEffect(Unit){details=false}
  if(v.preparingAttachment)LinearProgressIndicator(M.fillMaxWidth())
  if(v.progress>=0)LinearProgressIndicator(progress={v.progress/100f},modifier=M.fillMaxWidth())
  Row(M.fillMaxWidth(),verticalAlignment=Alignment.Bottom,horizontalArrangement=Arrangement.spacedBy(8.dp)){
   BoxWithConstraints(M.weight(1f).clip(RoundedCornerShape(22.dp)).background(colors.surfaceVariant)){
    // Keep the text column stable while typing, even when adding or removing lines.
    val largeFont=LocalDensity.current.fontScale>1.2f
    val stacked=narrowEditor||!tight&&((!compact&&(editing||input.text.isNotEmpty()||largeFont))||
     maxWidth<238.dp||(maxWidth<270.dp&&editorLines>1))
    val end=if(d.edit.isEmpty())96.dp else 48.dp
    Box(M.fillMaxWidth().padding(start=if(stacked)14.dp else 48.dp,end=if(stacked)14.dp else end,
     bottom=if(stacked)48.dp else 0.dp).heightIn(min=48.dp).padding(vertical=11.dp).onFocusChanged{editing=it.hasFocus},contentAlignment=Alignment.CenterStart){
     SpellInput(v,input,if(stacked)(editorLines-1).coerceAtLeast(1) else editorLines,focus,::update)
    }
    Box(M.align(Alignment.BottomStart)){
     IconButton(enabled=!v.sending,onClick={
      format=input.copy(composition=null)
      focusManager.clearFocus()
     },modifier=M.size(48.dp).semantics{contentDescription="Форматирование"}){
      Text("Aa",color=if(format!=null)accent else sub,fontSize=with(LocalDensity.current){17.dp.toSp()},fontWeight=FontWeight.Medium)
     }
    }
    Row(M.align(Alignment.BottomEnd)){
     Ico(Icons.Outlined.SentimentSatisfiedAlt,"Эмодзи",if(tools)accent else sub){tools=!tools}
     if(d.edit.isEmpty())IconButton(enabled=!v.sending&&!v.preparingAttachment,onClick={keyboard?.hide();attachMenu=true},modifier=M.size(48.dp)){
      Icon(painterResource(R.drawable.paperclip),"Прикрепить файл",M.size(23.dp),tint=sub)
     }
    }
   }
   var confirmCommand by remember(owner,d.text){mutableStateOf(false)}
   val isCommand=d.text.matches(Regex("/[a-zA-Z0-9_-]+(?: .*|)"))&&d.files.isEmpty()&&d.reply==null&&d.pending.isEmpty()&&d.edit.isEmpty()
   if(confirmCommand)AlertDialog(onDismissRequest={confirmCommand=false},title={Text("Команда Mattermost")},text={Text(d.text.take(160))},
    confirmButton={TextButton({confirmCommand=false;v.command()}){Text("Выполнить")}},
    dismissButton={TextButton({confirmCommand=false;v.send()}){Text("Отправить текстом")}})
   val enabled=!v.preparingAttachment&&!v.importing&&!d.missing&&(d.text.isNotBlank()||d.files.isNotEmpty())
   val buttonColor by animateColorAsState(if(enabled)blue else colors.primaryContainer,if(v.motion)tween(110)else snap(),label="send")
   Box(M.size(48.dp).clip(CircleShape).background(buttonColor)
    .combinedClickable(enabled=enabled&&!v.sending,onClick={if(isCommand)confirmCommand=true else v.send()},onLongClickLabel="Запланировать отправку",onLongClick=if(d.edit.isEmpty())({schedule=true})else null),contentAlignment=Alignment.Center){
    if(v.sending)CircularProgressIndicator(M.size(22.dp),color=Color.White,strokeWidth=2.dp)
    else Icon(if(d.edit.isEmpty())Icons.Outlined.Send else Icons.Outlined.Check,"Отправить",M.size(23.dp),tint=if(enabled)Color.White else accent)
   }
  }
 }
 format?.let{original->
  FormatBar{op->
   format=null
   if(owner==v.key&&original.text==v.draft.text&&!v.sending){
    update(if(op==null)original else formatDraft(original,op))
    restoreFocus=true
   }
  }
 }
 if(tools)EmojiPicker(v,{tools=false}){name->
  val token=if(name in v.custom)":$name:" else v.standard.table[name]?:emoji[name]?:":$name:"
  if(v.key==owner&&v.draft.text==input.text){
   val start=input.selection.min
   val result=input.text.replaceRange(start,input.selection.max,token)
   editor=TextFieldValue(result,TextRange(start+token.length))
   v.editDraft(v.draft.copy(text=result),true)
  }
  tools=false
 }
 val graphite=v.dark==GRAPHITE
 LaunchedEffect(schedule){
  if(schedule){
   schedule=false;val cal=Calendar.getInstance().apply{add(Calendar.HOUR_OF_DAY,1)};val session=v.api
   val pickerContext=if(graphite)android.view.ContextThemeWrapper(context,R.style.GraphiteDialog) else context
   DatePickerDialog(pickerContext,{_,y,m,day->
    TimePickerDialog(pickerContext,{_,h,min->
     cal.set(y,m,day,h,min,0)
     if(v.api===session&&v.key==owner&&v.draft==d&&v.page=="chat"&&cal.timeInMillis>System.currentTimeMillis())v.send(cal.timeInMillis)else v.error="Проверьте время и чат"
    },cal.get(Calendar.HOUR_OF_DAY),cal.get(Calendar.MINUTE),true).show()
   },cal.get(Calendar.YEAR),cal.get(Calendar.MONTH),cal.get(Calendar.DAY_OF_MONTH)).show()
  }
 }
}
@Composable fun Viewer(v:Flow,p:Pair<String,String>){
 var attempt by remember(p){mutableIntStateOf(0)}
 val image=key(attempt){networkImage(v,p.first,2560)}
 val file=(v.posts.asSequence()+v.sideRows.asSequence()+v.pins.asSequence()).flatMap{it.files.asSequence()}.firstOrNull{p.first=="files/"+it.id}
 val destination=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")){uri->if(uri!=null&&file!=null&&v.picture==p)v.download(file,uri)}
 var zoom by remember{mutableFloatStateOf(1f)};var pan by remember{mutableStateOf(Offset.Zero)}
 Dialog({v.picture=null},properties=DialogProperties(usePlatformDefaultWidth=false)){
  val screen=LocalConfiguration.current.screenWidthDp
  val density=LocalDensity.current.density
  Box(M.fillMaxSize().background(Color.Black).pointerInput(Unit){detectTransformGestures{_,d,z,_->zoom=(zoom*z).coerceIn(1f,6f);pan=if(zoom==1f)Offset.Zero else pan+d}}.then(if(zoom==1f)M.sideDrag(p,1,{},{x,speed->if(canReturn(x,screen*density,density,speed))v.picture=null})else M).pointerInput(Unit){
    detectTapGestures(onDoubleTap={zoom=if(zoom==1f)2.5f else 1f;pan=Offset.Zero},onTap={v.picture=null})
  }){
   if(image!=null)Image(image,p.second,M.fillMaxSize().graphicsLayer(scaleX=zoom,scaleY=zoom,translationX=pan.x,translationY=pan.y),contentScale=ContentScale.Fit)
   else if(v.unavailable.containsKey(p.first+"_2560")){
    Column(M.align(Alignment.Center),horizontalAlignment=Alignment.CenterHorizontally){
     Line("Изображение недоступно",color=Color.White)
     TextButton({v.unavailable.remove(p.first+"_2560");attempt++}){Text("Повторить",color=Color.White)}
    }
   }else Line("Загрузка изображения…",M.align(Alignment.Center),color=Color.White)
   Row(M.fillMaxWidth().background(Color.Black.copy(.6f)).statusBarsPadding(),verticalAlignment=Alignment.CenterVertically){
    Ico(Icons.Outlined.Close,"Закрыть",Color.White){v.picture=null}
    Line(p.second,M.weight(1f),color=Color.White)
    if(file!=null)Ico(Icons.Outlined.FileDownload,"Скачать оригинал",Color.White){if(v.canExportFile())destination.launch(file.name)}
   }
   if(image!=null)Row(M.align(Alignment.BottomCenter).navigationBarsPadding().padding(12.dp).background(Color.Black.copy(.7f),CircleShape),verticalAlignment=Alignment.CenterVertically){
    Ico(Icons.Outlined.Remove,"Уменьшить",Color.White){zoom=(zoom/1.5f).coerceAtLeast(1f);if(zoom==1f)pan=Offset.Zero}
    Line((zoom*100).roundToInt().toString()+"%",M.clickable{zoom=1f;pan=Offset.Zero}.padding(9.dp),14,Color.White)
    Ico(Icons.Outlined.Add,"Увеличить",Color.White){zoom=(zoom*1.5f).coerceAtMost(6f)}
   }
  }
 }
}