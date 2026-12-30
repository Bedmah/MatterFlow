package io.matterflow.mobile

import android.graphics.Bitmap
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.*
import kotlin.math.*

private val inks=listOf(0xfffa424a,0xffffbf2f,0xff38d77c,0xff359aff,0xffad6dfd,0xffffffff,0xff121212).map{it.toInt()}
private data class EditTool(val id:Int,val label:String,val icon:ImageVector)
private val tools=listOf(
 EditTool(PEN,"Кисть",Icons.Outlined.Brush),EditTool(ARROW,"Стрелка",Icons.Outlined.NorthEast),
 EditTool(BOX,"Рамка",Icons.Outlined.CropSquare),EditTool(OVAL,"Овал",Icons.Outlined.PanoramaFishEye),
 EditTool(LABEL,"Текст",Icons.Outlined.Title),EditTool(MASK,"Мозаика",Icons.Outlined.GridOn),
 EditTool(CROP,"Обрезка",Icons.Outlined.Crop),EditTool(HAND,"Рука",Icons.Outlined.PanTool)
)

@Composable private fun PhotoSurface(frame:PhotoFrame,tool:Int,ink:Int,width:Float,busy:Boolean,commit:(PhotoMark)->Unit){
 val w=frame.image.width.toFloat()
 val h=frame.image.height.toFloat()
 var zoom by remember{mutableFloatStateOf(1f)}
 var pan by remember{mutableStateOf(Offset.Zero)}
 var live by remember(tool){mutableStateOf<PhotoMark?>(null)}
 var label by remember{mutableStateOf<Offset?>(null)}
 val submit by rememberUpdatedState(commit)
 fun bound(offset:Offset,area:Size,scale:Float):Offset{
  val dx=max(0f,(w*scale-area.width)/2)
  val dy=max(0f,(h*scale-area.height)/2)
  return Offset(offset.x.coerceIn(-dx,dx),offset.y.coerceIn(-dy,dy))
 }
 Canvas(M.fillMaxSize().clipToBounds().pointerInput(frame,tool,ink,width,busy){
  if(busy)return@pointerInput
  val area=Size(size.width.toFloat(),size.height.toFloat())
  val fit=min(area.width/w,area.height/h)
  val center=area.center
  val origin=Offset(w/2,h/2)
  fun local(pos:Offset)=(pos-center-bound(pan,area,fit*zoom))/(fit*zoom)+origin
  awaitEachGesture{
   val first=awaitFirstDown(requireUnconsumed=false)
   val start=local(first.position)
   var moving=tool==HAND
   val draw=start.x in 0f..w&&start.y in 0f..h
   val path=mutableListOf<Offset>()
   val seed=PhotoMark(tool,start,color=ink,size=width,path=path)
   if(draw&&!moving&&tool!=LABEL)live=seed
   first.consume()
   try{
    while(true){
     val e=awaitPointerEvent()
     if(e.changes.none{it.pressed})break
     if(e.changes.count{it.pressed}>1){moving=true;live=null}
     if(moving){
      val pivot=e.calculateCentroid(useCurrent=false)
      if(pivot.isSpecified){
       val next=(zoom*e.calculateZoom()).coerceIn(1f,6f)
       val delta=pivot-center
       pan=bound((pan-delta)*(next/zoom)+delta+e.calculatePan(),area,fit*next)
       zoom=next
      }
     }else if(draw&&tool!=LABEL){
      val at=local(e.changes.first().position)
      val point=Offset(at.x.coerceIn(0f,w),at.y.coerceIn(0f,h))
      if(tool==PEN&&path.lastOrNull()!=point)path.add(point)
      live=seed.copy(b=point)
     }
     e.changes.forEach{it.consume()}
    }
    if(!moving&&draw){
     if(tool==LABEL)label=start
     else live?.takeIf{it.valid()}?.let{submit(it)}
    }
   }finally{live=null}
  }
 }){
  val factor=min(size.width/w,size.height/h)*zoom
  val pos=size.center+bound(pan,size,factor)-Offset(w/2,h/2)*factor
  drawIntoCanvas{
   val c=it.nativeCanvas
   c.save();c.translate(pos.x,pos.y);c.scale(factor,factor);c.clipRect(0f,0f,w,h)
   frame.paint(c)
   val stroke=max(w,h)/280f
   val current=live
   if(current!=null&&current.tool!=CROP)c.annotate(current,stroke,w,h)
   val crop=if(current?.tool==CROP)current.bounds() else frame.crop
   if(crop!=null){
    val shade=android.graphics.Paint().apply{color=0x99000000.toInt()}
    c.drawRect(0f,0f,w,crop.top,shade);c.drawRect(0f,crop.bottom,w,h,shade)
    c.drawRect(0f,crop.top,crop.left,crop.bottom,shade);c.drawRect(crop.right,crop.top,w,crop.bottom,shade)
    c.annotate(PhotoMark(CROP,crop.topLeft,crop.bottomRight),stroke,w,h)
   }
   c.restore()
  }
 }
 label?.let{where->
  var text by remember{mutableStateOf("")}
  AlertDialog(onDismissRequest={label=null},title={Text("Надпись на фото")},
   text={Field(text,"Текст"){text=it.take(180)}},
   confirmButton={TextButton({submit(PhotoMark(LABEL,where,color=ink,size=width,text=text.trim()));label=null},enabled=text.isNotBlank()){Text("Добавить")}},
   dismissButton={TextButton({label=null}){Text("Отмена")}})
 }
}

