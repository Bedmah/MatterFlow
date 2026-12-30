package io.matterflow.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.PopupProperties
import kotlinx.coroutines.*

// Let the IME handle paragraph starts, including Shift overrides and composing text.
// Never rewrite TextFieldValue: pasted text, markup and selection must stay intact.
private val sentenceKeys=KeyboardOptions(capitalization=KeyboardCapitalization.Sentences)
private val plainKeys=KeyboardOptions(capitalization=KeyboardCapitalization.None)
internal fun Flow.messageKeys()=if(capitalizeMessages)sentenceKeys else plainKeys

@Composable internal fun SpellInput(v:Flow,input:TextFieldValue,lines:Int,focus:FocusRequester,change:(TextFieldValue)->Unit){
 val density=LocalDensity.current
 val checker=v.spelling
 val enabled=v.checkWords
 val owner=v.key
 var layout by remember(owner){mutableStateOf<TextLayoutResult?>(null)}
 var selected by remember(owner,input.text,enabled){mutableStateOf<Mark?>(null)}
 var ignored by remember(owner,enabled){mutableStateOf(setOf<String>())}
 var issues by remember(owner,enabled){mutableStateOf(emptyList<Mark>())}
 val value=input.text
 LaunchedEffect(owner,enabled,value,v.technical){
  if(!enabled||value.isBlank()){issues=emptyList();return@LaunchedEffect}
  delay(if(value.last().isLetter())550 else 180)
  issues=withContext(Dispatchers.Default){checker.check(value,v.technical)}
 }
 val composition=input.composition
 val marks=remember(value,issues,ignored,composition,v.personal){
  issues.filter{it.end<=value.length&&value.regionMatches(it.start,it.word,0,it.word.length)&&it.word.lowercase() !in ignored&&it.word.lowercase() !in v.personal&&
   (composition==null||composition.max<=it.start||composition.min>=it.end)}
 }
 val current by rememberUpdatedState(marks)
 val color=if(fg.luminance()>.5f)Color(0xFFFF777D)else Color(0xFFD22D43)
 val scroll=key(owner){rememberScrollState()}
 val tint=accent
 // Scroll the text and the decoration together, including wrapped and bidirectional lines.
 val measured=layout
 val maxHeight=with(density){
  if(measured!=null&&measured.lineCount>=lines)
   kotlin.math.ceil(measured.getLineBottom(lines-1)).toDp()
  else (21.sp.roundToPx()*lines).toDp()
 }
 Box(M.fillMaxWidth(),contentAlignment=Alignment.CenterStart){
  if(value.isEmpty())Line(if(v.chat?.root=="")"Сообщение" else "Ответ",color=sub,size=16)
  BasicTextField(input,change,M.focusRequester(focus).fillMaxWidth().heightIn(max=maxHeight).drawWithContent{
    drawContent()
    val total=scroll.maxValue
    if(total in 1 until Int.MAX_VALUE){
     val height=(size.height*size.height/(size.height+total)).coerceIn(minOf(size.height,10.dp.toPx()),size.height)
     val y=(size.height-height)*scroll.value/total
     val x=size.width-1.6.dp.toPx()
     drawLine(tint.copy(.67f),Offset(x,y),Offset(x,y+height),2.5.dp.toPx(),StrokeCap.Round)
    }
   }.verticalScroll(scroll).padding(end=6.dp)
   .pointerInput(owner,enabled,value){
    if(enabled)awaitEachGesture{
     // Observe without claiming the gesture. A focused TextField consumes taps
     // itself, including taps used to move the caret.
     val down=awaitFirstDown(requireUnconsumed=false,pass=PointerEventPass.Initial)
     var up:PointerInputChange?=null
     while(true){
      val event=awaitPointerEvent(PointerEventPass.Initial)
      val touch=event.changes.singleOrNull()?.takeIf{it.id==down.id}?:break
      if((touch.position-down.position).getDistance()>=viewConfiguration.touchSlop)break
      if(!touch.pressed){up=touch;break}
     }
     val result=layout
     if(up!=null&&result!=null&&up.uptimeMillis-down.uptimeMillis<viewConfiguration.longPressTimeoutMillis&&
       (up.position-down.position).getDistance()<viewConfiguration.touchSlop){
      val i=result.getOffsetForPosition(up.position)
      val pos=up.position
      selected=current.firstOrNull{m->i in m.start..m.end&&m.end<=result.layoutInput.text.length&&
       (maxOf(m.start,i-1)..minOf(m.end-1,i)).any{result.getBoundingBox(it).inflate(4.dp.toPx()).contains(pos)}}
     }
    }
   }.drawWithContent{
    drawContent()
    val result=layout?:return@drawWithContent
    if(marks.isEmpty()||result.layoutInput.text.text!=value)return@drawWithContent
    val step=1.65.dp.toPx()
    val path=Path()
    val top=scroll.value.toFloat()
    val bottom=top+scroll.viewportSize
    val visibleStart=result.getLineStart(result.getLineForVerticalPosition(top))
    val visibleEnd=result.getLineEnd(result.getLineForVerticalPosition(bottom))
    val first=marks.binarySearchBy(visibleStart){it.end}.let{if(it<0)-it-1 else it}
    for(index in first until marks.size){
     val m=marks[index]
     if(m.start>=visibleEnd)break
     var start=m.start
     while(start<m.end){
      val line=result.getLineForOffset(start)
      val end=minOf(result.getLineEnd(line),m.end)
      if(end<=start)break
      val x0=result.getBoundingBox(start).left
      val x1=result.getBoundingBox(end-1).right
      val baseline=result.getLineBaseline(line)
      val y=minOf(baseline+3.dp.toPx(),result.getLineBottom(line)-1.65.dp.toPx(),bottom-step)
      if(baseline>=top&&y>baseline){
       var x=x0;var amp=.82.dp.toPx()
       path.moveTo(x,y)
       while(x<x1){x=minOf(x+step,x1);path.lineTo(x,y+amp);amp=-amp}
      }
      start=end
     }
    }
    drawPath(path,color,style=androidx.compose.ui.graphics.drawscope.Stroke(1.15.dp.toPx(),cap=StrokeCap.Round))
   },keyboardOptions=v.messageKeys(),enabled=!v.sending,cursorBrush=SolidColor(accent),onTextLayout={layout=it},
   textStyle=TextStyle(color=fg,fontSize=16.sp,lineHeight=21.sp))
  LaunchedEffect(input.selection,layout,scroll.viewportSize){
   if(scroll.isScrollInProgress&&layout?.layoutInput?.text?.text!=value)return@LaunchedEffect
   val result=layout?:return@LaunchedEffect
   if(result.layoutInput.text.text==value&&scroll.viewportSize>0){
    val line=result.getLineForOffset(input.selection.end)
    val top=result.getLineTop(line).toInt()
    val bottom=kotlin.math.ceil(result.getLineBottom(line)).toInt()
    if(bottom>scroll.value+scroll.viewportSize)scroll.scrollTo(bottom-scroll.viewportSize)
    else if(top<scroll.value)scroll.scrollTo(top)
   }
  }
  selected?.takeIf{it in marks&&!v.sending}?.let{m->
   val choices by produceState<List<String>?>(null,m){
    this.value=withContext(Dispatchers.Default){checker.suggest(m.word)}
   }
   DropdownMenu(true,{selected=null},properties=PopupProperties(focusable=false),containerColor=colors.surfaceVariant,shape=round){
    if(choices==null)LinearProgressIndicator(M.width(150.dp))
    else if(choices.isNullOrEmpty())Line("Нет вариантов",M.padding(16.dp),14,sub)
    choices.orEmpty().forEachIndexed{i,s->
     DropdownMenuItem(text={Line(s,color=if(i==0)accent else fg,bold=i==0)},onClick={
      if(owner==v.key&&v.draft.text==value&&!v.sending){
       val next=value.replaceRange(m.start,m.end,s)
       change(TextFieldValue(next,TextRange(m.start+s.length)))
      }
      selected=null
     })
    }
    HorizontalDivider(color=colors.outline)
    if(validDictionaryWord(m.word))DropdownMenuItem(text={Line("Добавить в словарь",color=accent)},onClick={v.word(m.word,true);selected=null})
    DropdownMenuItem(text={Line("Пропустить",color=sub)},onClick={ignored=ignored+m.word.lowercase();selected=null})
   }
  }
 }
}
