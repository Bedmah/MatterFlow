package io.matterflow.mobile

import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.*
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import java.util.UUID

class CaptureProvider:FileProvider()
internal enum class AttachmentKind { CAMERA,GALLERY,FILES }
internal data class PendingAttachment(val kind:AttachmentKind,val key:String,val capture:File?=null,val output:Uri?=null)

// The camera receives permission for one random file. Never expose the rest of the cache.
internal fun Context.captureFolder()=File(cacheDir,"chat-camera")
internal fun Context.newCapture(key:String):PendingAttachment{
 val dir=captureFolder()
 if(!dir.isDirectory&&!dir.mkdirs())throw IOException()
 val file=File(dir,UUID.randomUUID().toString()+".jpg")
 val uri=FileProvider.getUriForFile(this,packageName+".capture",file)
 if(!file.createNewFile())throw IOException()
 return PendingAttachment(AttachmentKind.CAMERA,key,file,uri)
}
internal fun Context.revokeCapture(request:PendingAttachment){
 request.output?.let{revokeUriPermission(it,Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)}
}
internal fun PendingAttachment.photo(limit:Long):Pick{
 val file=requireNotNull(capture)
 val size=file.length()
 if(size>limit)throw Limit()
 val opts=BitmapFactory.Options().apply{inJustDecodeBounds=true}
 BitmapFactory.decodeFile(file.path,opts)
 if(size<=0||opts.outWidth<=0||opts.outHeight<=0)throw IOException()
 val ext=when(opts.outMimeType){
  "image/jpeg"->"jpg"
  "image/heic"->"heic"
  "image/heif"->"heif"
  "image/png"->"png"
  "image/webp"->"webp"
  else->throw IOException()
 }
 return Pick(requireNotNull(output),"Фото "+stamp(file.lastModified(),"HH-mm-ss")+"."+ext,size,opts.outMimeType)
}

// Register on the activity, so a change of editor or a rotation cannot redirect the result.
internal class AttachmentPicker(host:ComponentActivity,private val flow:()->Flow){
 private val camera=host.registerForActivityResult(TakePicture()){ok->
  flow().finishAttachment(AttachmentKind.CAMERA,captured=ok)
 }
 private val photos=host.registerForActivityResult(PickMultipleVisualMedia()){uris->
  flow().finishAttachment(AttachmentKind.GALLERY,uris)
 }
 private val photo=host.registerForActivityResult(PickVisualMedia()){uri->
  flow().finishAttachment(AttachmentKind.GALLERY,listOfNotNull(uri))
 }
 private val files=host.registerForActivityResult(OpenMultipleDocuments()){uris->
  flow().finishAttachment(AttachmentKind.FILES,uris)
 }
 fun open(kind:AttachmentKind){
  val v=flow()
  val request=try{v.beginAttachment(kind)}catch(_:Exception){v.error="Не удалось подготовить вложение";null}?:return
  try{
   when(kind){
    AttachmentKind.CAMERA->camera.launch(requireNotNull(request.output))
    AttachmentKind.GALLERY->{
     val media=PickVisualMediaRequest(PickVisualMedia.ImageAndVideo)
     if(v.maxFiles-v.draft.files.size==1)photo.launch(media)else photos.launch(media)
    }
    AttachmentKind.FILES->files.launch(arrayOf("*/*"))
   }
  }catch(_:Exception){
   v.finishAttachment(kind)
   v.error=if(kind==AttachmentKind.CAMERA)"Камера недоступна. Выберите фото из галереи." else "Не удалось открыть выбор файлов"
  }
 }
}
