package io.matterflow.mobile

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.*
import android.graphics.BitmapFactory
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.*
import org.json.JSONObject

internal val jiraFormats=setOf("image/jpeg","image/png","image/webp","image/gif","image/bmp")
private val slots=Semaphore(2)

internal fun jiraSample(width:Int,height:Int,max:Int):Int{
 require(width in 1..40000&&height in 1..40000)
 var step=1
 while(maxOf(width,height)/step>max)step*=2
 return step
}

@Composable private fun Photo(v:Flow,j:Api,file:JSONObject,small:Boolean,active:Boolean=true){
 val id="jira/"+v.jiraHost+"/"+file.s("id")+"/"+small
 val auto=!small||v.fetchMedia&&file.optLong("size",-1) in 1..2097152
 var failed by remember(id){mutableStateOf(false)}
 var animation by remember(id,j){mutableStateOf<AnimatedImageDrawable?>(null)}
 val bitmap by produceState<Bitmap?>(v.images.get(id),id,auto,j){
  if(value!=null||!auto)return@produceState
  failed=false
  try{
   val decoded=slots.withPermit{withContext(Dispatchers.IO){
    val bytes=j.jiraImage(file,if(small)2097152 else 12582912)
    val opts=BitmapFactory.Options().apply{inJustDecodeBounds=true}
    BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)
    opts.inSampleSize=jiraSample(opts.outWidth,opts.outHeight,if(small)384 else 2048)
    opts.inJustDecodeBounds=false
    ensureActive()
    if(!small&&opts.outMimeType=="image/gif"){
     val gif=runCatching{ImageDecoder.decodeDrawable(ImageDecoder.createSource(java.nio.ByteBuffer.wrap(bytes))){decoder,info,_->
      decoder.setTargetSampleSize(jiraSample(info.size.width,info.size.height,1024))
     } as? AnimatedImageDrawable}.getOrNull()
     if(gif!=null)return@withContext gif
    }
    requireNotNull(BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts))
   }}
   if(j===v.jira)when(decoded){
    is Bitmap->{value=decoded;if(small)v.images.put(id,decoded)}
    is AnimatedImageDrawable->animation=decoded
    else->failed=true
   }
  }catch(e:CancellationException){throw e}
   catch(e:Exception){failed=true}
 }
 val image=bitmap
 val gif=animation
 if(image==null&&gif==null){
  if(!auto||failed){
   if(small)Icon(Icons.Outlined.Image,file.s("filename"),tint=sub)
   else Line("Предпросмотр недоступен. Сохраните оригинал.",M.padding(20.dp),color=Color.White,n=3)
  }else CircularProgressIndicator(M.size(24.dp))
  return
 }
 if(small&&image!=null){Image(image.asImageBitmap(),file.s("filename"),M.fillMaxSize(),contentScale=ContentScale.Crop);return}
 var zoom by remember(id){mutableFloatStateOf(1f)}
 var pan by remember(id){mutableStateOf(Offset.Zero)}
 BoxWithConstraints(M.fillMaxSize().clipToBounds()){
  val w=constraints.maxWidth;val h=constraints.maxHeight
  val transform=rememberTransformableState{factor,delta,_->
   zoom=(zoom*factor).coerceIn(1f,5f)
   val x=w*(zoom-1)/2;val y=h*(zoom-1)/2
   pan=Offset((pan.x+delta.x).coerceIn(-x,x),(pan.y+delta.y).coerceIn(-y,y))
  }
  val frame=M.fillMaxSize()
   .pointerInput(id){detectTapGestures(onDoubleTap={zoom=if(zoom>1f)1f else 2f;pan=Offset.Zero})}
   .transformable(transform,canPan={zoom>1f})
   .graphicsLayer{scaleX=zoom;scaleY=zoom;translationX=pan.x;translationY=pan.y}
  if(gif!=null){
   val life=androidx.compose.ui.platform.LocalContext.current as? LifecycleOwner
   AndroidView(factory={android.widget.ImageView(it)},modifier=frame,update={
    if(it.drawable!==gif)it.setImageDrawable(gif)
    it.contentDescription=file.s("filename")
   })
   DisposableEffect(gif,life,active){
    fun refresh(){if(active&&life?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED)!=false)gif.start() else gif.stop()}
    val observer=LifecycleEventObserver{_,_->refresh()}
    life?.lifecycle?.addObserver(observer);refresh()
    onDispose{life?.lifecycle?.removeObserver(observer);gif.stop()}
   }
  }else if(image!=null)Image(image.asImageBitmap(),file.s("filename"),frame,contentScale=ContentScale.Fit)
 }
}

@Composable internal fun JiraPhotos(v:Flow,j:Api,files:List<JSONObject>,save:(JSONObject)->Unit){
 var first by remember{mutableIntStateOf(-1)}
 LazyRow(horizontalArrangement=Arrangement.spacedBy(8.dp)){
  itemsIndexed(files){i,f->
   Box(M.size(88.dp).clip(RoundedCornerShape(12.dp)).background(colors.surfaceVariant).clickable{first=i},contentAlignment=Alignment.Center){Photo(v,j,f,true)}
  }
 }
 if(first !in files.indices)return
 Dialog({first=-1},properties=DialogProperties(usePlatformDefaultWidth=false)){
  val pager=rememberPagerState(initialPage=first){files.size}
  Column(M.fillMaxSize().background(Color.Black).safeDrawingPadding()){
   val file=files[pager.currentPage]
   Row(M.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
    IconButton({first=-1}){Icon(Icons.Outlined.Close,"Закрыть",tint=Color.White)}
    Line(file.s("filename"),M.weight(1f),14,Color.White)
    IconButton({save(file)}){Icon(Icons.Outlined.FileDownload,"Сохранить оригинал",tint=Color.White)}
   }
   HorizontalPager(pager,M.weight(1f)){index->
    Box(M.fillMaxSize(),contentAlignment=Alignment.Center){Photo(v,j,files[index],false,index==pager.currentPage)}
   }
   Line("${pager.currentPage+1} / ${files.size}",M.align(Alignment.CenterHorizontally).padding(10.dp),13,Color.White)
  }
 }
}
