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
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.view.SurfaceView
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.*
import androidx.media3.common.*
import androidx.media3.datasource.DataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.sync.withPermit

internal class MediaReader(private val file:FileRef,private val load:(Long,Long)->ByteArray){
 private var offset=0L
 private var buffer=ByteArray(0)
 private val closed=AtomicBoolean()
 fun stop(){closed.set(true)}
 @Synchronized fun read(pos:Long,out:ByteArray,start:Int,amount:Int):Int{
  if(pos<0||start<0||amount<0||start>out.size-amount)throw IOException()
  if(closed.get()||pos>=file.size)return -1
  if(amount==0)return 0
  if(pos<offset||pos>=offset+buffer.size){
   val end=pos+minOf(file.size-pos,512*1024L)-1
   val bytes=load(pos,end)
   if(closed.get())return -1
   offset=when(bytes.size.toLong()){
    file.size->0L
    end-pos+1->pos
    else->throw IOException()
   }
   buffer=bytes
  }
  val i=(pos-offset).toInt()
  val n=minOf(amount,buffer.size-i)
  buffer.copyInto(out,start,i,i+n)
  return n
 }
}

private val videoExtensions=setOf("mp4","webm","m4v","mov","mkv","3gp","3gpp","ts","m2ts","mpg","mpeg","avi","ogv")
private val soundExtensions=setOf("mp3","ogg","wav","aac","m4a","flac","opus","amr")
internal fun FileRef.video()=mime.startsWith("video/",true)||name.substringAfterLast('.',"").lowercase() in videoExtensions
internal fun FileRef.playable()=video()||mime.startsWith("audio/",true)||name.substringAfterLast('.',"").lowercase() in soundExtensions
private fun clock(ms:Long)="%d:%02d".format(ms/60000,ms/1000%60)

