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

@Composable fun Folders(v:Flow,r:Room){
 var name by remember{mutableStateOf("")}
 FlowSheet(onDismissRequest={v.folderEditor=null},containerColor=colors.surface){
  val current=v.folders.location(r.id)
  Line("Переместить чат",M.padding(horizontal=18.dp),18,fg,true)
  Text(v.title(r)+(current?.let{" · "+it.label}?:""),M.padding(horizontal=18.dp,vertical=6.dp),color=sub,fontSize=14.sp,maxLines=2)
  LazyColumn(M.heightIn(max=300.dp)){
   if(current!=null)item{RowItem(Icons.Outlined.FolderOff,"Без папки",if(current.type=="favorites")"Снять закрепление" else "Убрать из «"+current.label+"»"){
    v.moveRoom(r,null)
   }}
   items(v.folders.filter{it.editable&&it.id!=current?.id},key={it.id}){f->
    RowItem(if(f.type=="favorites")Icons.Outlined.PushPin else Icons.Outlined.FolderOpen,
      f.label,when{f.type=="favorites"->"Закрепить в Mattermost";current?.type=="favorites"->"Снять закрепление и переместить";else->""}){v.moveRoom(r,f)}
   }
  }
  Column(M.padding(16.dp).imePadding(),verticalArrangement=Arrangement.spacedBy(12.dp)){
   Field(name,"Название новой папки"){name=it.take(64)}
   Primary("Создать и добавить",name.isNotBlank()&&!v.savingFolder){v.createFolder(r,name)}
  }
 }
}
@Composable fun NewChannel(v:Flow){
 var name by remember{mutableStateOf("")};var slug by remember{mutableStateOf("")};var privateRoom by remember{mutableStateOf(false)}
 Column{
  Bar("Новый канал",v::back)
  Column(M.verticalScroll(rememberScrollState()).padding(16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
   Field(name,"Название канала"){name=it.take(64)}
   Field(slug,"Адрес канала"){slug=it.lowercase().take(64)}
   Text("От 2 до 64 символов. Латиница, цифры, дефис или подчёркивание.",color=sub,fontSize=13.sp)
   Row(verticalAlignment=Alignment.CenterVertically){Line("Закрытый канал",M.weight(1f));Switch(privateRoom,{privateRoom=it},colors=SwitchDefaults.colors(checkedTrackColor=blue,checkedThumbColor=androidx.compose.ui.graphics.Color.White,uncheckedTrackColor=colors.surfaceVariant,uncheckedThumbColor=sub,uncheckedBorderColor=colors.outline))}
   Primary("Создать канал",!v.busyAction&&name.isNotBlank()&&slug.matches(Regex("[a-z0-9][a-z0-9_-]{1,63}"))){v.createChannel(name,slug,privateRoom)}
  }
 }
}

