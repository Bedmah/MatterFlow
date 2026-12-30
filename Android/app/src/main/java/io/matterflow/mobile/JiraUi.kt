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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.foundation.text.selection.SelectionContainer

@Composable internal fun JiraBadge(v:Flow,id:String){
 if(v.hideJira)return
 val items=v.board.links[id]?:return
 var open by remember(id){mutableStateOf(false)}
 Box(M.offset((-5).dp,(-5).dp).size(28.dp).clip(CircleShape).background(colors.surface).clickable{open=true},contentAlignment=Alignment.Center){
  Icon(Icons.Outlined.Assignment,"Связанные заявки Jira",M.size(19.dp),tint=accent)
 }
 if(open)TicketSheet(v,items,id){open=false}
}
@Composable private fun TicketSheet(v:Flow,items:List<JSONObject>,id:String?,close:()->Unit){
 ScrollingSheet(close,colors.surface){
  Section("Активные заявки · "+items.size)
  for(ticket in items)IssueCard(v,ticket,id,close)
 }
}
@Composable internal fun IssueCard(v:Flow,ticket:JSONObject,id:String?=null,close:()->Unit={}){
 val ctx=LocalContext.current
 val f=ticket.o("fields");val key=ticket.s("key")
 val url=v.jiraHost+"/browse/"+key
 val role=if(id==null)"" else ticket.roles(v.board.effective).filterKeys{v.board.confirmed[it]==id}.values.flatten().distinct().joinToString(" и ")
 val status=f.o("status")
 val tint=when(status.o("statusCategory").s("key")){"done"->if(fg.luminance()<.5)Color(0xff137552)else Color(0xff74dbab);"indeterminate"->accent;else->sub}
 Column(M.padding(horizontal=12.dp,vertical=4.dp).fillMaxWidth().clip(round).background(colors.surfaceVariant).clickable{close();v.ticket(key)}.padding(horizontal=12.dp,vertical=6.dp)){
  Row(verticalAlignment=Alignment.CenterVertically){
   Icon(Icons.Outlined.Assignment,null,M.size(17.dp),tint=accent)
   Line(key,M.weight(1f).clickable{copy(ctx,key)}.padding(7.dp),14,accent,true)
   Ico(Icons.Outlined.Link,"Копировать ссылку"){copy(ctx,url)}
   Ico(Icons.Outlined.OpenInBrowser,"Открыть в браузере"){browse(ctx,url)}
  }
  Line(f.s("summary"),size=16,bold=true,n=3)
  FlowRow(horizontalArrangement=Arrangement.spacedBy(8.dp),modifier=M.padding(vertical=6.dp)){
   Line(status.s("name"),size=13,color=tint,bold=true)
   Line(f.o("priority").s("name"),size=13,color=if(f.o("priority").s("id") in setOf("1","2"))colors.error else sub)
   if(role.isNotEmpty())Line(role,size=13,color=accent)
   Line(f.s("updated").take(10),size=13,color=sub)
  }
 }
}
@Composable internal fun JiraFolder(v:Flow,hold:(Room)->Unit){
 val b=v.board
 val peers=remember(v.rooms){v.rooms.filter{it.kind=="D"}.associateBy{it.peer}}
 val pins=v.pinsFor("jira")
 fun rank(id:String)=pins.indexOf(peers[id]?.id).takeIf{it>=0}?:Int.MAX_VALUE
 var more by remember{mutableStateOf<List<JSONObject>?>(null)}
 LaunchedEffect(v.live){b.sync()}
 LazyColumn(M.fillMaxSize()){
  item{Row(M.padding(horizontal=10.dp).fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
   BoxWithConstraints(M.weight(1f)){
    val scale=androidx.compose.ui.platform.LocalDensity.current.fontScale
    if(maxWidth.value<54f+192f*scale){
     var expanded by remember{mutableStateOf(false)}
     Row(M.heightIn(min=48.dp).clickable{expanded=true},verticalAlignment=Alignment.CenterVertically){
      Line(if(b.byTicket)"По заявкам" else "По сотрудникам",M.weight(1f,false),14,accent,true,n=2)
      Icon(Icons.Outlined.ArrowDropDown,"Группировка",tint=accent)
     }
     DropdownMenu(expanded,{expanded=false}){
      for(group in listOf(true,false))DropdownMenuItem(
       text={Text(if(group)"По заявкам" else "По сотрудникам")},
       leadingIcon={if(group==b.byTicket)Icon(Icons.Outlined.Check,null)},
       onClick={expanded=false;b.filters(groups=group)})
     }
    }else Row(M.horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(5.dp)){
     Choice(b.byTicket,"По заявкам"){b.filters(groups=true)}
     Choice(!b.byTicket,"По сотрудникам"){b.filters(groups=false)}
    }
   }
   Ico(Icons.Outlined.Launch,"Мои заявки"){v.tickets()}
  }}
  if(v.jiraLoading)item{LinearProgressIndicator(M.fillMaxWidth())}
  if(b.successAt>0)item{Line("Обновлено · "+stamp(b.successAt,"dd.MM HH:mm"),M.padding(horizontal=14.dp,vertical=4.dp),12,sub)}
  if(b.message.isNotBlank())item{Text(b.message,M.padding(14.dp),color=sub)}
  if(b.links.isEmpty()&&!v.jiraLoading)item{Empty("Нет связанных сотрудников Mattermost")}
  fun LazyListScope.personRow(id:String,group:String){
   item(key=group+"."+id){
    val p=v.people[id]
    val room=peers[id]
    if(room!=null)RoomRow(v,room,{hold(room)},pinned=room.id in pins){v.open(room)}
    else if(p!=null)PersonRow(v,p,"Написать · @"+p.login){v.profile=p}
    if(group.isNotEmpty())b.issueGroups.firstOrNull{it.tickets.first().s("key")==group}?.let{g->
     val roles=g.tickets.map{t->t.roles(b.effective).filterKeys{b.confirmed[it]==id}.values.flatten().distinct().joinToString(" и ")}.distinct()
     if(roles.isNotEmpty())Line(if(roles.size==1)roles.first() else "Роли по заявкам",M.padding(start=68.dp,bottom=4.dp).clickable{more=g.tickets},12,sub)
    }
   }
  }
  if(b.byTicket)for(g in b.issueGroups.sortedBy{it.people.minOfOrNull(::rank)?:Int.MAX_VALUE}){
   val main=g.tickets.first()
   val key=main.s("key")
   val signature=g.people.joinToString(":")
   val folded=signature in b.collapsed
   item(key="issue:"+key){
    HorizontalDivider(color=colors.outline)
    Row(M.fillMaxWidth().padding(horizontal=14.dp),verticalAlignment=Alignment.CenterVertically){
     Line(key,M.weight(1f,false).combinedClickable(onClick={v.ticket(key)},onLongClick={more=g.tickets}).padding(vertical=10.dp),14,accent,true)
     if(g.tickets.size>1)Line("+"+(g.tickets.size-1),M.padding(start=6.dp).clip(CircleShape).background(colors.primaryContainer).clickable{more=g.tickets}.padding(horizontal=10.dp,vertical=6.dp),14,accent,true)
     Spacer(M.weight(.05f))
     Ico(if(folded)Icons.Outlined.ExpandMore else Icons.Outlined.ExpandLess,"Свернуть или развернуть"){
      b.collapsed=if(folded)b.collapsed-signature else b.collapsed+signature
     }
    }
   }
   if(!folded)for(id in g.people.sortedBy(::rank))personRow(id,key)
  }else for(id in b.links.keys.sortedWith(compareBy<String>{rank(it)}.thenByDescending{peers[it]?.time?:0L}))personRow(id,"")
 }
 more?.let{TicketSheet(v,it,null){more=null}}
}
@Composable private fun Connections(v:Flow){
 val b=v.board
 if(!b.ready){LinearProgressIndicator(M.fillMaxWidth());return}
 var url by remember{mutableStateOf(v.jiraHost)}
 var token by remember{mutableStateOf("")}
 var ex by remember{mutableStateOf(v.express)}
 var choice by remember{mutableStateOf(b.options)}
 var find by remember{mutableStateOf("")}
 val valid=runCatching{choice.mappings()}.isSuccess
 Column(M.verticalScroll(rememberScrollState()).padding(16.dp),verticalArrangement=Arrangement.spacedBy(10.dp)){
  Line("Jira Data Center",bold=true)
  Text("Доступ только для чтения. Адрес и токен сохраняются зашифрованными.",color=sub,fontSize=14.sp)
  Field(url,"Сервер HTTPS"){url=it;b.invalidate()}
  Field(token,if(v.jiraHost.isNotBlank()&&url==v.jiraHost)"Оставить текущий токен" else "Персональный токен Jira",true){token=it;b.invalidate()}
  if(url.isNotBlank()){
   TextButton({b.check(url,token)},enabled=!b.checking&&!Lab.testing){Text(if(b.checking)"Проверяем…" else "Проверить и получить поля")}
   if(b.verified.isNotEmpty())Text(b.verified,color=accent)
   SwitchLine(Icons.Outlined.FolderShared,"Папка и значки Jira","При совпадении логинов. Логины участников заявок будут проверены на текущем сервере Mattermost.",choice.linkPeople){choice=choice.copy(linkPeople=it)}
   if(choice.linkPeople){
    SwitchLine(Icons.Outlined.Person,"Автор заявки","Reporter",choice.reporter){choice=choice.copy(reporter=it)}
    SwitchLine(Icons.Outlined.People,"Сотрудники","Поле User",choice.users){choice=choice.copy(users=it)}
    if(choice.users){
     Field(choice.fields,"Поле User · customfield_…"){choice=choice.copy(fields=it.take(512))}
     Text(if(valid)"Пусто — автоматический выбор. Для разных проектов укажите, например, ABC=12345, DEF=67890." else "Ожидается числовой ID или customfield_12345.",color=if(valid)sub else colors.error,fontSize=13.sp)
     if(b.available.isNotEmpty()){
      Field(find,"Поиск по названию или ID"){find=it}
      b.available.filter{it.name.contains(find,true)||it.id.contains(find,true)}.take(6).forEach{field->
       RowItem(Icons.Outlined.PersonSearch,field.name,field.id+if(field.multi)" · несколько" else " · один"){choice=choice.copy(fields=field.id)}
      }
     }
    }
   }
  }
  HorizontalDivider(color=colors.outline)
  Line("eXpress",bold=true)
  OutlinedTextField(ex,{ex=it},M.fillMaxWidth(),label={Text("Адреса веб-клиентов HTTPS")},minLines=2,maxLines=5,shape=round)
  Text("До 8 адресов, каждый с новой строки. Вход через браузер телефона. Для одного сайта используется его текущая сессия.",color=sub,fontSize=13.sp)
  Primary("Сохранить",!v.busyAction&&valid&&!Lab.testing){runCatching{v.integrations(url,token,ex,choice)}.onFailure{v.error="Проверьте адреса и токен Jira"}}
 }
}
private fun filterKey(label:String)=java.security.MessageDigest.getInstance("SHA-256").digest(label.toByteArray()).joinToString(""){"%02x".format(it)}
@Composable private fun MyIssues(v:Flow){
 val b=v.board
 val list=v.issues
 val labels=remember(list){list.map{it.o("fields").o("status").s("name")}.distinct().sorted().associateWith(::filterKey)}
 val active=remember(list){list.count{!it.done()}}
 val shown=remember(list,b.bucket,b.statuses,b.query){list.filter{row->
  val f=row.o("fields")
  (b.bucket==0||row.done()==(b.bucket==2))&&(b.statuses.isEmpty()||labels[f.o("status").s("name")] in b.statuses)&&
  (row.s("key")+" "+f.s("summary")).contains(b.query.trim(),true)
 }}
 Column{
  SearchBox(b.query,"Номер или название"){b.query=it}
  LazyRow(contentPadding=PaddingValues(horizontal=12.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
   itemsIndexed(listOf("Все · "+list.size,"Активные · "+active,"Закрытые · "+(list.size-active))){i,title->Choice(b.bucket==i,title){b.filters(i)}}
  }
  LazyRow(contentPadding=PaddingValues(horizontal=12.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
   item{Choice(b.statuses.isEmpty(),"Все статусы"){b.filters(labels=emptySet())}}
   items(labels.keys.toList()){name->
    val key=labels.getValue(name)
    Choice(key in b.statuses,name){b.filters(labels=if(key in b.statuses)b.statuses-key else b.statuses+key)}
   }
   if((b.statuses-labels.values.toSet()).isNotEmpty())item{Choice(true,"Сбросить недоступные"){b.filters(labels=b.statuses.intersect(labels.values.toSet()))}}
  }
  if(v.jiraLoading)LinearProgressIndicator(M.fillMaxWidth())
  LazyColumn{
   if(b.successAt>0)item{Line("Обновлено · "+stamp(b.successAt,"dd.MM HH:mm"),M.padding(horizontal=14.dp,vertical=4.dp),12,sub)}
   if(b.message.isNotEmpty())item{Text(b.message,M.padding(14.dp),color=sub)}
   item{Section("Найдено · "+shown.size)}
   items(shown,key={it.s("key")}){IssueCard(v,it)}
   if(shown.isEmpty()&&!v.jiraLoading)item{Empty("Нет заявок по этим условиям")}
  }
 }
}
private val wikiMention=Regex("""\[~([a-zA-Z0-9._-]+)]""")
private val wikiLink=Regex("""\[([^|\]\n]{1,250})\|(https?://[^\s\]]+)]""")
private val wikiAttachment=Regex("""\[\^([^]\n]+)]""")
private val wikiMono=Regex("""\{\{([^}]+)\}\}""")
private val wikiBold=Regex("""(?<!\*)\*([^*\n]+)\*(?!\*)""")
private val wikiHeader=Regex("""^h[1-6]\. """)
private val wikiBullet=Regex("""^\* """)
internal fun wikiLine(line:String):String{
 if(line.length>4096)return line
 val input=line.replace(wikiBullet,"- ").replace(wikiHeader,"## ")
 fun markup(text:String)=text.replace(wikiMention,"@$1").replace(wikiLink,"[$1]($2)")
  .replace(wikiAttachment,"📎 $1").replace(wikiBold,"**$1**").replace("||"," | ")
 return buildString{
  var offset=0
  for(part in wikiMono.findAll(input)){
   append(markup(input.substring(offset,part.range.first)))
   append(96.toChar());append(part.groupValues[1]);append(96.toChar())
   offset=part.range.last+1
  }
  append(markup(input.substring(offset)))
 }
}
@Composable private fun Wiki(v:Flow,raw:String){
 val ctx=LocalContext.current
 val url=v.jiraHost
 val body=remember(raw,url){buildAnnotatedString{
  var code=false;var quote=false
  for(line in raw.take(48000).lineSequence()){
   if(line.startsWith("{code")||line.startsWith("{noformat}")){code=!code;continue}
   if(line.trim()=="{quote}"){quote=!quote;continue}
   if(code){
    withStyle(SpanStyle(fontFamily=androidx.compose.ui.text.font.FontFamily.Monospace,background=Color.Gray.copy(.15f))){append(line+"\n")}
    continue
   }
   if(quote)append("│ ")
   val text=wikiLine(line)
   val tokens=Regex("""\[([^]\n]{1,250})]\((https?://[^\s)]+)\)|https?://[^\s<>]+|\b[A-Z][A-Z0-9_]*-\d+\b|\*\*([^*\n]+)\*\*|@[\w.-]+|_([^_\n]+)_|\x60([^\x60]+)\x60""")
   var start=0
   for(m in tokens.findAll(text)){
    append(text.substring(start,m.range.first))
    val g=m.groupValues
    when{
     g[3].isNotEmpty()->withStyle(SpanStyle(fontWeight=FontWeight.Bold)){append(g[3])}
     g[4].isNotEmpty()->withStyle(SpanStyle(fontStyle=androidx.compose.ui.text.font.FontStyle.Italic)){append(g[4])}
     g[5].isNotEmpty()->withStyle(SpanStyle(fontFamily=androidx.compose.ui.text.font.FontFamily.Monospace)){append(g[5])}
     m.value.startsWith('@')->withStyle(SpanStyle(fontWeight=FontWeight.Medium)){append(m.value)}
     else->{
      val key=m.value
      val target=g[2].ifBlank{key}
      withLink(LinkAnnotation.Clickable(target,TextLinkStyles(SpanStyle(textDecoration=TextDecoration.Underline))){if(issuePattern.matches(key))v.ticket(key)else browse(ctx,target)}){append(g[1].ifBlank{key})}
     }
    }
    start=m.range.last+1
   }
   append(text.substring(start)+"\n")
  }
 }}
 SelectionContainer{Text(body,color=fg)}
 if(raw.length>48000)Text("Длинный текст сокращён. Полная версия доступна в Jira.",color=sub)
}
@Composable private fun JiraPerson(v:Flow,person:JSONObject,role:String){
 val title=person.s("displayName")
 if(title.isEmpty())return
 val id=v.board.confirmed[person.s("name").lowercase()]
 val user=id?.let{v.people[it]}
 Row(M.fillMaxWidth().clickable(enabled=user!=null){v.profile=user}.padding(vertical=6.dp),verticalAlignment=Alignment.CenterVertically){
  if(user!=null)Avatar(v,user.id,user.name,34)else Icon(Icons.Outlined.Person,null,tint=sub)
  Column(M.padding(start=8.dp).weight(1f)){
   Line(user?.name?:title,bold=true,n=2)
   Line(role,size=12,color=sub)
  }
  if(user!=null&&!user.inactive&&!user.bot)Ico(Icons.Outlined.ChatBubbleOutline,"Написать"){v.direct(user)}
 }
}
@Composable private fun Ticket(v:Flow){
 val b=v.board;val ctx=LocalContext.current
 val ticket=v.issue
 val key=b.selectedKey
 var pick by rememberSaveable(key,v.jira){mutableStateOf<String?>(null)}
 val j=v.jira?:return
 val destination=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")){uri->
  val file=ticket?.o("fields")?.a("attachment")?.rows()?.firstOrNull{it.s("id")==pick&&safeJiraFile(v.jiraHost,it)!=null};pick=null
  if(file==null&&uri!=null)v.error="Вложение недоступно"
  if(file!=null&&uri!=null&&j===v.jira)v.runTask{
   v.saveAttachment{(ctx.contentResolver.openOutputStream(uri)?:throw java.io.IOException()).use{j.jiraDownload(file,it)}}
   v.error="Вложение сохранено"
  }
 }
 LazyColumn(M.fillMaxSize(),contentPadding=PaddingValues(16.dp),verticalArrangement=Arrangement.spacedBy(10.dp)){
  item{Row(verticalAlignment=Alignment.CenterVertically){
   Line(key,M.weight(1f).clickable{copy(ctx,key)},16,accent,true)
   TextButton({browse(ctx,v.jiraHost+"/browse/"+key)}){Text("Открыть в Jira")}
  }}
  if(b.detailError.isNotEmpty())item{Text(b.detailError,color=colors.error)}
  if(ticket==null){if(b.detailError.isEmpty())item{LinearProgressIndicator(M.fillMaxWidth())};return@LazyColumn}
  val f=ticket.o("fields")
  item{
   Text(f.s("summary"),fontSize=20.sp,fontWeight=FontWeight.Bold,color=fg)
   Line(f.o("status").s("name")+" · "+f.o("priority").s("name"),color=accent)
   Line("Создана "+f.s("created").take(10)+" · Изменена "+f.s("updated").take(10),size=13,color=sub,n=2)
   JiraPerson(v,f.o("reporter"),"Автор")
   val field=b.effective.fieldFor(key,f)
   if(field==null&&b.effective.populated(f).size>1)Line("Несколько полей User. Уточните ID в настройках Jira.",size=13,color=sub,n=3)
   if(field!=null){
    f.optJSONObject(field)?.let{JiraPerson(v,it,"User")}
    f.a(field).rows().forEach{JiraPerson(v,it,"User")}
   }
  }
  if(f.s("description").isNotBlank())item{Wiki(v,f.s("description"))}
  val photos=f.a("attachment").rows().filter{it.s("mimeType").lowercase() in jiraFormats&&safeJiraFile(v.jiraHost,it)!=null}
  if(photos.isNotEmpty())item{JiraPhotos(v,j,photos){photo->pick=photo.s("id");destination.launch(photo.s("filename"))}}
  items(f.a("attachment").rows()){file->
   val name=file.s("filename")
   if(safeJiraFile(v.jiraHost,file)!=null)RowItem(Icons.Outlined.FileDownload,name,bytes(file.optLong("size"))){pick=file.s("id");destination.launch(name)}
   else Text(name+" · доступно в Jira",color=sub)
  }
  val comments=f.o("comment")
  val rows=comments.a("comments").rows()
  item{Section("Комментарии · "+rows.size);if(comments.optInt("total")>rows.size)Text("Загружена часть комментариев",color=sub)}
  items(rows){c->
   HorizontalDivider(color=colors.outline)
   JiraPerson(v,c.o("author"),c.s("created").take(16).replace('T',' '))
   Wiki(v,c.s("body"))
  }
 }
}
@Composable fun Services(v:Flow,section:String){
 Column{
  Bar(when(section){"connections"->"Подключения";"jira"->"Мои заявки";else->"Заявка"},v::back){
   if(section=="jira")Ico(Icons.Outlined.Refresh,"Обновить"){v.board.sync(true)}
  }
  when(section){"connections"->Connections(v);"jira"->MyIssues(v);else->Ticket(v)}
 }
}