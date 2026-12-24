package io.matterflow.mobile

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSpec
import okhttp3.Call
import okhttp3.Response
import java.io.*
import java.util.concurrent.TimeUnit

internal data class VideoSpan(val count:Long,val total:Long)
private val spanPattern=Regex("""bytes\s+(\d+)-(\d+)/(\d+)""",RegexOption.IGNORE_CASE)
internal fun videoSpan(header:String?,at:Long,expected:Long,declared:Long):VideoSpan{
 val groups=spanPattern.matchEntire(header.orEmpty().trim())?.groupValues?:throw IOException()
 val first=groups[1].toLongOrNull()?:throw IOException()
 val last=groups[2].toLongOrNull()?:throw IOException()
 val size=groups[3].toLongOrNull()?:throw IOException()
 if(first!=at||last<first||last>=size||expected>0&&expected!=size)throw IOException()
 val n=last-first+1
 if(declared>=0&&declared!=n)throw IOException()
 return VideoSpan(n,size)
}

// Each reader is tied to one immutable attachment. No URL from the decoder is fetched.
// With no Range support retain a single sequential stream, indexing consumed bytes
// in an unlinked, private scratch file so an MP4 tail seek does not restart the download.
internal class MediaPipe(private val api:Api,private val file:FileRef,private val cache:File,private val poster:Boolean=false):Closeable{
 @Volatile private var active:Call?=null
 @Volatile private var stopped=false
 private var response:Response?=null
 private var body:InputStream?=null
 private var spool:RandomAccessFile?=null
 private var offset=0L
 private var spanEnd=0L
 private var whole=false
 private var calls=0
 private var budget=3*1024*1024
 private val scratch=ByteArray(65536)
 var length=file.size.takeIf{it>0}?:-1L
  private set
 fun cancel(){stopped=true;active?.cancel()}
 private fun disconnect(){response?.close();response=null;active=null;body=null}
 private fun checkOpen(){if(stopped||Thread.currentThread().isInterrupted)throw InterruptedIOException()}
 private fun connect(pos:Long,plain:Boolean=false){
  disconnect();checkOpen()
  if(poster&&(budget<=0||++calls>9))throw IOException()
  val end=if(poster)minOf(if(length>0)length-1 else Long.MAX_VALUE,pos+minOf(budget,512*1024)-1) else null
  val call=api.mediaCall(file,pos,end,plain)
  active=call
  if(poster)call.timeout().timeout(6,TimeUnit.SECONDS)
  checkOpen()
  val res=call.execute()
  response=res
  val stream=res.body?:throw IOException()
  if(!res.header("Content-Encoding","identity").equals("identity",true))throw IOException()
  val declared=stream.contentLength()
  when(res.code){
   206->{
    val span=videoSpan(res.header("Content-Range"),pos,length,declared)
    length=span.total;spanEnd=pos+span.count;offset=pos
   }
   200->{
    if(length>0&&declared>=0&&length!=declared)throw IOException()
    if(declared>=0)length=declared
    whole=true;offset=0
    spanEnd=length.takeIf{it>0}?:Long.MAX_VALUE
    if(spool==null){
     val f=File.createTempFile("mf-media-",null,cache)
     try{spool=RandomAccessFile(f,"rw")}finally{if(!f.delete()){spool?.close();throw IOException()}}
    }
   }
   400,416,501->if(!plain)return connect(pos,true)else throw IOException()
   else->throw Remote(res.code)
  }
  body=stream.byteStream()
 }
 private fun pull(out:ByteArray,start:Int,size:Int):Int{
  checkOpen()
  val count=if(poster)minOf(budget,size)else size
  if(count<=0)throw IOException()
  val n=body!!.read(out,start,count)
  if(n==-1){
   if(length>=0&&offset<spanEnd)throw EOFException()
   length=offset;return -1
  }
  if(poster)budget-=n
  if(whole){
   val disk=spool!!
   disk.seek(offset);disk.write(out,start,n)
  }
  offset+=n
  return n
 }
 @Synchronized fun read(pos:Long,out:ByteArray,start:Int,count:Int):Int{
  checkOpen()
  if(pos<0||start<0||count<0||start>out.size-count)throw IOException()
  if(count==0)return 0
  if(length>=0&&pos>=length)return -1
  try{
   if(body==null||!whole&&(pos!=offset||offset>=spanEnd))connect(pos)
   if(whole){
    if(pos<offset){
     val disk=spool!!
     disk.seek(pos);return disk.read(out,start,minOf(count.toLong(),offset-pos).toInt())
    }
    if(poster&&pos-offset>=budget)throw IOException()
    while(pos>offset){
     if(pull(scratch,0,minOf(scratch.size.toLong(),pos-offset).toInt())<0)return -1
    }
   }
   if(pos>=spanEnd)return -1
   return pull(out,start,minOf(count.toLong(),spanEnd-pos).toInt())
  }catch(e:IOException){disconnect();whole=false;throw e}
 }
 @Synchronized override fun close(){cancel();disconnect();spool?.close();spool=null}
}

@androidx.media3.common.util.UnstableApi
internal class ClipSource(private val pipe:MediaPipe):BaseDataSource(true){
 private var location:Uri?=null
 private var at=0L
 private var remaining=C.LENGTH_UNSET.toLong()
 override fun getUri()=location
 override fun open(dataSpec:DataSpec):Long{
  transferInitializing(dataSpec)
  at=dataSpec.position
  val length=pipe.length
  if(length>=0&&at>length)throw IOException()
  remaining=when{
   length<0->dataSpec.length
   dataSpec.length<0->length-at
   else->minOf(length-at,dataSpec.length)
  }
  location=dataSpec.uri
  transferStarted(dataSpec)
  return remaining
 }
 override fun read(buffer:ByteArray,offset:Int,length:Int):Int{
  if(length==0)return 0
  if(remaining==0L)return C.RESULT_END_OF_INPUT
  val n=pipe.read(at,buffer,offset,if(remaining<0)length else minOf(remaining,length.toLong()).toInt())
  if(n>0){at+=n;if(remaining>=0)remaining-=n;bytesTransferred(n)}
  return n
 }
 override fun close(){if(location!=null){location=null;transferEnded()}}
}
