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
import androidx.compose.material.icons.filled.*
import androidx.compose.runtime.saveable.*
import androidx.compose.foundation.selection.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.*
import java.util.*
import java.text.SimpleDateFormat
import org.json.*

@Composable fun SearchBox(q:String,hint:String,change:(String)->Unit){
 Row(M.padding(horizontal=16.dp,vertical=8.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(colors.surfaceVariant)
  .padding(start=12.dp).heightIn(min=46.dp),verticalAlignment=Alignment.CenterVertically){
  Icon(Icons.Outlined.Search,null,M.size(21.dp),tint=sub)
  Box(M.weight(1f).padding(horizontal=10.dp,vertical=8.dp)){
   if(q.isEmpty())Line(if(LocalDensity.current.fontScale>1.2f)"Поиск" else hint,size=16,color=sub)
   BasicTextField(q,change,modifier=M.fillMaxWidth(),singleLine=true,cursorBrush=SolidColor(accent),
    textStyle=TextStyle(color=fg,fontSize=16.sp))
  }
  if(q.isNotEmpty())Ico(Icons.Outlined.Cancel,"Очистить"){change("")}
 }
}
@Composable fun RoomRow(v:Flow,r:Room,hold:(()->Unit)?=null,pinned:Boolean=false,open:()->Unit){
 val p=v.latest[r.id]?.takeUnless{it.hiddenEvent(v.eventMode)}
 if(v.foreground&&v.page=="home"&&v.tab==0&&v.peekId.isBlank()&&v.profile==null&&v.picture==null&&p!=null&&p.uid==v.me&&r.kind=="D")LaunchedEffect(v.api,r.id,p.id,v.live){v.watchPreview(r,p)}
 LaunchedEffect(r.id,r.time,v.flat(r),v.eventMode){v.loadPreview(r)}
 val unread=r.unread>0&&!r.muted
 val sender=when{p==null||p.deleted||p.event!=null->"";p.uid==v.me->"Вы";r.kind=="D"->"";else->v.author(p)}
 val body=if(p!=null)remember(p){derivedStateOf{preview(p,v.people)}}.value else when(r.kind){"D"->status(v.presence[r.peer]);"P"->"Закрытый канал";"G"->"Групповой чат";else->"Канал"}
 val name=v.title(r)
 Row(M.fillMaxWidth().combinedClickable(onClick=open,onLongClick=hold).padding(start=14.dp,end=16.dp,top=if(v.compactRows)5.dp else 10.dp,bottom=if(v.compactRows)5.dp else 10.dp),verticalAlignment=Alignment.CenterVertically){
  if(v.showAvatars)Box{
   Box(if(hold==null)M else M.combinedClickable(onClick=open,onLongClick={v.peekId=r.id},onLongClickLabel="Предпросмотр")){
    Avatar(v,r.peer,name,if(v.compactRows)40 else 52,r.kind)
   }
   if(r.kind=="D")JiraBadge(v,r.peer)
  }
  Column(M.padding(start=12.dp).weight(1f),verticalArrangement=Arrangement.spacedBy(3.dp)){
   Row(verticalAlignment=Alignment.CenterVertically){
    Row(M.weight(1f),verticalAlignment=Alignment.CenterVertically){
     NameLine(v,name,r.peer,16,M.weight(1f,false))
     if(r.muted)Icon(Icons.Outlined.NotificationsOff,null,tint=sub,modifier=M.padding(start=4.dp).size(15.dp))
    }
    
    if(r.kind=="D"&&p!=null&&p.uid==v.me&&!p.deleted&&p.event==null){
     val level=v.receipt(p,r)
     Icon(if(level==Receipt.Sent)Icons.Outlined.Check else Icons.Outlined.DoneAll,level.label,M.padding(start=4.dp).size(17.dp),tint=accent)
    }
    if(pinned)Icon(Icons.Outlined.PushPin,"Закреплено",M.padding(start=4.dp).size(15.dp).rotate(32f),tint=accent)
    Line(dateLabel(r.time),M.padding(start=6.dp),12,if(unread)accent else sub)
   }
   Row(verticalAlignment=Alignment.CenterVertically){
    val icons=InlineIcons(v)
    Text(buildAnnotatedString{
     if(sender.isNotBlank())withStyle(SpanStyle(color=if(r.muted)sub else accent)){append(sender+": ")}
     icons.appendTo(this,body)
    },M.weight(1f),inlineContent=icons.content,fontSize=15.sp,lineHeight=20.sp,maxLines=1,overflow=TextOverflow.Ellipsis,color=if(unread)fg.copy(.87f)else sub)
    if(r.unread>0&&v.smart.mode("rows",true)!=Badge.OFF){Spacer(M.width(8.dp));UnreadBadge(tally(listOf(r),true,true),v.smart.mode("rows",true),r.muted)}
   }
  }
 }
}
@Composable fun Home(v:Flow){
 var menu by remember{mutableStateOf<Room?>(null)}
 var teams by remember{mutableStateOf(false)}
 var options by remember{mutableStateOf(false)}
 var editing by rememberSaveable{mutableStateOf(false)}
 val tabs=listOf("Чаты","Обсуждения","Поиск","Настройки")
 val saved=rememberSaveableStateHolder()
 if(editing&&v.page=="home"&&v.tab==0){Organize(v){editing=false};return}
 BoxWithConstraints(M.fillMaxSize()){
 val constrained=v.tab==2&&maxHeight<260.dp
 val narrow=maxWidth.value<306f*LocalDensity.current.fontScale
 Column(M.fillMaxSize()){
  if(v.tab==0){
   v.rooms.find{it.id==v.sideId}?.let{SideStrip(v,it,true)}
   Row(M.fillMaxWidth().padding(start=16.dp,end=4.dp).heightIn(min=56.dp),verticalAlignment=Alignment.CenterVertically){
    Row(M.weight(1f).clickable{teams=true;v.reloadTeams()}.heightIn(min=52.dp),verticalAlignment=Alignment.CenterVertically){
     Image(painterResource(R.drawable.mark),null,M.size(32.dp))
     Spacer(M.width(10.dp))
     Column(M.weight(1f,false)){
      Line(v.teams.find{it.id==v.team}?.name?:"MatterFlow",size=20,bold=true)
      if(!v.live)Line(if(v.listBusy)"Загрузка…" else "Подключение…",size=12,color=sub)
     }
     Icon(Icons.Outlined.ExpandMore,"Сменить команду",tint=sub,modifier=M.size(20.dp))
    }
    Ico(Icons.Outlined.Edit,"Порядок чатов и папки",accent){editing=true}
    Box{
     Ico(Icons.Outlined.MoreVert,"Сортировка и обновление"){options=true}
     DropdownMenu(options,{options=false},containerColor=colors.surfaceVariant,shape=round){
      DropdownMenuItem(text={Text("Начать переписку")},leadingIcon={Icon(Icons.Outlined.AddComment,null)},onClick={options=false;v.tab=2})
      DropdownMenuItem(text={Text("Порядок чатов и папки")},leadingIcon={Icon(Icons.Outlined.Edit,null)},onClick={options=false;editing=true})
      HorizontalDivider(color=colors.outline)
      DropdownMenuItem(text={Text("Обновить")},leadingIcon={Icon(Icons.Outlined.Refresh,null)},onClick={options=false;v.refresh()})
     }
    }
   }
   if(v.switchingTeam.isNotEmpty())LinearProgressIndicator(M.fillMaxWidth().height(2.dp))
  }else if(!constrained)Bar(tabs[v.tab],v::goBack){if(v.tab==1)Ico(Icons.Outlined.Refresh,"Обновить"){v.discussions()}}
  Box(M.weight(1f).fillMaxWidth()){
   saved.SaveableStateProvider(v.tab){
    when(v.tab){
     0->Rooms(v,{menu=it})
     1->Topics(v)
     2->Search(v)
     3->Settings(v)
    }
   }
  }
  HorizontalDivider(color=colors.outline,thickness=.5.dp)
  if(!constrained)Row(M.fillMaxWidth().heightIn(min=60.dp).selectableGroup(),verticalAlignment=Alignment.CenterVertically){
   tabs.forEachIndexed{i,label->
    val selected=i==v.tab
    val c by animateColorAsState(if(selected)accent else sub,if(v.motion)tween(130)else snap(),label="tab")
    Column(M.weight(1f).then(if(narrow)M.semantics{contentDescription=label}else M)
     .selectable(selected,role=androidx.compose.ui.semantics.Role.Tab,onClick={v.tab=i}).heightIn(min=48.dp).padding(vertical=8.dp),
     horizontalAlignment=Alignment.CenterHorizontally,verticalArrangement=Arrangement.spacedBy(3.dp)){
     val update=if(i==3)v.appUpdates.available else null
     Box(M.size(24.dp)){
      if(i==0){
       Icon(painterResource(if(selected)R.drawable.chats_mail_selected else R.drawable.chats_mail),null,tint=c,modifier=M.size(24.dp))
      }else{
       val glyph=when(i){
        1->if(selected)Icons.Filled.ChatBubble else Icons.Outlined.ChatBubbleOutline
        2->if(selected)Icons.Filled.Search else Icons.Outlined.Search
        else->if(selected)Icons.Filled.Settings else Icons.Outlined.Settings
       }
       Icon(glyph,update?.let{"Доступна версия $it"},tint=c,modifier=M.size(24.dp))
      }
      if(update!=null)Box(M.align(Alignment.TopEnd).offset(x=4.dp,y=(-3).dp).size(12.dp)
       .background(colors.surface,CircleShape).padding(2.dp).background(Color(0xFFFFBD28),CircleShape))
     }
     if(!narrow)Line(label,size=11,color=c,bold=selected)
    }
   }
  }
 }
 }
 menu?.let{r->ScrollingSheet({menu=null},containerColor=colors.surface){
  Line(v.title(r),M.padding(horizontal=18.dp),18,fg,true)
  RowItem(Icons.Outlined.DoneAll,if(r.unread>0)"Прочитал" else "Отметить непрочитанным"){menu=null;if(r.unread>0)v.read(r)else v.unread(r)}
  RowItem(Icons.Outlined.Visibility,"Предпросмотр","Без отметки о прочтении"){menu=null;v.peekId=r.id}
  SideAction(v,r){menu=null}
  ChannelLink(v,r){menu=null}
  RoomOptions(v,r){menu=null}
  RowItem(Icons.Outlined.Info,"Информация"){menu=null;v.open(r);v.info()}
 }}
 if(teams)ScrollingSheet({teams=false},containerColor=colors.surface){
  Section("Команды Mattermost")
  v.teams.forEach{t->
   val current=t.id==v.team
   RowItem(if(current)Icons.Outlined.CheckCircle else Icons.Outlined.Groups,t.name,
    when{t.id==v.switchingTeam->"Подключение…";current->"Выбрана · "+t.slug;else->t.slug},if(current)accent else fg){
    teams=false;v.switchTeam(t.id)
   }
  }
  if(v.teams.isEmpty())RowItem(Icons.Outlined.Refresh,"Обновить список команд"){v.reloadTeams()}
  HorizontalDivider(color=colors.outline)
  Accounts(v){teams=false}
 }
}
@Composable fun RoomOptions(v:Flow,r:Room,close:()->Unit){
 RowItem(Icons.Outlined.NotificationsOff,if(r.muted)"Включить уведомления" else "Заглушить чат"){v.mute(r);close()}
 PinAction(v,r,v.folder,close)
 if(!v.folders.managed(r.id)){
  val current=v.folders.location(r.id)
  RowItem(Icons.Outlined.FolderOpen,"Переместить в папку…",current?.label.orEmpty()){close();v.folderEditor=r}
 }
 ChatRule(v,r)
 RowItem(Icons.Outlined.Inbox,if(r.id in v.hidden)"Показывать в «Новых»" else "Скрыть из «Новых»"){v.hide(r);close()}
}
fun folderRows(id:String,rooms:List<Room>,folders:List<Folder>,hidden:Set<String>):List<Room> = when(id){
 "all"->rooms
 "new"->rooms.filter{it.unread>0&&it.id !in hidden}
 "dm"->rooms.filter{it.kind=="D"}
 "groups"->rooms.filter{it.kind=="G"}
 "channels"->rooms.filter{it.kind=="O"||it.kind=="P"}
 else->{val ids=folders.find{it.id==id}?.ids.orEmpty().toSet();rooms.filter{it.id in ids}}
}
fun folderBadge(rows:List<Room>,messages:Boolean=false):Int{
 val seen=hashSetOf<String>()
 return rows.sumOf{if(it.unread<=0||it.muted&&it.mentions<=0||!seen.add(it.id))0L
  else if(!messages)1L else if(it.muted)it.mentions.toLong() else it.unread.toLong()}.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}
@Composable fun Rooms(v:Flow,hold:(Room)->Unit){
 var menu by remember{mutableStateOf<String?>(null)}
 val data by remember(v){derivedStateOf{v.tabData()}}
 val list=remember(data){data.map{it.first}}
 menu?.let{id->FolderSheet(v,id){menu=null}}
 val selected=list.indexOfFirst{it.first==v.folder}.coerceAtLeast(0)
 val pager=rememberPagerState(initialPage=selected,pageCount={list.size})
 val co=rememberCoroutineScope()
 val scroll=rememberLazyListState()
 LaunchedEffect(selected){
  if(!pager.isScrollInProgress&&pager.settledPage!=selected)pager.scrollToPage(selected)
 }
 LaunchedEffect(list){
  val initial=list.indexOfFirst{it.first==v.folder}.coerceAtLeast(0)
  if(pager.currentPage!=initial)pager.scrollToPage(initial)
  var move:Job?=null
  snapshotFlow{pager.settledPage}.collect{page->
   list.getOrNull(page)?.let{v.folder=it.first}
   move?.cancel()
   move=launch{
    val target=(page-1).coerceAtLeast(0)
    if(v.motion)scroll.animateScrollToItem(target)else scroll.scrollToItem(target)
   }
  }
 }
 Column{
  LazyRow(M.padding(horizontal=10.dp,vertical=5.dp).fillMaxWidth().clip(CircleShape).background(colors.surfaceVariant),
   state=scroll,contentPadding=PaddingValues(4.dp),horizontalArrangement=Arrangement.spacedBy(3.dp)){
   itemsIndexed(list,key={_,f->f.first}){i,f->
    val active=i==pager.currentPage
    val badge=data[i].second
    val fill by animateColorAsState(if(active)colors.primaryContainer else Color.Transparent,if(v.motion)tween(125)else snap(),label="folder")
    Row(M.clip(CircleShape).background(fill).combinedClickable(onLongClick={menu=f.first},onClick={co.launch{if(v.motion)pager.animateScrollToPage(i) else pager.scrollToPage(i)}})
      .heightIn(min=40.dp).padding(horizontal=13.dp),verticalAlignment=Alignment.CenterVertically){
     if(f.first=="jira")Icon(Icons.Outlined.Assignment,null,M.padding(end=4.dp).size(16.dp),tint=accent)
     Line(f.second,M.widthIn(max=195.dp),size=15,color=if(active)accent else sub,bold=true)
     val mode=v.smart.mode(f.first,v.showBadges,v.compactDefault)
     if(badge.count.total>0&&mode!=Badge.OFF){
      Spacer(M.width(if(mode==Badge.COMPACT)4.dp else 6.dp))
      UnreadBadge(badge.count,mode,mode==Badge.COMPACT&&badge.onlyMuted)
     }
    }
   }
  }
  if(v.listBusy&&v.rooms.isEmpty())LinearProgressIndicator(M.fillMaxWidth().height(1.dp))
  else HorizontalDivider(color=colors.outline,thickness=1.dp)
  HorizontalPager(pager,M.fillMaxSize(),verticalAlignment=Alignment.Top,key={list[it].first}){i->
   val id=list[i].first
   if(id=="jira"){JiraFolder(v,hold);return@HorizontalPager}
   val sorted by remember(v,id){derivedStateOf{v.sortedRows(id,v.rowsFor(id,v.rooms))}}
   val pinned by remember(v,id){derivedStateOf{v.pinsFor(id).toSet()}}
   LazyColumn(M.fillMaxSize(),contentPadding=PaddingValues(bottom=8.dp)){
    // At the top, anchor the list to its beginning rather than a chat that may move down.
    // Once scrolled, the visible room ID remains the anchor.
    item(key=":top"){Spacer(M.height(1.dp))}
    items(sorted,key={it.id}){r->RoomRow(v,r,{hold(r)},r.id in pinned){v.open(r)};HorizontalDivider(M.padding(start=78.dp),color=colors.outline,thickness=.5.dp)}
    if(sorted.isEmpty()&&!v.listBusy)item{Empty(if(id=="new")"Все сообщения прочитаны" else "Здесь пока нет чатов")}
   }
  }
 }
}
fun replyLabel(n:Int):String{
 val word=when{n%100 in 11..14->"ответов";n%10==1->"ответ";n%10 in 2..4->"ответа";else->"ответов"}
 return "$n $word"
}
@Composable fun Topics(v:Flow){
 LaunchedEffect(v.team){v.discussions()}
 var query by rememberSaveable{mutableStateOf("")}
 var unread by rememberSaveable{mutableStateOf(false)}
 val topics=v.topics.filter{t->(!unread||t.unread>0)&&(query.isBlank()||t.root.text.contains(query,true)||v.author(t.root).contains(query,true)||v.rooms.find{it.id==t.root.ch}?.let{v.title(it).contains(query,true)}==true)}
 LazyColumn(M.fillMaxSize()){
  item{
   SearchBox(query,"Поиск в загруженных обсуждениях"){query=it}
   Row(M.padding(horizontal=12.dp).horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(6.dp),verticalAlignment=Alignment.CenterVertically){
    Choice(!unread,"Все"){unread=false};Choice(unread,"Непрочитанные"){unread=true}
   }
   if(v.topicBusy)LinearProgressIndicator(M.fillMaxWidth())
  }
  if(!v.topicBusy&&topics.isEmpty())item{Empty(if(query.isNotBlank()||unread)"Нет подходящих обсуждений" else "Здесь появятся обсуждения, на которые вы подписаны",Icons.Outlined.QuestionAnswer)}
  items(topics,key={it.root.id}){t->
   val r=v.rooms.find{it.id==t.root.ch}
   val name=v.author(t.root)
   Row(M.fillMaxWidth().clickable{if(r!=null)v.open(r,t.root.id)else v.locate(t.root)}.padding(16.dp)){
    if(t.root.event==null)Avatar(v,t.root.uid,name,44)else Icon(Icons.Outlined.Info,null,M.size(44.dp),tint=sub)
    Column(M.padding(start=12.dp).weight(1f),verticalArrangement=Arrangement.spacedBy(4.dp)){
     Row(verticalAlignment=Alignment.CenterVertically){
      Line(r?.let{v.title(it)}?:"Обсуждение",M.weight(1f),16,fg,true)
      Line(dateLabel(t.root.time),size=12,color=sub)
     }
     IconLine(v,(if(t.root.event==null)name+": " else "")+preview(t.root,v.people))
     Row(verticalAlignment=Alignment.CenterVertically){
      Icon(Icons.Outlined.QuestionAnswer,null,M.size(16.dp),tint=accent)
      Line(replyLabel(t.replies),M.padding(start=6.dp).weight(1f),14,accent,true);Count(t.unread)
     }
    }
   };HorizontalDivider(M.padding(start=72.dp),color=colors.outline)
  }
  if(!v.topicBusy&&v.topicCursor.isNotEmpty())item{RowItem(Icons.Outlined.ExpandMore,"Ещё обсуждения"){v.discussions(true)}}
 }
}
@Composable fun Search(v:Flow){
 var q by rememberSaveable{mutableStateOf("")}
 var joining by remember{mutableStateOf<Room?>(null)}
 joining?.let{c->Confirm("Вступить в канал?",c.title,{joining=null}){joining=null;v.join(c)}}
 LaunchedEffect(q){v.search(q)}
 Column{
  SearchBox(q,"Чаты, люди и сообщения"){q=it}
  if(v.searching)LinearProgressIndicator(M.fillMaxWidth())
  LazyColumn{
   if(q.isBlank())item{
    RowItem(Icons.Outlined.AttachFile,"Поиск файлов"){v.page="files"}
    RowItem(Icons.Outlined.GroupAdd,"Создать группу"){v.page="group"}
    RowItem(Icons.Outlined.AddCircleOutline,"Создать канал"){v.page="channel"}
    HorizontalDivider(color=colors.outline)
    Section("Недавние чаты")
   }
   val rooms=v.rooms.filter{v.roomMatches(it,q)}.sortedByDescending{it.time}
   if(q.isNotBlank()){
    if(v.results.users.isNotEmpty())item{Section("Люди")}
    items(v.results.users){u->val current=v.people[u.id]?:u;if(!current.inactive)PersonRow(v,current){v.profile=current}}
    if(v.morePeople&&!v.searching)item{TextButton({v.moreEmployees()}){Text("Показать ещё сотрудников")}}
    if(v.results.channels.isNotEmpty())item{Section("Каналы")}
    items(v.results.channels){r->RowItem(Icons.Outlined.Tag,r.title,"Вступить в канал"){joining=r}}
   }
   if(q.isNotBlank()&&rooms.isNotEmpty())item{Section("Чаты")}
   items(rooms){r->RoomRow(v,r){v.open(r)}}
   if(q.isNotBlank()&&v.results.posts.isNotEmpty())item{Section("Сообщения")}
   if(q.isNotBlank())items(v.results.posts){p->PostRow(v,p)}
   if(!v.searching&&q.isNotBlank()&&rooms.isEmpty()&&v.results==Found())item{Empty("Ничего не найдено",Icons.Outlined.Search)}
  }
 }
}
@Composable fun PostRow(v:Flow,p:Post){
 Column(M.fillMaxWidth().clickable{v.locate(p)}.padding(16.dp)){
  Line(v.author(p)+" · "+stamp(p.time,"dd.MM HH:mm"),color=accent,bold=true)
  IconLine(v,preview(p,v.people),3)
 };HorizontalDivider(color=colors.outline)
}
@Composable fun Collection(v:Flow,pinned:Boolean){
 Column{Bar(if(pinned)"Закреплённые" else "Сохранённые",v::back)
 LazyColumn{
  if(v.pins.isEmpty()&&!v.collectionBusy)item{Empty("Нет сообщений",Icons.Outlined.BookmarkBorder)}
  items(v.pins,key={it.id}){p->PostRow(v,p)}
  if(v.collectionBusy)item{LinearProgressIndicator(M.fillMaxWidth())}
  else if(!pinned&&v.savedNext>0)item{RowItem(Icons.Outlined.ExpandMore,"Показать ещё"){v.collection(true,true)}}
 }}
}
@Composable fun Forward(v:Flow){
 var q by remember{mutableStateOf("")}
 Column{Bar("Переслать",v::back);SearchBox(q,"Выберите чат"){q=it}
 Line(if(v.forwardFiles)"Оригиналы прикрепятся к черновику. Отправьте их вручную." else "Ссылка появится в черновике",M.padding(16.dp),14,sub)
 LazyColumn{items(v.rooms.filter{v.roomMatches(it,q)}.sortedByDescending{it.time}){r->RoomRow(v,r){v.forwardTo(r)}}}}
}
@Composable internal fun SharePicker(v:Flow,data:SharedMaterial){
 var q by remember(data,v.account?.scope){mutableStateOf("")}
 androidx.compose.ui.window.Dialog({v.sharing=null},properties=androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth=false)){
  Surface(M.fillMaxSize(),color=colors.surface){
   Column(M.safeDrawingPadding().imePadding()){
    Bar("В черновик",{v.sharing=null})
    Row(M.horizontalScroll(rememberScrollState()).padding(horizontal=12.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
     v.sessions.forEach{s->FilterChip(selected=s.scope==v.account?.scope,onClick={if(s.scope!=v.account?.scope&&!v.sending&&!v.importing)v.select(s)},
      label={Line("@"+s.user.login+" · "+Uri.parse(s.base).host,M.widthIn(max=300.dp),13)})}
    }
    Line(if(data.items.isEmpty())data.text else "Вложений · "+data.items.size+"   "+data.text,M.padding(horizontal=16.dp,vertical=6.dp),14,sub,n=2)
    SearchBox(q,"Найти чат"){q=it}
    if(v.importing||v.loading)LinearProgressIndicator(M.fillMaxWidth())
    if(v.error.isNotEmpty())Line(v.error,M.padding(12.dp),14,colors.error,n=3)
    val rows=v.rooms.filter{v.roomMatches(it,q)}.sortedByDescending{it.time}
    if(rows.isEmpty()&&!v.loading)Line("Нет доступных чатов",M.padding(16.dp),14,sub)
    LazyColumn{items(rows,key={it.id}){r->RoomRow(v,r){v.importShared(r,data)}}}
   }
  }
 }
}
private fun Flow.roomMatches(room:Room,q:String)=title(room).contains(q.trim(),true)||people[room.peer]?.let{names.policy.matches(it,q)}==true
