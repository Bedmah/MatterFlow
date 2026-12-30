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

fun plannedRows(data:JSONObject,team:String,me:String):List<JSONObject>{
 require(data.has(team))
 return (data.a(team).rows()+data.a("directChannels").rows()).filter{
  it.s("user_id")==me&&it.s("id").matches(iconName)&&it.s("channel_id").matches(iconName)
 }.distinctBy{it.s("id")}.sortedBy{it.optLong("scheduled_at")}
}
@Composable fun Planned(v:Flow){
 val a=v.api?:return;val tid=v.team;val uid=v.me
 var chosen by remember{mutableStateOf<JSONObject?>(null)}
 var rows by remember{mutableStateOf(emptyList<JSONObject>())}
 var retry by remember{mutableIntStateOf(0)}
 var busy by remember{mutableStateOf(true)}
 var failed by remember{mutableStateOf(false)}
 val co=rememberCoroutineScope()
 LaunchedEffect(retry,a,tid){
  busy=true;failed=false
  try{
   rows=withContext(Dispatchers.IO){plannedRows(a.get("posts/scheduled/team/"+tid.seg()+"?includeDirectChannels=true"),tid,uid)}
  }catch(e:CancellationException){throw e}catch(_:Exception){failed=true;rows=emptyList()}
  finally{busy=false}
 }
 Column{
  Bar("По расписанию",v::goBack){if(!busy)Ico(Icons.Outlined.Refresh,"Обновить"){retry++}}
  if(busy)LinearProgressIndicator(M.fillMaxWidth())
  if(failed)Empty("Не удалось получить список. Проверьте подключение и доступность планировщика на сервере.")
  else if(rows.isEmpty()&&!busy)Empty("Удерживайте кнопку отправки в чате, чтобы выбрать дату и время",Icons.Outlined.ScheduleSend)
  else LazyColumn{
   items(rows,key={it.s("id")}){item->
    val room=v.rooms.find{it.id==item.s("channel_id")}
    if(room!=null){
     Row(M.fillMaxWidth().padding(14.dp),verticalAlignment=Alignment.CenterVertically){
      Avatar(v,room.peer,v.title(room),42,room.kind)
      Column(M.padding(horizontal=12.dp).weight(1f)){
       Line(v.title(room),size=16,bold=true)
       if(item.s("error_code").isNotEmpty())Line("Не отправлено",size=13,color=colors.error)
       Line(stamp(item.optLong("scheduled_at"),"HH:mm · d MMM yyyy"),size=13,color=accent,n=3)
       IconLine(v,item.s("message").ifBlank{"Вложение"},3)
      }
      if(!busy)Ico(Icons.Outlined.DeleteOutline,"Отменить отправку"){chosen=item}
     }
     HorizontalDivider(M.padding(start=68.dp),color=colors.outline)
    }else Line("Чат недоступен",M.padding(16.dp),color=sub)
   }
  }
 }
 chosen?.let{entry->
  Confirm("Отменить отправку?","Запланированное сообщение будет удалено с сервера.",{chosen=null}){
   chosen=null;busy=true
   co.launch{
    try{
     withContext(Dispatchers.IO){a.raw("posts/schedule/"+entry.s("id").seg(),"DELETE")}
     rows=rows-entry
    }catch(e:CancellationException){throw e}catch(e:Exception){v.error=problem(e)}
    finally{busy=false}
   }
  }
 }
}

