package io.matterflow.mobile
import android.media.*
import android.graphics.*
import android.os.*
import androidx.test.platform.app.InstrumentationRegistry
import androidx.media3.common.*
import androidx.media3.exoplayer.ExoPlayer
import org.junit.Test
import org.junit.Assert.*
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@androidx.media3.common.util.UnstableApi
class Mobile18DeviceTest{
 private val runner=InstrumentationRegistry.getInstrumentation()
 private fun main(block:()->Unit){
  var error:Throwable?=null
  runner.runOnMainSync{try{block()}catch(t:Throwable){error=t}}
  error?.let{throw it}
 }
 private fun waitFor(label:String,predicate:()->Boolean){
  repeat(120){var ok=false;main{ok=predicate()};if(ok)return;Thread.sleep(100)}
  fail(label)
 }
 // Silent video of a two-colour test card, no camera or microphone access.
 private fun sample(cache:File):ByteArray{
  val tmp=File.createTempFile("card",".mp4",cache)
  val codec=MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
  val mux=MediaMuxer(tmp.path,MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
  try{
   val format=MediaFormat.createVideoFormat("video/avc",320,192).apply{
    setInteger(MediaFormat.KEY_COLOR_FORMAT,MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
    setInteger(MediaFormat.KEY_BIT_RATE,600000);setInteger(MediaFormat.KEY_FRAME_RATE,15);setInteger(MediaFormat.KEY_I_FRAME_INTERVAL,1)
   }
   codec.configure(format,null,null,MediaCodec.CONFIGURE_FLAG_ENCODE)
   val input=codec.createInputSurface()
   codec.start()
   val info=MediaCodec.BufferInfo()
   var track=-1;var n=0
   try{
    for(i in 0..180){
     if(i<45){
      val c=input.lockCanvas(null);c.drawColor(Color.rgb(38,100,208))
      c.drawCircle(160f,96f,58f,Paint().apply{color=Color.WHITE})
      input.unlockCanvasAndPost(c)
     }else if(i==45)codec.signalEndOfInputStream()
     val idx=codec.dequeueOutputBuffer(info,30000)
     if(idx==MediaCodec.INFO_OUTPUT_FORMAT_CHANGED){track=mux.addTrack(codec.outputFormat);mux.start()}
     if(idx>=0){
      if(info.size>0&&info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG==0){
       info.presentationTimeUs=n++*66666L
       mux.writeSampleData(track,codec.getOutputBuffer(idx)!!,info)
      }
      codec.releaseOutputBuffer(idx,false)
      if(info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM!=0)break
     }
    }
    assertTrue(n>=30);mux.stop();return tmp.readBytes()
   }finally{input.release()}
  }finally{codec.release();mux.release();tmp.delete()}
 }
 @Test fun mobile18(){
  val app=runner.targetContext.applicationContext as FlowApp
  check(app.packageName=="io.matterflow.mobile.parityqa"&&Lab.testing)
  lateinit var f:Flow
  main{f=app.flow;f.dismissAlerts()}
  val ui=runner.startActivitySync(android.content.Intent(app,MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
  waitFor("lab"){Lab.fixture!=null&&!f.loading}
  val mock=Lab.fixture!!
  mock.mobile18=true
  fun shot(label:String){
   Thread.sleep(700)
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
  waitFor("studio"){f.team==mock.team&&f.rooms.isNotEmpty()&&f.teams.size==4&&f.policyReady}
  val session=f.account!!
  main{assertTrue(f.needsGuide(session));f.guide=true}
  Thread.sleep(600)
  main{f.dismissGuide();assertFalse(f.needsGuide(session))}
  val source=f.rooms.first()
  val text=(1..12).joinToString("\n"){"Строка "+it+" · проект"}
  main{
   f.open(source);f.editDraft(Draft(text,listOf(Pick(android.net.Uri.EMPTY,"Данные.txt",8,"text/plain"))))
   f.backHome();f.switchTeam(mock.id(502))
  }
  waitFor("error rollback"){f.switchingTeam.isEmpty()&&f.team==mock.team&&f.rooms.isNotEmpty()&&f.error.isNotEmpty()}
  main{f.error="";f.switchTeam(mock.id(503));f.switchTeam(mock.id(501))}
  waitFor("other project"){f.team==mock.id(501)&&f.rooms.singleOrNull()?.id==mock.id(700)}
  Thread.sleep(1100)
  main{assertEquals(mock.id(501),f.team);assertEquals(mock.id(700),f.rooms.single().id);f.switchTeam(mock.team)}
  waitFor("back"){f.team==mock.team&&f.rooms.any{it.id==source.id}&&f.policyReady}
  main{f.open(source)}
  waitFor("draft restored"){f.posts.isNotEmpty()&&f.draft.text==text&&f.draft.files.singleOrNull()?.name=="Данные.txt"}
  shot("editor")
  val a=f.api!!
  val full=FileRef(mock.id(716),"Тест.mp4",0L,false,"video/mp4")
  mock.sample=sample(app.cacheDir)
  val poster=MediaPipe(a,full,app.cacheDir,true).use{loadPoster(a,full,it,true)}
  assertNotNull("frame without server thumbnail",poster)
  assertTrue(poster!!.width>100)
  val range=full.copy(id=mock.id(717),size=mock.sample.size.toLong())
  for(file in listOf(range,full)){
   val pipe=MediaPipe(a,file,app.cacheDir)
   lateinit var player:ExoPlayer
   var ready=false;var failure=""
   main{
    player=ExoPlayer.Builder(app).build()
    player.addListener(object:Player.Listener{
     override fun onPlayerError(error:PlaybackException){failure=error.errorCodeName}
     override fun onPlaybackStateChanged(state:Int){ready=state==Player.STATE_READY}
    })
    player.setMediaSource(clipSource(pipe,file));player.prepare();player.play()
   }
   try{
    waitFor("buffer"){failure.isNotBlank()||ready&&player.currentPosition>50}
    main{assertEquals("",failure);player.seekTo(1200)}
    waitFor("seek"){failure.isNotBlank()||ready&&player.currentPosition>=1200}
    assertEquals("",failure)
   }finally{pipe.cancel();main{player.release()};pipe.close()}
  }
  val big=ByteArray(13*1024*1024+53){i->(i%241).toByte()}
  val sample=mock.sample
  mock.sample=big
  val calls=mock.requests18
  MediaPipe(a,full.copy(size=big.size.toLong()),app.cacheDir).use{pipe->
   val out=ByteArray(16)
   assertEquals(16,pipe.read(0,out,0,16))
   assertEquals(16,pipe.read(big.size-16L,out,0,16));assertArrayEquals(big.takeLast(16).toByteArray(),out)
   assertEquals(16,pipe.read(100,out,0,16));assertArrayEquals(big.copyOfRange(100,116),out)
  }
  assertEquals(calls+1,mock.requests18)
  mock.sample=sample
  main{f.posts=listOf(f.posts.first().copy(text="Видео",files=listOf(full.copy(name="Вложение",mime="")),event=null,deleted=false));f.editDraft(Draft())}
  waitFor("thumbnail in chat"){f.images.get("video-poster/"+full.id)!=null}
  assertEquals("Тест.mp4",f.fileInfo.get(full.id)?.name)
  shot("cover")
  Thread.sleep(2500)
  main{mock.mobile18=false;f.logout(expired=true);ui.finish()}
 }
}