internal fun videoFrame(pipe:MediaPipe,file:FileRef):Bitmap?{
 val reader=MediaReader(file){a,b->
  val bytes=ByteArray((b-a+1).toInt())
  var pos=0
  while(pos<bytes.size){
   val n=pipe.read(a+pos,bytes,pos,bytes.size-pos)
   if(n<1)throw IOException()
   pos+=n
  }
  bytes
 }
 val source=object:MediaDataSource(){
  override fun getSize()=file.size.takeIf{it>0}?:-1L
  override fun readAt(position:Long,buffer:ByteArray,offset:Int,size:Int):Int{
   return try{
    if(file.size>0)reader.read(position,buffer,offset,size)else pipe.read(position,buffer,offset,size)
   }catch(_:IOException){-1}
  }
  override fun close(){reader.stop()}
 }
 val decoder=MediaMetadataRetriever()
 try{
  decoder.setDataSource(source)
  val w=decoder.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull()?:return null
  val h=decoder.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull()?:return null
  if(w<=0||h<=0)return null
  val factor=minOf(1f,640f/maxOf(w,h))
  return decoder.getScaledFrameAtTime(350000,MediaMetadataRetriever.OPTION_CLOSEST_SYNC,
   (w*factor).toInt().coerceAtLeast(1),(h*factor).toInt().coerceAtLeast(1))
 }finally{try{decoder.release()}finally{source.close()}}
}
internal fun loadPoster(a:Api,f:FileRef,pipe:MediaPipe,allowFrame:Boolean):Bitmap?{
 for(kind in listOf("preview","thumbnail")){
  try{
   val bytes=a.picture("files/"+f.id.seg()+"/"+kind,3*1024*1024)
   val opts=BitmapFactory.Options().apply{inJustDecodeBounds=true}
   BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)
   if(opts.outWidth<=0||opts.outHeight<=0)continue
   opts.inJustDecodeBounds=false
   opts.inSampleSize=1
   while(maxOf(opts.outWidth,opts.outHeight)/opts.inSampleSize>960)opts.inSampleSize*=2
   BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)?.let{return it}
  }catch(e:Remote){if(e.status !in listOf(400,404,415,501))return null}
   catch(_:Limit){continue}
 }
 return if(allowFrame)videoFrame(pipe,f)else null
}
private val posterSlots=kotlinx.coroutines.sync.Semaphore(2)
// Some WebSocket events carry file_ids without metadata.files.
@Composable internal fun resolveAttachment(v:Flow,file:FileRef):FileRef {
 val a=v.api?:return file
 if(file.name!="Вложение"||file.mime.isNotBlank())return file
 val key="file-info/"+file.id
 var detail by remember(a,file){mutableStateOf(v.fileInfo.get(file.id))}
 LaunchedEffect(a,file){
  if(detail!=null||(v.unavailable[key]?:0)>System.currentTimeMillis())return@LaunchedEffect
  delay(160)
  val info=posterSlots.withPermit{
   try{withContext(Dispatchers.IO){
    val data=a.progressSnapshot("files/"+file.id.seg()+"/info")
    if(data.s("id")==file.id)attachment(file.id,data)else null
   }}catch(e:CancellationException){throw e}catch(_:Exception){null}
  }
  if(v.api===a){
   if(info!=null){v.fileInfo.put(file.id,info);detail=info}
   else v.unavailable[key]=System.currentTimeMillis()+90000
  }
 }
 return detail?:file
}
@Composable internal fun VideoCover(v:Flow,file:FileRef){
 val a=v.api?:return
 val key="video-poster/"+file.id
 val frame=v.allowVideoFrame&&v.fetchMedia
 var poster by remember(a,key){mutableStateOf(v.images.get(key))}
 val pipe=remember(a,key,frame){MediaPipe(a,file,v.app.cacheDir,true)}
 DisposableEffect(pipe){onDispose{pipe.cancel()}}
 LaunchedEffect(pipe){
  if(!v.fetchMedia||poster!=null||(v.unavailable[key]?:0)>System.currentTimeMillis())return@LaunchedEffect
  delay(240)
  val result=posterSlots.withPermit{
   withContext(Dispatchers.IO){
    try{pipe.use{loadPoster(a,file,it,frame)}}catch(e:CancellationException){throw e}catch(_:Exception){null}
   }
  }
  if(v.api===a){
   if(result!=null){v.images.put(key,result);poster=result}
   else if(frame)v.unavailable[key]=System.currentTimeMillis()+90000
  }
 }
 val image=poster
 if(image!=null)Image(image.asImageBitmap(),file.name,M.fillMaxSize(),contentScale=ContentScale.Crop)
 else Box(M.fillMaxSize().background(Brush.linearGradient(listOf(colors.primaryContainer,colors.surfaceVariant))).padding(10.dp)){
  Icon(Icons.Outlined.Videocam,"Видео",tint=accent,modifier=M.size(20.dp))
  Line(file.name,M.align(Alignment.BottomStart),12,sub)
 }
}