// Survives configuration changes for this open draft only. No bitmap or file in saved state.
internal class PhotoSession(val file:Pick){
 val marks=mutableStateListOf<PhotoMark>()
 val redo=mutableStateListOf<PhotoMark>()
}
@Composable internal fun PhotoMarkup(v:Flow,editor:PhotoSession,close:()->Unit){
 val pick=editor.file
 val marks=editor.marks
 val redo=editor.redo
 val ctx=LocalContext.current
 val session=v.api;val room=v.key
 var photo by remember{mutableStateOf<Bitmap?>(null)}
 var frame by remember{mutableStateOf<PhotoFrame?>(null)}
 var busy by remember{mutableStateOf(false)}
 var problem by remember{mutableStateOf("")}
 val scope=rememberCoroutineScope()
 LaunchedEffect(pick){
  try{
   val original=withContext(Dispatchers.IO){pick.decodeImage(ctx,2048,true)}
   val edits=marks.toList()
   photo=original;frame=if(edits.isEmpty())PhotoFrame(original)else withContext(Dispatchers.Default){replayPhoto(original,edits)}
  }catch(e:CancellationException){throw e}catch(_:Exception){problem="Не удалось открыть фото для правки. Исходный файл сохранён."}
 }
 var tool by remember{mutableIntStateOf(PEN)}
 var color by remember{mutableIntStateOf(inks.first())}
 var thickness by remember{mutableFloatStateOf(6f)}
 var generation by remember{mutableIntStateOf(0)}
 var palette by remember{mutableStateOf(false)}
 var discard by remember{mutableStateOf(false)}
 fun back(){if(!busy){if(marks.isEmpty())close()else discard=true}}
 fun change(mark:PhotoMark?,undo:Boolean=false){
  val base=photo?:return
  val shown=frame?:return
  if(busy||undo&&marks.isEmpty())return
  if(!undo&&mark==null&&redo.isEmpty())return
  val op=if(undo)marks.last()else mark?:redo.last()
  val previous=if(undo)marks.dropLast(1)else emptyList()
  busy=true
  scope.launch{
   try{
    frame=when{
     undo->withContext(Dispatchers.Default){replayPhoto(base,previous)}
     op.tool==MASK||op.tool>=TURN->withContext(Dispatchers.Default){shown.applyEdit(op)}
     else->shown.applyEdit(op)
    }
    if(undo){redo.add(marks.removeAt(marks.lastIndex))}
    else{marks.add(op);if(mark==null)redo.removeAt(redo.lastIndex)else redo.clear()}
    if(op.tool>=TURN)generation++
    problem=""
   }catch(e:CancellationException){throw e}catch(_:Exception){problem="Не удалось применить изменение"}finally{busy=false}
  }
 }
 fun save(){
  val picture=frame?:return
  if(busy||marks.isEmpty())return
  busy=true
  scope.launch{
   try{
    val bytes=withContext(Dispatchers.Default){picture.png()}
    val draft=v.draft
    if(session!==v.api||room!=v.key||v.sending||draft.files.none{it===pick})return@launch
    if(bytes.size>v.maxFile||!v.copyFits(pick,bytes.size)){problem="Слишком большой файл. Уменьшите область обрезки.";return@launch}
    val copy=pick.copy(name=pick.name.substringBeforeLast(".").removeSuffix("-edit")+"-edit.png",mime="image/png",size=bytes.size.toLong(),copyBytes=bytes,stored=null,vaultId=java.util.UUID.randomUUID().toString())
    v.editDraft(draft.copy(files=draft.files.map{if(it===pick)copy else it}));close()
   }catch(e:CancellationException){throw e}catch(_:Exception){problem="Не удалось создать копию"}finally{busy=false}
  }
 }
 Dialog(::back,properties=DialogProperties(usePlatformDefaultWidth=false,dismissOnClickOutside=false)){
  Column(M.fillMaxSize().background(colors.surface).safeDrawingPadding()){
   Bar("Фото",::back){
    IconButton({change(null,true)},enabled=marks.isNotEmpty()&&!busy){Icon(Icons.Outlined.Undo,"Отменить",tint=if(marks.isNotEmpty())fg else sub.copy(.48f))}
    IconButton({change(null)},enabled=redo.isNotEmpty()&&!busy){Icon(Icons.Outlined.Redo,"Повторить",tint=if(redo.isNotEmpty())fg else sub.copy(.48f))}
    TextButton(onClick=::save,enabled=!busy&&frame!=null&&marks.isNotEmpty(),colors=ButtonDefaults.textButtonColors(disabledContentColor=sub.copy(.58f))){Text("Готово")}
   }
   Box(M.weight(1f).fillMaxWidth().background(Color.Black),contentAlignment=Alignment.Center){
    val shot=frame
    if(shot==null){if(problem.isEmpty())CircularProgressIndicator()}
    else key(generation){
     val px=thickness*max(shot.image.width,shot.image.height)/1200f
     PhotoSurface(shot,tool,color,px.coerceAtLeast(1f),busy){change(it)}
    }
    if(busy)LinearProgressIndicator(M.align(Alignment.TopCenter).fillMaxWidth())
   }
   if(problem.isNotEmpty())Line(problem,M.padding(10.dp),13,colors.error,n=3)
   Row(M.fillMaxWidth().padding(horizontal=8.dp),verticalAlignment=Alignment.CenterVertically){
    if(tool in listOf(PEN,ARROW,BOX,OVAL,LABEL)){
     Box{
      IconButton({palette=true},M.semantics{contentDescription="Цвет"}){
       Box(M.size(25.dp).background(Color(color),CircleShape).border(1.dp,sub,CircleShape))
      }
      DropdownMenu(palette,{palette=false}){
       Column(M.padding(horizontal=4.dp)){
        inks.chunked(4).forEachIndexed{i,row->
         Row{row.forEachIndexed{j,ink->
          val label=listOf("Красный","Жёлтый","Зелёный","Синий","Фиолетовый","Белый","Чёрный")[i*4+j]
          IconButton({color=ink;palette=false},M.semantics{contentDescription=label}){
           Box(M.size(30.dp).background(Color(ink),CircleShape).border(if(color==ink)3.dp else 1.dp,if(color==ink)accent else sub,CircleShape))
          }
         }}
        }
       }
      }
     }
    }
    if(tool!=CROP&&tool!=HAND){
     Slider(value=thickness,onValueChange={thickness=it},valueRange=1f..25f,modifier=M.weight(1f).semantics{contentDescription="Размер инструмента"})
    }else Line(if(tool==CROP)"Выделите область" else "Двигайте фото",M.weight(1f),13,sub,n=2)
    Ico(Icons.Outlined.RotateRight,"Повернуть"){change(PhotoMark(TURN))}
    Ico(Icons.Outlined.Flip,"Отразить по горизонтали"){change(PhotoMark(FLIP_X))}
    IconButton({change(PhotoMark(FLIP_Y))}){Icon(Icons.Outlined.Flip,"Отразить по вертикали",M.rotate(90f),tint=sub)}
   }
   Row(M.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal=6.dp),horizontalArrangement=Arrangement.spacedBy(3.dp)){
    tools.forEach{item->
     val active=tool==item.id
     Column(M.clip(round).background(if(active)colors.primaryContainer else Color.Transparent)
      .clickable{tool=item.id}.padding(horizontal=9.dp,vertical=6.dp).widthIn(min=38.dp),horizontalAlignment=Alignment.CenterHorizontally){
      Icon(item.icon,null,M.size(22.dp),tint=if(active)accent else sub)
      Line(item.label,size=12,color=if(active)accent else fg,bold=active)
     }
    }
   }
   Row(M.fillMaxWidth().padding(horizontal=12.dp),verticalAlignment=Alignment.CenterVertically){
    Line(when(tool){
     LABEL->"Коснитесь фото для надписи"
     MASK->"Закрасьте область мозаикой"
     HAND->"Масштаб двумя пальцами"
     CROP->"Затемнение останется за кадром"
     else->"Копия PNG до 2048 пикселей"
    },M.weight(1f),12,sub,n=2)
    TextButton({marks.clear();redo.clear();photo?.let{frame=PhotoFrame(it)};generation++;problem=""},enabled=!busy&&photo!=null){Text("Сбросить")}
   }
  }
  if(discard)AlertDialog(onDismissRequest={discard=false},title={Text("Выйти без сохранения?")},
   text={Text("В сообщении останется исходное фото.")},
   confirmButton={TextButton({discard=false;close()}){Text("Выйти")}},
   dismissButton={TextButton({discard=false}){Text("Продолжить")}})
 }
}
