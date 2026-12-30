package io.matterflow.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*

// Rebuilt on folder, unread or preference changes, never on a scroll frame.
internal fun Flow.tabData():List<Pair<Pair<String,String>,FolderStats>>{
 val options=folderOptions()
 val unread=rooms.filter{it.unread>0}
 val hiddenIds=if(smart.carry&&hideFiled)folders.filter{it.type=="custom"&&it.id in smart.hidden}.mapTo(hashSetOf()){it.id}else emptySet()
 val carry=if(hiddenIds.isEmpty())emptySet() else smart.project(folders).filter{it.id in hiddenIds}.flatMapTo(hashSetOf()){it.ids}
 return options.filterNot{it.first in smart.hidden}.mapNotNull{tab->
  val id=tab.first
  val subset=rowsFor(id,if(hideEmpty)rooms else unread)
  if(hideEmpty&&id!="all"&&subset.isEmpty()&&!(id=="jira"&&board.links.isNotEmpty()))return@mapNotNull null
  val rows=if(id=="all"&&carry.isNotEmpty())subset+unread.filter{it.id in carry}else subset
  tab to folderStats(rows,messageBadges,smart.muted)
 }
}
@Composable internal fun UnreadBadge(n:Tally,mode:Badge,muted:Boolean=false){
 if(mode==Badge.OFF||n.total==0)return
 if(mode==Badge.DOT){Box(M.size(9.dp).background(if(muted)sub else if(n.red>0)colors.error else blue,CircleShape));return}
 if(mode==Badge.SPLIT){
  if(n.red>0)Count(n.red,true,muted)
  if(n.red>0&&n.blue>0)Spacer(M.width(3.dp))
  if(n.blue>0)Count(n.blue,false,muted)
 }else Count(n.total,n.red>0,muted,compact=mode==Badge.COMPACT)
}
@Composable internal fun PinAction(v:Flow,r:Room,key:String,close:()->Unit){
 val local=r.id in v.smart.pins[key].orEmpty()
 RowItem(Icons.Outlined.PushPin,if(local)"Открепить на телефоне" else "Закрепить на телефоне",
  "Только в этой папке · без перемещения"){
  v.togglePin(r,key);close()
 }
 val fav=v.folders.favorites()
 if(fav!=null&&!v.folders.managed(r.id)&&!v.sidebarUnavailable){
  val saved=r.id in fav.ids
  RowItem(if(saved)Icons.Outlined.Star else Icons.Outlined.StarOutline,
   if(saved)"Убрать из избранного" else "В избранное Mattermost","На всех устройствах"){
   v.askFavorite(r);close()
  }
 }
}
@Composable private fun BadgeOption(v:Flow,key:String,title:String){
 val state=v.smart
 val mode=state.badges[key]?:Badge.DEFAULT
 var expanded by remember(key){mutableStateOf(false)}
 val detail=if(mode!=Badge.DEFAULT)mode.title else "По умолчанию · "+state.mode(key,true,v.compactDefault).title.lowercase()
 RowItem(Icons.Outlined.Badge,title,detail){expanded=!expanded}
 if(expanded)Badge.entries.forEach{item->
  RowItem(if(item==mode)Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,item.title,color=if(item==mode)accent else fg){
   v.rules(state.withBadge(key,item));expanded=false
  }
 }
}
@Composable internal fun SmartManager(v:Flow){
 val tabs=v.folderOptions()
 val s=v.smart
 var menu by remember{mutableStateOf<String?>(null)}
 menu?.let{id->FolderSheet(v,id){menu=null}}
 Column(M.fillMaxSize()){
  Bar("Папки и счётчики",v::back)
  LazyColumn{
   item{Section("Порядок на устройстве")}
   itemsIndexed(tabs,key={_,t->t.first}){i,(id,title)->
    fun shift(delta:Int){
     val order=tabs.map{it.first}.toMutableList()
     java.util.Collections.swap(order,i,i+delta);v.rules(s.copy(order=order))
    }
    val shown=id !in s.hidden
    val large=androidx.compose.ui.platform.LocalDensity.current.fontScale>1.25f
    Column{
    if(large)Line(title,M.fillMaxWidth().clickable{menu=id}.padding(start=16.dp,top=10.dp,end=12.dp),color=if(shown)fg else sub,n=3)
    Row(M.fillMaxWidth().padding(horizontal=6.dp),verticalAlignment=Alignment.CenterVertically){
     if(id=="all")Box(M.size(48.dp),contentAlignment=Alignment.Center){Icon(Icons.Outlined.Inbox,null,tint=accent)}
     else Ico(if(shown)Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff,if(shown)"Скрыть" else "Показать",if(shown)accent else sub){
      v.rules(s.copy(hidden=if(shown)s.hidden+id else s.hidden-id))
     }
     if(large)Spacer(M.weight(1f))else Box(M.weight(1f).clickable{menu=id}.heightIn(min=48.dp),contentAlignment=Alignment.CenterStart){Line(title,color=if(shown)fg else sub,n=2)}
     if(i>0)Ico(Icons.Outlined.KeyboardArrowUp,"Выше"){shift(-1)}
     if(i<tabs.lastIndex)Ico(Icons.Outlined.KeyboardArrowDown,"Ниже"){shift(1)}
     Ico(Icons.Outlined.MoreVert,"Настроить"){menu=id}
    }
    }
   }
   item{
    RowItem(Icons.Outlined.CreateNewFolder,"Папки Mattermost","Создание, названия и порядок на сервере"){v.page="manageFolders"}
    HorizontalDivider(color=colors.outline)
    Section("Непрочитанные")
    SwitchLine(Icons.Outlined.Badge,"Счётчики папок","Показывать на вкладках",v.showBadges){v.badgeStyle(it,v.messageBadges)}
    if(v.showBadges){
     BadgeOption(v,"*","Стиль счётчиков")
     SwitchLine(Icons.Outlined.MarkEmailUnread,"Считать сообщения","Если отключить, считаются чаты",v.messageBadges){v.badgeStyle(true,it)}
     SwitchLine(Icons.Outlined.Inbox,"Перенести во «Все»","Учитывать чаты скрытых папок",s.carry){v.rules(s.copy(carry=it))}
    }
    BadgeOption(v,"rows","Счётчики в чатах")
    SwitchLine(Icons.Outlined.NotificationsOff,"Учитывать заглушенные","Иначе учитываются только упоминания",s.muted){v.rules(s.copy(muted=it))}
    Line("Красный — личные сообщения и упоминания. Синий — другая активность.",M.padding(16.dp),13,sub,n=4)
   }
  }
 }
}
@Composable internal fun FolderSheet(v:Flow,id:String,close:()->Unit){
 val f=v.folders.find{it.id==id}
 val title=v.folderOptions().find{it.first==id}?.second?:return
 val s=v.smart
 val rows=v.rowsFor(id,v.rooms)
 var prompt by remember{mutableStateOf("")}
 var label by remember{mutableStateOf(title)}
 var sorting by remember{mutableStateOf(false)}
 when(prompt){
  "rename"->AlertDialog(onDismissRequest={prompt=""},title={Text("Название папки")},text={Field(label,"Название"){label=it.take(64)}},
   confirmButton={TextButton({v.editFolder(f,label.trim());close()},enabled=label.isNotBlank()){Text("Сохранить")}},dismissButton={TextButton({prompt=""}){Text("Отмена")}})
  "remove"->Confirm("Удалить папку «"+title+"»?","Папка исчезнет из Mattermost. Переписки сохранятся.",{prompt=""}){v.editFolder(f,null);close()}
  "read"->Confirm("Прочитать всё?","Непрочитанные чаты в папке «"+title+"» будут отмечены в Mattermost.",{prompt=""}){v.readFolder(rows);close()}
 }
 ScrollingSheet(close,colors.surface){
  Line(title,M.padding(horizontal=18.dp,vertical=8.dp),18,bold=true,n=2)
  val stats=remember(v,id){derivedStateOf{v.tabData().firstOrNull{it.first.first==id}?.second?:folderStats(v.rowsFor(id,v.rooms),true,v.smart.muted)}}.value
  Line("Личные · "+stats.direct+"    Упоминания · "+stats.mentions+"    Другие · "+stats.ordinary,M.padding(start=18.dp,end=18.dp,bottom=10.dp),13,sub,n=4)
  HorizontalDivider(color=colors.outline)
  if(rows.any{it.unread>0})RowItem(Icons.Outlined.DoneAll,"Прочитать всё"){prompt="read"}
  if(v.showBadges)BadgeOption(v,id,"Счётчик")
  if(id!="jira"){
   val names=mapOf("recent" to "По активности","alpha" to "По названию","manual" to "Вручную")
   RowItem(Icons.Outlined.Sort,"Сортировка",names[v.sortMode(id)].orEmpty()){sorting=!sorting}
   if(sorting)for((key,name) in names)if(key!="manual"||f!=null){
    RowItem(if(key==v.sortMode(id))Icons.Outlined.CheckCircle else Icons.Outlined.RadioButtonUnchecked,name){v.sortFolder(id,key);close()}
   }
  }
  val rule=when(id){"dm","channels","groups","mention"->id;"all","muted","new"->"";else->"folder."+id}
  if(rule.isNotEmpty())RuleOption(v,rule,"Уведомления")
  if(v.page!="smart")RowItem(Icons.Outlined.SwapVert,"Изменить порядок"){close();v.page="smart"}
  if(id!="all")RowItem(Icons.Outlined.VisibilityOff,if(id in s.hidden)"Показать папку" else "Скрыть папку"){
   v.rules(s.copy(hidden=if(id in s.hidden)s.hidden-id else s.hidden+id));close()
  }
  if(f?.type=="custom"&&!v.savingFolder){
   RowItem(Icons.Outlined.Edit,"Переименовать"){prompt="rename"}
   RowItem(Icons.Outlined.DeleteOutline,"Удалить папку",color=colors.error){prompt="remove"}
  }
 }
}
