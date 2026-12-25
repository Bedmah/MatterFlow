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

import androidx.compose.ui.semantics.*

data class Tone(val name:String,val button:Color,val darkLink:Color,val lightLink:Color)
val tones=listOf(
 Tone("Синий",Color(0xFF2668D2),Color(0xFF7CBCFF),Color(0xFF09539C)),
 Tone("Лазурный",Color(0xFF0075AD),Color(0xFF64CEFF),Color(0xFF00658D)),
 Tone("Бирюзовый",Color(0xFF00796F),Color(0xFF61D8C2),Color(0xFF006A61)),
 Tone("Индиго",Color(0xFF565CC9),Color(0xFFA8B1FF),Color(0xFF4249B6)),
 Tone("Сливовый",Color(0xFF8A509C),Color(0xFFDEAAF1),Color(0xFF803B86)),
 Tone("Голубой",Color(0xFF1176B3),Color(0xFF6AC4FA),Color(0xFF0069A3)),
 Tone("Коралл",Color(0xFFC64F59),Color(0xFFFF999B),Color(0xFFB33847))
)
const val GRAPHITE=3
const val SKY=5
fun restoredTheme(theme:Int,tone:Int,legacy:Boolean)=
 if(legacy&&theme==1&&tone==SKY)GRAPHITE else theme.coerceIn(0,GRAPHITE)

fun flowColors(light:Boolean,index:Int,graphite:Boolean=false):ColorScheme{
 val base=if(light) day else night
 val tone=tones.getOrElse(index){tones.first()}
 if(graphite){
  val bg=Color(0xFF121212);val panel=Color(0xFF181818);val raised=Color(0xFF252526)
  val ink=Color(0xFFF5F5F5);val muted=Color(0xFFAEAEAF);val link=tone.darkLink
  val selected=if(index==SKY)Color(0xFF233642) else lerp(panel,link,.16f)
  val outgoing=if(index==SKY)Color(0xFF1F4359) else lerp(panel,link,.21f)
  return night.copy(
   background=bg,onBackground=ink,surface=panel,onSurface=ink,surfaceVariant=raised,onSurfaceVariant=muted,
   surfaceContainerLowest=bg,surfaceContainerLow=panel,surfaceContainer=Color(0xFF202020),
   surfaceContainerHigh=raised,surfaceContainerHighest=Color(0xFF303030),surfaceDim=bg,surfaceBright=Color(0xFF383838),
   outline=Color(0xFF39393B),outlineVariant=Color(0xFF373739),surfaceTint=Color.Transparent,
   primary=link,onPrimary=bg,primaryContainer=selected,onPrimaryContainer=ink,
   secondary=tone.button,onSecondary=Color.White,secondaryContainer=Color(0xFF272728),onSecondaryContainer=ink,
   tertiary=link,onTertiary=bg,tertiaryContainer=outgoing,onTertiaryContainer=ink,
   inverseSurface=ink,inverseOnSurface=panel,inversePrimary=tone.lightLink)
 }
 if(light&&index==SKY)return day.copy(primary=tone.lightLink,secondary=tone.button,surfaceVariant=Color(0xFFF0F1F3),
   onSurface=Color(0xFF18191B),onSurfaceVariant=Color(0xFF60666C),tertiaryContainer=Color(0xFFD8EFFF),primaryContainer=Color(0xFFDDF2FE))
 if(tone==tones.first())return base.copy(secondary=tone.button)
 return base.copy(primary=if(light)tone.lightLink else tone.darkLink,secondary=tone.button,
  primaryContainer=lerp(base.surface,if(light)tone.button else tone.darkLink,if(light).16f else .24f),
  tertiaryContainer=lerp(base.surface,if(light)tone.button else tone.darkLink,if(light).19f else .25f))
}
@Composable fun TonePicker(v:Flow,selection:Int=v.selectedTone,pick:(Int)->Unit=v::chooseTone) {
 Row(M.fillMaxWidth().padding(horizontal=8.dp,vertical=4.dp),verticalAlignment=Alignment.CenterVertically){
  tones.forEachIndexed{i,t->
   val chosen=selection==i
   Box(M.weight(1f).height(48.dp).clip(CircleShape).clickable{pick(i)},contentAlignment=Alignment.Center){
    Box(M.widthIn(max=44.dp).fillMaxWidth().aspectRatio(1f).then(if(chosen)M.border(2.dp,accent,CircleShape)else M)
     .padding(5.dp).background(t.button,CircleShape).semantics{contentDescription=t.name;selected=chosen},contentAlignment=Alignment.Center){
      if(chosen)Icon(Icons.Outlined.Check,null,tint=Color.White,modifier=M.size(20.dp))
    }
   }
  }
 }
}
