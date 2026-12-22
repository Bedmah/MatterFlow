package io.matterflow.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp

internal enum class Format(val label:String,val open:String="",val close:String=open){
 Bold("Полужирный","**"), Italic("Курсив","_"), Strike("Зачёркнутый","~~"),
 Title("Заголовок"), Link("Ссылка","[","](https://)"), Code("Код в строке","`"),
 Block("Блок кода","```\n","\n```"), Quote("Цитата"), List("Маркированный список"), Number("Нумерованный список");
 fun prefix(i:Int)=when(this){Title->"## ";Quote->"> ";List->"- ";Number->"$i. ";else->""}
}

internal fun formatDraft(input:TextFieldValue,f:Format):TextFieldValue{
 val text=input.text
 val a=input.selection.min
 val b=input.selection.max
 fun changed(from:Int,to:Int,insert:String,start:Int,end:Int)=
  TextFieldValue(text.replaceRange(from,to,insert),TextRange(start,end))
 if(f.open.isEmpty()){
  val from=text.lastIndexOf('\n',a-1)+1
  val to=if(b>a&&text[b-1]=='\n')b-1 else text.indexOf('\n',b).let{if(it<0)text.length else it}
  val lines=text.substring(from,to).split('\n')
  val remove=lines.indices.all{lines[it].startsWith(f.prefix(it+1))}
  val block=lines.mapIndexed{i,line->if(remove)line.removePrefix(f.prefix(i+1)) else f.prefix(i+1)+line}.joinToString("\n")
  val end=from+block.length
  val caret=(a+(if(remove)-1 else 1)*f.prefix(1).length).coerceIn(from,end)
  return if(a==b)changed(from,to,block,caret,caret)else changed(from,to,block,from,end)
 }
 val part=text.substring(a,b)
 val l=f.open;val r=f.close
 if(a>=l.length&&text.startsWith(l,a-l.length)&&text.startsWith(r,b)){
  return changed(a-l.length,b+r.length,part,a-l.length,b-l.length)
 }
 if(part.length>=l.length+r.length&&part.startsWith(l)&&part.endsWith(r)){
  val inner=part.substring(l.length,part.length-r.length)
  return changed(a,b,inner,a,a+inner.length)
 }
 val before=if(f==Format.Block&&a>0&&text[a-1]!='\n')"\n" else ""
 val after=if(f==Format.Block&&b<text.length&&text[b]!='\n')"\n" else ""
 val out=before+l+part+r+after
 val start=a+before.length+l.length
 if(f==Format.Link&&part.isNotEmpty()){
  val url=start+part.length+2
  return changed(a,b,out,url,url+"https://".length)
 }
 return changed(a,b,out,start,start+part.length)
}

private val Format.icon:ImageVector get()=when(this){
 Format.Bold->Icons.Outlined.FormatBold
 Format.Italic->Icons.Outlined.FormatItalic
 Format.Strike->Icons.Outlined.StrikethroughS
 Format.Title->Icons.Outlined.Title
 Format.Link->Icons.Outlined.Link
 Format.Code->Icons.Outlined.Code
 Format.Block->Icons.Outlined.DataObject
 Format.Quote->Icons.Outlined.FormatQuote
 Format.List->Icons.Outlined.FormatListBulleted
 Format.Number->Icons.Outlined.FormatListNumbered
}
@Composable internal fun FormatBar(onFormat:(Format?)->Unit){
 ScrollingSheet({onFormat(null)},colors.surface){
  Row(M.fillMaxWidth().padding(start=18.dp,end=6.dp),verticalAlignment=Alignment.CenterVertically){
   Line("Форматирование",M.weight(1f),18,fg,true,n=2)
   Ico(Icons.Outlined.Close,"Закрыть"){onFormat(null)}
  }
  BoxWithConstraints(M.fillMaxWidth().padding(horizontal=8.dp)){
   val columns=if(maxWidth.value<306*LocalDensity.current.fontScale)1 else 2
   Column{
    Format.entries.chunked(columns).forEachIndexed{i,items->
     if(i>0)HorizontalDivider(M.padding(horizontal=10.dp),color=colors.outline,thickness=.5.dp)
     Row(M.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
      items.forEach{item->
       Row(M.weight(1f).clickable{onFormat(item)}.heightIn(min=52.dp).padding(horizontal=10.dp,vertical=6.dp),verticalAlignment=Alignment.CenterVertically){
        Icon(item.icon,null,M.size(22.dp),tint=accent)
        val name=when(item){Format.Number->"Нумерация";Format.List->"Список";else->item.label}
        Line(name,M.padding(start=10.dp),14,n=3)
       }
      }
     }
    }
   }
  }
 }
}

