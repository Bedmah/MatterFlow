package io.matterflow.mobile

import android.app.*
import android.content.*
import android.net.Uri
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import okhttp3.*
import org.json.*
import java.io.*
import java.util.UUID

data class Draft(val text:String="",val files:List<Pick> = emptyList(),val reply:Post?=null,val edit:String="")
data class Topic(val root:Post,val unread:Int,val replies:Int)
data class ChatState(val room:Room,val root:String="",val focus:String=""){
 // A short-lived anchor belongs to this exact screen, never to a different account.
 var anchor:String?=null
 var offset=0
 var hasNewer=false
 var hasOlder=false
}
data class Found(val users:List<Person> = emptyList(),val posts:List<Post> = emptyList(),val channels:List<Room> = emptyList())
fun merge(old:List<Post>, fresh:List<Post>)=(fresh+old).distinctBy{it.id}.sortedByDescending{it.time}
fun preview(p:Post,people:Map<String,Person> = emptyMap())=when{
 p.deleted->"Сообщение удалено"
 p.event!=null->p.eventLabel(people).take(180).replace('\n',' ')
 p.text.isNotBlank()->p.text.replace('\n',' ').take(180)
 p.files.firstOrNull()?.image==true->"Фото"
 else->p.files.firstOrNull()?.name.orEmpty()
}
fun shouldNotify(room:Room,p:Post,me:String,mention:Boolean,presence:String?,visible:Boolean):Boolean{
 if(p.ch!=room.id||visible||p.deleted||p.uid==me||room.muted||room.push=="none"||presence==null||presence=="dnd")return false
 return mention||room.push=="all"||room.kind=="D"||room.kind=="G"
}
// Closing even an idle TLS socket can write close_notify. Run outside the
// session job so switching accounts cannot cancel cleanup of the previous one.
internal fun CoroutineScope.releaseTransport(socket:WebSocket?,vararg clients:Closeable?)=launch(Dispatchers.IO){
 try{socket?.cancel()}catch(_:Exception){}
 for(client in clients)try{client?.close()}catch(_:Exception){}
}

