package io.matterflow.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.pdf.PdfRenderer
import android.media.MediaMetadataRetriever
import android.webkit.MimeTypeMap
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import java.nio.ByteBuffer
import kotlin.math.*

internal fun Pick.formatName():String{
 val ext=name.substringAfterLast('.',"").takeIf{it.length in 1..16&&it.all(Char::isLetterOrDigit)}
 return ext?.uppercase()?:MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)?.uppercase()
  ?:mime.takeUnless{it.isBlank()||it=="application/octet-stream"}?:"Файл"
}
private fun Pick.details()=formatName()+" · "+when{
 size<0->"Размер неизвестен"
 size==0L->"0 Б"
 else->bytes(size)
}
internal fun Pick.imageFile()=mime.startsWith("image/",true)||formatName() in setOf("JPG","JPEG","WEBP","PNG","GIF","HEIF","HEIC","AVIF","BMP")
private fun Pick.movie()=FileRef("",name,size,false,mime).video()
internal fun Pick.decodeImage(ctx:Context,edge:Int,edit:Boolean=false):Bitmap{
 val src=copyBytes?.let{ImageDecoder.createSource(ByteBuffer.wrap(it))}?:ImageDecoder.createSource(ctx.contentResolver,uri)
 return ImageDecoder.decodeBitmap(src){decoder,info,_->
  if(edit)require(!info.isAnimated)
  decoder.allocator=ImageDecoder.ALLOCATOR_SOFTWARE
  val size=info.size
  val ratio=min(1.0,edge.toDouble()/max(size.width,size.height))
  decoder.setTargetSize(max(1,(ratio*size.width).toInt()),max(1,(ratio*size.height).toInt()))
 }
}
private val thumbSlots=Semaphore(2)
internal fun Pick.localPreview(ctx:Context,large:Boolean):Bitmap?{
 if(source!=null)return null
 val edge=if(large)1280 else 192
 if(imageFile())return decodeImage(ctx,edge)
 if(movie()){
  val reader=MediaMetadataRetriever()
  try{
   return ctx.contentResolver.openFileDescriptor(uri,"r")?.use{
    reader.setDataSource(it.fileDescriptor)
    val w=reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull()?:return null
    val h=reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull()?:return null
    val scale=min(1f,edge.toFloat()/max(w,h).coerceAtLeast(1))
    reader.getScaledFrameAtTime(350000,MediaMetadataRetriever.OPTION_CLOSEST_SYNC,max(1,(w*scale).toInt()),max(1,(h*scale).toInt()))
   }
  }finally{reader.release()}
 }
 if(large&&mime=="application/pdf"){
  val fd=ctx.contentResolver.openFileDescriptor(uri,"r")?:return null
  val doc=try{PdfRenderer(fd)}catch(e:Exception){fd.close();throw e}
  return doc.use{it.openPage(0).use{page->
   val ratio=edge.toFloat()/max(page.width,page.height).coerceAtLeast(1)
   Bitmap.createBitmap((page.width*ratio).toInt().coerceIn(1,edge),(page.height*ratio).toInt().coerceIn(1,edge),Bitmap.Config.ARGB_8888).also{bmp->
    bmp.eraseColor(android.graphics.Color.WHITE)
    page.render(bmp,null,null,PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
   }
  }}
 }
 return null
}
@Composable private fun AttachmentImage(v:Flow,p:Pick,large:Boolean){
 val context=LocalContext.current
 val image=p.imageFile()
 val video=p.movie()
 val remote=p.source
 val bitmap=if(remote!=null&&(image||video))networkImage(v,"files/"+remote.file.seg()+"/preview",if(large)1280 else 192)
 else produceState<ImageBitmap?>(null,p,large){
  try{value=thumbSlots.withPermit{withContext(Dispatchers.IO){p.localPreview(context,large)?.asImageBitmap()}}}
  catch(e:CancellationException){throw e}catch(_:Exception){value=null}
 }.value
 val icon=when{
  image->Icons.Outlined.Image
  video->Icons.Outlined.Videocam
  p.mime.startsWith("audio/")->Icons.Outlined.Audiotrack
  p.formatName()=="PDF"->Icons.Outlined.PictureAsPdf
  p.formatName() in listOf("ZIP","7Z","RAR","GZ")->Icons.Outlined.FolderZip
  p.formatName() in listOf("XLS","XLSX","CSV","ODS")->Icons.Outlined.TableChart
  else->Icons.Outlined.Description
 }
 Box((if(large)M.fillMaxWidth().heightIn(min=86.dp,max=320.dp) else M.size(48.dp)).clip(RoundedCornerShape(10.dp)).background(colors.primaryContainer),contentAlignment=Alignment.Center){
  if(bitmap!=null){
   Image(bitmap,p.name,if(large)M.fillMaxWidth() else M.fillMaxSize(),contentScale=if(large)ContentScale.Fit else ContentScale.Crop)
   if(video&&!large)Icon(Icons.Outlined.Videocam,null,M.align(Alignment.BottomEnd).background(Color.Black.copy(.6f)).size(18.dp),tint=Color.White)
  }else Icon(icon,null,M.size(if(large)44.dp else 26.dp),tint=accent)
 }
}
@Composable internal fun DraftFiles(v:Flow,files:List<Pick>,edit:(Pick)->Unit){
 var detail by remember(v.api,v.key){mutableStateOf<Pick?>(null)}
 fun remove(file:Pick){
  if(v.sending)return
  v.editDraft(v.draft.copy(files=v.draft.files.filterNot{it===file}))
  detail=null
 }
 BoxWithConstraints(M.fillMaxWidth().padding(bottom=6.dp)){
  val columns=(maxWidth.value/(170f*LocalDensity.current.fontScale.coerceAtLeast(1f))).toInt().coerceIn(1,3)
  val pages=files.chunked(columns)
  val pager=rememberPagerState{pages.size}
  var count by remember(v.api,v.key){mutableIntStateOf(files.size)}
  LaunchedEffect(files.size){
   val adding=files.size>count
   count=files.size
   if(adding){if(v.motion)pager.animateScrollToPage(pages.lastIndex)else pager.scrollToPage(pages.lastIndex)}
  }
  Column{
   HorizontalPager(pager,M.fillMaxWidth(),pageSpacing=6.dp){page->
    Row(M.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(6.dp)){
     pages[page].forEach{p->key(p){
      Row(M.weight(1f).clip(RoundedCornerShape(15.dp)).background(colors.surfaceVariant).padding(start=6.dp),verticalAlignment=Alignment.CenterVertically){
       val editable=!v.sending&&p.editable()
       Box(M.clip(RoundedCornerShape(10.dp)).semantics{contentDescription=if(editable)"Изменить фото" else "Предпросмотр"}
        .clickable{if(editable)edit(p)else detail=p}){
        AttachmentImage(v,p,false)
        if(editable)Icon(Icons.Outlined.Edit,null,M.align(Alignment.BottomEnd).size(21.dp).background(Color.Black.copy(.7f),CircleShape).padding(3.dp),tint=Color.White)
       }
       Column(M.weight(1f).clickable{detail=p}.padding(start=5.dp,top=10.dp,bottom=10.dp)){
        Line(p.name,size=14,bold=true)
        Line(p.details(),size=12,color=accent)
       }
       if(!v.sending)IconButton({remove(p)},M.size(40.dp)){Icon(Icons.Outlined.Close,"Убрать "+p.name,M.size(20.dp),tint=sub)}
      }
     }}
    }
   }
   if(pages.size>1)Row(M.fillMaxWidth().padding(top=4.dp),horizontalArrangement=Arrangement.Center){
    repeat(pages.size){i->Box(M.padding(horizontal=2.dp).size(if(i==pager.currentPage)14.dp else 5.dp,5.dp).background(if(i==pager.currentPage)accent else sub.copy(.45f),CircleShape))}
   }
  }
 }
 detail?.takeIf{p->files.any{it===p}}?.let{p->
  ScrollingSheet({detail=null},colors.surface){
   Column(M.padding(horizontal=18.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
    AttachmentImage(v,p,true)
    Text(p.name,color=fg,fontSize=16.sp)
    Text(p.details(),color=accent,fontSize=14.sp)
    if(p.mime.isNotBlank()&&p.mime!="application/octet-stream")Text(p.mime,color=sub,fontSize=12.sp)
    if(p.mime=="application/pdf"&&p.source==null)Line("PDF · первая страница при наличии доступа",size=13,color=sub,n=2)
   }
   if(!v.sending){
    if(p.editable())RowItem(Icons.Outlined.Edit,"Изменить фото"){detail=null;edit(p)}
    RowItem(Icons.Outlined.DeleteOutline,"Убрать из сообщения",color=colors.error){remove(p)}
   }
  }
 }
}
