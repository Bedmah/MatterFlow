package io.matterflow.mobile

import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Offset
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

// Keep exactly the same tab positions on press, drag and release.
internal fun editorTabs(folders:List<Folder>):List<Pair<String,String>>{
 val tabs=folders.tabs(true)
 val editable=folders.filter{it.editable}.mapTo(hashSetOf()){it.id}
 return tabs.sortedBy{if(it.first=="all")0 else if(it.first in editable)1 else 2}
}

internal fun canDrop(tab:String,source:String?,folders:List<Folder>)=
 if(tab=="all")source!=null else tab!=source&&folders.any{it.id==tab&&it.editable}

internal class HeldRoom(val room:Room,val rows:List<Room>,val height:Int,start:Offset){
 var point by mutableStateOf(start)
}

internal fun rowShift(index:Int,from:Int,to:Int,height:Int):Int=when{
 from<0||to<0||index<0->0
 index>from&&index<=to->-height
 index<from&&index>=to->height
 else->0
}

internal fun edgePressure(position:Float,extent:Float,edge:Float):Float{
 val span=minOf(edge,extent/3)
 if(span<=0f||position !in 0f..extent)return 0f
 return when{
  position<span->position/span-1f
  position>extent-span->1f-(extent-position)/span
  else->0f
 }
}

// Only run frames while the pointer is in a scrollable edge zone. A short
// dwell prevents passing over the first row from moving the list.
internal suspend fun scrollDrag(held:HeldRoom,bar:LazyListState,list:LazyListState,
 width:Float,top:Float,tabs:Float,density:Float,reorder:Boolean){
 fun edge():Pair<LazyListState,Float>?{
  val p=held.point
  if(p.x !in 0f..width)return null
  val horizontal=p.y in 0f..tabs
  if(!horizontal&&(!reorder||p.y<top))return null
  val state=if(horizontal)bar else list
  val extent=if(horizontal)width else state.layoutInfo.viewportSize.height.toFloat()
  val pressure=edgePressure(if(horizontal)p.x else p.y-top,extent,(if(horizontal)30 else 44)*density)
  if(pressure==0f||pressure<0&&!state.canScrollBackward||pressure>0&&!state.canScrollForward)return null
  return state to pressure
 }
 snapshotFlow{edge()?.let{it.first to (it.second>0)}}.collectLatest{direction->
  if(direction==null)return@collectLatest
  delay(210)
  var previous=withFrameNanos{it}
  while(true){
   val now=withFrameNanos{it}
   val (state,pressure)=edge()?:break
   if(state!=direction.first||(pressure>0)!=direction.second)break
   val speed=if(state==bar)225f else 475f
   val dt=((now-previous)/1_000_000_000f).coerceIn(0f,.035f)
   state.scrollBy(pressure*speed*density*dt)
   previous=now
  }
 }
}

