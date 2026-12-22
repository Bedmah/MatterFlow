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
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.ui.viewinterop.AndroidView
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.widget.ImageView
import java.nio.ByteBuffer
import androidx.lifecycle.compose.LifecycleResumeEffect

val iconName=Regex("[A-Za-z0-9_+-]{1,128}")
private val codes=Regex(":([A-Za-z0-9_+-]{1,128}):")
data class Glyphs(val table:Map<String,String> = emptyMap(),val sections:Map<String,List<String>> = emptyMap())
fun parseGlyphs(lines:List<String>):Glyphs{
 val map=linkedMapOf<String,String>()
 val groups=linkedMapOf<String,MutableList<String>>()
 for(line in lines){
  val row=line.split('\t')
  if(row.size<3)continue
  groups.getOrPut(row[0]){mutableListOf()}.add(row[2])
  row.drop(2).forEach{map[it]=row[1]}
 }
 return Glyphs(map,groups)
}
private val categories=mapOf("smileys-emotion" to "Лица","people-body" to "Люди","animals-nature" to "Природа","food-drink" to "Еда","travel-places" to "Места","activities" to "Спорт","objects" to "Предметы","symbols" to "Символы","flags" to "Флаги","component" to "Тон")
@Composable fun Glyph(v:Flow,name:String,size:Int=22){
 val id=v.custom[name]
 if(id==null){
  if(v.iconsFailed&&name !in v.standard.table)LaunchedEffect(name){v.findIcon(name)}
  val symbol=v.standard.table[name]?:emoji[name]?:name
  Line(symbol,size=if(symbol==name&&name.length>2)12 else size)
  return
 }
 val a=v.api
 val px=with(LocalDensity.current){size.dp.roundToPx()}.coerceIn(24,128)
 val icon by produceState<Drawable?>(null,id,a,px,v.motion){
  value=null
  val data=a?.let{v.glyph(it,id)}?:return@produceState
  val motion=v.motion
  value=withContext(Dispatchers.Default){
   runCatching{
    val from=ImageDecoder.createSource(ByteBuffer.wrap(data))
    val config=ImageDecoder.OnHeaderDecodedListener{d,i,_->
     val w=i.size.width;val h=i.size.height
     require(w in 1..4096&&h in 1..4096)
     val scale=px.toFloat()/maxOf(w,h)
     if(scale<1)d.setTargetSize(maxOf(1,(w*scale).toInt()),maxOf(1,(h*scale).toInt()))
    }
    if(motion)ImageDecoder.decodeDrawable(from,config)
    else android.graphics.drawable.BitmapDrawable(v.app.resources,ImageDecoder.decodeBitmap(from,config))
   }.getOrNull()
  }
 }
 val drawable=icon
 if(drawable==null)Box(M.size(size.dp),contentAlignment=Alignment.Center){Line(":"+name+":",size=10,color=sub)}
 else key(drawable){
  AndroidView(factory={ImageView(it).apply{contentDescription=":"+name+":";setImageDrawable(drawable)}},modifier=M.size(size.dp))
  LifecycleResumeEffect(drawable){
   (drawable as? AnimatedImageDrawable)?.start()
   onPauseOrDispose{(drawable as? AnimatedImageDrawable)?.stop()}
  }
 }
}
class InlineIcons(private val v:Flow){
 val content=mutableMapOf<String,InlineTextContent>()
 fun appendTo(out:AnnotatedString.Builder,text:String){
  var at=0
  codes.findAll(text).forEach{m->
   val name=m.groupValues[1]
   out.append(text.substring(at,m.range.first))
   if(name in v.custom && (name in content||content.size<48)){
    content.getOrPut(name){InlineTextContent(Placeholder(1.17.em,1.17.em,PlaceholderVerticalAlign.TextCenter)){Glyph(v,name,20)}}
    out.appendInlineContent(name,m.value)
   }else out.append(v.standard.table[name]?:emoji[name]?:m.value)
   at=m.range.last+1
  }
  out.append(text.substring(at))
 }
}
@Composable fun IconLine(v:Flow,value:String,lines:Int=2){
 val inline=InlineIcons(v)
 val body=buildAnnotatedString{inline.appendTo(this,value)}
 Text(body,inlineContent=inline.content,color=sub,fontSize=15.sp,maxLines=lines,overflow=TextOverflow.Ellipsis)
}
@Composable fun EmojiPicker(v:Flow,close:()->Unit,pick:(String)->Unit){
 var query by remember{mutableStateOf("")}
 var category by remember{mutableStateOf("")}
 val table=v.standard;val custom=v.custom
 val state=rememberLazyGridState()
 val names=remember(query,category,table,custom){
  val q=query.trim().trim(':')
  val base=when(category){
   ""->emoji.keys.toList()+custom.keys+table.sections.values.flatten()
   "server"->custom.keys.toList()
   else->table.sections[category].orEmpty()
  }
  if(q.isBlank())base.distinctBy{if(it in custom)it else table.table[it]?:it}
  else{
   val hits=table.table.filter{it.key.contains(q,true)||it.value.contains(q)}.values.toSet()
   base.filter{it.contains(q,true)||table.table[it] in hits}.distinctBy{if(it in custom)it else table.table[it]?:it}
  }
 }
 LaunchedEffect(query,category){state.scrollToItem(0)}
 FlowSheet(close,colors.surface){
  Column(M.fillMaxWidth().padding(horizontal=12.dp).imePadding()){
   Row(verticalAlignment=Alignment.CenterVertically){
    OutlinedTextField(query,{query=it.take(100)},M.weight(1f),singleLine=true,shape=round,
     leadingIcon={Icon(Icons.Outlined.Search,null)},placeholder={Text("Поиск эмодзи")})
    Ico(Icons.Outlined.Close,"Закрыть"){close()}
   }
   LazyRow(M.padding(vertical=6.dp),horizontalArrangement=Arrangement.spacedBy(5.dp)){
    items(listOf("","server")+table.sections.keys.filter{it in categories}){key->
     Choice(key==category,when(key){""->"Все";"server"->"Сервер";else->categories[key]?:key}){category=key}
    }
   }
   if(v.iconsLoading)LinearProgressIndicator(M.fillMaxWidth())
   if(v.iconsFailed)TextButton({v.loadIcons()}){Text("Загрузить эмодзи сервера ещё раз")}
   Box(M.fillMaxWidth().height(328.dp)){
   if(names.isEmpty()&&!v.iconsLoading)Line(if(category=="server"&&custom.isEmpty())"Нет доступных эмодзи сервера" else "Ничего не найдено",M.padding(12.dp),color=sub)
   LazyVerticalGrid(GridCells.Adaptive(46.dp),state=state,modifier=M.fillMaxWidth().height(328.dp)){
    items(names,key={it}){name->
     Box(M.height(48.dp).clip(round).clickable(onClickLabel=":"+name+":"){pick(name)},contentAlignment=Alignment.Center){Glyph(v,name,26)}
    }
   }
   }
  }
 }
}

