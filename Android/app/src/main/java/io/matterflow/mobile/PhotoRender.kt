package io.matterflow.mobile

import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Matrix
import android.graphics.RectF
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import java.io.ByteArrayOutputStream
import kotlin.math.*

internal fun Pick.editable()=source==null&&imageFile()&&formatName()!="GIF"&&mime!="image/gif"
internal const val CROP=0
internal const val BOX=1
internal const val ARROW=2
internal const val PEN=3
internal const val OVAL=4
internal const val LABEL=5
internal const val MASK=6
internal const val HAND=7
internal const val TURN=8
internal const val FLIP_X=9
internal const val FLIP_Y=10

internal data class PhotoMark(
 val tool:Int,val a:Offset=Offset.Zero,val b:Offset=a,
 val color:Int=0xfffa424a.toInt(),val size:Float=0f,
 val path:List<Offset> = emptyList(),val text:String=""
){
 fun bounds()=Rect(min(a.x,b.x),min(a.y,b.y),max(a.x,b.x),max(a.y,b.y))
 fun valid()=when(tool){
  PEN->true
  ARROW->(a-b).getDistance()>=4
  LABEL->text.isNotBlank()
  else->bounds().let{it.width>=4&&it.height>=4}
 }
}

internal fun AndroidCanvas.annotate(m:PhotoMark,unit:Float,w:Float,h:Float){
 val stroke=m.size.takeIf{it>0}?:unit
 val p=Paint(Paint.ANTI_ALIAS_FLAG).apply{
  color=m.color;strokeWidth=stroke;style=Paint.Style.STROKE
  strokeCap=Paint.Cap.ROUND;strokeJoin=Paint.Join.ROUND
 }
 val (tool,a,b)=m
 val r=m.bounds()
 when(tool){
  ARROW->{
   drawLine(a.x,a.y,b.x,b.y,p)
   val angle=atan2(a.y-b.y,a.x-b.x)
   val len=min(stroke*5,(a-b).getDistance()*.55f)
   for(side in listOf(-.55f,.55f))drawLine(b.x,b.y,b.x+len*cos(angle+side),b.y+len*sin(angle+side),p)
  }
  PEN->{
   if(m.path.isEmpty())drawPoint(a.x,a.y,p)
   else drawPath(Path().apply{moveTo(a.x,a.y);m.path.forEach{lineTo(it.x,it.y)}},p)
  }
  OVAL->drawOval(r.left,r.top,r.right,r.bottom,p)
  BOX->drawRect(r.left,r.top,r.right,r.bottom,p)
  LABEL->{
   p.style=Paint.Style.FILL
   p.textSize=max(9f,stroke*6f)
   p.setShadowLayer(max(1f,stroke*.5f),0f,1f,0xbb000000.toInt())
   val x=min(a.x,max(0f,w-p.measureText(m.text)))
   val y=(a.y-p.ascent()).coerceAtMost(h-p.descent())
   drawText(m.text,x,y,p)
  }
  MASK,CROP->{
   p.color=android.graphics.Color.WHITE;p.strokeWidth=max(1f,unit*.5f)
   drawRect(r.left,r.top,r.right,r.bottom,p)
  }
 }
}

// Keep vector marks during drawing. Only pixel operations need a new raster.
internal data class PhotoFrame(val image:Bitmap,val crop:Rect?=null,val marks:List<PhotoMark> = emptyList()){
 fun paint(canvas:AndroidCanvas){
  canvas.drawBitmap(image,0f,0f,Paint(Paint.FILTER_BITMAP_FLAG))
  val unit=max(image.width,image.height)/280f
  marks.forEach{canvas.annotate(it,unit,image.width.toFloat(),image.height.toFloat())}
 }
 fun applyEdit(m:PhotoMark):PhotoFrame{
  if(m.tool==CROP)return copy(crop=m.bounds())
  if(m.tool !in listOf(MASK,TURN,FLIP_X,FLIP_Y))return copy(marks=marks+m)
  val w=image.width
  val h=image.height
  val turn=m.tool==TURN
  val out=Bitmap.createBitmap(if(turn)h else w,if(turn)w else h,Bitmap.Config.ARGB_8888)
  val transform=Matrix().apply{
   when(m.tool){
    TURN->{setRotate(90f);postTranslate(h.toFloat(),0f)}
    FLIP_X->setScale(-1f,1f,w/2f,h/2f)
    FLIP_Y->setScale(1f,-1f,w/2f,h/2f)
   }
  }
  val canvas=AndroidCanvas(out)
  canvas.save();canvas.concat(transform);paint(canvas);canvas.restore()
  if(m.tool==MASK){
   val r=m.bounds()
   val area=android.graphics.Rect(floor(r.left).toInt(),floor(r.top).toInt(),ceil(r.right).toInt(),ceil(r.bottom).toInt())
   val block=max(5,m.size.roundToInt()*3)
   val small=Bitmap.createBitmap(max(1,area.width()/block),max(1,area.height()/block),Bitmap.Config.ARGB_8888)
   try{
    AndroidCanvas(small).drawBitmap(out,area,android.graphics.Rect(0,0,small.width,small.height),Paint(Paint.FILTER_BITMAP_FLAG))
    canvas.drawBitmap(small,null,area,Paint().apply{isFilterBitmap=false;xfermode=android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.SRC)})
   }finally{small.recycle()}
  }
  val moved=crop?.let{
   val r=RectF(it.left,it.top,it.right,it.bottom)
   transform.mapRect(r)
   Rect(r.left,r.top,r.right,r.bottom)
  }
  return PhotoFrame(out,moved)
 }
 fun png():ByteArray{
  val area=crop?:Rect(0f,0f,image.width.toFloat(),image.height.toFloat())
  val bitmap=Bitmap.createBitmap(area.width.roundToInt().coerceAtLeast(1),area.height.roundToInt().coerceAtLeast(1),Bitmap.Config.ARGB_8888)
  try{
   val canvas=AndroidCanvas(bitmap)
   canvas.translate(-area.left.roundToInt().toFloat(),-area.top.roundToInt().toFloat())
   paint(canvas)
   return ByteArrayOutputStream().use{out->check(bitmap.compress(Bitmap.CompressFormat.PNG,100,out));out.toByteArray()}
  }finally{bitmap.recycle()}
 }
}
internal fun replayPhoto(image:Bitmap,marks:List<PhotoMark>):PhotoFrame{
 var frame=PhotoFrame(image)
 for(m in marks){
  val prior=frame.image
  frame=frame.applyEdit(m)
  if(prior!==image&&prior!==frame.image)prior.recycle()
 }
 return frame
}
internal fun annotatedCopy(image:Bitmap,marks:List<PhotoMark>)=replayPhoto(image,marks).png()