@androidx.media3.common.util.UnstableApi
internal fun clipSource(pipe:MediaPipe,file:FileRef):ProgressiveMediaSource{
 val uri=Uri.Builder().scheme("mfclip").authority("local").appendPath("clip."+file.name.substringAfterLast('.',"").take(10)).build()
 return ProgressiveMediaSource.Factory(DataSource.Factory{ClipSource(pipe)}).createMediaSource(MediaItem.fromUri(uri))
}
@androidx.media3.common.util.UnstableApi
@Composable internal fun Playback(v:Flow,file:FileRef){
 val api=v.api?:return
 val context=LocalContext.current
 val life=context as? LifecycleOwner
 var attempt by remember(api,file){mutableIntStateOf(0)}
 val pipe=remember(api,file,attempt){MediaPipe(api,file,v.app.cacheDir)}
 val player=remember(pipe){ExoPlayer.Builder(context).setUseLazyPreparation(false).build()}
 var loading by remember(pipe){mutableStateOf(true)}
 var failure by remember(pipe){mutableStateOf("")}
 var playing by remember(pipe){mutableStateOf(false)}
 var ratio by remember(pipe){mutableFloatStateOf(16f/9f)}
 var position by remember(pipe){mutableLongStateOf(0)}
 var duration by remember(pipe){mutableLongStateOf(0)}
 var buffered by remember(pipe){mutableIntStateOf(0)}
 var seek by remember(pipe){mutableStateOf<Float?>(null)}
 DisposableEffect(player){
  val observer=LifecycleEventObserver{_,event->if(event==Lifecycle.Event.ON_STOP)player.pause()}
  life?.lifecycle?.addObserver(observer)
  val listener=object:Player.Listener{
   override fun onPlayerError(error:PlaybackException){
    failure=if(error.errorCode in 3000..4999)"Телефон не поддерживает формат или кодек этого файла." else "Не удалось загрузить видео или аудио. Проверьте соединение и доступ к файлу."
    playing=false;loading=false
   }
   override fun onVideoSizeChanged(size:VideoSize){
    if(size.width>0&&size.height>0)ratio=(size.width*size.pixelWidthHeightRatio/size.height).coerceIn(.18f,6f)
   }
   override fun onEvents(player:Player,events:Player.Events){
    loading=player.playbackState==Player.STATE_BUFFERING
    playing=player.playWhenReady&&player.playbackState!=Player.STATE_ENDED
    duration=player.duration.coerceAtLeast(0)
    position=player.currentPosition.coerceAtLeast(0)
    buffered=player.bufferedPercentage
   }
  }
  player.addListener(listener)
  player.setAudioAttributes(AudioAttributes.DEFAULT,true)
  player.setHandleAudioBecomingNoisy(true)
  player.setMediaSource(clipSource(pipe,file))
  player.playWhenReady=life?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED)!=false
  player.prepare()
  onDispose{
   life?.lifecycle?.removeObserver(observer);player.removeListener(listener)
   pipe.cancel();player.release();v.closeMedia(pipe)
  }
 }
 LaunchedEffect(player,playing,loading){
  while(playing||loading){position=player.currentPosition;buffered=player.bufferedPercentage;delay(300)}
 }
 Dialog({v.playback=null},properties=DialogProperties(usePlatformDefaultWidth=false)){
  Column(M.fillMaxSize().background(colors.background).systemBarsPadding()){
   Bar(file.name,{v.playback=null})
   Box(M.weight(1f).fillMaxWidth(),contentAlignment=Alignment.Center){
    if(failure.isNotEmpty()){
     Column(M.padding(20.dp),horizontalAlignment=Alignment.CenterHorizontally){
      Text(failure,color=fg)
      TextButton({attempt++}){Text("Повторить")}
      Text("Оригинал можно скачать из сообщения.",color=sub,fontSize=13.sp)
     }
    }else{
     if(file.video())key(player){AndroidView(factory={ctx->SurfaceView(ctx).also{player.setVideoSurfaceView(it)}},modifier=M.aspectRatio(ratio))}
     else Icon(Icons.Outlined.MusicNote,null,M.size(76.dp),tint=accent)
     if(loading)CircularProgressIndicator(M.size(46.dp).background(Color.Black.copy(.35f),CircleShape).padding(6.dp),color=Color.White)
    }
   }
   if(failure.isEmpty()){
    if(duration>0)LinearProgressIndicator(progress={buffered.coerceIn(0,100)/100f},modifier=M.fillMaxWidth().height(2.dp))
    Row(M.fillMaxWidth().padding(10.dp),verticalAlignment=Alignment.CenterVertically){
     Ico(if(playing)Icons.Outlined.Pause else Icons.Outlined.PlayArrow,if(playing)"Пауза" else "Воспроизвести",accent){
      if(playing)player.pause()else{if(player.playbackState==Player.STATE_ENDED)player.seekTo(0);player.play()}
     }
     if(duration>0&&player.isCurrentMediaItemSeekable){
      Slider(seek?:position.toFloat().coerceIn(0f,duration.toFloat()),{seek=it},M.weight(1f),valueRange=0f..duration.toFloat(),
       onValueChangeFinished={seek?.let{player.seekTo(it.toLong())};seek=null})
     }else Spacer(M.weight(1f))
     Line(if(loading&&duration==0L)"Загрузка…" else clock(seek?.toLong()?:position)+" / "+clock(duration),size=12,color=sub)
    }
   }
  }
 }
}
