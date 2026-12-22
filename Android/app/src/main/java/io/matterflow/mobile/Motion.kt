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
import java.util.*
import java.text.SimpleDateFormat
import org.json.*

import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import kotlin.math.abs
import kotlin.math.min

internal fun isSideways(x:Float,y:Float,slop:Float)=x>slop&&x>abs(y)*1.32f
internal fun canReturn(distance:Float,width:Float,density:Float,speed:Float):Boolean{
 val limit=min(96f*density,width*.22f)
 return speed > -550f*density && (distance>=limit || distance>=32f*density && speed>650f*density)
}

// Children see Main first. A slider, a text selection or a scrolling list keeps its gesture.
// The reply handler declines rightward drags before consuming movement.
internal fun Modifier.sideDrag(identity:Any,direction:Int,move:(Float)->Unit,end:(Float,Float)->Unit)=
 pointerInput(identity,direction){
  awaitEachGesture{
   val first=awaitFirstDown(requireUnconsumed=false)
   val tracker=VelocityTracker()
   tracker.addPosition(first.uptimeMillis,first.position)
   var active=false
   var last=0f
   try{
    while(true){
     val event=awaitPointerEvent()
     val change=event.changes.singleOrNull()?:break
     if(change.id!=first.id)break
     if(!change.pressed){
      if(active){
       active=false
       end(last,tracker.calculateVelocity().x*direction)
      }
      break
     }
     if(change.isConsumed)break
     val delta=change.position-first.position
     val distance=delta.x*direction
     tracker.addPosition(change.uptimeMillis,change.position)
     if(!active){
      val slop=viewConfiguration.touchSlop
      if(abs(delta.y)<slop&&abs(delta.x)<slop)continue
      if(!isSideways(distance,delta.y,slop))break
      active=true
     }
     change.consume()
     last=distance.coerceAtLeast(0f)
     move(last)
    }
   }finally{if(active)end(0f,0f)}
  }
 }

@Composable fun BackSurface(v:Flow,route:String,enabled:Boolean,content:@Composable ()->Unit){

 val density=LocalDensity.current.density
 val haptic=LocalHapticFeedback.current
 val co=rememberCoroutineScope()
 val action by rememberUpdatedState {v.goBack()}
 var width by remember(route){mutableIntStateOf(0)}
 var drag by remember(route){mutableFloatStateOf(0f)}
 var release by remember(route){mutableStateOf<Job?>(null)}
 val enabledMotion=v.motion
 Box(M.fillMaxSize().clipToBounds()
  .onSizeChanged{width=it.width}
  .then(if(!enabled)M else M.sideDrag(route to enabledMotion,1,{x->release?.cancel();drag=x.coerceIn(0f,width.toFloat())},{x,speed->
    if(x>0f&&canReturn(x,width.toFloat(),density,speed)){
     haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
     if(!enabledMotion)action() else release=co.launch{
      val time=(180f*(1-drag/width.coerceAtLeast(1))).toInt().coerceIn(65,160)
      animate(drag,width.toFloat(),animationSpec=tween(time,easing=LinearOutSlowInEasing)){value,_->drag=value}
      if((v.page+if(v.page=="chat")v.key else "") == route.substringBefore(':') || route=="forward" || route=="login")action()
     }
    }else if(enabledMotion)release=co.launch{
      animate(drag,0f,animationSpec=tween(145,easing=FastOutSlowInEasing)){value,_->drag=value}
    }else drag=0f
  }))){
  val show by remember(route){derivedStateOf{drag>0f}}
  if(enabled&&show){
   if(route.startsWith("chat")&&v.stack.isNotEmpty())PreviousChat(v,v.stack.last())
   Box(M.matchParentSize().graphicsLayer{alpha=.16f*(1f-drag/width.coerceAtLeast(1))}.background(Color.Black))
  }
  Box(M.fillMaxSize().then(if(!enabled)M else M.graphicsLayer{
   translationX=drag
   shadowElevation=if(drag>0)9*density else 0f
  }).background(colors.surface)){content()}
 }
}

@Composable private fun PreviousChat(v:Flow,state:ChatState){
 val r=state.room
 val rows=v.previousRows(state)
 val start=rows.indexOfFirst{it.id==state.anchor}.coerceAtLeast(0)
 Column(M.fillMaxSize().background(colors.surface)){
  Row(M.fillMaxWidth().height(60.dp).padding(horizontal=14.dp),verticalAlignment=Alignment.CenterVertically){
   Icon(Icons.Outlined.ArrowBack,null,tint=sub)
   Spacer(M.width(12.dp));Avatar(v,r.peer,v.title(r),38,r.kind)
   Line(v.title(r),M.padding(start=9.dp),16,fg,true)
  }
  Box(M.weight(1f)){
   Backdrop(v)
   LazyColumn(state=rememberLazyListState(start,state.offset),reverseLayout=true,userScrollEnabled=false,modifier=M.fillMaxSize(),contentPadding=PaddingValues(bottom=26.dp)){
    itemsIndexed(rows,key={_,p->p.id}){i,p->
     val prev=rows.getOrNull(i+1)
     Bubble(v,p,r,beginsGroup(prev,p),false,{},{},state.root)
    }
   }
  }
  Line(v.previousText(state).ifEmpty{"Сообщение"},M.fillMaxWidth().padding(8.dp).background(colors.surfaceVariant,CircleShape).padding(14.dp),16,sub)
 }
}

@Composable fun ScrollingSheet(onDismissRequest:()->Unit,containerColor:Color,content:@Composable ColumnScope.()->Unit){
 FlowSheet(onDismissRequest,containerColor){
  Column(M.fillMaxWidth().verticalScroll(rememberScrollState()),content=content)
 }
}

@Composable fun FlowSheet(onDismissRequest:()->Unit,containerColor:Color,content:@Composable ColumnScope.()->Unit){
 val density=LocalDensity.current.density
 val close by rememberUpdatedState(onDismissRequest)
 var width by remember{mutableIntStateOf(0)}
 val sheet=rememberModalBottomSheetState(skipPartiallyExpanded=true)
 val co=rememberCoroutineScope()
 ModalBottomSheet(onDismissRequest=onDismissRequest,sheetState=sheet,containerColor=containerColor,
  shape=RoundedCornerShape(topStart=24.dp,topEnd=24.dp),
  dragHandle={Box(M.padding(vertical=12.dp).size(36.dp,4.dp).background(sub.copy(.55f),CircleShape))}){
   Column(M.fillMaxWidth().padding(bottom=12.dp).onSizeChanged{width=it.width}
    .sideDrag(Unit,1,{},{x,speed->
     if(x>0f&&canReturn(x,width.toFloat(),density,speed)){
      co.launch{sheet.hide();if(!sheet.isVisible)close()}
     }
    }),content=content)
 }
}
