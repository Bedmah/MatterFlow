package io.matterflow.mobile

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.*
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import kotlinx.coroutines.delay

private data class Landing(val item:HeldRoom,val target:Offset)
private data class FolderTransfer(val roomId:String,val folderId:String?,val title:String?)

private val sortTitles=mapOf("recent" to "По активности","alpha" to "По алфавиту","manual" to "Вручную")
private fun sortIcon(mode:String)=when(mode){
 "manual"->Icons.Outlined.DragIndicator
 "alpha"->Icons.Outlined.SortByAlpha
 else->Icons.Outlined.Schedule
}

internal fun reorderVisible(folder:Folder,rows:List<Room>,from:String,to:String):SidebarEdit.Order?{
 val members=folder.ids.toSet()
 val visible=rows.map{it.id}.filter{it in members}.toMutableList()
 val index=visible.indexOf(to)
 if(index<0||from==to||!visible.remove(from))return null
 visible.add(index,from)
 return SidebarEdit.Order(folder,visible)
}

private fun LazyListState.at(pos:Float)=layoutInfo.visibleItemsInfo.firstOrNull{
 pos>=it.offset+layoutInfo.beforeContentPadding&&pos<it.offset+it.size+layoutInfo.beforeContentPadding
}?.key as? String

@Composable fun Organize(v:Flow,close:()->Unit){
 val folders=v.folders
 val fav=folders.favorites()
 val tabs=remember(folders,v.smart.order){editorTabs(folders)+builtIns.toList().filter{pair->folders.tabs(true).none{it.first==pair.first}}}
 val id=v.folder.takeIf{key->tabs.any{it.first==key}}?:"all"
 val mode=v.sortMode(id)
 val current=folders.find{it.id==id}
 val liveRows by remember(id,v,mode){derivedStateOf{v.sortedRows(id,v.rowsFor(id,v.rooms))}}
 val pinned=v.smart.pins[id].orEmpty().toSet()
 val locations=remember(folders){folders.filter{it.editable}.flatMap{f->f.ids.map{it to f}}.toMap()}
 val blocked=remember(folders){folders.filter{it.type=="managed"}.flatMap{it.ids}.toSet()}
 var options by remember(id){mutableStateOf(false)}
 var actions by remember(id){mutableStateOf<String?>(null)}
 var held by remember(id){mutableStateOf<HeldRoom?>(null)}
 var landing by remember(id){mutableStateOf<Landing?>(null)}
 var pending by remember(id){mutableStateOf<FolderTransfer?>(null)}
 var savingOrder by remember(id){mutableStateOf<List<Room>?>(null)}
 LaunchedEffect(v.savingFolder){if(!v.savingFolder)savingOrder=null}
 val rows=held?.rows?:savingOrder?.takeIf{v.savingFolder}?:liveRows
 val bar=rememberLazyListState(initialFirstVisibleItemIndex=(tabs.indexOfFirst{it.first==id}-1).coerceAtLeast(0))
 val list=rememberLazyListState()
 val drag=held
 val source=drag?.let{locations[it.room.id]}
 val localPins=v.smart.pins[id].orEmpty()
 val draggingPin=drag?.room?.id in localPins
 val reorder=if(draggingPin)Folder(id,"",localPins,"local")else source?.takeIf{it==current||id=="all"&&it==fav}
 val haptic=LocalHapticFeedback.current
 val density=LocalDensity.current
 // Keep the grip outside the system back gesture and leave avatars available for scrolling.
 val gripInset=with(density){(WindowInsets.systemGestures.getLeft(this,LayoutDirection.Ltr).toDp()-12.dp).coerceAtLeast(0.dp)}
 val gripWidth=gripInset+48.dp
 var width by remember{mutableIntStateOf(0)}
 var height by remember{mutableIntStateOf(0)}
 val tabHeight=with(density){maxOf(52.dp,20.sp.toDp()+20.dp)}
 val hintHeight=with(density){maxOf(48.dp,18.sp.toDp()*2+8.dp)}
 val tabsEnd=with(density){tabHeight.roundToPx().toFloat()}
 val listTop=with(density){tabsEnd+hintHeight.roundToPx()}
 fun targetTab(pos:Offset)=if(pos.y in 0f..<tabsEnd&&pos.x in 0f..<width.toFloat())
  bar.at(pos.x)?.takeIf{canDrop(it,source?.id,folders)} else null
 fun targetChat(pos:Offset)=if(pos.y>=listTop&&pos.y<height&&pos.x in 0f..<width.toFloat())
  list.at(pos.y-listTop)else null
 val drop by remember(drag,folders,width,tabsEnd){derivedStateOf{drag?.let{targetTab(it.point)}}}
 val over by remember(drag,reorder,width,height,listTop){derivedStateOf{
  if(drag==null||reorder==null)null else targetChat(drag.point)?.takeIf{it!=drag.room.id&&it in reorder.ids}
 }}
 val fromIndex=remember(drag){rows.indexOfFirst{it.id==drag?.room?.id}}
 val overIndex=remember(drag,over){if(over==null)-1 else rows.indexOfFirst{it.id==over}}
 fun finishDrag(){
  val item=held?:return
  val room=item.room
  val origin=locations[room.id]
  val folder=targetTab(item.point)?.takeIf{canDrop(it,origin?.id,folders)}
  val to=targetChat(item.point)
  held=null
  if(v.savingFolder||v.sidebarUnavailable||v.rooms.none{it.id==room.id}||v.folders!=folders)return
  if(folder!=null){
   val dest=folders.find{it.id==folder&&it.editable}
   if(folder!="all"&&dest==null)return
   val chip=bar.layoutInfo.visibleItemsInfo.firstOrNull{it.key==folder}
   val x=chip?.let{it.offset+bar.layoutInfo.beforeContentPadding+it.size/2f}?:item.point.x
   if(v.motion)landing=Landing(item,Offset(x,tabsEnd/2))
   pending=FolderTransfer(room.id,dest?.id,dest?.label)
   v.moveRoom(room,dest)
  }else if(to!=null&&room.id in localPins){
   v.rules(v.smart.copy().moved(id,room.id,to))
  }else if(to!=null&&to !in localPins&&origin!=null&&(origin==current||id=="all"&&origin==fav)){
   reorderVisible(origin,item.rows,room.id,to)?.let{edit->
    val index=item.rows.indexOfFirst{it.id==to}
    savingOrder=item.rows.toMutableList().apply{remove(room);add(index,room)}
    v.changeSidebar(edit)
   }
  }
 }
 BackHandler{if(held!=null)held=null else close()}
 LaunchedEffect(id){
  val info=bar.layoutInfo
  val selected=info.visibleItemsInfo.firstOrNull{it.key==id}
  if(selected!=null){
   val distance=when{
    selected.offset<0->selected.offset
    else->(selected.offset+selected.size-info.viewportSize.width+info.beforeContentPadding+info.afterContentPadding).coerceAtLeast(0)
   }
   if(distance!=0){
    if(v.motion)bar.animateScrollBy(distance.toFloat(),tween(140)) else bar.scrollBy(distance.toFloat())
   }
  }
  list.scrollToItem(0)
 }
 LaunchedEffect(drag,width,height,tabsEnd,listTop){
  if(drag!=null)scrollDrag(drag,bar,list,width.toFloat(),listTop,tabsEnd,density.density,reorder!=null)
 }
 LaunchedEffect(drop){if(drop!=null)haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)}
 LaunchedEffect(pending,v.savingFolder){
  val transfer=pending?:return@LaunchedEffect
  if(v.savingFolder)return@LaunchedEffect
  if(folders.location(transfer.roomId)?.id==transfer.folderId)delay(1350)
  pending=null
 }
 val onDrop by rememberUpdatedState({finishDrag()})
 val latestRows by rememberUpdatedState(liveRows)
 Column(M.fillMaxSize().background(colors.surface)){
  Bar("Порядок чатов",close){
   if(v.savingFolder)CircularProgressIndicator(M.size(19.dp),strokeWidth=2.dp)
   TextButton(onClick=close){Text("Готово")}
  }
  Box(M.weight(1f).fillMaxWidth().onSizeChanged{width=it.width;height=it.height}
   .pointerInput(id,folders,v.savingFolder,v.sidebarUnavailable,tabsEnd,listTop,width,height,gripWidth){
   if(v.savingFolder||v.sidebarUnavailable)return@pointerInput
   // Keep the gesture on the parent even when scrolling recycles the original row.
   awaitEachGesture{
    val down=awaitFirstDown(requireUnconsumed=false,pass=PointerEventPass.Initial)
    if(down.position.x !in gripInset.toPx()..gripWidth.toPx()||down.position.y<listTop)return@awaitEachGesture
    val key=targetChat(down.position)?:return@awaitEachGesture
    val itemHeight=list.layoutInfo.visibleItemsInfo.firstOrNull{it.key==key}?.size?:return@awaitEachGesture
    val picked=latestRows.firstOrNull{it.id==key&&key !in blocked}?:return@awaitEachGesture
    var started=false
    try{
     while(true){
      val e=awaitPointerEvent(PointerEventPass.Initial)
      val c=e.changes.singleOrNull()?.takeIf{it.id==down.id&&!it.isConsumed}?:break
      if(started&&held==null)break
      if(!c.pressed){
       if(started&&c.changedToUp()){held?.point=c.position;c.consume();onDrop()}
       break
      }
      if(!started&&(c.position-down.position).getDistance()>viewConfiguration.touchSlop){
       started=true
       pending=null;landing=null
       held=HeldRoom(picked,latestRows,itemHeight,c.position)
       haptic.performHapticFeedback(HapticFeedbackType.LongPress)
      }
      if(started){held?.point=c.position;c.consume()}
     }
    }finally{if(started)held=null}
   }
  }){
   Column{
    val moving=drag!=null
    LazyRow(M.fillMaxWidth().height(tabHeight),state=bar,
     contentPadding=PaddingValues(horizontal=10.dp),horizontalArrangement=Arrangement.spacedBy(6.dp),
     verticalAlignment=Alignment.CenterVertically){
     items(tabs,key={it.first}){entry->
      val target=moving&&entry.first==drop
      val active=!moving&&entry.first==id
      val enabled=!moving||canDrop(entry.first,source?.id,folders)
      val bg by animateColorAsState(when{
       target->accent
       active->colors.primaryContainer
       else->colors.surfaceVariant
      },if(v.motion)tween(105)else snap(),label="drop tab")
      Row(M.clip(CircleShape).background(bg).clickable(enabled=!moving){v.folder=entry.first}
       .padding(horizontal=12.dp,vertical=9.dp),verticalAlignment=Alignment.CenterVertically){
       Line(entry.second,M.widthIn(max=180.dp),14,when{
        target->colors.onPrimary
        active->accent
        !enabled->sub.copy(alpha=.45f)
        else->fg
       },true)
      }
     }
    }
    Row(M.fillMaxWidth().height(hintHeight).background(colors.background).padding(horizontal=12.dp),verticalAlignment=Alignment.CenterVertically){
     if(v.sidebarUnavailable){
      Row(M.clickable{if(!v.listBusy)v.refresh()}.height(44.dp),verticalAlignment=Alignment.CenterVertically){
       Icon(Icons.Outlined.Refresh,"Повторить",M.size(18.dp),tint=accent)
       Line(if(v.listBusy)"Загружаем папки…" else "Папки недоступны · Повторить",M.padding(start=8.dp),14,accent)
      }
     }else if(drag!=null){
      Line(if(over!=null)"Отпустите, чтобы изменить порядок"
       else if(reorder!=null)"На другой чат для сортировки или на папку вверху"
       else "Перетащите на нужную папку вверху",
       M.graphicsLayer{alpha=((drag.point.y-listTop-size.height*.5f)/24.dp.toPx()).coerceIn(0f,1f)},
       13,if(over!=null)accent else sub,n=2)
     }else if(pending!=null){
      val transfer=pending!!
      val confirmed=!v.savingFolder&&folders.location(transfer.roomId)?.id==transfer.folderId
      if(confirmed)Icon(Icons.Outlined.Check,null,M.padding(end=8.dp).size(18.dp),tint=accent)
      Line(if(!confirmed)"Перемещение…" else transfer.title?.let{"Перемещено в «$it»"}?:"Чат убран из папки",
       size=14,color=accent)
     }else{
      Box{
       Row(M.clickable{options=true}.height(44.dp),verticalAlignment=Alignment.CenterVertically){
        Icon(sortIcon(mode),null,M.size(17.dp),tint=accent)
        Line(sortTitles[mode].orEmpty(),M.padding(start=5.dp),14,accent,true)
        Icon(Icons.Outlined.ExpandMore,null,M.size(18.dp),tint=accent)
       }
       DropdownMenu(options,{options=false},containerColor=colors.surfaceVariant,shape=round){
        sortTitles.filterKeys{it!="manual"||current!=null}.forEach{(key,title)->
         DropdownMenuItem(text={Text(title)},leadingIcon={Icon(sortIcon(key),null)},
          trailingIcon={if(mode==key)Icon(Icons.Outlined.Check,null,tint=accent)},
          onClick={options=false;v.sortFolder(id,key)})
        }
       }
      }
      Spacer(M.width(12.dp))
      if(density.fontScale<1.3f)Line(if(current!=null)"Порядок в Mattermost" else "Тяните за точки слева",M.weight(1f),12,sub,n=2)
     }
    }
    LazyColumn(M.fillMaxSize(),state=list){
     // Anchor at the actual top when the first two pins swap. Keep ID anchoring deeper down.
     item(key=":top"){Spacer(M.height(1.dp))}
     itemsIndexed(rows,key={_,r->r.id}){index,r->
      val pin=r.id in pinned
      val locked=r.id in blocked||v.sidebarUnavailable
      val active=drag?.room?.id==r.id
      val leaveGap=active&&overIndex>=0
      val shift by animateFloatAsState(rowShift(index,fromIndex,overIndex,drag?.height?:0).toFloat(),
       if(moving&&v.motion)tween(125)else snap(),label="reorder space")
      Column(M.graphicsLayer{translationY=shift;alpha=if(leaveGap)0f else if(active).24f else 1f}){
       Row(M.fillMaxWidth().clickable(enabled=!v.savingFolder&&!locked){actions=r.id}
       .heightIn(min=68.dp),verticalAlignment=Alignment.CenterVertically){
       Icon(if(locked)Icons.Outlined.Lock else Icons.Outlined.DragIndicator,if(locked)"Управляется сервером" else "Перетащить или открыть действия",M.padding(start=gripInset).size(48.dp).padding(12.dp),tint=sub)
       Avatar(v,r.peer,v.title(r),40,r.kind)
       Column(M.weight(1f).padding(start=10.dp)){
        Line(v.title(r),size=15,bold=true)
        Line(locations[r.id]?.label?:when{v.sidebarUnavailable->"Нет связи с папками";locked->"Управляется сервером";r.kind=="D"->"Личный чат";r.kind=="G"->"Группа";else->"Канал"},size=13,color=if(pin)accent else sub)
       }
       if(!locked){
        Ico(Icons.Outlined.PushPin,if(pin)"Открепить на телефоне" else "Закрепить на телефоне",if(pin)accent else sub){
         if(!v.savingFolder){
          v.togglePin(r,id)
         }
        }
        Ico(Icons.Outlined.FolderOpen,"Переместить в папку"){if(!v.savingFolder)v.folderEditor=r}
       }
      }
      HorizontalDivider(M.padding(start=gripWidth+50.dp),color=colors.outline,thickness=.5.dp)
      }
     }
     if(rows.isEmpty())item{Empty("Здесь пока нет чатов")}
    }
   }
   val flight=landing
   val card=drag?:flight?.item
   if(card!=null){
    val progress=remember(flight){Animatable(0f)}
    LaunchedEffect(flight){
     if(flight!=null){
      progress.animateTo(1f,tween(160,easing=FastOutSlowInEasing))
      landing=null
     }
    }
    val room=card.room
    val destination=drop
    val title=v.title(room)
    Row(M.widthIn(max=300.dp).fillMaxWidth(.8f).height(hintHeight-4.dp)
     .graphicsLayer{
      val p=card.point
      val t=progress.value
      val margin=8.dp.toPx()
      val x=(p.x-size.width*.32f).coerceIn(margin,(width-size.width-margin).coerceAtLeast(margin))
      val minY=tabsEnd+2.dp.toPx()
      val y=(p.y-size.height*.5f).coerceIn(minY,(height-size.height).coerceAtLeast(minY))
      translationX=x+((flight?.target?.x?:0f)-size.width/2-x)*t
      translationY=y+((flight?.target?.y?:0f)-size.height/2-y)*t
      scaleX=1f-.76f*t;scaleY=scaleX;alpha=1f-t
     }.shadow(6.dp,round).background(colors.surfaceVariant,round)
     .border(1.dp,accent.copy(alpha=if(destination!=null).85f else .32f),round)
     .padding(horizontal=10.dp),verticalAlignment=Alignment.CenterVertically){
     Avatar(v,room.peer,title,30,room.kind)
     Line(title,M.weight(1f).padding(horizontal=8.dp),14,bold=true)
     if(destination!=null){
      Icon(Icons.AutoMirrored.Outlined.ArrowForward,null,M.size(16.dp),tint=accent)
      Line(if(destination=="all")"Из папки" else folders.firstOrNull{it.id==destination}?.label.orEmpty(),
       M.weight(1f).padding(start=4.dp),13,accent,true)
     }else Icon(Icons.Outlined.DragIndicator,null,M.size(18.dp),tint=sub)
    }
   }
  }
 }
 actions?.let{key->rows.find{it.id==key}?.let{r->
  val from=locations[key]
  val f=from?.takeIf{key !in localPins&&(it==current||id=="all"&&it==fav)}
  val group=if(f==null)emptyList()else rows.filter{locations[it.id]==f}
  val i=group.indexOf(r)
  ScrollingSheet({actions=null},colors.surface){
   Line(v.title(r),M.padding(horizontal=18.dp,vertical=6.dp),18,bold=true)
   if(f!=null){
    fun shift(delta:Int){actions=null;reorderVisible(f,group,key,group[i+delta].id)?.let(v::changeSidebar)}
    if(i>0)RowItem(Icons.Outlined.ArrowUpward,"Поднять выше"){shift(-1)}
    if(i>=0&&i<group.lastIndex)RowItem(Icons.Outlined.ArrowDownward,"Опустить ниже"){shift(1)}
   }
   if(key in localPins){
    val order=localPins.filter{pin->rows.any{it.id==pin}}
    val pos=order.indexOf(key)
    if(pos>0)RowItem(Icons.Outlined.ArrowUpward,"Поднять выше"){v.rules(v.smart.moved(id,key,order[pos-1]));actions=null}
    if(pos in 0 until order.lastIndex)RowItem(Icons.Outlined.ArrowDownward,"Опустить ниже"){v.rules(v.smart.moved(id,key,order[pos+1]));actions=null}
   }
   PinAction(v,r,id){actions=null}
   RowItem(Icons.Outlined.FolderOpen,"Переместить в папку…"){actions=null;v.folderEditor=r}
  }
 }}
}