class Flow(val app:Application) {
 private val processScope=CoroutineScope(SupervisorJob()+Dispatchers.Main.immediate)
 private val config=app.getSharedPreferences("options",0)
 val appUpdates=AppUpdates(config,processScope)
 val store=SafeStore(app)
 private var tone by mutableIntStateOf(config.getInt("tone",0).coerceIn(0,tones.lastIndex))
 private var graphiteTone by mutableIntStateOf(config.getInt("graphiteTone",SKY).coerceIn(0,tones.lastIndex))
 var dark by mutableIntStateOf(restoredTheme(config.getInt("theme",0),tone,!config.contains("graphiteTone")))
 val selectedTone get()=if(dark==GRAPHITE)graphiteTone else tone
 fun chooseTone(i:Int){if(dark==GRAPHITE)graphiteTone=i else tone=i;prefs()}
 val hasLocalArt=app.assets.list("")?.contains("yadro.a8")==true
 var pattern by mutableIntStateOf(config.getInt("wall",0))
 val hasPattern get()=pattern in 0..5||pattern==7&&hasLocalArt
 private val wallStyles=mutableStateMapOf<String,WallStyle>()
 private fun wallKey(light:Boolean)="pattern."+pattern+if(light)".day" else ".night"
 fun wallStyle(light:Boolean):WallStyle{
  val key=wallKey(light)
  return wallStyles[key]?:wallLimits(config.getInt(key+".opacity",defaultOpacity(light)),config.getInt(key+".scale",100))
 }
 fun setWallStyle(light:Boolean,style:WallStyle){
  val key=wallKey(light)
  wallStyles[key]=style
  config.edit().putInt(key+".opacity",style.opacity).putInt(key+".scale",style.scale).apply()
 }
 internal val spelling=Spelling{app.assets.open("spell/"+it)}
 var checkWords by mutableStateOf(config.getBoolean("spell",true))
  private set
 fun enableSpelling(on:Boolean){checkWords=on;config.edit().putBoolean("spell",on).apply()}
 var motion by mutableStateOf(config.getBoolean("motion",true))
 var alerts by mutableStateOf(config.getBoolean("alerts",false))
 var noticeMode by mutableStateOf(NoticeMode.restore(config.getString("noticeMode",null)))
  private set
 var limitedPreview by mutableStateOf(false)
  private set
 private val effectiveMode get()=if(limitedPreview)NoticeMode.HIDDEN else noticeMode
 fun configureNotices(mode:NoticeMode){
  if(noticeMode==mode)return
  noticeMode=mode
  config.edit().putString("noticeMode",mode.name).apply()
  clearNotices()
 }
 var textSize by mutableIntStateOf(config.getInt("size",16))
 fun prefs(){config.edit().putInt("tone",tone).putInt("graphiteTone",graphiteTone).putInt("theme",dark).putInt("wall",pattern).putBoolean("motion",motion).putBoolean("alerts",alerts).putInt("size",textSize).apply()}
 var loading by mutableStateOf(true)
 var error by mutableStateOf("")
 var sessions by mutableStateOf(listOf<Session>())
 var account by mutableStateOf<Session?>(null)
 var api by mutableStateOf<Api?>(null)
 var teams by mutableStateOf(listOf<Team>())
 val team get()=account?.team.orEmpty()
 val me get()=account?.user?.id.orEmpty()
 var allowActivity by mutableStateOf(false)
 fun statusLabel(id:String)=activityLabel(presence[id],if(allowActivity&&people[id]?.showActivity==true)lastActive[id]?:0 else 0)
 var allowMood by mutableStateOf(false)
 var flatDM by mutableStateOf(false)
  private set
 fun flat(r:Room)=inlineEnabled(flatDM,r.kind)
 private fun inCurrent(ch:String,root:String)=chat?.let{it.room.id==ch&&(it.root==root||flat(it.room))}==true
 fun setInline(value:Boolean){
  val s=account?:return
  if(flatDM==value)return
  flatDM=value
  config.edit().putBoolean(s.scope+"inline",value).apply()
  history.evictAll()
  rooms.filter{it.kind=="D"}.forEach{latest.remove(it.id)}
  chat?.takeIf{it.room.kind=="D"}?.let{open(it.room)}
  topics=topics.filterNot{t->rooms.any{it.id==t.root.ch&&flat(it)}}
  refresh()
 }
 val lastActive=mutableStateMapOf<String,Long>()
 private val checked=mutableMapOf<String,Long>()
 private val visibleIds=mutableMapOf<String,Int>()
 fun observe(id:String):()->Unit{
  if(id.isBlank())return {}
  val epoch=generation
  visibleIds[id]=(visibleIds[id]?:0)+1
  watch(id)
  return {if(epoch==generation){
   val count=visibleIds[id]?:0
   if(count<=1)visibleIds.remove(id) else visibleIds[id]=count-1
  }}
 }
 private val wanted=linkedSetOf<String>()
 private var statusJob:Job?=null
 private val versions=mutableMapOf<String,Long>()
 fun watch(id:String,force:Boolean=false){
  val a=api?:return
  if(id.isBlank()||!started)return
  if(!force&&android.os.SystemClock.elapsedRealtime()-(checked[id]?:-100000L)<60000L)return
  wanted.add(id)
  if(statusJob?.isActive==true)return
  statusJob=runTask(true){
   while(wanted.isNotEmpty()&&started){
    delay(120)
    if(!started)break
    val batch=wanted.take(100)
    wanted.removeAll(batch.toSet())
    val snapshot=batch.associateWith{versions[it]}
    batch.forEach{checked[it]=android.os.SystemClock.elapsedRealtime()}
    try{
     val data=io{JSONArray(a.raw("users/status/ids","POST",JSONArray(batch))).rows()}
     data.forEach{row->
      val uid=row.s("user_id")
      if(uid in snapshot&&snapshot[uid]==versions[uid])updatePresence(row)
     }
    }catch(e:CancellationException){throw e}catch(_:IOException){batch.forEach{checked.remove(it)}}
   }
  }
 }
 private fun updatePresence(row:JSONObject){
  val id=row.s("user_id");val state=row.s("status")
  if(id.isEmpty()||state !in listOf("online","away","dnd","offline","ooo"))return
  versions[id]=(versions[id]?:0L)+1
  presence[id]=state
  if(allowActivity&&state!="online"&&row.optLong("last_activity_at")>0L&&people[id]?.showActivity!=false)lastActive[id]=row.optLong("last_activity_at")
  else lastActive.remove(id)
 }
 fun changeStatus(state:String)=runTask{
  val a=api!!;val id=me
  val res=io{a.raw("users/"+id.seg()+"/status","PUT",obj("user_id" to id,"status" to state))}
  if(res.isNotBlank())updatePresence(JSONObject(res))
  watch(id,true)
 }
 fun changeMood(value:Mood?)=runTask{
  val a=api!!;val id=me;val path="users/"+id.seg()+"/status/custom"
  io{
   if(value==null)a.raw(path,"DELETE")
   else {
    val data=obj("emoji" to value.icon,"text" to value.title,"duration" to "")
    if(value.end>0)data.put("duration","date_and_time").put("expires_at",java.time.Instant.ofEpochMilli(value.end).toString())
    a.raw(path,"PUT",data)
   }
  }
  people[id]?.let{people[id]=it.copy(mood=value)}
 }
 var standard by mutableStateOf(Glyphs())
 var custom by mutableStateOf<Map<String,String>>(emptyMap())
 var iconsLoading by mutableStateOf(false)
 var iconsFailed by mutableStateOf(false)
 private var iconJob:Job?=null
 val glyphCache=object:LruCache<String,ByteArray>(4096){override fun sizeOf(k:String,v:ByteArray)=v.size/1024+1}
 private val icons=kotlinx.coroutines.sync.Semaphore(4)
 private val lookupNames=mutableSetOf<String>()
 private val missed=LruCache<String,Long>(300)
 fun findIcon(name:String){
  val a=api?:return
  val now=System.currentTimeMillis()
  if(name.length !in 1..64||!iconName.matches(name)||name in custom||name in standard.table||
     !iconsFailed||name in lookupNames||lookupNames.size>=8||now<(missed.get(name)?:0L))return
  lookupNames.add(name);missed.put(name,now+300000)
  runTask(true){
   try{
    icons.acquire()
    try{
     val row=io{a.get("emoji/name/"+name.seg())}
     if(row.s("name")==name&&row.optLong("delete_at")==0L)custom=custom+(name to row.s("id").seg())
    }finally{icons.release()}
   }finally{if(api===a)lookupNames.remove(name)}
  }
 }
 private val failedIcons=LruCache<String,Long>(200)
 suspend fun glyph(a:Api,id:String):ByteArray?{
  icons.acquire()
  try{
   if(a!==api||System.currentTimeMillis()<(failedIcons.get(id)?:0L))return null
   glyphCache.get(id)?.let{return it}
   val bytes=io{a.picture("emoji/"+id.seg()+"/image",1024*1024)}
   if(a===api)glyphCache.put(id,bytes)
   return bytes
  }catch(e:CancellationException){throw e}catch(_:Exception){if(a===api)failedIcons.put(id,System.currentTimeMillis()+60000);return null}
  finally{icons.release()}
 }
 fun loadIcons(){
  val a=api?:return
  if(iconJob?.isActive==true)return
  iconJob=runTask(true){
   iconsLoading=true;iconsFailed=false
   val result=linkedMapOf<String,String>()
   try{
    var page=0
    while(true){
     val rows=io{a.array("emoji?page="+page+"&per_page=200&sort=name")}
     val before=result.size
     rows.forEach{e->if(e.optLong("delete_at")==0L&&e.s("name").matches(iconName)&&e.s("id").matches(iconName))result[e.s("name")]=e.s("id")}
     if(page==0&&custom.isEmpty())custom=result.toMap()
     if(rows.size<200)break
     if(before==result.size||++page>=250)throw Limit()
    }
    custom=result
   }catch(e:CancellationException){throw e}catch(_:Exception){iconsFailed=true}
   finally{if(api===a)iconsLoading=false}
  }
 }
 val people=mutableStateMapOf<String,Person>()
 val presence=mutableStateMapOf<String,String>()
 val latest=mutableStateMapOf<String,Post>()
 val unavailable=mutableMapOf<String,Long>()
 val images=object:LruCache<String,android.graphics.Bitmap>(16384){override fun sizeOf(k:String,v:android.graphics.Bitmap)=v.byteCount/1024+1}
 var rooms by mutableStateOf(listOf<Room>())
 var folders by mutableStateOf(listOf<Folder>())
 var sidebarUnavailable by mutableStateOf(false)
  private set
 private fun updateFolders(result:List<Folder>?){
  sidebarUnavailable=result==null
  if(result!=null)folders=result
 }
 var savingFolder by mutableStateOf(false)
  private set
 private var folderVersion=0L
 private val localSort=mutableStateMapOf<String,String>()
 private fun sortKey(id:String)=account!!.scope+"sort."+team+"."+id
 fun sortMode(id:String)=folders.find{it.id==id}?.mode?:localSort[id]?:account?.let{config.getString(sortKey(id),"recent")}?:"recent"
 fun sortFolder(id:String,mode:String){
  if(savingFolder||account==null)return
  val f=folders.find{it.id==id}
  if(f!=null){if(f.editable&&mode!=f.mode)changeSidebar(SidebarEdit.Sort(f,mode));return}
  if(id in listOf("all","new","dm","channels")&&mode in listOf("alpha","recent")){
   config.edit().putString(sortKey(id),mode).apply()
   localSort[id]=mode
  }
 }
 var chat by mutableStateOf<ChatState?>(null)
 val stack=mutableStateListOf<ChatState>()
 var page by mutableStateOf("home")
 var tab by mutableIntStateOf(0)
 var folder by mutableStateOf("all")
 var posts by mutableStateOf(listOf<Post>())
 var topics by mutableStateOf(listOf<Topic>())
 var results by mutableStateOf(Found())
 var members by mutableStateOf(listOf<Person>())
 var admins by mutableStateOf(setOf<String>())
 var memberCount by mutableIntStateOf(-1)
 var moreMembers by mutableStateOf(false)
 var profile by mutableStateOf<Person?>(null)
 var picture by mutableStateOf<Pair<String,String>?>(null)
 var pins by mutableStateOf(listOf<Post>())
 var saved by mutableStateOf(setOf<String>())
 var forward by mutableStateOf<Post?>(null)
 private val typists=TypingRoster()
 private val outboundTyping=TypingThrottle()
 private var allowTyping=true
 var typingUsers by mutableStateOf(emptyList<String>())
  private set
 private fun resetTyping(){
  typingTimer?.cancel();typingTimer=null
  typists.clear();typingUsers=emptyList()
  outboundTyping.reset()
 }
 private fun updateTyping(){
  typingTimer?.cancel()
  val now=android.os.SystemClock.elapsedRealtime()
  typingUsers=typists.participants(now)
  val wait=typists.nextDelay(now)
  typingTimer=if(wait==null)null else scope.launch{delay(wait);updateTyping()}
 }
 var busyAction by mutableStateOf(false)
 var folderEditor by mutableStateOf<Room?>(null)
 var progress by mutableIntStateOf(-1)
 var live by mutableStateOf(false)
 var listBusy by mutableStateOf(false)
 var feedBusy by mutableStateOf(false)
 var more by mutableStateOf(false)
 var newer by mutableStateOf(false)
 var searching by mutableStateOf(false)
 var jump by mutableStateOf("")
 var divider by mutableStateOf("")
 var sending by mutableStateOf(false)
 var maxFile=100L*1024*1024
 var maxFiles=10
 private val draftMap=mutableStateMapOf<String,Draft>()
 val key get()=chat?.let{it.room.id+"."+it.root}.orEmpty()
 val draft get()=draftMap[key]?:Draft()
 private var writeJob:Job?=null
 private val tombstones=mutableSetOf<String>()
 private val history=object:LruCache<String,List<Post>>(10){}
 private var generation=0L
 private var navId=0L
 private var ws:WebSocket?=null
 private var reconnect:Job?=null
 private var sessionJob=SupervisorJob()
 private val scope get()=CoroutineScope(processScope.coroutineContext+sessionJob)
 private var updates:Job?=null
 private var feed:Job?=null
 private var lookup:Job?=null
 private var typingTimer:Job?=null
 private var started by mutableStateOf(false)
 private val receipts=ReadProgress()
 private var pluginMissing=false
 private val probeLock=kotlinx.coroutines.sync.Mutex()
 private var nextProbe=0L
 private val denied=mutableSetOf<Direct>()
 val canProbe get()=started&&page=="chat"&&profile==null&&picture==null&&forward==null
 fun receipt(p:Post,r:Room?=chat?.room):Receipt{
  val dm=r?.let{Direct.of(it,me)}?:return Receipt.Sent
  return receipts.status(dm,p)
 }
 suspend fun watchRead(state:ChatState,dm:Direct){
  val a=api?:return
  val visit=navId
  fun active()=a===api&&visit==navId&&canProbe&&state===chat&&state.root.isEmpty()&&
   Direct.of(rooms.find{it.id==dm.channel}?:state.room,me)==dm
  fun now()=android.os.SystemClock.elapsedRealtime()
  var checkPlugin=true
  var round=0
  while(active()){
   delay(when(round++){0->420L;1->5000L;2->12000L;3->25000L;else->60000L})
   if(!active()||dm in denied&&pluginMissing)return
   probeLock.lock()
   try{
    if(nextProbe>now())delay(nextProbe-now())
    if(!active())return
    val batch=dm.roots(posts.filter{it.uid==dm.me&&it.root.isEmpty()&&receipts.status(dm,it)==Receipt.Sent})
    if(batch.isEmpty())return
    nextProbe=now()+2500
    var edge:Boundary?=null
    if(dm !in denied){
     try{
      val path="channels/"+dm.channel.seg()
      val snapshot=io{a.progressSnapshot(path)}
      if(!active()||!dm.matches(snapshot))return
      val member=io{a.progressSnapshot(path+"/members/"+dm.peer.seg())}
      if(!active())return
      edge=dm.resolve(snapshot,member)
      if(edge!=null)receipts.apply(dm,batch,edge)
     }catch(e:Remote){
      if(!active())return
      when(e.status){
       403,404->denied.add(dm)
       429->{nextProbe=now()+60000;return}
       else->return
      }
     }
    }
    // Optional read-only provider, same origin. Never report a view on behalf of the user.
    if(!pluginMissing&&(checkPlugin||edge==null)&&(edge==null||batch.values.any{edge.at(it)==Receipt.Sent})){
     checkPlugin=false
     try{
      val plugin=io{a.dmBoundary(dm)}
      if(!active())return
      if(plugin!=null)receipts.apply(dm,batch,plugin)
     }catch(e:Remote){
      if(!active())return
      if(e.status in setOf(401,403,404,405,501))pluginMissing=true
      if(e.status==429){nextProbe=now()+60000;return}
     }catch(e:CancellationException){throw e}catch(_:Exception){if(edge==null)return}
    }
    if(edge==null&&pluginMissing)return
   }catch(e:CancellationException){throw e}catch(_:Exception){round=maxOf(round,3)}
   finally{probeLock.unlock()}
  }
 }
 var connectionHidden by mutableStateOf(app.connectionHidden())
  private set
 var background by mutableStateOf(false)
  private set
 var allowed by mutableStateOf(app.canNotify())
  private set
 var offerAlerts by mutableStateOf(!config.contains("offered")&&!alerts)
 fun dismissAlerts(){offerAlerts=false;config.edit().putBoolean("offered",true).apply()}
 private var starting=false
 private fun service()=Intent(app,ConnectionService::class.java)
 fun alerts(enable:Boolean){
  dismissAlerts();alerts=enable;prefs()
  if(!enable){
   config.edit().remove("noticeCheckpoint").apply()
   gap=null;syncing?.cancel();recoveryJob?.cancel();clearNotices()
  }
  checkPermission()
 }
 fun checkPermission(){
  val wasAllowed=allowed
  allowed=app.canNotify()
  if(wasAllowed&&!allowed)clearNotices()
  connectionHidden=app.connectionHidden()
  if(!alerts||!allowed||account==null){
   if(background||starting)app.stopService(service())
   starting=false
  }else if(started&&!background&&!starting){
   starting=true
   runCatching{app.startForegroundService(service())}.onFailure{serviceFailed()}
  }
 }
 fun serviceFailed(){starting=false;error="Не удалось включить фоновую связь. Проверьте ограничения Android."}
 fun serviceAttached(connected:Boolean){
  starting=false;background=connected
  if(connected){connect();if(!started)checkpoint()}else if(!started)disconnect()
 }
 private fun disconnect(){
  watchdog?.cancel();resetTyping();reconnect?.cancel()
  val previous=ws
  ws=null;live=false
  if(previous!=null)processScope.releaseTransport(previous)
 }
 fun networkRestored(){
  if(!background)return
  rememberGap();disconnect();retry=2;connect()
 }
 // Only for Android restarting a sticky service. An ordinary login must not replay old chats.
 private var stickyRestart=false
 private var checkpointJob:Job?=null
 fun resumeService(){
  stickyRestart=true
  if(rooms.isNotEmpty())recoverSticky()
 }
 private fun checkpoint(){
  if(!alerts||!allowed||account==null||gap!=null||!live)return
  config.edit().putString("noticeOwner",nonce).putLong("noticeCheckpoint",System.currentTimeMillis()).apply()
 }
 private fun recoverSticky(){
  if(!stickyRestart||rooms.isEmpty())return
  stickyRestart=false
  if(!alerts||!allowed||nonce.isBlank()||config.getString("noticeOwner","")!=nonce)return
  val last=config.getLong("noticeCheckpoint",0)
  val now=System.currentTimeMillis()
  if(last<=0L||last>=now)return
  val since=maxOf(last,now-15*60_000L)
  gap=rooms.associate{it.id to it.copy(time=since,mentions=0)}
  if(live)syncNotices()
 }
 private var retry=1
 private val delivered=android.util.LruCache<String,Boolean>(512)
 private val waiting=linkedMapOf<String,Pair<Post,Boolean>>()
 private var syncing:Job?=null
 private var waitingIntent:Intent?=null
 private var pendingNotice=""
 private var pendingThread=""
 private var nonce=""
 private val disk=Dispatchers.IO.limitedParallelism(1)
 fun notice(intent:Intent){
  if(intent.getStringExtra("notice").isNullOrEmpty())return
  if(loading&&account==null){waitingIntent=intent;return}
  if(nonce.isEmpty()||intent.getStringExtra("notice")!=nonce)return
  val id=intent.getStringExtra("room")?:return
  val thread=intent.getStringExtra("root").orEmpty()
  clearNotice(id,thread)
  if(rooms.isEmpty()){pendingNotice=id;pendingThread=thread}
  else rooms.find{it.id==id}?.let{open(it,thread)}
 }
 private var fetchId=0
 var jiraHost by mutableStateOf("")
 var jiraLoading by mutableStateOf(false)
 var truncated by mutableStateOf(false)
 var issues by mutableStateOf(listOf<JSONObject>())
 var issue by mutableStateOf<JSONObject?>(null)
 private var jira:Api?=null
 var express by mutableStateOf("")
 var hidden by mutableStateOf(setOf<String>())
 fun title(r:Room)=people[r.peer]?.name?:r.title.ifBlank{if(r.kind=="D")"Личный диалог" else r.name}
 fun author(p:Post)=if(p.event!=null)"Системное событие" else if(p.uid==me)"Вы" else people[p.uid]?.name?:"Пользователь"
 private fun rememberAccounts(){
  val encoded=JSONArray(sessions.map{it.encoded()}).toString()
  processScope.launch(disk){store.write("accounts",encoded)}
 }
 init {
  processScope.launch{standard=withContext(Dispatchers.IO){app.assets.open("emoji.tsv").bufferedReader().use{parseGlyphs(it.readLines())}}}
  processScope.launch {
   try {
    sessions=withContext(Dispatchers.IO){
     val text=store.read("accounts")
     if(text.isBlank())emptyList() else JSONArray(text).rows().map{Session(origin(it.s("base"),Lab.testing),it.s("token"),person(it),it.s("team"),it.optBoolean("embedded_root",false))}
    }
    sessions.firstOrNull()?.let{select(it)}
   }catch(_:Exception){error="Не удалось открыть хранилище. Войдите заново."}finally{loading=false;waitingIntent?.let{notice(it)};waitingIntent=null}
  }
 }
 var loginNote by mutableStateOf("")
 var loginSuccess by mutableStateOf(false)
 private var loginTask:Job?=null
 fun cancelLogin(){
  loginTask?.let{it.cancel();loading=false;loginTask=null}
  loginNote=""
 }
 fun login(url:String,user:String,password:String,otp:String,token:String,embedded:Boolean,probe:Boolean=false){
  if(loading)return
  loading=true;error="";loginNote="";loginSuccess=false
  loginTask=processScope.launch {
   try {
    val result=withContext(Dispatchers.IO){
     val base=origin(url,Lab.testing)
     if(Lab.testing)require(base==Lab.base)
     val a=Api(base,if(probe)"" else token.trim(),trustContext=if(embedded)app else null)
     try{
      if(probe){
       val status=a.get("system/ping").s("status")
       if(!status.equals("ok",true))throw JSONException("ping")
       null
      }else{
       val credential=a.authenticate(user,password,otp)
       val u=person(a.get("users/me"))
       val team=a.array("users/me/teams").firstOrNull()?.getString("id")?:throw Remote(403)
       Session(base,credential,u,team,embedded)
      }
     }finally{a.close()}
    }
    if(result==null){
     loginSuccess=true
     loginNote=if(Lab.testing)"Стенд доступен" else "Mattermost доступен. Сертификат проверен. Теперь можно войти."
    }else select(result)
   }catch(e:CancellationException){throw e}
   catch(t:Exception){loginNote=loginProblem(t)}
   finally{if(currentCoroutineContext().isActive){loading=false;loginTask=null}}
  }
 }
 fun select(s:Session?){
  flushDraft()
  if(account!=null)clearNotices()
  pendingNotice="";pendingThread="";waiting.clear();delivered.evictAll();retry=1
  val oldScope=account?.scope
  if(oldScope!=null)config.edit().remove(oldScope+"notice").apply()
  nonce=s?.let{val name=it.scope+"notice";config.getString(name,null)?:UUID.randomUUID().toString().also{key->config.edit().putString(name,key).apply()}}.orEmpty()
  appUpdates.foreground(false)
  receipts.clear();denied.clear();pluginMissing=false;nextProbe=0
  generation++;navId++;sessionJob.cancel();sessionJob=SupervisorJob()
  disconnect()
  processScope.releaseTransport(null,api,jira)
  api=null;jira=null;account=s;profile=null;picture=null;forward=null;chat=null;busyAction=false;folderEditor=null;stack.clear()
  allowTyping=true;allowActivity=false;allowMood=false;limitedPreview=false;policyReady=false;userReady=false;userPush="";gap=null;needsRooms=false;recoveryRetries=0;syncing=null
  flatDM=s?.let{config.getBoolean(it.scope+"inline",false)}?:false
  visibleIds.clear();lastActive.clear();checked.clear();wanted.clear();versions.clear()
  lookupNames.clear();missed.evictAll();glyphCache.evictAll();failedIcons.evictAll();custom=emptyMap();iconsFailed=false;iconsLoading=false
  page="home";tab=0;folder="all";people.clear();presence.clear();latest.clear();history.evictAll();images.evictAll();unavailable.clear();savedDraft.clear()
  folderVersion++;savingFolder=false;sidebarUnavailable=false;localSort.clear()
  posts=emptyList();rooms=emptyList();folders=emptyList();teams=emptyList();members=emptyList();saved=emptySet()
  topics=emptyList();pins=emptyList();draftMap.clear();tombstones.clear();results=Found();resetTyping();sending=false;feedBusy=false
  searching=false;listBusy=false;progress=-1;error="";jiraHost="";issues=emptyList();issue=null;express="";hidden=emptySet()
  maxFiles=10;maxFile=100L*1024*1024
  checkPermission()
  if(s==null)return
  sessions=listOf(s)+sessions.filterNot{it.base==s.base&&it.user.id==s.user.id}
  rememberAccounts()
  val a=try{Api(s.base,s.key,trustContext=if(s.embedded)app else null)}catch(t:Exception){
   account=null;alerts(false);loginSuccess=false;loginNote=loginProblem(t);return
  }
  api=a;people[me]=s.user;loadIcons()
  appUpdates.foreground(started)
  runTask(true){val raw=io{a.get("users/me")};val full=person(raw);if(full.id==me){people[me]=full;setPushPrefs(raw)}}
  runTask {
    val prefs=io {store.read(s.scope+"integrations").ifBlank{"{}"}.let(::JSONObject)}
    jiraHost=prefs.s("jira");express=prefs.s("express")
    if(jiraHost.isNotEmpty())jira=Api(origin(jiraHost),prefs.s("pat"),true)
    hidden=io{store.read(s.scope+"hidden")}.split(',').filter{it.isNotBlank()}.toSet()
  }
  runTask {
   teams=io{a.array("users/me/teams").map{Team(it.getString("id"),it.s("display_name"),it.s("name"))}}
   if(teams.isNotEmpty()&&teams.none{it.id==team})select(s.copy(team=teams.first().id))
  }
  runTask(true) {
   val cfg=io{a.get("config/client?format=old")}
   allowTyping=cfg.optBoolean("EnableUserTypingMessages",true)
   if(!allowTyping)resetTyping()
   setPreviewPolicy(cfg)
   allowActivity=cfg.optBoolean("EnableLastActiveTime",false)
   allowMood=cfg.optBoolean("EnableCustomUserStatuses",false)
   if(allowActivity)chat?.let{watch(it.room.peer,true)}
   maxFile=cfg.optLong("MaxFileSize",maxFile).coerceAtLeast(0)
   maxFiles=cfg.optInt("MaxFileCount",10).coerceIn(0,100)
  }
  runTask(true){saved=io{a.array("users/me/preferences").filter{it.s("category")=="flagged_post"&&it.s("value")=="true"}.map{it.s("name")}.toSet()}}
  refresh();connect()
 }
 fun logout(expired:Boolean=false){
   val s=account?:return
   val next=sessions.filterNot{it.base==s.base&&it.user.id==s.user.id}
   sessions=next;select(next.firstOrNull())
   if(next.isEmpty())rememberAccounts()
   if(expired)return
   processScope.launch(disk){store.removeScope(s.scope)}
   processScope.launch(Dispatchers.IO){
    runCatching{Api(s.base,s.key,trustContext=if(s.embedded)app else null).use{it.raw("users/logout","POST")}}
   }
 }
 fun active(v:Boolean){
  started=v
  appUpdates.foreground(v&&api!=null)
  if(v){checkPermission();connect();visibleIds.keys.forEach{watch(it)};chat?.let{watch(it.room.peer);posts.take(20).forEach{p->watch(p.uid)}};if(rooms.isNotEmpty()){refresh();reload()}}
  else {resetTyping();flushDraft();if(!background&&!starting)disconnect()else checkpoint()}
 }
 fun runTask(quiet:Boolean=false,block:suspend ()->Unit)=scope.launch{
  try{block()}catch(e:CancellationException){throw e}catch(e:Exception){
   if(e is Remote&&e.status==401&&!quiet){error=problem(e)}
   else if(!quiet)error=problem(e)
  }
 }
 private suspend fun <T> io(action:()->T)=withContext(Dispatchers.IO){action()}
 private fun connect(){
  val a=api?:return
  if((!started&&!background)||ws!=null)return
  val epoch=generation
  ws=a.stream(object:WebSocketListener(){
   override fun onOpen(socket:WebSocket,r:Response){socket.send(a.handshake())}
   override fun onMessage(socket:WebSocket,text:String){
    val event=runCatching{JSONObject(text)}.getOrNull()?:return
    processScope.launch{if(epoch==generation&&socket===ws)receive(event)}
   }
   override fun onClosing(socket:WebSocket,code:Int,reason:String){socket.close(code,null);lost(socket)}
   override fun onFailure(socket:WebSocket,t:Throwable,r:Response?){lost(socket)}
   fun lost(socket:WebSocket){processScope.launch{
    if(epoch!=generation||socket!==ws)return@launch
    rememberGap();watchdog?.cancel();resetTyping();ws=null;live=false;reconnect=scope.launch{delay(retry*1000L);retry=(retry*2).coerceAtMost(60);connect()}
   }}
  })
  val connecting=ws
  watchdog=scope.launch{
   delay(22000)
   if(ws===connecting&&!live){rememberGap();disconnect();connect()}
  }
 }
 private fun soon(){
  if(!started||updates?.isActive==true)return
  updates=scope.launch{delay(750);refresh()}
 }
 private fun receive(e:JSONObject){
  val d=e.o("data");val ev=e.s("event")
  when(ev){
   "post_acknowledgement_added","post_acknowledgement_removed","custom_io.github.686f6c61.read-receipts_read"->{
    val ch=e.o("broadcast").s("channel_id").ifEmpty{d.s("channel_id")}.ifEmpty{chat?.room?.id.orEmpty()}
    val dm=rooms.find{it.id==ch}?.let{Direct.of(it,me)}?:return
    receipts.event(dm,e,posts+listOfNotNull(latest[ch]))
   }
   "hello"->{watchdog?.cancel();live=true;recoveryRetries=0;if(gap!=null||waiting.isNotEmpty())syncNotices();if(retry>1&&started){checked.clear();visibleIds.keys.forEach{watch(it)};refresh();reload();loadIcons();chat?.let{watch(it.room.peer)}};retry=1}
   "posted","post_edited","post_deleted"->{
    val p=runCatching{post(JSONObject(d.s("post")))}.getOrNull()?:return
    if(ev=="post_deleted"||p.deleted){
     waiting.remove(p.id)
     cards.remove(scope,p.ch,p.id)
     erase(p);soon();return
    }
    if(p.id in tombstones)return
    if(ev=="post_edited"){
     waiting.remove(p.id)
     cards.remove(scope,p.ch,p.id)
    }
    if(ev=="posted"&&p.uid!=me){
     val mentioned=runCatching{JSONArray(d.s("mentions")).strings().contains(me)}.getOrDefault(false)
     incoming(p,mentioned,hint=d.s("sender_name"))
     if(background&&!started&&checkpointJob?.isActive!=true)checkpointJob=scope.launch{delay(1200);checkpoint()}
    }
    if(!started)return
    upsert(p)
    if(ev=="posted"&&inCurrent(p.ch,p.root)&&p.uid in typingUsers){
     typists.remove(p.uid);updateTyping()
    }
    soon()
   }
   "reaction_added","reaction_removed"->{
    val r=runCatching{JSONObject(d.s("reaction"))}.getOrNull()?:return
    reaction(r.s("post_id"),r.s("user_id"),r.s("emoji_name"),ev=="reaction_added")
   }
   "typing"->{
    val state=chat?:return
    if(!started||!live||!allowTyping||page!="chat")return
    val sender=typingSender(e,me,state.room.id,state.root,flat(state.room))?:return
    typists.note(sender,android.os.SystemClock.elapsedRealtime())
    updateTyping()
   }
   "status_change"->updatePresence(d)
   "user_updated"->runCatching{JSONObject(d.s("user"))}.getOrNull()?.let{raw->
    val user=runCatching{person(raw)}.getOrNull()?:return@let
    if(user.id in people)people[user.id]=user
    if(user.id==me&&raw.has("notify_props"))setPushPrefs(raw)
   }
   "emoji_added","emoji_deleted"->loadIcons()
   "user_removed"->{if(d.s("user_id")==me){val ch=d.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")};revoke(ch)};soon()}
   "channel_viewed"->{
    val ch=d.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")}
    if(d.s("user_id")==me||d.s("user_id").isBlank())clearNotice(ch,if(rooms.any{it.id==ch&&flat(it)})null else "")
    soon()
   }
   "channel_member_updated","user_added","direct_added","group_added"->if(started)soon()else syncNotices(membership=true)
   "sidebar_category_updated","sidebar_category_created","sidebar_category_order_updated","sidebar_category_deleted","preferences_changed","preferences_deleted"->soon()
   "channel_deleted"->{val ch=d.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")};if(ch.isNotBlank())revoke(ch);soon()}
   "thread_read_changed"->{val id=d.s("thread_id");if(id.isNotBlank())cards.readThread(id);soon()}
   "channel_updated","thread_updated","post_unread"->soon()
  }
 }
 private val cards=ChatNotifications(app)
 internal fun dismissNotice(tag:String){cards.dismiss(tag)}
 private var userPush=""
 private var policyReady=false
 private var userReady=false
 private var gap:Map<String,Room>?=null
 private var needsRooms=false
 private var recoveryJob:Job?=null
 private var watchdog:Job?=null
 private fun rememberGap(){
  if(alerts&&allowed&&gap==null&&rooms.isNotEmpty())gap=rooms.associateBy{it.id}
 }
 private fun clearNotice(ch:String,root:String?=null){
  waiting.entries.removeAll{(_,v)->v.first.ch==ch&&(root==null||v.first.root==root)}
  cards.clear(ch,root)
 }
 private fun clearNotices(){
  cards.clearAll();waiting.clear()
 }
 private fun incoming(p:Post,mentioned:Boolean,queue:Boolean=true,hint:String=""){
  val a=api?:return
  if(!alerts||!allowed||p.id.isEmpty()||p.uid==me||p.deleted||p.id in tombstones||delivered.get(p.id)==true)return
  val r=rooms.firstOrNull{it.id==p.ch}
  if(r==null||!userReady||!policyReady||presence[me]==null&&queue){
   if(queue){
    if(waiting.size>=80)waiting.remove(waiting.keys.first())
    val full=effectiveMode==NoticeMode.FULL
    waiting[p.id]=p.copy(text=if(full)p.text.take(500) else "",files=if(full)p.files.take(2) else emptyList(),reacts=emptyMap()) to mentioned
    syncNotices()
   }
   return
  }
  delivered.put(p.id,true)
  val rule=noticeRule(r,userPush)
  if(!shouldNotify(r.copy(push=rule),p,me,mentioned,presence[me]?:"unknown",started&&page=="chat"&&inCurrent(p.ch,p.root)))return
  if(!app.canNotify())return
  val sender=people[p.uid]?.name.orEmpty().ifBlank{hint}
  val content=noticeText(effectiveMode,r,p,sender,standard.table,people)
  cards.add(scope,a,nonce,r,p,if(flat(r))"" else p.root,effectiveMode,sender,content,images.get("users/"+p.uid+"/image_256"))
 }
 private fun setPushPrefs(user:JSONObject){
  if(user.s("id")!=me)return
  val push=user.o("notify_props").s("push")
  if(userReady&&push=="none"&&userPush!=push)clearNotices()
  userPush=push;userReady=true
 }
 private fun setPreviewPolicy(cfg:JSONObject){
  val hidden=cfg.s("PushNotificationContents").lowercase() in setOf("generic","generic_no_channel")
  if(hidden&&!limitedPreview)cards.clearAll()
  limitedPreview=hidden;policyReady=true
 }
 private fun drainWaiting(){
  for((p,mention) in waiting.values.toList()){
   if(!userReady||!policyReady||rooms.none{it.id==p.ch})continue
   waiting.remove(p.id)
   incoming(p,mention,false)
  }
 }
 // Reconcile on a gap or missing membership, not on every post. Keep queued events on transient failures.
 private fun syncNotices(membership:Boolean=false){
  val a=api?:return;val uid=me;val tid=team
  if(!alerts||!allowed)return
  if(membership)needsRooms=true
  if(syncing?.isActive==true)return
  syncing=runTask(true){
   delay(310)
   var failed=false
   val previous=gap
   val fetch=previous!=null||needsRooms||waiting.values.any{w->rooms.none{it.id==w.first.ch}}
   needsRooms=false
   try{
    if(!policyReady)setPreviewPolicy(io{a.get("config/client?format=old")})
    if(!userReady)setPushPrefs(io{a.get("users/me")})
    if(previous!=null||presence[me]==null){
     val version=versions[uid]
     val self=try{io{JSONArray(a.raw("users/status/ids","POST",JSONArray(listOf(uid)))).rows().find{it.s("user_id")==uid}}}
      catch(e:CancellationException){throw e}catch(_:Exception){null}
     if(self!=null&&version==versions[uid])updatePresence(self)
    }
    val revision=folderVersion
    val stamp=fetchId
    if(fetch){
     val fresh=io{a.loadRooms(tid,uid)}
     if(stamp==fetchId){
      val before=rooms
      rooms=fresh.first
      if(revision==folderVersion&&!savingFolder)updateFolders(fresh.second)
      val ids=rooms.mapTo(hashSetOf()){it.id}
      before.filterNot{it.id in ids}.forEach{revoke(it.id)}
      rooms.filter{it.muted||it.push=="none"}.forEach{clearNotice(it.id)}
     }
     if(previous!=null&&gap===previous){
      val missed=fresh.first.filter{room->
       val old=previous[room.id]
       old!=null&&canRecover(room,old.time,userPush)
      }.sortedByDescending{it.time}.take(12)
      for(room in missed){
       if(!alerts||!allowed||gap!==previous)break
       val old=previous.getValue(room.id)
       val items=try{io{page(a.get("channels/"+room.id.seg()+"/posts?per_page=24&collapsedThreads=false&skipFetchThreads=true"))}}
       catch(e:CancellationException){throw e}
       catch(e:Remote){if(e.status==403||e.status==404)clearNotice(room.id) else failed=true;continue}
       catch(_:Exception){failed=true;continue}
       if(gap!==previous)break
       val current=rooms.find{it.id==room.id}?:continue
       if(noticeRule(current,userPush)=="none")continue
       if(current.seen>room.seen||current.muted)continue
       if(needsMentionSummary(room,old,userPush)&&presence[me]!="dnd"&&
          !(started&&page=="chat"&&inCurrent(room.id,""))&&waiting.values.none{it.first.ch==room.id&&it.second}){
        cards.mentionSummary(scope,nonce,room,effectiveMode)
       }
       val restored=recoveredPosts(room,old.time,uid,items)
       // A channel mention counter alone cannot identify which post mentioned us.
       for(p in restored){
        val queued=waiting.remove(p.id)
        incoming(p,queued?.second==true,false)
       }
      }
      if(!failed&&live&&gap===previous){gap=null;checkpoint()}
     }
    }
    drainWaiting()
    if(fetch&&!failed)waiting.entries.removeAll{(_,value)->rooms.none{it.id==value.first.ch}}
   }catch(e:CancellationException){throw e}
   catch(_:Exception){failed=true;if(fetch)needsRooms=true;drainWaiting()}
   finally{
    if(api===a&&alerts&&allowed){
     syncing=null
     if(failed){
      if(recoveryRetries<3){
       recoveryJob?.cancel()
       recoveryJob=scope.launch{delay(1500L shl recoveryRetries++);syncNotices()}
      }
     }else{
      recoveryRetries=0
      if(needsRooms||waiting.isNotEmpty()||gap!=null&&gap!==previous&&live)syncNotices()
     }
    }
   }
  }
 }
 private var recoveryRetries=0
 private fun revoke(id:String){
  receipts.forget(id)
  clearNotice(id)
  if(id.isEmpty())return
  if(chat?.room?.id==id||stack.any{it.room.id==id}){stack.clear();backHome();picture=null;profile=null}
  rooms=rooms.filterNot{it.id==id};latest.remove(id);history.evictAll()
  draftMap.keys.filter{it.startsWith(id+".")}.forEach{draftMap.remove(it)}
  topics=topics.filterNot{it.root.ch==id};results=Found();pins=emptyList()
  val prefix=account!!.scope+"draft."+id+"."
  runTask{io{store.removeScope(prefix)}}
 }
 fun refresh(){
  val a=api?:return;val tid=team;val uid=me
  val revision=folderVersion
  val stamp=++fetchId
  listBusy=true
  runTask {
   try{
    val pair=try{io{a.loadRooms(tid,uid)}}catch(e:Remote){
     if(e.status==401&&stamp==fetchId){logout(expired=true);error="Сессия истекла. Войдите заново.";return@runTask};throw e
    }
    if(stamp!=fetchId)return@runTask
    val known=pair.first.map{it.id}.toSet()
    rooms.filterNot{it.id in known}.forEach{revoke(it.id)}
    rooms=pair.first;rooms.filter{it.muted||it.push=="none"}.forEach{clearNotice(it.id)};if(revision==folderVersion&&!savingFolder)updateFolders(pair.second)
    recoverSticky()
    if(pendingNotice.isNotEmpty()){val id=pendingNotice;pendingNotice="";rooms.find{it.id==id}?.let{open(it,pendingThread)};pendingThread=""}
    val peers=(listOf(me)+rooms.map{it.peer}).filter{it.isNotBlank()}.distinct()
    users(peers)
    watch(me)
    rooms.take(20).forEach{watch(it.peer)}
    if(tab==1)discussions()
   }finally{if(stamp==fetchId)listBusy=false}
  }
 }
 fun users(ids:List<String>){
  val a=api?:return
  val missing=ids.distinct().filter{it.isNotBlank()&&it !in people}
  if(missing.isNotEmpty())runTask(true){io{a.people(missing)}.forEach{people[it.id]=it}}
 }
 private val permits=kotlinx.coroutines.sync.Semaphore(3)
 var followTail=true;var tailRequest by mutableIntStateOf(0)
 suspend fun loadPreview(r:Room){
  val a=api?:return
  val inline=flat(r)
  if((latest[r.id]?.time?:0)>=r.time)return
  permits.acquire()
  try{
   val p=io{page(a.get("channels/"+r.id.seg()+"/posts?per_page=1&collapsedThreads="+!inline+"&skipFetchThreads=true")).firstOrNull{inline||it.root.isEmpty()}}
   if(a===api&&inline==flat(r)&&p!=null&&p.id !in tombstones&&p.ch==r.id){
    if((latest[r.id]?.time?:0)<=p.time)latest[r.id]=p
    users(p.participants())
   }
  }catch(e:CancellationException){throw e}catch(_:Exception){}finally{permits.release()}
 }
 fun open(r:Room,root:String="",target:String="",push:Boolean=false,restore:ChatState?=null){
  if(flat(r)&&root.isNotBlank()){open(r,target=target.ifBlank{root});return}
  val old=chat
  if(old!=null)history.put(key,posts)
  flushDraft()
  if(push&&old!=null){old.hasNewer=newer;old.hasOlder=more;stack.add(old)} else if(!push)stack.clear()
  navId++;lookup?.cancel();feed?.cancel()
  followTail=true;chat=restore?:ChatState(r,root,target)
  page="chat";profile=null;picture=null;resetTyping();jump=target;divider="";more=false;newer=false;searching=false
  if(tab!=2)results=Found();pins=emptyList();members=emptyList();admins=emptySet();memberCount=-1
  posts=history.get(key).orEmpty().filter{it.id !in tombstones||it.deleted}
  val k=key;val scopeId=account!!.scope+"draft."+k
  if(k !in draftMap)runTask{val text=io{store.read(scopeId)};if(k !in draftMap&&text.isNotBlank())draftMap[k]=Draft(text)}
  if(restore!=null&&restore.anchor!=null&&posts.any{it.id==restore.anchor}){
   more=restore.hasOlder;newer=restore.hasNewer;feedBusy=false;followTail=false
   if(!newer)reload()
  }else reload(true)
 }
 fun previousRows(s:ChatState)=history.get(s.room.id+"."+s.root).orEmpty()
 fun previousText(s:ChatState)=draftMap[s.room.id+"."+s.root]?.text.orEmpty()
 fun backHome(){
  flushDraft();navId++;feed?.cancel();lookup?.cancel();resetTyping();searching=false;feedBusy=false
  if(chat!=null)history.put(key,posts)
  stack.clear();chat=null;page="home";posts=emptyList();jump="";divider=""
 }
 fun goBack(){
  if(page=="home"&&profile==null&&picture==null&&forward==null)tab=0 else back()
 }
 fun back(){
  when{
   picture!=null->picture=null
   profile!=null->profile=null
   forward!=null->forward=null
   page=="issue"->page="jira"
   page=="invite"->{page="info";lookup?.cancel();searching=false}
   page!="chat"&&page!="home"->{page=if(chat==null)"home" else "chat";lookup?.cancel();searching=false}
   stack.isNotEmpty()->{val prev=stack.removeAt(stack.lastIndex);val rest=stack.toList();open(rooms.find{it.id==prev.room.id}?:prev.room,prev.root,restore=prev);stack.addAll(rest)}
   else->backHome()
  }
 }
 fun reload(initial:Boolean=false,older:Boolean=false,after:Boolean=false,tail:Boolean=false){
  val a=api?:return;val state=chat?:return;val id=state.room.id;val tid=state.root;val epoch=navId
  if((older||after)&&feedBusy)return
  if(newer&&!older&&!after&&!tail&&!initial)return
  feed?.cancel()
  val cursor=if(older)posts.lastOrNull()?.id else if(after)posts.firstOrNull()?.id else null
  val inline=flat(state.room)
  val around=initial&&tid.isEmpty()&&state.focus.isEmpty()&&state.room.unread>=60
  var next=false;var previous=false
  feedBusy=true
  feed=runTask{
   try{
    val fetched=io{
     if(tid.isNotBlank())page(a.get("posts/"+tid.seg()+"/thread"))
     else {
      val route="channels/"+id.seg()+"/posts?per_page=60&collapsedThreads="+!inline+"&skipFetchThreads=true"
      val response=when{
       around->try {a.get("users/me/channels/"+id.seg()+"/posts/unread?limit_after=40&limit_before=20&collapsedThreads="+!inline+"&skipFetchThreads=true")}
        catch(e:Remote){if(e.status!=404)throw e;a.get(route)}
       cursor!=null->a.get(route+(if(after)"&after=" else "&before=")+cursor.seg())
       else->a.get(route)
      }
      val result=page(response)
      previous=if(response.has("prev_post_id"))response.s("prev_post_id").isNotEmpty() else result.size>=60
      next=(around||after)&&response.s("next_post_id").isNotEmpty()
      if(initial&&state.focus.isNotBlank()&&result.none{it.id==state.focus}){
       val target=post(a.get("posts/"+state.focus.seg()))
       require(target.ch==id)
       if(!inline&&target.root.isNotEmpty()) listOf(target) else {
        val ahead=a.get(route+"&after="+target.id.seg())
        val behind=a.get(route+"&before="+target.id.seg())
        previous=behind.s("prev_post_id").isNotEmpty()||behind.a("order").length()>=60
        next=ahead.s("next_post_id").isNotEmpty()||ahead.a("order").length()>=60
        merge(page(ahead),listOf(target)+page(behind))
       }
      }else result
     }
    }
    if(epoch!=navId)return@runTask
    if(!inline&&initial&&tid.isEmpty()&&state.focus.isNotBlank()&&fetched.singleOrNull()?.root?.isNotEmpty()==true){
     open(state.room,fetched.first().root,state.focus);return@runTask
    }
    val visible=fetched.filter{it.ch==id&& includesPost(inline,tid,it)}.map{if(it.id in tombstones)it.tombstone()else it}
    val seenIds=posts.mapTo(HashSet()){it.id}
    val changed=visible.any{it.id !in seenIds}
    if(!after)more=previous&&visible.isNotEmpty()&&(!older||changed)
    if(!older)newer=next&&visible.isNotEmpty()&&(!after||changed)
    posts=if(initial||tail||tid.isNotEmpty())visible else merge(posts,visible)
    if(tail){jump="";tailRequest++}
    users(posts.flatMap{it.participants()})
    if(initial&&tid.isEmpty()&&state.room.unread>0&&state.focus.isEmpty()){
     divider=posts.lastOrNull{it.time>state.room.seen&&it.uid!=me&&!it.deleted}?.id.orEmpty()
     if(posts.indexOfFirst{it.id==divider}>4)jump=divider
    }
    if(tid.isEmpty()&&posts.isNotEmpty()&&(latest[id]?.time?:0)<=posts.first().time)latest[id]=posts.first()
   }catch(e:Remote){if(e.status==403)revoke(id);throw e}
   finally{if(epoch==navId)feedBusy=false}
  }
 }
 fun read(r:Room,thread:String="",automatic:Boolean=false){
  if(automatic&&(!started||newer||jump.isNotBlank()))return
  val a=api?:return;val t=team;val stamp=rooms.find{it.id==r.id}?.time
  runTask{
   io{if(thread.isNotBlank())a.raw("users/me/teams/"+t.seg()+"/threads/"+thread.seg()+"/read/"+System.currentTimeMillis(),"PUT")
      else a.raw("channels/members/me/view","POST",obj("channel_id" to r.id))}
   if(rooms.find{it.id==r.id}?.time==stamp)clearNotice(r.id,if(flat(r))null else thread)
   if(thread.isEmpty())rooms=rooms.map{if(it.id==r.id&&it.time==stamp)it.copy(unread=0,mentions=0,seen=System.currentTimeMillis())else it}
   else topics=topics.map{if(it.root.id==thread)it.copy(unread=0)else it}
  }
 }
 fun unread(r:Room){
  val a=api?:return;val uid=me
  val inline=flat(r)
  runTask {
   io{val p=page(a.get("channels/"+r.id.seg()+"/posts?per_page=1&collapsedThreads="+!inline)).first{inline||it.root.isEmpty()}
    a.raw("users/"+uid.seg()+"/posts/"+p.id.seg()+"/set_unread","POST",obj("collapsed_threads_supported" to !inline))}
   refresh()
  }
 }
 fun discussions(){
  val a=api?:return;val t=team
  runTask{
   topics=io{a.get("users/me/teams/"+t.seg()+"/threads?per_page=60&extended=true").a("threads").rows().mapNotNull{v->
    v.optJSONObject("post")?.let{Topic(post(it),v.optInt("unread_replies"),v.optInt("reply_count"))}
   }}.filterNot{t->rooms.any{it.id==t.root.ch&&flat(it)}}
   users(topics.flatMap{it.root.participants()})
  }
 }
 fun editDraft(d:Draft,typed:Boolean=false){
  val state=chat?:return
  draftMap[key]=d
  if(typed&&d.text.isNotBlank()&&started&&live&&allowTyping&&page=="chat"&&
     outboundTyping.send(state.room.id,state.root,android.os.SystemClock.elapsedRealtime())){
   ws?.send(obj("action" to "user_typing","seq" to 10,"data" to obj("channel_id" to state.room.id,"parent_id" to state.root)).toString())
  }
  writeJob?.cancel();writeJob=scope.launch{delay(500);flushDraft()}
 }
 private fun flushDraft(){
  val s=account?:return
  val d=draftMap[key]?:return
  if(d.edit.isNotEmpty())return
  val id=s.scope+"draft."+key
  processScope.launch(disk){store.write(id,d.text)}
 }
 fun attach(uris:List<Uri>){
  val k=key
  runTask {
   val items=io{uris.distinct().map{uri->
    require(uri.scheme=="content")
    val resolver=app.contentResolver
    resolver.query(uri,arrayOf(OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE),null,null,null)?.use{c->
     check(c.moveToFirst())
     val size=if(c.isNull(1))-1L else c.getLong(1)
     Pick(uri,c.getString(0)?:"Файл",size,resolver.getType(uri)?:"application/octet-stream")
    }?:throw IOException()
   }}
   val d=draftMap[k]?:Draft()
   if(items.size+d.files.size>maxFiles||items.any{it.size>maxFile})throw Limit()
   draftMap[k]=d.copy(files=d.files+items)
  }
 }
 fun send(scheduled:Long=0){
  val state=chat?:return;val a=api?:return;val d=draft;val k=key;val ch=state.room.id;val uid=me
  if(sending||d.text.isBlank()&&d.files.isEmpty())return
  val reply=d.reply
  val link=if(reply!=null)permalink(reply) else ""
  val line=if(reply==null)"" else "> [Ответ "+author(reply).replace("]","")+"]("+link+") "+preview(reply,people).take(100)+"\n\n"
  val txt=line+d.text
  val storage=account!!.scope+"draft."+k
  sending=true
  runTask {
   try{
    val limit=maxFile
    val p=io{
     val files=d.files.mapIndexed{i,f->
      a.upload(app,ch,f,limit){done->
       val pct=(100*(i+(done.toDouble()/f.size.coerceAtLeast(1)).coerceAtMost(1.0))/d.files.size).toInt()
       if(a===api&&pct!=progress)progress=pct
      }
     }
     val data=obj("message" to txt,"channel_id" to ch,"root_id" to state.root,"file_ids" to JSONArray(files))
     when{
      d.edit.isNotEmpty()->post(JSONObject(a.raw("posts/"+d.edit.seg()+"/patch","PUT",obj("message" to d.text))))
      scheduled>0->{
       val result=a.post("posts/schedule",data.put("scheduled_at",scheduled).put("user_id",uid))
       require(result.s("channel_id")==ch&&result.s("root_id")==state.root&&result.s("id").matches(iconName))
       null
      }
      else->post(a.post("posts",data.put("pending_post_id",uid+":"+UUID.randomUUID())))
     }
    }
    if(p!=null)upsert(p) else error="Отправка запланирована"
    if(draftMap[k]==d){draftMap[k]=savedDraft.remove(k)?:Draft();val remain=draftMap[k]!!.text;withContext(disk){store.write(storage,remain)}}
    soon()
   }catch(e:IOException){error=if(e is Remote||e is Limit)problem(e)else "Отправка не подтверждена. Проверьте чат перед повтором."}
   finally{if(api===a){sending=false;progress=-1}}
  }
 }
 fun permalink(p:Post)=account!!.base+"/"+(teams.find{it.id==team}?.slug?:team)+"/pl/"+p.id
 fun forwardTo(r:Room){
  val p=forward?:return
  forward=null;open(r)
  val k=key;val id=account!!.scope+"draft."+k
  runTask{
   val previous=io{store.read(id)}
   val d=draftMap[k]?:Draft(previous)
   draftMap[k]=d.copy(text=d.text+(if(d.text.isBlank())"" else "\n")+permalink(p)+"\n")
   if(k==key)flushDraft()
  }
 }
 fun locate(p:Post){
  val r=rooms.find{it.id==p.ch}
  if(r!=null)open(r,p.root,p.id)else error="Чат недоступен в текущей команде"
 }
 fun upsert(p:Post){
  if(p.id in tombstones)return
  if(p.ch==chat?.room?.id&&(inCurrent(p.ch,p.root)||p.id==chat?.root)&&(!newer||posts.any{it.id==p.id})){
   val advance=posts.none{it.id==p.id}&&(posts.firstOrNull()?.time?:0)<=p.time&&(followTail||(p.uid==me&&p.event==null))
   posts=merge(posts,listOf(p));if(advance)tailRequest++;users(p.participants())
  }else if(p.root.isNotEmpty()&&p.ch==chat?.room?.id&&chat?.root==""){reload()}
  val visible=p.root.isEmpty()||rooms.any{it.id==p.ch&&flat(it)}
  if(newer&&p.ch==chat?.room?.id&&p.uid==me&&p.event==null&&visible&&p.time>(posts.firstOrNull()?.time?:0))reload(tail=true)
  if(visible&&(latest[p.ch]?.time?:0)<=p.time)latest[p.ch]=p
  if(visible)rooms=rooms.map{if(it.id==p.ch&&it.time<p.time)it.copy(time=p.time)else it}
 }
 private fun erase(p:Post){
  receipts.forget(p.ch,p.id);tombstones.add(p.id);history.evictAll();images.evictAll()
  posts=posts.map{if(it.id==p.id)it.tombstone()else it}
  if(latest[p.ch]?.id==p.id)latest[p.ch]=p.tombstone()
  if(picture!=null&&p.files.any{"files/"+it.id==picture?.first})picture=null
  pins=pins.filterNot{it.id==p.id};results=results.copy(posts=results.posts.filterNot{it.id==p.id})
  topics=topics.filterNot{it.root.id==p.id}
  if(forward?.id==p.id)forward=null
  draftMap.toMap().forEach{(k,v)->if(v.edit==p.id)draftMap[k]=Draft() else if(v.reply?.id==p.id)draftMap[k]=v.copy(reply=null)}
 }
 fun delete(p:Post)=runTask{val a=api!!;io{a.raw("posts/"+p.id.seg(),"DELETE")};erase(p);soon()}
 fun pin(p:Post)=runTask{val a=api!!;io{a.raw("posts/"+p.id.seg()+if(p.pinned)"/unpin" else "/pin","POST")};reload()}
 fun save(p:Post)=runTask{
  val a=api!!;val uid=me;val remove=p.id in saved
  val data=JSONArray().put(obj("user_id" to uid,"category" to "flagged_post","name" to p.id,"value" to "true"))
  io{a.raw("users/me/preferences"+if(remove)"/delete" else "",if(remove)"POST" else "PUT",data)}
  saved=if(remove)saved-p.id else saved+p.id
 }
 fun react(p:Post,name:String)=runTask{
  val a=api!!;val uid=me;val remove=p.reacts[name]?.contains(uid)==true
  io{if(remove)a.raw("users/"+uid.seg()+"/posts/"+p.id.seg()+"/reactions/"+name.seg(),"DELETE")
     else a.raw("reactions","POST",obj("user_id" to uid,"post_id" to p.id,"emoji_name" to name))}
  reaction(p.id,uid,name,!remove)
 }
 private fun reaction(id:String,uid:String,name:String,add:Boolean){
  posts=posts.map{p->if(p.id!=id||p.deleted)p else{
   val list=p.reacts[name].orEmpty()-uid
   p.copy(reacts=if(add)p.reacts+(name to (list+uid))else if(list.isEmpty())p.reacts-name else p.reacts+(name to list))
  }}
 }
 fun collection(flag:Boolean){
  val a=api?:return;val tid=team;val ch=chat?.room?.id
  page=if(flag)"saved" else "pins";pins=emptyList()
  runTask{
   val list=io{page(a.get(if(flag)"users/me/posts/flagged?team_id="+tid.seg()+"&page=0&per_page=80" else "channels/"+ch!!.seg()+"/pinned"))}
   if(page==(if(flag)"saved" else "pins")&&chat?.room?.id==ch){pins=list.filterNot{it.id in tombstones};users(pins.flatMap{it.participants()})}
  }
 }
 fun search(q:String,invite:Boolean=false,inside:Room?=null,peopleOnly:Boolean=false){
  lookup?.cancel();results=Found();searching=false
  val term=q.trim().trimStart('@');if(term.isBlank())return
  val a=api?:return;val t=team;val ch=chat?.room?.id
  searching=true
  lookup=runTask{
   try{
    delay(320)
    if(inside!=null){
     val query="in:"+inside.name+" "+term
     val hits=io{page(a.post("teams/"+t.seg()+"/posts/search",obj("terms" to query,"is_or_search" to false)))}
     results=Found(posts=hits.filter{it.ch==inside.id&&it.id !in tombstones})
     users(results.posts.flatMap{it.participants()});return@runTask
    }
    val ids=io{
     val body=obj("term" to term,"team_id" to t,"limit" to 30,"allow_inactive" to false)
     if(invite)body.put("not_in_channel_id",ch)
     JSONArray(a.raw("users/search","POST",body)).rows().filter{it.optLong("delete_at")==0L}.map(::person)
    }
    results=Found(users=ids.filter{it.id!=me});ids.forEach{people[it.id]=it}
    if(!invite&&!peopleOnly){
     val hits=io{page(a.post("teams/"+t.seg()+"/posts/search",obj("terms" to term,"is_or_search" to false)))}
     results=results.copy(posts=hits.filterNot{it.id in tombstones});users(hits.flatMap{it.participants()})
     val channels=io{JSONArray(a.raw("teams/"+t.seg()+"/channels/search","POST",obj("term" to term))).rows().map{room(it,JSONObject(),me)}}
     results=results.copy(channels=channels.filter{v->rooms.none{it.id==v.id}})
    }
   }finally{if(currentCoroutineContext().isActive)searching=false}
  }
 }
 private val savedDraft=mutableMapOf<String,Draft>()
 fun beginEdit(p:Post){if(draft.edit.isEmpty())savedDraft[key]=draft;draftMap[key]=Draft(text=p.text,edit=p.id)}
 fun cancelEdit(){draftMap[key]=savedDraft.remove(key)?:Draft()}
 fun navigateLink(ctx:Context,url:String){
  val prefix=account?.base?:""
  if(prefix.isNotEmpty()&&url.startsWith(prefix+"/")&&url.contains("/pl/")){
   val id=Uri.parse(url).lastPathSegment?:return
   runTask{val a=api!!;locate(io{post(a.get("posts/"+id.seg()))})}
  }else browse(ctx,url)
 }
 fun mention(login:String){
  val known=people.values.firstOrNull{it.login==login}
  if(known!=null){profile=known;return}
  runTask{val a=api!!;profile=io{person(a.get("users/username/"+Uri.encode(login)))}}
 }
 fun createGroup(users:List<Person>) {
  if(busyAction||users.size !in 2..7)return
  busyAction=true
  runTask{
   val a=api!!;val uid=me
   try{
    val r=io{room(a.post("channels/group",JSONArray(users.map{it.id}+uid)),JSONObject(),uid)}
    if(page=="group")open(r);refresh()
   }finally{busyAction=false}
  }
 }
 fun createChannel(label:String,slug:String,privateChannel:Boolean){
  if(busyAction||label.isBlank()||!slug.matches(Regex("[a-z0-9][a-z0-9_-]{1,63}")))return
  busyAction=true
  runTask{
   val a=api!!;val uid=me;val t=team
   try{
    val data=obj("team_id" to t,"name" to slug,"display_name" to label.trim(),"type" to if(privateChannel)"P" else "O")
    val r=io{room(a.post("channels",data),JSONObject(),uid)}
    if(page=="channel")open(r);refresh()
   }finally{busyAction=false}
  }
 }
 fun moveRoom(r:Room,target:Folder?){
  if(folders.managed(r.id)||rooms.none{it.id==r.id})return
  val from=folders.location(r.id)?.id
  if(from!=target?.id)changeSidebar(SidebarEdit.Move(r,from,target?.id))
 }
 fun createFolder(r:Room,name:String){
  if(name.isBlank()||folders.managed(r.id))return
  val from=folders.location(r.id)?.id
  changeFolders{a,uid,t->
   val path="users/"+uid.seg()+"/teams/"+t.seg()+"/channels/categories"
   val current=sidebar(a.get(path),uid,t)
   if(current.managed(r.id)||current.location(r.id)?.id!=from)throw FolderConflict()
   val result=a.post(path,obj("type" to "custom","team_id" to t,"user_id" to uid,
    "display_name" to name.trim(),"channel_ids" to JSONArray(listOf(r.id))))
   val created=sidebar(obj("categories" to JSONArray().put(result)),uid,t).single()
   current.map{it.copy(ids=it.ids-r.id)}+created
  }
 }
 fun changeSidebar(edit:SidebarEdit)=changeFolders{a,uid,t->a.applySidebar(uid,t,edit)}
 private fun changeFolders(operation:(Api,String,String)->List<Folder>){
  val a=api?:return;val uid=me;val t=team
  if(savingFolder)return
  savingFolder=true;folderVersion++
  folderEditor=null
  runTask{
   try{
    val updated=io{operation(a,uid,t)}
    if(api===a)updateFolders(updated)
   }catch(e:CancellationException){throw e}
   catch(e:Exception){error=problem(e)}
   finally{
    if(api===a){
     savingFolder=false;folderVersion++
     // Reconcile implicit server moves and concurrent changes, including servers without WS events.
     if(started)soon()
    }
   }
  }
 }
 fun join(r:Room)=runTask{
   val a=api!!;val uid=me
   io{a.raw("channels/"+r.id.seg()+"/members","POST",obj("user_id" to uid))}
   refresh();open(r)
 }
 fun direct(u:Person){
  val a=api?:return;val uid=me
  profile=null
  rooms.find{it.peer==u.id}?.let{open(it);return}
  runTask{
   val r=io{room(a.post("channels/direct",JSONArray(listOf(uid,u.id))),JSONObject(),uid)}
   people[u.id]=u;open(r);refresh()
  }
 }
 fun info(offset:Int=0){
  val r=chat?.room?:return;val a=api?:return;val id=r.id.seg()
  if(r.peer.isNotEmpty()){profile=people[r.peer];return}
  page="info";moreMembers=false
  if(offset==0){members=emptyList();admins=emptySet()
   runTask(true){val n=io{a.get("channels/$id/stats").optInt("member_count")};if(chat?.room?.id==id)memberCount=n}
  }
  runTask {
   val list=io{a.array("users?in_channel=$id&page=$offset&per_page=100&sort=admin&active=true").map(::person)}
   val roles=io{if(list.isEmpty())emptyList()else JSONArray(a.raw("channels/$id/members/ids","POST",JSONArray(list.map{it.id}))).rows()}
   if(chat?.room?.id!=id)return@runTask
   admins=admins+roles.filter{it.optBoolean("scheme_admin")||it.s("roles").split(" ").contains("channel_admin")}.map{it.s("user_id")}
   members=(members+list).distinctBy{it.id}.sortedBy{it.id !in admins};people.putAll(list.associateBy{it.id})
   moreMembers=list.size==100
  }
 }
 fun addPeople(ids:List<String>){
  val id=chat?.room?.id?:return;val a=api?:return
  if(searching)return
  searching=true
  runTask {
   try{for(uid in ids)io{a.raw("channels/"+id.seg()+"/members","POST",obj("user_id" to uid.seg()))}}
   finally{searching=false;if(chat?.room?.id==id&&page=="invite")info()}
  }
 }
 fun mute(r:Room)=runTask {
  val a=api!!;val uid=me
  io{a.raw("channels/"+r.id.seg()+"/members/"+uid.seg()+"/notify_props","PUT",obj("mark_unread" to if(r.muted)"all" else "mention"))}
  refresh()
 }
 fun hide(r:Room){
  hidden=if(r.id in hidden)hidden-r.id else hidden+r.id
  val k=account!!.scope+"hidden";val value=hidden.joinToString(",");runTask{io{store.write(k,value)}}
 }
 fun download(f:FileRef,uri:Uri){
  val a=api?:return
  runTask{
   io{(app.contentResolver.openOutputStream(uri)?:throw IOException()).use{a.download(f.id,it)}}
   error="Файл сохранён"
  }
 }
 fun integrations(url:String,pat:String,web:String){
  val host=if(url.isBlank())"" else origin(url)
  val ex=if(web.isBlank())"" else origin(web)
  if(host.isNotBlank())require(pat.isNotBlank())
  require(!Lab.testing)
  val id=account!!.scope+"integrations"
  runTask{
   val j=if(host.isNotBlank())Api(host,pat,true)else null
   if(j!=null)io{j.get("myself")}
   io{store.write(id,obj("jira" to host,"pat" to pat,"express" to ex).toString())}
   processScope.releaseTransport(null,jira)
   jira=j;jiraHost=host;express=ex;page="home";issues=emptyList();error="Подключения сохранены"
  }
 }
 fun tickets(){
  val j=jira?:return;page="jira"
  jiraLoading=true
  runTask{try{val data=io{j.get("search?jql=assignee%3DcurrentUser%28%29%20ORDER%20BY%20updated%20DESC&maxResults=80&fields=summary,status,priority,updated")}
   if(j===jira){issues=data.a("issues").rows();truncated=data.optInt("total",issues.size)>issues.size}
   }finally{if(j===jira)jiraLoading=false}}
 }
 fun ticket(id:String){
  val j=jira?:return;page="issue";issue=null
  runTask{val result=io{j.get("issue/"+id.seg()+"?fields=summary,status,description,comment,priority,reporter,updated")}
   if(j===jira&&page=="issue"&&result.s("key")==id)issue=result}
 }
}

