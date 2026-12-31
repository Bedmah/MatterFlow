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

data class Draft(val text:String="",val files:List<Pick> = emptyList(),val reply:Post?=null,val edit:String="",val pending:String="",val missing:Boolean=false)
internal fun Draft.simple()=files.isEmpty()&&reply==null&&edit.isEmpty()&&pending.isEmpty()&&!missing
data class Topic(val root:Post,val unread:Int,val replies:Int,val lastReply:Long=0,val viewed:Long=0)
data class ChatState(val room:Room,val root:String="",val focus:String=""){
 // A short-lived anchor belongs to this exact screen, never to a different account.
 var anchor:String?=null
 var offset=0
 var unreadLine=""
 var readRetryAt=0L
 var hasNewer=false
 var hasOlder=false
 var loaded=false
 var fetchedAt=0L
 var readThrough=0L
 // Keep HTTP boundaries independent of late socket arrivals.
 var previousCursor:String?=null
 var nextCursor:String?=null
 var openingWindow=false
 val pendingLive=linkedMapOf<String,Post>()
 // A bounded queue is not proof that we have every post since the last HTTP page.
 var droppedLiveThrough=0L
 internal var photoEditor by mutableStateOf<PhotoSession?>(null)
}
data class Found(val users:List<Person> = emptyList(),val posts:List<Post> = emptyList(),val channels:List<Room> = emptyList())
fun merge(old:List<Post>, fresh:List<Post>)=(fresh+old).distinctBy{it.id}.sortedByDescending{it.time}
private val previewWhitespace=Regex("""\s+""")
fun preview(p:Post,people:Map<String,Person> = emptyMap())=when{
 p.deleted->"Сообщение удалено"
 p.meeting!=null->"Встреча в Контур.Толке"
 p.event!=null->p.eventLabel(people).take(180).replace('\n',' ')
 p.text.isNotBlank()||p.cards.isNotEmpty()->p.summary(180).replace(previewWhitespace," ")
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
 internal val compactDefault=config.getBoolean("compactBadgeDefault",!config.contains("qa2.previous")&&!app.getSharedPreferences("private",0).contains("accounts")&&!config.contains("folder.badge")).also{
  if(!config.contains("compactBadgeDefault"))config.edit().putBoolean("compactBadgeDefault",it).apply()
 }
 private val legacy=config.getBoolean("qa2.previous",app.getSharedPreferences("private",0).contains("accounts")||config.contains("theme")).also{
  if(!config.contains("qa2.previous"))config.edit().putBoolean("qa2.previous",it).apply()
 }
 internal var smart by mutableStateOf(Smart())
  private set
 internal var keepNew by mutableStateOf<String?>(null)
 internal fun rules(next:Smart){
  smart=next
  config.edit().putString(option("smart2"),next.encode()).apply()
  if(folder in next.hidden)folder="all"
 }
 internal var favoritePrompt by mutableStateOf<FavoriteRequest?>(null)
 internal fun togglePin(r:Room,key:String=folder){
  if(!savingFolder&&rooms.any{it.id==r.id})rules(smart.pin(key,r.id))
 }
 internal fun askFavorite(r:Room){
  if(savingFolder||sidebarUnavailable||folders.managed(r.id))return
  val fav=folders.favorites()?:return
  favoritePrompt=FavoriteRequest(r,folders.location(r.id)?.id,r.id in fav.ids)
 }
 internal fun applyFavorite(request:FavoriteRequest){
  if(favoritePrompt!=request)return
  favoritePrompt=null
  val r=request.room
  val fav=folders.favorites()?:return
  if(savingFolder||sidebarUnavailable||rooms.none{it.id==r.id}||folders.managed(r.id)||
     request.source!=folders.location(r.id)?.id||request.remove!=(r.id in fav.ids)){
   error="Список папок изменился. Откройте меню заново";return
  }
  val home=folders.find{it.type=="custom"&&r.id in it.ids}
  val pinned=r.id in fav.ids
  val slot=smart.home[r.id]
  if(!pinned){
   val before=if(home==null)smart.home-r.id else smart.home+(r.id to HomeSlot(home.id,smart.project(folders).first{it.id==home.id}.ids.indexOf(r.id)))
   rules(smart.copy(home=before))
  }
  changeSidebar(SidebarEdit.Favorite(r,if(pinned)fav.id else home?.id,slot?.id,slot?.index?:0))
 }
 internal fun readFolder(rows:List<Room>){
  val a=api?:return
  val ids=rows.filter{it.unread>0}.distinctBy{it.id}
  runTask{
   for(r in ids){
    if(a!==api)return@runTask
    if(rooms.none{it.id==r.id&&it.time==r.time&&it.unread>0})continue
    val token=fence.token(r.id)
    val at=io{a.confirmChannel(r.id,flat(r))}
    if(a!==api)return@runTask
    finishView(r,token,at)
    delay(180)
   }
  }
 }
 val appUpdates=AppUpdates(app,config,processScope)
 val store=SafeStore(app)
 private var tone by mutableIntStateOf(config.getInt("tone",0).coerceIn(0,tones.lastIndex))
 internal fun toneFor(theme:Int)=if(theme==GRAPHITE)graphiteTone else tone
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
 var capitalizeMessages by mutableStateOf(config.getBoolean("messages.capitalize",true))
  private set
 fun setCapitalization(on:Boolean){
  capitalizeMessages=on
  config.edit().putBoolean("messages.capitalize",on).apply()
 }
 var checkWords by mutableStateOf(config.getBoolean("spell",true))
  private set
 fun enableSpelling(on:Boolean){checkWords=on;config.edit().putBoolean("spell",on).apply()}
 var motion by mutableStateOf(config.getBoolean("motion",true))
 var alerts by mutableStateOf(config.getBoolean("alerts",false))
 internal var look by mutableStateOf(NoticeLook())
  private set
 var noticeMode by mutableStateOf(NoticeMode.restore(config.getString("noticeMode",null)))
  private set
 var limitedPreview by mutableStateOf(false)
  private set
 internal val effectiveMode get()=look.effective(noticeMode,limitedPreview)
 internal fun appearance(value:NoticeLook){
  if(look==value)return
  look=value
  config.edit().putString(option("notice.look"),value.encode()).apply()
  clearNotices()
 }
 private fun accountLabel()=if(sessions.size>1&&look.account&&effectiveMode.identify)
  account?.user?.login?.take(64) else null
 fun configureNotices(mode:NoticeMode){
  if(mode==NoticeMode.INHERIT||noticeMode==mode)return
  noticeMode=mode
  config.edit().putString(option("notice.mode"),mode.name).apply()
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
  rooms.filter{it.kind=="D"}.forEach{fence.change(it.id,true);clearNotice(it.id)}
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
 internal val names=NameBook(app,config){clearNotices()}
 val people=names.entries
 val presence=mutableStateMapOf<String,String>()
 val latest=mutableStateMapOf<String,Post>()
 val unavailable=mutableStateMapOf<String,Long>()
 val fileInfo=LruCache<String,FileRef>(128)
 val images=object:LruCache<String,android.graphics.Bitmap>(16384){override fun sizeOf(k:String,v:android.graphics.Bitmap)=v.byteCount/1024+1}
 var rooms by mutableStateOf(listOf<Room>())
 var folders by mutableStateOf(listOf<Folder>())
 var sidebarUnavailable by mutableStateOf(false)
  private set
 private fun updateFolders(result:List<Folder>?){
  sidebarUnavailable=result==null
  if(result!=null){
   folders=result
   val fav=result.favorites()
   if(fav!=null&&smart.home.isNotEmpty()){
    val valid=smart.home.filter{(id,pos)->id in fav.ids&&result.any{it.id==pos.id&&it.type=="custom"}}
    if(valid!=smart.home)rules(smart.copy(home=valid))
   }
  }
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
  if(id in builtIns&&mode in listOf("alpha","recent")){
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
 internal var tag by mutableStateOf<JSONObject?>(null)
 var profile by mutableStateOf<Person?>(null)
 var picture by mutableStateOf<Pair<String,String>?>(null)
 var pins by mutableStateOf(listOf<Post>())
 var saved by mutableStateOf(setOf<String>())
 var forwardFiles by mutableStateOf(false)
 var allowTransfer by mutableStateOf(false)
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
 var playback by mutableStateOf<FileRef?>(null)
 internal fun closeMedia(pipe:MediaPipe){processScope.launch(Dispatchers.IO){pipe.close()}}
 var allowVideoFrame by mutableStateOf(false)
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
 private var policyRevision=0L
 private var mobileDownloadBlocked=false
 internal fun canExportFile():Boolean{
  if(!mobileDownloadBlocked)return true
  error="Скачивание файлов запрещено настройками сервера"
  return false
 }
 private val draftMap=mutableStateMapOf<String,Draft>()
 val key get()=chat?.let{it.room.id+"."+it.root}.orEmpty()
 val draft get()=draftMap[key]?:Draft()
 private var writeJob:Job?=null
 private val tombstones=RecentIds(2048)
 private val previewStamps=LruCache<String,String>(512)
 private val pendingUsers=mutableSetOf<String>()
 var morePeople by mutableStateOf(false)
 private var expandPeople:(()->Unit)?=null
 fun moreEmployees(){expandPeople?.invoke()}
 fun trimMemory(deep:Boolean){
  if(deep){history.evictAll();images.evictAll();glyphCache.evictAll();fileInfo.evictAll();unavailable.clear();previewStamps.evictAll()}
  else{history.trimToSize(4);images.trimToSize(4096);glyphCache.trimToSize(1024)}
 }
 fun cacheSize()=images.size()+glyphCache.size()
 var showBadges by mutableStateOf(config.getBoolean("folder.badge",true))
 var messageBadges by mutableStateOf(config.getBoolean("folder.messages",false))
 fun badgeStyle(show:Boolean,messages:Boolean){
  showBadges=show;messageBadges=messages
  config.edit().putBoolean(option("folder.badge"),show).putBoolean(option("folder.messages"),messages).apply()
 }
 var mobileMedia by mutableStateOf(config.getBoolean("media.metered",true))
 fun setMobileMediaPolicy(on:Boolean){mobileMedia=on;config.edit().putBoolean("media.metered",on).apply()}
 var metered by mutableStateOf(app.getSystemService(android.net.ConnectivityManager::class.java).isActiveNetworkMetered)
 val fetchMedia get()=mobileMedia||!metered
 private val history=object:LruCache<String,List<Post>>(10){}
 private var generation=0L
 private var navId=0L
 private var ws:WebSocket?=null
 private var reconnect:Job?=null
 private var sessionJob=SupervisorJob()
 private val scope get()=CoroutineScope(processScope.coroutineContext+sessionJob)
 private var updates:Job?=null
 private var feed:Job?=null
 private var requestSequence=0L
 private var refreshAfterPage=false
 var loadFailed by mutableStateOf(false)
 var feedError by mutableStateOf("")
 private var retryDirection=0
 fun retryPage()=reload(older=retryDirection==-1,after=retryDirection==1,tail=retryDirection==2)
 var mutedThreads by mutableStateOf(emptySet<String>())
  private set
 fun toggleThreadMute(root:String){
  if(root.isBlank())return
  mutedThreads=if(root in mutedThreads)mutedThreads-root else mutedThreads+root
  config.edit().putStringSet(option("quietThreads"),mutedThreads).apply()
  if(root in mutedThreads)cards.readThread(root)
 }
 private var lookup:Job?=null
 private var typingTimer:Job?=null
 private var started by mutableStateOf(false)
 val foreground get()=started
 private val receipts=ReadProgress()
 private var pluginMissing=false
 private val probeLock=kotlinx.coroutines.sync.Mutex()
 private var nextProbe=0L
 private val denied=mutableSetOf<Direct>()
 val canProbe get()=started&&sharing==null&&page=="chat"&&profile==null&&picture==null&&forward==null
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
  if(enable&&!alerts){
   baseline=rooms.takeIf{it.isNotEmpty()}?.associateBy{it.id}
   threadSince=System.currentTimeMillis()
  }
  dismissAlerts();alerts=enable;prefs()
  if(!enable){
   config.edit().remove("noticeCheckpoint").apply()
   gap=null;recovered.clear();syncing?.cancel();recoveryJob?.cancel();threadJob?.cancel();clearNotices()
  }
  checkPermission()
 }
 fun checkPermission(){
  val wasAllowed=allowed
  allowed=app.canNotify()
  if(wasAllowed&&!allowed)clearNotices()
  connectionHidden=app.connectionHidden()
  if(!loading||account!=null)NoticeBackup.configure(app,alerts&&allowed&&account!=null)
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
  if(connected){connect();if(rooms.isNotEmpty())scheduleCheck()}else if(!started)disconnect()
 }
 private fun disconnect(){
  watchdog?.cancel();resetTyping();reconnect?.cancel()
  val previous=ws
  ws=null;live=false
  if(previous!=null)processScope.releaseTransport(previous)
 }
 fun networkRestored(){
  metered=app.getSystemService(android.net.ConnectivityManager::class.java).isActiveNetworkMetered
  if(!background&&!started)return
  recoveryRetries=0;rememberGap();disconnect();retry=2;connect()
 }
 // Only for Android restarting a sticky service. An ordinary login must not replay old chats.
 private var stickyRestart=false
 private var checkpointJob:Job?=null
 fun resumeService(){
  stickyRestart=true
  if(rooms.isNotEmpty())recoverSticky()
 }
 private fun checkpoint(){
  if(!alerts||!allowed||account==null||gap!=null||rooms.isEmpty()||syncAt<=0||syncProblem)return
  config.edit().putString("noticeOwner",nonce).putLong("noticeCheckpoint",syncAt).apply()
 }
 private fun recoverSticky(){
  if(!stickyRestart||rooms.isEmpty())return
  stickyRestart=false
  if(!alerts||!allowed||nonce.isBlank()||config.getString("noticeOwner","")!=nonce)return
  val last=config.getLong("noticeCheckpoint",0)
  val now=System.currentTimeMillis()
  if(last<=0L||last>=now)return
  val since=recoveryStart(last,now)
  threadSince=since
  gap=rooms.associate{it.id to it.copy(time=since,mentions=0)}
  if(live||runningBackup)scheduleCheck(true)
 }
 private var retry=1
 private val deliveredMentions=android.util.LruCache<String,Boolean>(512)
 private val delivered=android.util.LruCache<String,Boolean>(512)
 private val waiting=linkedMapOf<String,Pair<Post,Boolean>>()
 private var syncing:Job?=null
 private var waitingIntent:Intent?=null
 private var pendingNotice=""
 private var pendingThread=""
 private var pendingTarget=""
 private var nonce=""
 private val disk=Dispatchers.IO.limitedParallelism(1)
 internal var externalLink by mutableStateOf<Destination?>(null)
 internal var sharing by mutableStateOf<SharedMaterial?>(null)
 internal var importing by mutableStateOf(false)
 fun notice(intent:Intent){
  if(intent.action==Intent.ACTION_SEND||intent.action==Intent.ACTION_SEND_MULTIPLE){
   sharing=runCatching{intent.shared(app.packageName)}.getOrNull()
   if(sharing==null)error="Не удалось получить материалы"
   return
  }
  if(intent.action==Intent.ACTION_VIEW&&intent.data?.scheme=="io.matterflow.mobile"){
   val attempt=interactive?:return
   if(loading||account!=null&&page!="login")return
   val code=attempt.takeCode(intent.dataString.orEmpty(),android.os.SystemClock.elapsedRealtime())
   if(code==null){loginNote="Вход не подтверждён или ссылка устарела. Начните заново.";return}
   interactive=null
   login(attempt.site,"","","","",attempt.embedded,oauth=attempt to code)
   return
  }
  if(intent.action==Intent.ACTION_VIEW){
   if(loading&&account==null){waitingIntent=intent;return}
   val target=account?.let{destination(it.base,intent.dataString.orEmpty())}
   if(target==null)error="Ссылка не относится к текущему подключению" else externalLink=target
   return
  }
  if(intent.getStringExtra("notice").isNullOrEmpty())return
  if(loading&&account==null){waitingIntent=intent;return}
  if(nonce.isEmpty()||intent.getStringExtra("notice")!=nonce)return
  val id=intent.getStringExtra("room")?:return
  val thread=intent.getStringExtra("root").orEmpty()
  val target=intent.getStringExtra("post").orEmpty()
  clearNotice(id,thread)
  if(rooms.isEmpty()){pendingNotice=id;pendingThread=thread;pendingTarget=target}
  else rooms.find{it.id==id}?.let{open(it,thread,target)}
 }
 private var fetchId=0
 var jiraHost by mutableStateOf("")
 var jiraLoading by mutableStateOf(false)
 var truncated by mutableStateOf(false)
 var issues by mutableStateOf(listOf<JSONObject>())
 var issue by mutableStateOf<JSONObject?>(null)
 internal var jira:Api?=null
 internal val board=JiraBoard(this)
 var express by mutableStateOf("")
 val webClients get()=express.lines().filter{it.isNotBlank()}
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
    sessions.firstOrNull()?.let{stickyRestart=true;select(it)}
   }catch(_:Exception){error="Не удалось открыть хранилище. Войдите заново."}finally{loading=false;waitingIntent?.let{notice(it)};waitingIntent=null}
  }
 }
 var loginNote by mutableStateOf("")
 var loginSuccess by mutableStateOf(false)
 private var loginTask:Job?=null
 private var interactive:AuthAttempt?=null
 internal var embeddedAllowed by mutableStateOf(!Lab.testing&&embeddedRootAllowed(app))
  private set
 private val loginTransport=java.util.concurrent.atomic.AtomicReference<Api?>()
 private var signingWithRoot=false
 private val trustQueue=Dispatchers.IO.limitedParallelism(1)

 // Observe managed configuration changes even while the notification service holds a socket.
 internal fun refreshTrustPolicy(){
  if(Lab.testing)return
  val allowed=embeddedRootAllowed(app)
  val changed=allowed!=embeddedAllowed
  embeddedAllowed=allowed
  if(!allowed&&(interactive?.embedded==true||signingWithRoot&&loginTask?.isActive==true)){
   cancelLogin()
   loginNote="Политика устройства изменилась. Повторите вход с системными сертификатами."
  }
  val a=api?:return
  if(account?.embedded!=true)return
  if(changed){rememberGap();disconnect()}
  processScope.launch{
   try{
    val rotated=withContext(trustQueue){a.rotateTrust(allowed)}
    if(api===a&&allowed==embeddedAllowed&&(rotated||changed)){
     disconnect();retry=2;connect()
     if(started){refresh();reload()}
    }
   }catch(e:CancellationException){throw e}
   catch(_:Exception){if(api===a)error="Не удалось обновить настройки доверия. Проверьте подключение."}
  }
 }
 fun startSSO(ctx:Context,url:String,id:String,embedded:Boolean){
  if(loading||Lab.testing)return
  interactive=null;loginSuccess=false
  val tryLogin=runCatching{AuthAttempt(origin(url),id.trim(),embedded,android.os.SystemClock.elapsedRealtime())}.getOrNull()
  if(tryLogin==null){loginNote="Проверьте адрес сервера и ID приложения OAuth";return}
  interactive=tryLogin
  if(!secureTab(ctx,tryLogin.requestUrl().toString())){interactive=null;loginNote="Не удалось открыть браузер"}
  else loginNote="Завершите вход в браузере в течение пяти минут."
 }
 fun cancelLogin(){
  interactive=null
  loginTask?.let{it.cancel();loading=false;loginTask=null}
  loginTransport.getAndSet(null)?.let{processScope.releaseTransport(null,it)}
  loginNote=""
 }
 internal fun login(url:String,user:String,password:String,otp:String,token:String,embedded:Boolean,probe:Boolean=false,oauth:Pair<AuthAttempt,String>?=null){
  interactive=null
  if(loading)return
  signingWithRoot=embedded
  loading=true;error="";loginNote="";loginSuccess=false
  loginTask=processScope.launch {
   try {
    val result=withContext(Dispatchers.IO){
     val base=origin(url,Lab.testing)
     if(Lab.testing)require(base==Lab.base)
     val a=Api(base,if(probe)"" else token.trim(),trustContext=if(embedded)app else null)
     try{
      currentCoroutineContext().ensureActive()
      if(embedded){
       loginTransport.set(a)
       currentCoroutineContext().ensureActive()
      }
      if(probe){
       val status=a.get("system/ping").s("status")
       if(!status.equals("ok",true))throw JSONException("ping")
       null
      }else{
       val credential=if(oauth!=null)a.exchange(oauth.first,oauth.second)else a.authenticate(user,password,otp)
       val u=person(a.get("users/me"))
       val team=a.array("users/me/teams").firstOrNull()?.getString("id")?:throw Remote(403)
       Session(base,credential,u,team,embedded)
      }
     }finally{loginTransport.compareAndSet(a,null);a.close()}
    }
    if(result==null){
     loginSuccess=true
     loginNote=if(Lab.testing)"Стенд доступен" else "Mattermost доступен. Сертификат проверен. Теперь можно войти."
    }else{
     select(result)

    }
   }catch(e:CancellationException){throw e}
   catch(t:Exception){loginNote=loginProblem(t)}
   finally{if(currentCoroutineContext().isActive){loading=false;loginTask=null}}
  }
 }
 var guide by mutableStateOf(false)
 internal fun needsGuide(s:Session)=config.getInt(guideKey(s),0)==0||guideUpdates&&config.getInt(guideKey(s),0)<BuildConfig.VERSION_CODE
 var guideUpdates by mutableStateOf(config.getBoolean("guide.updates",true))
  private set
 var technical by mutableStateOf(config.getBoolean("spell.technical",legacy))
  private set
 fun technicalOption(on:Boolean){technical=on;config.edit().putBoolean("spell.technical",on).apply()}
 fun guideOption(on:Boolean){guideUpdates=on;config.edit().putBoolean("guide.updates",on).apply()}
 var hideJira by mutableStateOf(config.getBoolean("jira.hidden",false))
  private set
 fun jiraVisibility(hidden:Boolean){hideJira=hidden;config.edit().putBoolean("jira.hidden",hidden).apply();if(hidden&&folder=="jira")folder="all" else if(!hidden&&board.options.linkPeople)board.sync()}
 private fun guideKey(s:Session)=s.scope+"setup.build"
 fun dismissGuide(){
  guide=false;dismissAlerts()
  account?.let{config.edit().putInt(guideKey(it),BuildConfig.VERSION_CODE).apply()}
 }
 private var teamChange:Job?=null
 private var teamSequence=0L
 var switchingTeam by mutableStateOf("")
  private set
 fun switchTeam(id:String){
  val old=account?:return
  val a=api?:return
  if(id==switchingTeam||teams.none{it.id==id})return
  val sequence=++teamSequence
  teamChange?.cancel();switchingTeam=""
  if(id==old.team)return
  if(sending||busyAction||savingFolder){error="Дождитесь завершения операции";return}
  switchingTeam=id
  val origin=navId
  teamChange=runTask{
   try{
    val pair=io{a.loadRooms(id,old.user.id,flatDM)}
    if(sequence!=teamSequence||account!==old||api!==a||switchingTeam!=id||origin!=navId||page!="home"||sending||savingFolder||busyAction)return@runTask
    teamChange=null;switchingTeam=""
    select(old.copy(team=id),pair)
   }catch(e:CancellationException){throw e}
   catch(_:Exception){if(sequence==teamSequence&&account===old&&switchingTeam==id)error="Не удалось открыть команду. Проверьте подключение и доступ."}
   finally{if(sequence==teamSequence&&account===old&&switchingTeam==id)switchingTeam=""}
  }
 }
 fun select(s:Session?,loaded:Pair<List<Room>,List<Folder>?>?=null){
  val same=account?.let{prior->s!=null&&prior.scope==s.scope&&prior.key==s.key&&prior.team!=s.team}==true
  val knownTeams=if(same)teams else emptyList()
  favoritePrompt=null
  cancelAttachment()
  flushDraft()
  if(!same)releaseCaptures((draftMap.values+savedDraft.values).flatMap{it.files})
  teamSequence++;teamChange?.cancel();teamChange=null;switchingTeam="";fetchId++
  interactive=null;guide=false;importing=false
  if(account!=null)clearNotices()
  recovered.clear();pendingNotice="";pendingThread="";waiting.clear();delivered.evictAll();deliveredMentions.evictAll();retry=1
  val oldScope=account?.scope
  if(oldScope!=null)config.edit().remove(oldScope+"notice").apply()
  nonce=s?.let{val name=it.scope+"notice";config.getString(name,null)?:UUID.randomUUID().toString().also{key->config.edit().putString(name,key).apply()}}.orEmpty()
  appUpdates.foreground(false)
  pendingUsers.clear();previewStamps.evictAll();expandPeople=null;morePeople=false
  meeting=null;talkEnabled=false;talkBusy=false;sideId="";peekId="";sideRows=emptyList()
  previewChecks.clear();following.clear();receipts.clear();denied.clear();pluginMissing=false;nextProbe=0
  generation++;navId++;sessionJob.cancel();sessionJob=SupervisorJob()
  fence.reset();baseline=null;checkJob=null;pendingCheck=false;threadCheck=false;missedThread=false
  statusProbeAt=0;lastAttempt=0;lastThreadCheck=0;notBefore=0;syncAt=0;syncProblem=false;threadSince=0;threadJob=null
  if(account!=null)stickyRestart=false
  disconnect()
  processScope.releaseTransport(null,api,jira)
  personal=emptySet();favoriteEmoji=emptyList();recentEmoji=emptyList()
  board.reset();names.reset(s,scope)
  externalLink=null;tag=null;allowVideoFrame=false;allowTransfer=false;api=null;jira=null;account=s;profile=null;picture=null;playback=null;forward=null;chat=null;busyAction=false;folderEditor=null;stack.clear()
  allowTyping=true;allowActivity=false;allowMood=false;limitedPreview=false;policyReady=false;userReady=false;userPush="";gap=null;needsRooms=false;recoveryRetries=0;syncing=null
  mutedThreads=if(s==null)emptySet() else config.getStringSet(option("quietThreads"),null)?.toSet().orEmpty()
  smart=if(s==null)Smart()else runCatching{Smart.decode(config.getString(option("smart2"),"").orEmpty())}.getOrDefault(Smart())
  keepNew=null
  showBadges=config.getBoolean(option("folder.badge"),config.getBoolean("folder.badge",true))
  messageBadges=config.getBoolean(option("folder.messages"),config.getBoolean("folder.messages",false))
  noticeMode=NoticeMode.restore(config.getString(option("notice.mode"),config.getString("noticeMode",null)))
  look=NoticeLook.decode(config.getString(option("notice.look"),null))
  quiet=QuietSettings(config,option("schedule."))
  restoreListOptions()
  flatDM=s?.let{config.getBoolean(it.scope+"inline",false)}?:false
  visibleIds.clear();lastActive.clear();checked.clear();wanted.clear();versions.clear()
  lookupNames.clear();missed.evictAll();glyphCache.evictAll();failedIcons.evictAll();custom=emptyMap();iconsFailed=false;iconsLoading=false
  page="home";tab=0;folder="all";people.clear();presence.clear();latest.clear();history.evictAll();images.evictAll();fileInfo.evictAll();unavailable.clear();if(!same)savedDraft.clear()
  folderVersion++;savingFolder=false;sidebarUnavailable=false;localSort.clear()
  posts=emptyList();rooms=emptyList();folders=emptyList();teams=knownTeams;members=emptyList();saved=emptySet()
  topicBusy=false;topicCursor="";collectionBusy=false;savedNext=0;collectionSeq++;topics=emptyList();pins=emptyList();if(!same){draftMap.clear();tombstones.clear()};results=Found();resetTyping();sending=false;feedBusy=false
  searching=false;listBusy=false;progress=-1;error="";jiraHost="";issues=emptyList();issue=null;express="";hidden=emptySet()
  policyRevision++;mobileDownloadBlocked=false;maxFiles=10;maxFile=100L*1024*1024
  checkPermission()
  if(s==null)return
  sessions=listOf(s)+sessions.filterNot{it.base==s.base&&it.user.id==s.user.id}
  rememberAccounts()
  val a=try{Api(s.base,s.key,trustContext=if(s.embedded)app else null)}catch(t:Exception){
   account=null;alerts(false);loginSuccess=false;loginNote=loginProblem(t);return
  }
  api=a;names.accept(s.user);loadIcons()
  if(!same)cleanGrants()
  if(!same)runTask(true){
   val prefix=s.scope+"draft."
   val saved=withContext(disk){
    val grants=app.readGrants()
    store.ids(prefix).mapNotNull{id->
     runCatching{id.removePrefix(prefix) to store.read(id).decodeDraft(grants,app.vault,id)}.getOrNull()
    }
   }
   if(a===api)saved.forEach{(k,d)->if(k !in draftMap)draftMap[k]=d}
  }
  guide=!Lab.testing&&needsGuide(s)
  runTask(true){
   val obj=withContext(disk){JSONObject(store.read(s.scope+"localLabels").ifBlank{"{}"})}
   if(api===a)names.labels(obj.keys().asSequence().associateWith{obj.s(it)}+names.aliases)
  }
  runTask(true){
   val data=withContext(disk){listOf("personal","recentEmoji","favoriteEmoji").map{JSONArray(store.read(s.scope+it).ifBlank{"[]"}).strings()}}
   personal=data[0].toSet();recentEmoji=data[1];favoriteEmoji=data[2]
  }
  appUpdates.foreground(started)
  runTask(true){
   val found=io{a.array("plugins/webapp").any{it.s("id")==TALK_PLUGIN}}
   if(api===a)talkEnabled=found
  }
  runTask(true){val raw=io{a.get("users/me")};val full=person(raw);if(full.id==me){names.accept(full);setPushPrefs(raw)}}
  runTask {
    val prefs=io {store.read(s.scope+"integrations").ifBlank{"{}"}.let(::JSONObject)}
    jiraHost=prefs.s("jira");express=prefs.s("express")
    if(jiraHost.isNotEmpty())jira=Api(origin(jiraHost),prefs.s("pat"),true)
    board.restore(prefs)

    val hiddenKey=option("hidden")
    val exclusions=io{store.read(hiddenKey).ifEmpty{store.read(s.scope+"hidden")}}
    if(api===a)hidden=exclusions.split(',').filter{it.isNotBlank()}.toSet()
  }
  if(loaded==null)reloadTeams()
  runTask(true) {
   val cfg=refreshPolicy(a)?:return@runTask
   allowTyping=cfg.optBoolean("EnableUserTypingMessages",true)
   if(!allowTyping)resetTyping()
   allowActivity=cfg.optBoolean("EnableLastActiveTime",false)
   allowMood=cfg.optBoolean("EnableCustomUserStatuses",false)
   if(allowActivity)chat?.let{watch(it.room.peer,true)}
  }
  loadPreferences(a)
  runTask(true){while(currentCoroutineContext().isActive){
   delay(125000)
   if(started&&jira!=null&&(board.options.linkPeople||page=="jira"))board.sync()
  }}
  if(loaded==null)refresh()else{
   acceptRooms(loaded.first,fence.version);updateFolders(loaded.second)
   users((listOf(me)+rooms.map{it.peer}).filter{it.isNotBlank()}.distinct())
   watch(me);rooms.take(20).forEach{watch(it.peer)}
  }
  periodicCheck()
  connect()
 }
 private var teamsFetch:Job?=null
 fun reloadTeams(){
  val a=api?:return
  if(teamsFetch?.isActive==true)return
  teamsFetch=runTask{
   val list=io{a.array("users/me/teams").filter{it.optLong("delete_at")==0L}.map{
    Team(it.getString("id"),it.s("display_name").ifBlank{it.s("name")},it.s("name"))
   }.distinctBy{it.id}}
   if(a!==api)return@runTask
   teams=list
   if(list.isNotEmpty()&&list.none{it.id==team})account?.let{select(it.copy(team=list.first().id))}
  }
 }
 private fun loadPreferences(a:Api){
  runTask(true){
   val rows=io{a.array("users/me/preferences")}
   names.preference(rows.find{it.s("category")=="display_settings"&&it.s("name")=="name_format"}?.s("value").orEmpty())
   saved=rows.filter{it.s("category")=="flagged_post"&&it.s("value")=="true"}.map{it.s("name")}.toSet()
  }
 }
 fun logout(expired:Boolean=false){
   val s=account?:return
   sharing=null
   val next=sessions.filterNot{it.base==s.base&&it.user.id==s.user.id}
   sessions=next;select(next.firstOrNull())
   if(next.isEmpty())rememberAccounts()
   if(expired)return
   processScope.launch(disk){store.removeScope(s.scope)};cleanGrants()
   processScope.launch(Dispatchers.IO){
    runCatching{Api(s.base,s.key,trustContext=if(s.embedded)app else null).use{it.raw("users/logout","POST")}}
   }
 }
 fun active(v:Boolean){
  started=v
  if(v)metered=app.getSystemService(android.net.ConnectivityManager::class.java).isActiveNetworkMetered
  if(v&&(board.options.linkPeople||page=="jira"))board.sync()
  appUpdates.foreground(v&&api!=null)
  if(v){app.getSystemService(NotificationManager::class.java).cancel(4);checkPermission();connect();if(gap!=null&&live){recoveryRetries=0;syncNotices()};visibleIds.keys.forEach{watch(it)};chat?.let{watch(it.room.peer);posts.take(20).forEach{p->watch(p.uid)}};if(rooms.isNotEmpty()){rememberGap();refresh();reload();scheduleCheck(true)}}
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
  if(notBefore>elapsed()){scheduleCheck();return}
  updates=scope.launch{delay(750);refresh()}
 }
 private fun receive(e:JSONObject){
  val d=e.o("data");val ev=e.s("event")
  when(ev){
   TALK_EVENT->{
    val m=meeting?:return
    val link=meetingLink(d.s("meeting_url"))?:return
    if(m.state===chat&&m.state.room.id==e.o("broadcast").s("channel_id")&&m.state.root==d.s("root_id")&&m.url==null&&!m.failed)
     meeting=when{m.pending->m.copy(candidate=link);m.done->m.copy(url=link);else->m}
   }
   "post_acknowledgement_added","post_acknowledgement_removed","custom_io.github.686f6c61.read-receipts_read"->{
    val ch=e.o("broadcast").s("channel_id").ifEmpty{d.s("channel_id")}.ifEmpty{chat?.room?.id.orEmpty()}
    val dm=rooms.find{it.id==ch}?.let{Direct.of(it,me)}?:return
    receipts.event(dm,e,posts+listOfNotNull(latest[ch]))
   }
   "hello"->{if(started&&board.options.linkPeople)board.sync();watchdog?.cancel();live=true;recoveryRetries=0;if(gap!=null||waiting.isNotEmpty()||rooms.isEmpty()&&!listBusy)scheduleCheck(true) else if(baseline!=null)checkpoint();if(retry>1&&started){checked.clear();visibleIds.keys.forEach{watch(it)};refresh();reload();loadIcons();chat?.let{watch(it.room.peer)}};retry=1}
   "posted","post_edited","post_deleted"->{
    val p=runCatching{post(JSONObject(d.s("post")))}.getOrNull()?:return
    if(ev=="post_deleted"||p.deleted){
     fence.confirm(p.ch)
     waiting.remove(p.id)
     cards.remove(scope,p.ch,p.id)
     erase(p);if(started)soon()else scheduleCheck(p.root.isNotEmpty());return
    }
    if(p.id in tombstones)return
    if(ev=="post_edited"){
     val queued=waiting.remove(p.id)
     val room=rooms.find{it.id==p.ch}
     if(room!=null)cards.revise(scope,p,noticeText(effectiveMode,room,p,author(p),standard.table,people,look.attachments).body)
     if(queued!=null)incoming(p,queued.second)
    }
    if(ev=="posted"){
     val room=rooms.firstOrNull{it.id==p.ch}
     if(room!=null&&(p.root.isBlank()||flat(room))&&p.time>room.seen)fence.posted(p.ch,p.time)
     if(p.root.isNotEmpty())missedThread=true
    }
    if(ev=="posted"&&p.uid!=me){
     val mentioned=runCatching{JSONArray(d.s("mentions")).strings().contains(me)}.getOrDefault(false)
     incoming(p,mentioned,hint=d.s("sender_name"))
     if(background&&!started&&cards.pending&&checkpointJob?.isActive!=true)checkpointJob=scope.launch{
      delay(6500)
      if(cards.pending&&!started)scheduleCheck()
     }
    }
    if(!started)return
    if(rooms.none{it.id==p.ch}){soon();return}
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
    if(user.id in people)names.accept(user)
    if(user.id==me&&raw.has("notify_props"))setPushPrefs(raw)
   }
   "added_to_team","leave_team","team_updated","team_deleted","team_restored"->reloadTeams()
   "emoji_added","emoji_deleted"->loadIcons()
   "user_removed"->{if(d.s("user_id")==me){val ch=d.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")};revoke(ch)};soon()}
   "channel_viewed","multiple_channels_viewed","post_unread"->{
    if(!ownSignal(e,me))return
    val ids=readSignals(e,me)
    val known=rooms.mapTo(hashSetOf()){it.id}
    ids.filter{it in known}.forEach{fence.change(it,ev=="post_unread")}
    scheduleCheck()
   }
   "channel_member_updated","user_added","direct_added","group_added"->if(started)soon()else scheduleCheck()
   "sidebar_category_updated","sidebar_category_created","sidebar_category_order_updated","sidebar_category_deleted"->soon()
   "preferences_changed","preferences_deleted"->{api?.let{loadPreferences(it)};soon()}
   "config_changed"->{policyRevision++;allowVideoFrame=false;allowTransfer=false;names.server(null);policyReady=false;api?.let{a->runTask(true){refreshPolicy(a)}}}
   "channel_deleted"->{val ch=d.s("channel_id").ifBlank{e.o("broadcast").s("channel_id")};if(ch.isNotBlank())revoke(ch);soon()}
   "thread_read_changed","thread_updated"->{
    if(e.o("broadcast").s("user_id").let{it.isNotBlank()&&it!=me})return
    missedThread=true;scheduleCheck(true)
    if(started&&tab==1)soon()
   }
   "channel_updated"->soon()
  }
 }
 internal var quiet by mutableStateOf(QuietSettings(config))
  private set
 fun pauseAlerts(minutes:Int){quiet.pause(minutes);if(minutes>0)clearNotices()}
 private val cards=ChatNotifications(app)
 private val actions=mutableSetOf<String>()
 internal suspend fun notificationAction(i:Intent){
  val tag=i.getStringExtra("tag")?:return
  val nm=app.getSystemService(android.app.NotificationManager::class.java)
  val id=i.getStringExtra("room")?:return
  val root=i.getStringExtra("root").orEmpty()
  val reply=i.getBooleanExtra("reply",false)
  val text=if(reply)android.app.RemoteInput.getResultsFromIntent(i)?.getCharSequence("answer")?.toString()?.trim().orEmpty() else ""
  if(!look.actions||reply&&effectiveMode!=NoticeMode.FULL)return
  if(reply&&(text.isBlank()||text.length>16383))return
  if(!actions.add(tag))return
  try{
   withTimeout(2500){while(loading||rooms.isEmpty())delay(60)}
   val a=api?:return
   if(!look.actions||reply&&effectiveMode!=NoticeMode.FULL)return
   if(nonce.isEmpty()||nonce!=i.getStringExtra("nonce")||rooms.none{it.id==id}||!alerts)return
   val at=i.getLongExtra("at",0)
   if(nm.activeNotifications.none{it.tag==tag&&it.id==2&&it.notification.`when`==at})return
   val t=team;val uid=me
   val inline=rooms.any{it.id==id&&flat(it)}
   val sent=io{
    if(reply)post(JSONObject(a.raw("posts","POST",obj("channel_id" to id.seg(),"root_id" to root,"message" to text,"pending_post_id" to uid+":"+UUID.randomUUID()),5)))
    else{
     if(root.isBlank())a.confirmChannel(id,inline,5)
     else a.raw("users/me/teams/"+t.seg()+"/threads/"+root.seg()+"/read/"+threadBoundary(at),"PUT",deadline=5)
     null
    }
   }
   if(a!==api)return
   if(sent!=null&&started)upsert(sent)
   if(nm.activeNotifications.any{it.tag==tag&&it.id==2&&it.notification.`when`==at}){
    nm.cancel(tag,2);cards.dismiss(tag)
   }
   scheduleCheck(root.isNotBlank())
  }catch(_:Exception){
   if(nonce==i.getStringExtra("nonce"))app.simpleNotice("Действие не подтверждено. Проверьте переписку.",3)
  }finally{actions.remove(tag)}
 }
 internal fun dismissNotice(tag:String){cards.dismiss(tag)}
 private var userPush=""
 internal var policyReady by mutableStateOf(false)
  private set
 private var userReady=false
 private var gap:Map<String,Room>?=null
 private var needsRooms=false
 private var recoveryJob:Job?=null
 private var watchdog:Job?=null
 private val fence=ReadFence()
 private var baseline:Map<String,Room>?=null
 private var checkJob:Job?=null
 private var statusProbeAt=0L
 private var lastAttempt=0L
 private var notBefore=0L
 private var pendingCheck=false
 private var threadCheck=false
 private var lastThreadCheck=0L
 private var threadSince=0L
 private var threadJob:Job?=null
 private var missedThread=false
 private var runningBackup=false
 internal var syncAt by mutableLongStateOf(0L)
  private set
 internal var syncProblem by mutableStateOf(false)
  private set
 private fun elapsed()=android.os.SystemClock.elapsedRealtime()
 private fun checkingAllowed()=started||((background||runningBackup)&&alerts&&allowed)
 private fun scheduleCheck(threads:Boolean=false){
  if(!checkingAllowed()||api==null)return
  pendingCheck=true
  threadCheck=threadCheck||threads
  if(checkJob?.isActive==true)return
  checkJob=scope.launch{
   while(pendingCheck&&checkingAllowed()){
    delay(350)
    delay((maxOf(lastAttempt+3000L,notBefore)-elapsed()).coerceAtLeast(0))
    if(!checkingAllowed())break
    if(elapsed()<notBefore)continue
    if(listBusy||syncing?.isActive==true){delay(650);continue}
    pendingCheck=false
    lastAttempt=elapsed()
    if(ws==null&&reconnect?.isActive!=true)connect()
    if(threadCheck||missedThread||elapsed()-lastThreadCheck>=300000L||cards.roots.isNotEmpty()||topics.any{it.unread>0}){
     threadCheck=false
     checkThreads()
    }
    if(alerts&&allowed){
     rememberGap()
     syncNotices(membership=true)
    }else if(started)refresh()
   }
  }
 }
 internal fun verifyConnection(){
  checkPermission()
  if(!live&&reconnect?.isActive!=true)connect()
  scheduleCheck(true)
 }
 internal suspend fun backupCheck(){
  while(loading)delay(100)
  if(account==null){NoticeBackup.configure(app,false);return}
  if(!alerts||!app.canNotify()||runningBackup)return
  if((background||started)&&live&&syncAt>0&&elapsed()-lastAttempt<120000L)return
  runningBackup=true
  try{
   while(listBusy)delay(100)
   scheduleCheck(true)
   checkJob?.join()
   syncing?.join()
   threadJob?.join()
   delay(900)
  }finally{runningBackup=false}
 }
 private fun periodicCheck(){
  scope.launch{
   while(isActive){
    // Wakes only while the process is scheduled. No wake lock or exact alarms.
    delay(30000)
    if(!checkingAllowed())continue
    val pending=cards.pending||gap!=null||waiting.isNotEmpty()||rooms.any{it.unread>0}||topics.any{it.unread>0}
    val interval=checkInterval(started,pending)
    if(elapsed()-lastAttempt>=interval)scheduleCheck()
   }
  }
 }
 private fun checkThreads(){
  val a=api?:return
  val t=team
  if(t.isBlank())return
  if(threadJob?.isActive==true||topicBusy||elapsed()-lastThreadCheck<3000){threadCheck=true;return}
  lastThreadCheck=elapsed()
  val before=topics.associateBy{it.root.id}
  val roots=cards.roots+before.filterValues{it.unread>0}.keys
  val since=threadSince.takeIf{it>0}?:syncAt
  val requestAt=System.currentTimeMillis()
  missedThread=false
  threadJob=runTask(true){
   val response=io{a.get("users/me/teams/"+t.seg()+"/threads?per_page=60&extended=false")}
   if(a!==api||t!=team)return@runTask
   val rows=response.a("threads").rows().associateBy{it.s("id").ifBlank{it.o("post").s("id")}}
   val checked=rows.toMutableMap()
   // A tracked discussion can be older than page 1. Never interpret absence as a read.
   for(root in (roots-rows.keys).take(4)){
    val data=try{io{a.get("users/me/teams/"+t.seg()+"/threads/"+root.seg())}}
      catch(e:CancellationException){throw e}catch(_:Exception){continue}
    if(data.s("id")==root)checked[root]=data
   }
   if(a!==api||t!=team)return@runTask
   val changes=mutableMapOf<String,Pair<Int,Long>>()
   val boundaries=mutableMapOf<Conversation,Long>()
   val missed=mutableListOf<JSONObject>()
   for((root,row) in checked){
    if(root.isBlank()||!row.has("unread_replies"))continue
    val seen=row.optLong("last_viewed_at")
    val last=row.optLong("last_reply_at")
    val unread=maxOf(row.optInt("unread_replies"),row.optInt("unread_mentions"))
    val old=before[root]
    if(old!=null&&(seen<old.viewed||last<old.lastReply))continue
    val boundary=if(unread==0)maxOf(seen,last)else seen
    val channel=row.o("post").s("channel_id").ifBlank{old?.root?.ch.orEmpty()}
    if(channel.isNotBlank()&&boundary>0){
     boundaries[Conversation(channel,root)]=boundary
     prune(channel,root,boundary)
    }
    if(since>0&&unread>0&&last>maxOf(since,seen)&&row.has("post"))missed.add(row)
    changes[root]=unread to seen
   }
   topics=topics.map{topic->
    val change=changes[topic.root.id]
    if(change==null||before[topic.root.id]!=topic)topic else topic.copy(unread=change.first,viewed=change.second)
   }
   cards.reconcileOrphans(nonce,rooms,topics,boundaries)
   if(!alerts||!allowed||!policyReady||!userReady)return@runTask
   for(row in missed.take(4)){
    if(api!==a||!alerts||!allowed)return@runTask
    recoverReplies(a,row,since)
   }
   threadSince=requestAt
  }
 }
 private fun newRoomBoundary(room:Room):Room? {
  if(config.getString("noticeOwner","")!=nonce)return null
  val since=recoveryStart(config.getLong("noticeCheckpoint",0),System.currentTimeMillis())
  return if(since==0L)null else room.copy(time=since,mentions=0)
 }
 private suspend fun recoverReplies(a:Api,row:JSONObject,since:Long){
  val parent=row.o("post")
  val channel=parent.s("channel_id")
  val root=parent.s("id")
  if(root.isBlank()||parent.optLong("delete_at")>0||root in tombstones)return
  val r=rooms.firstOrNull{it.id==channel}?:return
  if(flat(r)||r.muted||noticeRule(r,userPush)=="none"||presence[me]=="dnd")return
  val mentions=row.optInt("unread_mentions")>0
  val ordinary=deliveryFor(r,root,false)
  val mention=deliveryFor(r,root,true)
  val full=ordinary in setOf(Delivery.ALL,Delivery.SILENT)||ordinary==Delivery.DEFAULT&&
    (noticeRule(r,userPush)=="all"||r.kind in setOf("D","G"))
  if(!full&&(!mentions||mention==Delivery.OFF))return
  val last=row.optLong("last_reply_at")
  val edge=maxOf(since,row.optLong("last_viewed_at"))
  val items=io{page(a.get("posts/"+root.seg()+"/thread?perPage=24&direction=up"))}
  if(a!==api||!alerts||!allowed||!policyReady||!userReady||!checkingAllowed())return
  val current=rooms.firstOrNull{it.id==channel}?:return
  val read=topics.firstOrNull{it.root.id==root}?.viewed?:0L
  if(current.muted||flat(current)||root in tombstones||read>=last||noticeRule(current,userPush)=="none")return
  val batch=items.filter{it.root==root&&it.ch==channel&&it.uid!=me&&it.time>maxOf(edge,read)&&it.time<=last&&
    !it.deleted&&it.id !in tombstones}.take(row.optInt("unread_replies").coerceIn(1,8))
  if(batch.isEmpty())return
  if(full)batch.asReversed().forEach{incoming(it,false,false)}
  else if(batch.none{deliveredMentions.get(it.id)==true}&&deliveryFor(current,root,true)!=Delivery.OFF&&presence[me]!="dnd"){
   cards.mentionSummary(scope,nonce,current.copy(time=last),effectiveMode,mention==Delivery.SILENT,look,accountLabel(),root)
  }
 }
 private fun prune(ch:String,root:String,at:Long){
  waiting.entries.removeAll{(_,v)->v.first.ch==ch&&v.first.time in 1..at&&
   (v.first.root==root||root.isEmpty()&&rooms.any{it.id==ch&&flat(it)})}
  cards.through(scope,ch,root,at)
 }
 // A partial channel index is not evidence that local drafts should be erased.
 private suspend fun confirmMissing(a:Api,fresh:List<Room>,uid:String){
  if(rooms.size==0)return
  val ids=fresh.mapTo(hashSetOf()){it.id}
  val missing=rooms.filterNot{it.id in ids}
  if(missing.isEmpty())return
  if(missing.size>8){
   // Verify a large index change without fanning out into hundreds of GETs.
   val tid=team
   val current=io{a.array("users/me/teams/"+tid.seg()+"/channels/members")}
    .filter{it.s("user_id")==uid}.mapTo(hashSetOf()){it.s("channel_id")}
   if(!current.containsAll(ids)||missing.any{it.id in current}||current.isEmpty())throw IOException("Partial channel index")
   return
  }
  for(r in missing){
   val gone=try{
    io{
     a.get("channels/"+r.id.seg()+"/members/"+uid.seg())
     a.get("channels/"+r.id.seg()).optLong("delete_at")>0
    }
   }catch(e:Remote){if(e.status==403||e.status==404)true else throw e}
   if(!gone)throw IOException("Incomplete channel listing")
  }
 }
 private fun acceptRooms(input:List<Room>,version:Long){
  val old=rooms.associateBy{it.id}
  val superseded=input.filter{fence.token(it.id)>version}.mapTo(hashSetOf()){it.id}
  val next=input.map{fence.merge(old[it.id],it,version)}
  rooms=next
  for(r in next){
   if(r.muted||r.push=="none"){clearNotice(r.id);continue}
   if(r.id in superseded||fence.unverified(r.id))continue
   val through=if(r.unread==0)maxOf(r.seen,r.mainTail(flat(r)))else r.seen
   if(through>0&&(cards.pending||waiting.isNotEmpty()))prune(r.id,"",through)
  }
  if(next.none{it.unread>0})app.getSystemService(NotificationManager::class.java).cancel(4)
  cards.reconcileOrphans(nonce,next.filterNot{it.id in superseded||fence.unverified(it.id)},topics)
  syncAt=System.currentTimeMillis()
  lastAttempt=elapsed()
  syncProblem=false
  if(baseline==null&&next.isNotEmpty()){
   baseline=next.associateBy{it.id}
   if(stickyRestart)recoverSticky()
   if(gap==null)checkpoint()
  }
 }
 private fun rememberGap(){
  if(alerts&&allowed&&gap==null)gap=baseline?:rooms.takeIf{it.isNotEmpty()}?.associateBy{it.id}
 }
 private fun clearNotice(ch:String,root:String?=null){
  waiting.entries.removeAll{(_,v)->v.first.ch==ch&&(root==null||v.first.root==root)}
  cards.clear(ch,root)
 }
 private fun clearNotices(){
  cards.clearAll();waiting.clear();app.getSystemService(android.app.NotificationManager::class.java).cancel(4)
 }
 private fun deliveryFor(r:Room,root:String,at:Boolean):Delivery{
  if(root.isNotEmpty()&&root in mutedThreads&&!flat(r))return Delivery.OFF
  val relevant=mutableSetOf<String>()
  if(smart.notify.keys.any{it.startsWith("folder.")}){
   smart.project(folders).filterTo(mutableListOf()){it.editable&&r.id in it.ids}.forEach{relevant.add(it.id)}
   if(!hideJira&&r.kind=="D"&&r.peer in board.links)relevant.add("jira")
   if(r.kind=="D"&&people[r.peer]?.bot==true)relevant.add("bots")
  }
  val policy=noticeRule(r,userPush)
  val governed=if(policy==r.push)r else r.copy(push=policy)
  return smart.delivery(governed,root.isNotBlank()&&!flat(r),at,relevant,started,page=="chat"&&inCurrent(r.id,root),quiet.muted(),System.currentTimeMillis())
 }
 private fun incoming(p:Post,mentioned:Boolean,queue:Boolean=true,hint:String=""){
  val a=api?:return
  if(quiet.muted()&&p.ch !in smart.bypass){delivered.put(p.id,true);return}
  if(!alerts||!allowed||p.id.isEmpty()||p.uid==me||p.deleted||p.id in tombstones||delivered.get(p.id)==true)return
  val r=rooms.firstOrNull{it.id==p.ch}
  if(r!=null&&p.time>0&&p.time<=(if(p.root.isEmpty()||flat(r))r.seen else topics.firstOrNull{it.root.id==p.root}?.viewed?:0L)){delivered.put(p.id,true);return}
  if(r==null||!userReady||!policyReady||presence[me]==null&&queue){
   if(queue){
    if(waiting.size>=80)waiting.remove(waiting.keys.first())
    val full=effectiveMode.textVisible
    waiting[p.id]=p.copy(text=if(full)p.summary(500) else "",cards=emptyList(),files=if(full)p.files.take(2) else emptyList(),reacts=emptyMap()) to mentioned
    syncNotices()
   }
   return
  }
  delivered.put(p.id,true)
  if(mentioned)deliveredMentions.put(p.id,true)
  val rule=noticeRule(r,userPush)
  val decision=deliveryFor(r,p.root,mentioned)
  if(decision==Delivery.OFF||rule=="none")return
  val deliverAll=decision==Delivery.ALL||decision==Delivery.SILENT
  if(!shouldNotify(r.copy(push=if(deliverAll)"all" else rule),p,me,mentioned,presence[me]?:"unknown",false))return
  if(!app.canNotify())return
  val sender=people[p.uid]?.name.orEmpty()
  val content=noticeText(effectiveMode,r,p,sender,standard.table,people,look.attachments)
  cards.add(scope,a,nonce,r,p,if(flat(r))"" else p.root,effectiveMode,sender,content,images.get("users/"+p.uid+"/image_256"),names.resolver(),decision==Delivery.SILENT,look,accountLabel())
 }
 private fun setPushPrefs(user:JSONObject){
  if(user.s("id")!=me)return
  val push=user.o("notify_props").s("push")
  if(userReady&&push=="none"&&userPush!=push)clearNotices()
  userPush=push;userReady=true
 }
 private fun applyFilePolicy(cfg:JSONObject){
  val attachments=cfg.optBoolean("EnableFileAttachments",true)
  val uploads=attachments&&cfg.optBoolean("EnableMobileFileUpload",true)
  mobileDownloadBlocked=!attachments||!cfg.optBoolean("EnableMobileFileDownload",true)
  allowVideoFrame=!mobileDownloadBlocked
  allowTransfer=uploads&&!mobileDownloadBlocked
  maxFile=cfg.optLong("MaxFileSize",100L*1024*1024).coerceAtLeast(0)
  maxFiles=if(uploads)cfg.optInt("MaxFileCount",10).coerceIn(0,100)else 0
 }
 private suspend fun refreshPolicy(a:Api):JSONObject?{
  val revision=policyRevision
  val cfg=io{a.get("config/client?format=old")}
  if(api!==a||revision!=policyRevision)return null
  applyFilePolicy(cfg)
  names.server(cfg)
  val hidden=cfg.s("PushNotificationContents").lowercase() in setOf("generic","generic_no_channel")
  if(hidden&&!limitedPreview)cards.clearAll()
  limitedPreview=hidden;policyReady=true
  return cfg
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
  if(elapsed()<notBefore){scheduleCheck();return}
  syncing=runTask(true){
   delay(310)
   var failed=false
   val previous=gap
   val fetch=previous!=null||needsRooms||waiting.values.any{w->rooms.none{it.id==w.first.ch}}
   needsRooms=false
   try{
    if(!policyReady&&refreshPolicy(a)==null)throw IOException("Stale server settings")
    if(!userReady)setPushPrefs(io{a.get("users/me")})
    if(presence[me]==null||previous!=null&&elapsed()-statusProbeAt>=120000L){
     statusProbeAt=elapsed()
     val version=versions[uid]
     val self=try{io{JSONArray(a.raw("users/status/ids","POST",JSONArray(listOf(uid)))).rows().find{it.s("user_id")==uid}}}
      catch(e:CancellationException){throw e}catch(_:Exception){null}
     if(self!=null&&version==versions[uid])updatePresence(self)
    }
    val revision=folderVersion
    val stamp=fetchId
    if(fetch){
     val version=fence.version
     val fresh=io{a.loadRooms(tid,uid,flatDM,sidebarNeeded=membership&&started&&previous==null)}
     confirmMissing(a,fresh.first,uid)
     if(stamp!=fetchId||listBusy){needsRooms=true;scheduleCheck();return@runTask}
     if(stamp==fetchId){
      val before=rooms
      acceptRooms(fresh.first,version)
      if(revision==folderVersion&&!savingFolder&&fresh.second!=null)updateFolders(fresh.second)
      val ids=rooms.mapTo(hashSetOf()){it.id}
      before.filterNot{it.id in ids}.forEach{revoke(it.id)}
      rooms.filter{it.muted||it.push=="none"}.forEach{clearNotice(it.id)}
     }
     if(previous!=null&&gap===previous){
      val missed=rooms.filter{room->
       val old=previous[room.id]?:newRoomBoundary(room)
       old!=null&&noticeRule(room,userPush)!="none"&&
        (canRecover(room,old.time,userPush)||deliveryFor(room,"",false) in setOf(Delivery.ALL,Delivery.SILENT)&&canRecover(room.copy(push="all"),old.time,userPush))
      }.sortedWith(compareByDescending<Room>{it.mentions>0}.thenByDescending{it.kind=="D"}.thenByDescending{it.time})
      var extraMissed=missed.size>36
      val checkedRooms=rooms.associateBy{it.id}
      for((index,room) in missed.take(36).withIndex()){
       if(recovered[room.id]==room.time)continue
       if(index>0)delay(if(index%12==0)1300 else 120)
       if(!alerts||!allowed||gap!==previous)break
       val old=previous[room.id]?:newRoomBoundary(room)?:continue
       val items=try{io{page(a.get("channels/"+room.id.seg()+"/posts?per_page="+room.unread.coerceIn(24,60)+"&collapsedThreads=false&skipFetchThreads=true"))}}
       catch(e:CancellationException){throw e}
       catch(e:Remote){if(e.status==403||e.status==404)clearNotice(room.id) else failed=true;continue}
       catch(_:Exception){failed=true;continue}
       if(gap!==previous)break
       recovered[room.id]=room.time
       val current=rooms.find{it.id==room.id}?:continue
       if(noticeRule(current,userPush)=="none")continue
       if(current.seen>room.seen||current.muted||current.unread<=0)continue
       val restored=recoveredPosts(room,old.time,uid,items.filter{it.root.isEmpty()||flat(current)}).filter{it.id !in tombstones}
       val ordinary=deliveryFor(current,"",false)
       val mentionRule=deliveryFor(current,"",true)
       // A count cannot identify the author, text or thread. Prefer the actual event when available.
       val known=waiting.values.any{it.first.ch==room.id&&it.second}||
        restored.any{delivered.get(it.id)==true&&deliveredMentions.get(it.id)==true}
       val unseen=restored.filter{delivered.get(it.id)!=true}
       val possible=unseen.filter{deliveryFor(current,it.root,true)!=Delivery.OFF}
       if(!known&&possible.isNotEmpty()&&presence[me]!="dnd"&&app.canNotify()&&
          needsMentionSummary(room,old,userPush,ordinary,mentionRule)&&
          possible.any{deliveryFor(current,it.root,false)==Delivery.OFF||noticeRule(current,userPush)!="all"}){
        val quietSummary=mentionRule==Delivery.SILENT||possible.any{deliveryFor(current,it.root,true)==Delivery.SILENT}
        cards.mentionSummary(scope,nonce,current,effectiveMode,quietSummary,look,accountLabel())
       }
       if(room.unread>restored.size&&restored.isNotEmpty()&&room.kind in listOf("D","G"))extraMissed=true
       for(p in restored){
        val queued=waiting.remove(p.id)
        incoming(p,queued?.second==true,false)
       }
      }
      if(!failed&&gap===previous){
       if(extraMissed&&smart.notify.values.none{it!=Delivery.DEFAULT}&&(!started||smart.foreground)&&smart.pauses.none{it.value>System.currentTimeMillis()}&&!quiet.muted()&&presence[me]!="dnd"&&app.canNotify())app.simpleNotice("Есть и другие непрочитанные сообщения. Откройте MatterFlow.",4)
       baseline=checkedRooms
       gap=null;recovered.clear();checkpoint()
      }
     }
    }
    drainWaiting()
    if(fetch&&!failed)waiting.entries.removeAll{(_,value)->rooms.none{it.id==value.first.ch}}
   }catch(e:CancellationException){throw e}
   catch(e:Exception){
    failed=true;syncProblem=true
    notBefore=elapsed()+retryDelay(recoveryRetries,(e as? Remote)?.retryMillis?:0L)
    if(fetch)needsRooms=true
    if(e is Remote&&e.status==401){
     clearNotices();notBefore=elapsed()+300000L;return@runTask
    }
    drainWaiting()
   }
   finally{
    if(api===a&&alerts&&allowed){
     syncing=null
     if(failed)syncProblem=true
     if(failed){
      if(recoveryRetries<6&&(background||started)){
       val waitMillis=maxOf(notBefore-elapsed(),retryDelay(recoveryRetries++))
       recoveryJob?.cancel()
       recoveryJob=scope.launch{delay(waitMillis);if(api===a&&checkingAllowed())scheduleCheck()}
      }
     }else{
      recoveryRetries=0
      if(needsRooms||waiting.isNotEmpty()||gap!=null&&gap!==previous&&live)scheduleCheck()
     }
    }
   }
  }
 }
 private var recoveryRetries=0
 private val recovered=mutableMapOf<String,Long>()
 private fun revoke(id:String){
  receipts.forget(id);fence.forget(id)
  clearNotice(id)
  if(id.isEmpty())return
  if(peekId==id)peekId=""
  if(sideId==id)setSide("")
  if(chat?.room?.id==id||stack.any{it.room.id==id}){stack.clear();backHome();picture=null;playback=null;profile=null}
  rooms=rooms.filterNot{it.id==id};latest.remove(id);history.evictAll()
  discardSources{it.channel==id}
  if(forward?.ch==id)forward=null
  (draftMap.keys+savedDraft.keys).filter{it.startsWith(id+".")}.forEach{
   releaseCaptures(draftMap.remove(it)?.files.orEmpty()+savedDraft.remove(it)?.files.orEmpty())
  }
  topics=topics.filterNot{it.root.ch==id};results=Found();pins=emptyList()
  val prefix=account!!.scope+"draft."+id+"."
  processScope.launch(disk){store.removeScope(prefix)};cleanGrants()
 }
 fun refresh(){
  val a=api?:return;val tid=team;val uid=me
  val revision=folderVersion
  val stamp=++fetchId
  val readVersion=fence.version
  listBusy=true
  runTask {
   try{
    val pair=try{io{a.loadRooms(tid,uid,flatDM)}}catch(e:Remote){
     if(e.status==401&&stamp==fetchId){logout(expired=true);error="Сессия истекла. Войдите заново.";return@runTask};throw e
    }
    if(stamp!=fetchId)return@runTask
    confirmMissing(a,pair.first,uid)
    if(stamp!=fetchId)return@runTask
    val known=pair.first.map{it.id}.toSet()
    rooms.filterNot{it.id in known}.forEach{revoke(it.id)}
    acceptRooms(pair.first,readVersion);if(revision==folderVersion&&!savingFolder)updateFolders(pair.second)
    recoverSticky()
    if(pendingNotice.isNotEmpty()){val id=pendingNotice;pendingNotice="";rooms.find{it.id==id}?.let{open(it,pendingThread,pendingTarget)};pendingThread="";pendingTarget=""}
    val peers=(listOf(me)+rooms.map{it.peer}).filter{it.isNotBlank()}.distinct()
    users(peers)
    watch(me)
    rooms.take(20).forEach{watch(it.peer)}
    if(tab==1)discussions()
   }catch(e:IOException){
    if(stamp==fetchId){
     syncProblem=true
     if(e is Remote&&e.status==429)notBefore=elapsed()+maxOf(e.retryMillis,30000L)
     if(rooms.isEmpty()&&checkingAllowed())scheduleCheck()
    }
    throw e
   }finally{if(stamp==fetchId)listBusy=false}
  }
 }
 fun users(ids:List<String>){
  val a=api?:return
  val missing=ids.filter{it.isNotBlank()&&it !in people&&pendingUsers.add(it)}
  if(missing.isNotEmpty())runTask(true){try{names.accept(io{a.people(missing)})}finally{if(a===api)pendingUsers.removeAll(missing.toSet())}}
 }
 private val permits=kotlinx.coroutines.sync.Semaphore(3)
 var followTail=true;var tailRequest by mutableIntStateOf(0)
 suspend fun loadPreview(r:Room){
  val a=api?:return
  val inline=flat(r)
  val mode=eventMode
  val stamp="${r.time}/$inline/$mode"
  fun fresh()=previewStamps.get(r.id)==stamp||latest[r.id]?.let{it.time>=r.time&&!it.hiddenEvent(mode)&&(inline||it.root.isEmpty())}==true
  if(fresh())return
  // Avoid starting a request for rows that only flash by during a fling.
  delay(110)
  permits.acquire()
  try{
   if(fresh()||api!==a)return
   val p=io{
    val route="channels/"+r.id.seg()+"/posts?collapsedThreads="+!inline+"&skipFetchThreads=true"
    var cursor=""
    repeat(3){n->
     val size=if(n==0)1 else 16
     val batch=page(a.get(route+"&per_page="+size+cursor))
     batch.firstOrNull{it.ch==r.id&&(inline||it.root.isEmpty())&&!it.hiddenEvent(mode)}?.let{return@io it}
     if(batch.size<size)return@io null
     cursor="&before="+batch.last().id.seg()
    }
    null
   }
   if(a===api&&inline==flat(r)&&mode==eventMode&&rooms.any{it.id==r.id&&it.time==r.time}){
    previewStamps.put(r.id,stamp)
    if(p!=null){
     if((latest[r.id]?.time?:0)<=p.time||latest[r.id]?.hiddenEvent(mode)==true)latest[r.id]=if(p.id in tombstones)p.tombstone()else p
     users(p.participants())
    }
   }
  }catch(e:CancellationException){throw e}catch(_:Exception){}finally{permits.release()}
 }
 var talkEnabled by mutableStateOf(false)
 var talkBusy by mutableStateOf(false)
 internal var meeting by mutableStateOf<Meeting?>(null)
 fun canMeet(state:ChatState)=talkEnabled&&state===chat&&rooms.any{it.id==state.room.id}&&
  (state.root.isEmpty()||posts.any{it.id==state.root&&it.root.isEmpty()&&!it.deleted})
 fun startMeeting(sound:Boolean){
  val request=meeting?:return
  val a=api?:return
  if(talkBusy||request.done||request.pending||!canMeet(request.state))return
  val state=request.state
  talkBusy=true;meeting=request.copy(pending=true)
  runTask{
   try{
    val link=io{a.createMeeting(state.room.id,state.root,sound)}
    val active=meeting
    if(active?.state===state&&active.pending&&canMeet(state))
     meeting=request.copy(done=true,url=link?:active.candidate)
   }catch(e:CancellationException){throw e}
   catch(e:Exception){if(meeting?.state===state)meeting=request.copy(done=true,failed=true)}
   finally{if(a===api)talkBusy=false}
  }
 }
 fun channelLink(r:Room):String?{
  if(r.kind !in listOf("O","P")||!r.name.matches(Regex("[a-zA-Z0-9_-]+")))return null
  val slug=teams.find{it.id==team}?.slug?.takeIf{it.matches(Regex("[a-zA-Z0-9_-]+"))}?:return null
  return (account?.base?:return null)+"/"+slug+"/channels/"+r.name
 }

 var peekId by mutableStateOf("")
 var sideId by mutableStateOf("")
 var sideRows by mutableStateOf(emptyList<Post>())
 fun setSide(id:String){
  if(id.isNotEmpty()&&rooms.none{it.id==id})return
  if(sideId.isNotBlank())persist(sideId+".")
  sideId=id;sideRows=emptyList();peekId=""
 }
 internal fun acceptSide(room:Room,before:List<Post>,batch:List<Post>){
  if(rooms.none{it.id==room.id})return
  val fresh=reconcile(batch,before,sideRows.filter{it.ch==room.id},true)
  sideRows=fresh.map{if(it.id in tombstones)it.tombstone()else it}.take(80)
  users(sideRows.flatMap{it.participants()})
 }
 fun swapSide(){
  val target=rooms.find{it.id==sideId}?:return
  val old=chat?.room?:return
  if(old.id==target.id)return
  setSide(old.id)
  open(target)
 }
 fun open(r:Room,root:String="",target:String="",push:Boolean=false,restore:ChatState?=null){
  if(flat(r)&&root.isNotBlank()){open(r,target=target.ifBlank{root});return}
  meeting=null;peekId=""
  val old=chat
  old?.photoEditor=null
  if(folder=="new"&&r.unread>0)keepNew=r.id
  if(old!=null)history.put(key,posts)
  flushDraft()
  if(push&&old!=null){old.unreadLine=divider;old.hasNewer=newer;old.hasOlder=more;stack.add(old)} else if(!push)stack.clear()
  navId++;lookup?.cancel();feed?.cancel()
  followTail=true;chat=restore?:ChatState(r,root,target)
  feedBusy=false;loadFailed=false;refreshAfterPage=false
  page="chat";profile=null;picture=null;resetTyping();jump=target;divider="";more=false;newer=false;searching=false
  if(tab!=2)results=Found();pins=emptyList();members=emptyList();admins=emptySet();memberCount=-1
  posts=history.get(key).orEmpty().filter{it.id !in tombstones||it.deleted}
  val k=key;val scopeId=account!!.scope+"draft."+k
  runTask{
   val current=draftMap[k]?:loadDraft(scopeId)
   if(key!=k)return@runTask
   if(k !in draftMap&&current!=Draft())draftMap[k]=current
   if(draft.missing)error="Некоторые файлы нужно прикрепить повторно"
   val id=draft.pending.takeIf{it.isNotBlank()}?:return@runTask
   val a=api?:return@runTask
   val original=posts.find{it.id==id}?:io{post(a.get("posts/"+id.seg()))}
   val latest=draftMap[k]?:return@runTask
   if(latest.pending==id&&original.ch==r.id&&original.id==id){
    draftMap[k]=latest.copy(pending="",reply=original.takeUnless{it.deleted||id in tombstones})
    persist(k)
   }
  }
  // A null anchor denotes the live end. Replaying the original unread jump would lose that position.
  if(restore!=null&&posts.isNotEmpty()&&(restore.anchor==null||posts.any{it.id==restore.anchor})){
   divider=restore.unreadLine.takeIf{line->posts.any{it.id==line}}.orEmpty()
   more=restore.hasOlder;newer=restore.hasNewer;feedBusy=false;followTail=restore.anchor==null
   if(!newer)reload()
  }else if(restore!=null&&restore.anchor==null)reload(tail=true) else reload(true)
 }
 fun previousRows(s:ChatState)=history.get(s.room.id+"."+s.root).orEmpty()
 fun previousText(s:ChatState)=draftMap[s.room.id+"."+s.root]?.text.orEmpty()
 fun backHome(){
  meeting=null;peekId=""
  keepNew=null
  flushDraft();navId++;feed?.cancel();lookup?.cancel();resetTyping();searching=false;feedBusy=false
  if(chat!=null)history.put(key,posts)
  stack.clear();chat=null;page="home";posts=emptyList();jump="";divider=""
 }
 fun goBack(){
  if(peekId.isNotBlank()&&picture==null&&playback==null&&profile==null){peekId="";return}
  if(page=="home"&&profile==null&&picture==null&&playback==null&&forward==null)tab=0 else back()
 }
 fun back(){
  when{
   playback!=null->playback=null
   picture!=null->picture=null
   profile!=null->profile=null
   forward!=null->forward=null
   page=="issue"->page=board.returnFromIssue()
   page=="invite"->{page="info";lookup?.cancel();searching=false}
   page!="chat"&&page!="home"->{page=if(chat==null)"home" else "chat";lookup?.cancel();searching=false}
   stack.isNotEmpty()->{val prev=stack.removeAt(stack.lastIndex);val rest=stack.toList();open(rooms.find{it.id==prev.room.id}?:prev.room,prev.root,restore=prev);stack.addAll(rest)}
   else->backHome()
  }
 }
 fun reload(initial:Boolean=false,older:Boolean=false,after:Boolean=false,tail:Boolean=false){
  val a=api?:return;val state=chat?:return;val id=state.room.id;val tid=state.root;val epoch=navId
  val opening=initial||!state.loaded&&!tail&&!older&&!after
  if(feedBusy&&!tail){
   if(!older&&!after)refreshAfterPage=true
   return
  }
  if(newer&&!older&&!after&&!tail&&!opening)return
  val request=++requestSequence
  feed?.cancel()
  val before=posts
  val oldPreview=latest[id]
  val pendingAtStart=state.pendingLive.toMap()
  val cursor=if(older)state.previousCursor?:before.lastOrNull()?.id else if(after)state.nextCursor?:before.firstOrNull()?.id else null
  state.openingWindow=opening&&tid.isEmpty()&&(state.focus.isNotEmpty()||state.room.unread>=60)
  val inline=flat(state.room)
  val snapshot=rooms.find{it.id==id}?:state.room
  val around=opening&&tid.isEmpty()&&state.focus.isEmpty()&&state.room.unread>=60
  feedBusy=true;loadFailed=false;feedError=""
  retryDirection=when{older->-1;after->1;tail->2;else->0}
  if(!older)state.fetchedAt=0
  feed=runTask{
   try{
    val page=io{loadWindow(id,tid,inline,if(opening)state.focus else "",around,cursor,after,a::get)}
    if(epoch!=navId||request!=requestSequence)return@runTask
    if(page.redirected.isNotEmpty()){
     open(state.room,page.redirected,state.focus);return@runTask
    }
    val visible=page.rows.map{row->
     val event=state.pendingLive[row.id]
     when{
      row.deleted||row.id in tombstones->row.tombstone()
      event!=null&&(event!==pendingAtStart[row.id]||event.edited&&!row.edited)->event
      else->row
     }
    }
    val seenIds=before.mapTo(HashSet()){it.id}
    val seenPage=visible.mapTo(HashSet()){it.id}
    page.rows.filter{it.deleted&&it.id !in tombstones}.forEach{removed->
     tombstones.add(removed.id)
     state.pendingLive.remove(removed.id)
     purgeFeedPost(removed)
    }
    val gap=!opening&&!tail&&!after&&!older&&tid.isEmpty()&&before.isNotEmpty()&&page.older&&visible.none{it.id in seenIds}
    if(gap&&!followTail){
     // Do not join disconnected slices: keep the old cursor until the user scrolls.
     newer=true;return@runTask
    }
    val replacing=opening||tail||tid.isNotEmpty()||gap
    if(!after){
     more=page.older
     if(replacing||older||!page.older||before.isEmpty())state.previousCursor=page.before
     else more=state.previousCursor!=null
    }
    if(!older){
     // We may have received more socket events than the queue holds while
     // the server was preparing a final page. Continue from its raw edge.
     val lost=state.droppedLiveThrough
     if(lost>0&&lost<=(visible.firstOrNull()?.time?:0))state.droppedLiveThrough=0
     val refill=state.droppedLiveThrough>0
     if(refill&&page.after==null)throw IOException("Unconfirmed live interval")
     newer=page.newer||refill
     state.nextCursor=page.after
    }
    // Only trim the span proved complete by a fresh tail page. Absence on a
    // partial page is never a reason to purge older history or user data.
    val refreshed=if(!older&&!after&&tid.isEmpty()&&page.verifiedTail&&!newer){
     val floor=visible.lastOrNull()?.time?:Long.MAX_VALUE
     fun omitted(p:Post)=!p.deleted&&p.ch==id&&includesPost(inline,"",p)&&p.id !in seenPage&&(!page.older||p.time>floor)
     val stale=before.filter(::omitted)
     val ids=stale.mapTo(hashSetOf()){it.id}
     if(oldPreview!=null&&latest[id]===oldPreview&&omitted(oldPreview)){
      latest.remove(id)
      ids.add(oldPreview.id)
     }
     if(ids.isNotEmpty()){
      // Absence is not a deletion event. Preserve draft body, files and
      // reply ID for revalidation, without sending stale quoted text.
      for(map in listOf(savedDraft,draftMap))for((k,d)in map.toMap()){
       val quote=d.reply?:continue
       if(quote.ch==id&&quote.id in ids)map[k]=d.copy(reply=null,pending=quote.id)
      }
      posts.filterNot{it.id in ids}
     }else posts
    }else posts
    var merged=reconcile(visible,before,refreshed,replacing)
    if(!older){
     // HTTP confirmed these records. Keep only the live tail outside the page.
     for(p in visible)state.pendingLive.remove(p.id)
     if(!newer){
      val arrivals=state.pendingLive.values.filter{it.id !in tombstones&&it.time>=(merged.firstOrNull()?.time?:0)}
      if(arrivals.isNotEmpty())merged=merge(merged,arrivals)
      state.pendingLive.clear()
     }
     state.loaded=true
     if(!newer)state.fetchedAt=snapshot.time.coerceAtLeast(1L)
    }
    posts=merged
    if(tail||gap){jump="";tailRequest++}
    for(p in visible)if(p.follows!=null)following[p.root.ifEmpty{p.id}]=p.follows
    users(visible.flatMap{it.participants()})
    if(opening&&tid.isEmpty()&&state.room.unread>0&&state.focus.isEmpty()){
     divider=posts.lastOrNull{it.time>state.room.seen&&it.uid!=me&&!it.deleted&&!it.hiddenEvent(eventMode)}?.id.orEmpty()
     if(divider.isNotBlank())jump=divider
    }
    if(tid.isEmpty()&&!older&&!newer)posts.firstOrNull{!it.hiddenEvent(eventMode)}?.let{if((latest[id]?.time?:0)<=it.time)latest[id]=it}
   }catch(e:CancellationException){throw e}
   catch(e:Exception){
    if(epoch==navId&&request==requestSequence){
     loadFailed=true
     feedError=when((e as? Remote)?.status){401,403->"Нет доступа";404->"Не найдено";else->"Сбой загрузки"}
     if(e is Remote&&e.status==403&&tid.isEmpty()&&state.focus.isEmpty()){revoke(id);error=problem(e)}
    }
   }finally{
    if(epoch==navId&&request==requestSequence){
     state.openingWindow=false
     feedBusy=false
     if(refreshAfterPage){
      refreshAfterPage=false
      if(!loadFailed&&!newer)scope.launch{if(epoch==navId&&request==requestSequence)reload()}
     }
    }
   }
  }
 }
 private fun finishView(snapshot:Room,token:Long,at:Long){
  val now=rooms.firstOrNull{it.id==snapshot.id}?:return
  if(fence.token(now.id)!=token||!now.samePosition(snapshot)){scheduleCheck();return}
  val updated=now.settled(at,flat(now))
  fence.confirm(now.id)
  rooms=rooms.map{if(it.id==now.id)updated else it}
  prune(now.id,"",updated.seen)
 }
 private val threadWrites=kotlinx.coroutines.sync.Mutex()
 fun read(r:Room,thread:String="",automatic:Boolean=false){
  val a=api?:return;val t=team
  val snapshot=rooms.find{it.id==r.id}?:return
  val token=fence.token(r.id)
  var at=0L
  val state=chat
  val end=posts.firstOrNull()?.time?:0L
  if(automatic){
   if(!started||newer||feedBusy||sharing!=null||jump.isNotBlank()||page!="chat"||
    state==null||state.readRetryAt>0&&elapsed()<state.readRetryAt||state.root!=thread||state.room.id!=r.id||!state.loaded||state.fetchedAt<=0||end<=state.readThrough)return
   if(thread.isBlank()&&!canConfirm(snapshot,flat(snapshot),end,state.fetchedAt))return
   if(thread.isNotBlank()&&topics.any{it.root.id==thread&&(it.lastReply>end||it.viewed>end)})return
   state.readThrough=end;state.readRetryAt=0
  }
  runTask{
   try{
    if(thread.isNotBlank()){
     threadWrites.lock()
     try{
      if(topics.any{it.root.id==thread&&it.viewed>end})return@runTask
      io{a.raw("users/me/teams/"+t.seg()+"/threads/"+thread.seg()+"/read/"+threadBoundary(end),"PUT",deadline=8)}
     }finally{threadWrites.unlock()}
    }else at=io{a.confirmChannel(r.id,flat(snapshot))}
   }catch(e:Exception){
    if(automatic&&state?.readThrough==end){
     state.readThrough=0
     state.readRetryAt=elapsed()+maxOf(5000L,(e as? Remote)?.retryMillis?:0L)
    }
    throw e
   }
   if(a!==api||t!=team)return@runTask
   if(thread.isNotBlank()&&topics.any{it.root.id==thread&&it.lastReply>end})return@runTask
   if(thread.isEmpty())finishView(snapshot,token,at)
   else{
    prune(r.id,thread,end)
    topics=topics.map{if(it.root.id==thread)it.copy(unread=0,viewed=maxOf(it.viewed,threadBoundary(end)))else it}
   }
  }
 }
 fun unread(r:Room){
  val a=api?:return;val uid=me
  val inline=flat(r)
  runTask {
   io{val p=page(a.get("channels/"+r.id.seg()+"/posts?per_page=1&collapsedThreads="+!inline)).first{inline||it.root.isEmpty()}
    a.raw("users/"+uid.seg()+"/posts/"+p.id.seg()+"/set_unread","POST",obj("collapsed_threads_supported" to !inline))}
   if(api!==a)return@runTask
   fence.change(r.id,true)
   refresh()
  }
 }
 var topicBusy by mutableStateOf(false)
 var topicCursor by mutableStateOf("")
 fun discussions(next:Boolean=false){
  val a=api?:return;val t=team
  val before=if(next)topicCursor else ""
  if(topicBusy||next&&before.isEmpty()||t.isEmpty())return
  topicBusy=true
  runTask{
   try{
    val items=io{
     val cursor=if(before.isBlank())"" else "&before="+before.seg()
     a.get("users/me/teams/"+t.seg()+"/threads?per_page=60&extended=true"+cursor).a("threads").rows()
    }
    val rows=items.mapNotNull{v->v.optJSONObject("post")?.let{Topic(post(it),maxOf(v.optInt("unread_replies"),v.optInt("unread_mentions")),v.optInt("reply_count"),v.optLong("last_reply_at"),v.optLong("last_viewed_at"))}}
    val last=items.lastOrNull()?.let{it.s("id").ifBlank{it.o("post").s("id")}}.orEmpty()
    val more=items.size>=60&&last!=before
    val preserve=!next&&topics.size>60&&more&&topics.any{it.root.id==last}
    val merged=if(next)topics+rows else if(preserve)rows+topics.dropWhile{it.root.id!=last}.drop(1)else rows
    if(!preserve)topicCursor=if(more)last else ""
    topics=merged.distinctBy{it.root.id}.filterNot{row->row.root.deleted||row.root.id in tombstones||rooms.any{it.id==row.root.ch&&flat(it)}}
    rows.forEach{following[it.root.id]=true}
    users(rows.flatMap{it.root.participants()})
   }finally{if(a===api)topicBusy=false}
  }
 }
 var personal by mutableStateOf(emptySet<String>())
 var recentEmoji by mutableStateOf(emptyList<String>())
 var favoriteEmoji by mutableStateOf(emptyList<String>())
 private fun saveLocal(id:String,list:Collection<String>){
  val scope=account?.scope?:return
  val text=JSONArray(list.toList()).toString()
  processScope.launch(disk){store.write(scope+id,text)}
 }
 fun word(value:String,add:Boolean){
  if(!validDictionaryWord(value))return
  val lower=value.lowercase()
  if(add&&personal.size>=2000){error="Личный словарь заполнен";return}
  personal=if(add)personal+lower else personal-lower
  saveLocal("personal",personal)
 }
 fun updateEmoji(recent:List<String>,favorites:List<String>){
  recentEmoji=recent.distinct().take(16);favoriteEmoji=favorites.distinct().take(10)
  saveLocal("recentEmoji",recentEmoji);saveLocal("favoriteEmoji",favoriteEmoji)
 }
 fun moveFolder(folder:Folder,other:Folder){
  if(folder.type!="custom"||other.type!="custom")return
  changeFolders{a,uid,t->
   val path="users/"+uid.seg()+"/teams/"+t.seg()+"/channels/categories"
   val current=sidebar(a.get(path),uid,t)
   val order=current.map{it.id}.toMutableList()
   if(folder.id !in order||other.id !in order)throw FolderConflict()
   java.util.Collections.swap(order,order.indexOf(folder.id),order.indexOf(other.id))
   a.raw(path+"/order","PUT",JSONArray(order))
   sidebar(a.get(path),uid,t)
  }
 }
 fun editFolder(folder:Folder?,label:String?){
  if(folder!=null&&folder.type!="custom"||label!=null&&label.length !in 1..64)return
  changeFolders{a,uid,t->
   val path="users/"+uid.seg()+"/teams/"+t.seg()+"/channels/categories"
   if(folder==null){
    a.post(path,obj("type" to "custom","team_id" to t,"user_id" to uid,"display_name" to requireNotNull(label),"channel_ids" to JSONArray()))
   }else{
    val snapshot=a.get(path)
    if(sidebar(snapshot,uid,t).none{it.id==folder.id&&it.type=="custom"&&it.title==folder.title})throw FolderConflict()
    if(label==null)a.raw(path+"/"+folder.id.seg(),"DELETE")
    else{
     val row=snapshot.a("categories").rows().first{it.s("id")==folder.id}
     a.raw(path,"PUT",JSONArray().put(row.put("display_name",label)))
    }
   }
   sidebar(a.get(path),uid,t)
  }
 }
 fun command(){
  if(preparingAttachment||importing)return
  if(draft.missing){error="Проверьте недоступные вложения";return}
  val state=chat?:return;val a=api?:return;val old=draft;val k=key;val t=team
  val scopeId=account!!.scope+"draft."+k
  if(sending||old.pending.isNotEmpty()||old.files.isNotEmpty()||old.reply!=null||old.edit.isNotEmpty()||!old.text.startsWith('/'))return
  sending=true
  runTask{
   try{
    val answer=io{a.post("commands/execute",obj("channel_id" to state.room.id,"team_id" to t,"root_id" to state.root,"command" to old.text))}
    if(draftMap[k]==old){draftMap.remove(k);withContext(disk){store.write(scopeId,"")}}
    error=answer.s("text").take(260).ifBlank{"Команда выполнена"}
   }finally{if(a===api)sending=false}
  }
 }
 fun editDraft(d:Draft,typed:Boolean=false){
  val state=chat?:return
  if(d.reply?.let{it.deleted||it.id in tombstones||it.ch!=state.room.id}==true||d.edit in tombstones){
   editDraft(d.copy(reply=null,edit="",pending=""),typed)
   return
  }
  if(d.files!==draft.files)releaseCaptures(draft.files.filter{old->d.files.none{it.uri==old.uri&&it.copyBytes==null}})
  val updateFiles=d.files!==draft.files||d.missing!=draft.missing
  draftMap[key]=d
  if(updateFiles){writeJob?.cancel();flushDraft()}
  if(typed&&d.text.isNotBlank()&&started&&live&&allowTyping&&page=="chat"&&
     outboundTyping.send(state.room.id,state.root,android.os.SystemClock.elapsedRealtime())){
   ws?.send(obj("action" to "user_typing","seq" to 10,"data" to obj("channel_id" to state.room.id,"parent_id" to state.root)).toString())
  }
  if(!updateFiles){writeJob?.cancel();writeJob=scope.launch{delay(500);flushDraft()}}
 }
 private suspend fun loadDraft(id:String)=withContext(disk){store.read(id).let{if(it.isEmpty())Draft()else it.decodeDraft(app.readGrants(),app.vault,id)}}
 private fun flushDraft(){persist(key);if(sideId.isNotEmpty()&&key!=sideId+".")persist(sideId+".")}
 private fun persist(k:String){
  val s=account?:return
  val d=savedDraft[k]?:draftMap[k]?:return
  if(d.edit.isNotEmpty())return
  val id=s.scope+"draft."+k
  processScope.launch(disk){
   try{
    val grants=if(d.files.isEmpty())emptySet() else app.readGrants()
    val staged=d.stage(app,store,id,grants)
    store.write(id,staged.encodeDraft(grants))
    if(staged.files.size<d.files.size)withContext(Dispatchers.Main){
     if(account?.scope==s.scope&&key==k&&draft.files===d.files&&warnedFiles!=d.files.map{it.vaultId}){
      warnedFiles=d.files.map{it.vaultId}
      error="Временный файл может не сохраниться после перезапуска. Выберите его через «Файлы»."
     }
    }
   }catch(_:Exception){withContext(Dispatchers.Main){if(account?.scope==s.scope)error="Не удалось сохранить черновик на устройстве"}}
  }
 }
 private var warnedFiles=emptyList<String>()
 private var cleanup:Job?=null
 private fun cleanGrants(){
  cleanup?.cancel()
  cleanup=processScope.launch(disk){
   delay(2500)
   val unused=app.readGrants().toMutableSet()
   val orphan=app.vault.listFiles().orEmpty().toMutableSet()
   if(unused.isEmpty()&&orphan.isEmpty())return@launch
   // A document can be attached in several accounts. Keep grants on any read error.
   val all=unused.toSet()
   for(id in store.ids("").filter{it.contains("_draft.")}){
    ensureActive()
    val d=runCatching{store.read(id).decodeDraft(all,app.vault,id)}.getOrNull()?:return@launch
    d.files.forEach{unused.remove(it.uri);it.stored?.let(orphan::remove)}
   }
   orphan.forEach{it.delete()}
   for(uri in unused)runCatching{app.contentResolver.releasePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION)}
 }
 }
 internal fun importShared(r:Room,data:SharedMaterial){
  if(importing||sending||sharing!==data)return
  val s=account?:return
  if(data.items.size>maxFiles){error="Лимит вложений · "+maxFiles;return}
  importing=true
  runTask{
   try{
    val k=r.id+"."
    val initial=draftMap[k]?:loadDraft(s.scope+"draft."+k)
    val picks=io{data.items.map{app.pickDocument(it)}}
    if(sharing!==data||account!==s||rooms.none{it.id==r.id}||sending)return@runTask
    val current=draftMap[k]?:initial
    if(current.edit.isNotEmpty()){error="Сначала завершите редактирование";return@runTask}
    if(picks.size+current.files.size>maxFiles||picks.any{it.size>maxFile}||picks.isNotEmpty()&&maxFile<=0)throw Limit()
    val text=listOf(current.text,data.text).filter{it.isNotEmpty()}.joinToString("\n")
    sharing=null;forward=null;playback=null
    open(r)
    editDraft(current.copy(text=text,files=current.files+picks))
    flushDraft()
   }finally{importing=false}
  }
 }
 fun copyFits(pick:Pick,size:Int)=(draftMap.values+savedDraft.values).sumOf{d->d.files.sumOf{if(it===pick)0L else it.copyBytes?.size?.toLong()?:0L}}+size<=24L*1024*1024
 private var pendingAttachment by mutableStateOf<PendingAttachment?>(null)
 val preparingAttachment get()=pendingAttachment!=null
 private val captures=mutableMapOf<Uri,File>()
 private fun releaseCaptures(files:List<Pick>){
  if(files.any{it.source==null})cleanGrants()
  if(captures.isEmpty())return
  files.mapNotNull{captures.remove(it.uri)}.forEach{file->processScope.launch(disk){file.delete()}}
 }
 private fun cancelAttachment(){
  val req=pendingAttachment?:return
  pendingAttachment=null
  app.revokeCapture(req)
  req.capture?.let{file->processScope.launch(disk){file.delete()}}
 }
 internal fun beginAttachment(kind:AttachmentKind):PendingAttachment?{
  if(key.isEmpty()||sending||draft.edit.isNotEmpty()||pendingAttachment!=null)return null
  if(draft.files.size>=maxFiles||maxFile<=0){error="Достигнут лимит вложений";return null}
  val req=if(kind==AttachmentKind.CAMERA)app.newCapture(key)else PendingAttachment(kind,key)
  pendingAttachment=req
  return req
 }
 internal fun finishAttachment(kind:AttachmentKind,uris:List<Uri> = emptyList(),captured:Boolean=false){
  val req=pendingAttachment?.takeIf{it.kind==kind}?:return
  if(req.key!=key||sending||draft.edit.isNotEmpty()||(!captured&&uris.isEmpty())){cancelAttachment();return}
  app.revokeCapture(req)
  val limit=maxFile
  runTask{
   try{
    val chosen=uris.distinct()
    if(chosen.size+draft.files.size>maxFiles)throw Limit()
    val items=io{
     if(kind==AttachmentKind.CAMERA)listOf(req.photo(limit))
     else chosen.map{uri->app.pickDocument(uri)}
    }
    if(req!==pendingAttachment||key!=req.key||sending||draft.edit.isNotEmpty())return@runTask
    if(items.size+draft.files.size>maxFiles||items.any{it.size>maxFile})throw Limit()
    if(req.capture!=null)captures[items.single().uri]=req.capture
    if(!captured)withContext(disk){chosen.forEach{uri->runCatching{app.contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION)}}}
    if(req!==pendingAttachment||key!=req.key||sending||draft.edit.isNotEmpty()){cleanGrants();return@runTask}
    editDraft(draft.copy(files=draft.files+items))
    pendingAttachment=null
   }finally{if(req===pendingAttachment)cancelAttachment()}
  }
 }
 private var sideWrite:Job?=null
 internal fun sideDraft(room:Room)=draftMap[room.id+"."]
 internal suspend fun prepareSide(room:Room){
  val session=account?:return
  val k=room.id+"."
  if(k in draftMap)return
  val value=loadDraft(session.scope+"draft."+k)
  if(session===account&&room.id==sideId&&k !in draftMap&&rooms.any{it.id==sideId})draftMap[k]=value
 }
 private fun sideTarget(room:Room)=room.id==sideId&&room.id!=chat?.room?.id&&page=="chat"&&rooms.any{it.id==room.id}
 internal fun writeSide(room:Room,text:String){
  val d=sideDraft(room)?:return
  if(!sideTarget(room)||sending||!d.simple()||text.length>16383)return
  val k=room.id+"."
  draftMap[k]=d.copy(text=text)
  sideWrite?.cancel()
  sideWrite=scope.launch{delay(450);persist(k)}
 }
 internal fun sendSide(room:Room){
  val d=sideDraft(room)?:return
  if(!sideTarget(room)||!d.simple()||d.text.startsWith('/'))return
  sendFrom(ChatState(room),d,0)
 }
 fun send(scheduled:Long=0){
  sendFrom(chat?:return,draft,scheduled)
 }
 private fun sendFrom(state:ChatState,d:Draft,scheduled:Long){
  if(preparingAttachment||importing){error="Дождитесь прикрепления файла";return}
  if(d.missing){error="Проверьте недоступные вложения";return}
  val a=api?:return;val k=state.room.id+"."+state.root;val ch=state.room.id;val uid=me
  if(d.pending.isNotBlank()){error="Откройте чат повторно или отмените ответ";return}
  if(sending||d.text.isBlank()&&d.files.isEmpty())return
  if(d.files.any{it.source!=null&&(!allowTransfer||it.source.post in tombstones||rooms.none{r->r.id==it.source.channel})}){error="Исходный файл недоступен";return}
  fun obsolete()=d.reply?.let{it.deleted||it.id in tombstones||it.ch!=ch}==true||d.edit in tombstones||
   d.files.any{it.source?.post?.let{post->post in tombstones}==true}
  if(obsolete()){error="Исходное сообщение удалено";return}
  val reply=d.reply?.let{source->posts.firstOrNull{it.id==source.id&&it.ch==ch}?:source}
  if(reply?.deleted==true){error="Исходное сообщение удалено";return}
  val link=if(reply!=null)permalink(reply) else ""
  val line=if(reply==null)"" else "> [Ответ "+(people[reply.uid]?.login?:"").replace("]","")+"]("+link+") "+preview(reply,people).take(100)+"\n\n"
  val txt=line+d.text
  if(d.files.size>maxFiles||d.files.any{it.size>maxFile}){error="Проверьте ограничения вложений";return}
  sending=true
  runTask {
   try{
    val limit=maxFile
    val files=io{d.files.mapIndexed{i,f->
      a.upload(app,ch,f,limit){done->
       val pct=(100*(i+(done.toDouble()/f.size.coerceAtLeast(1)).coerceAtMost(1.0))/d.files.size).toInt()
       if(a===api&&pct!=progress)progress=pct
      }
    }}
    if(d.files.size>maxFiles||d.files.any{it.size>maxFile||it.source!=null&&!allowTransfer}){
     error="Изменились ограничения вложений. Проверьте черновик."
     return@runTask
    }
    if(api!==a||rooms.none{it.id==ch}||obsolete()||draftMap[k]!=d){
     error="Сообщение изменилось. Проверьте черновик перед отправкой."
     return@runTask
    }
    val p=io{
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
    if(p!=null){upsert(p);if(key==k&&newer)reload(tail=true)} else error="Отправка запланирована"
    if(draftMap[k]==d){releaseCaptures(d.files);draftMap[k]=savedDraft.remove(k)?:Draft();persist(k)}
    soon()
   }catch(e:IOException){error=if(e is Remote||e is Limit)problem(e)else "Отправка не подтверждена. Проверьте чат перед повтором."}
   finally{if(api===a){sending=false;progress=-1}}
  }
 }
 fun permalink(p:Post)=account!!.base+"/"+(teams.find{it.id==team}?.slug?:team)+"/pl/"+p.id
 internal fun localDrafts()=draftMap.mapNotNull{(key,d)->
  if(rooms.none{it.id==key.substringBefore('.')}||d.edit.isNotEmpty()||d.text.isBlank()&&d.files.isEmpty()&&d.reply==null&&d.pending.isEmpty())null else Working(key.substringBefore('.'),key.substringAfter('.'),d.text,d.files.size,0,true)
 }
 internal fun importText(item:Working){
  val r=rooms.firstOrNull{it.id==item.room}?:return
  open(r,item.root)
  val k=key;val id=account!!.scope+"draft."+k
  runTask{
   val text=loadDraft(id)
   if(key!=k||rooms.none{it.id==item.room})return@runTask
   val d=draftMap[k]?:text
   if(d.edit.isNotBlank()){error="Сначала завершите редактирование";return@runTask}
   if(item.text.isNotBlank()&&d.text!=item.text)editDraft(d.copy(text=if(d.text.isBlank())item.text else d.text+"\n"+item.text))
  }
 }
 fun forwardTo(r:Room){
  val p=forward?:return
  val files=forwardFiles
  if(files&&(!allowTransfer||p.files.isEmpty()||p.deleted||p.files.any{it.size<0||it.size>maxFile})){error="Передача файлов недоступна";return}
  forward=null;open(r)
  val k=key;val id=account!!.scope+"draft."+k
  runTask{
   val previous=loadDraft(id)
   val d=draftMap[k]?:previous
   if(p.id in tombstones||rooms.none{it.id==p.ch}||rooms.none{it.id==r.id})return@runTask
   if(d.edit.isNotEmpty()){error="Сначала завершите редактирование";return@runTask}
   if(files){
    val add=p.files.map{Pick(android.net.Uri.EMPTY,it.name,it.size,it.mime,Original(it.id,p.id,p.ch))}
    if(add.size+d.files.size>maxFiles)throw Limit()
    draftMap[k]=d.copy(files=d.files+add)
   }else draftMap[k]=d.copy(text=d.text+(if(d.text.isBlank())"" else "\n")+permalink(p)+"\n")
   persist(k)
  }
 }
 fun locate(p:Post){
  val r=rooms.find{it.id==p.ch}
  if(r!=null)open(r,p.root,p.id)else error="Чат недоступен в текущей команде"
 }
 fun upsert(p:Post){
  if(p.id in tombstones)return
  if(p.ch==peekId.ifBlank{sideId}&&rooms.any{it.id==p.ch&&includesPost(flat(it),"",p)}){
   sideRows=merge(sideRows.filter{it.ch==p.ch},listOf(p)).take(80)
  }
  val active=chat
  val relevant=active!=null&&p.ch==active.room.id&&(inCurrent(p.ch,p.root)||p.id==active.root)
  if(active!=null&&relevant&&(newer||active.openingWindow)&&posts.none{it.id==p.id}){
   active.pendingLive[p.id]=p
   if(active.pendingLive.size>128){
    val evicted=active.pendingLive.remove(active.pendingLive.keys.first())
    if(evicted!=null)active.droppedLiveThrough=maxOf(active.droppedLiveThrough,evicted.time)
   }
  }else if(relevant){
   val advance=posts.none{it.id==p.id}&&(posts.firstOrNull()?.time?:0)<=p.time&&(followTail||(p.uid==me&&p.event==null))
   posts=merge(posts,listOf(p));if(advance)tailRequest++;users(p.participants())
  }else if(p.root.isNotEmpty()&&p.ch==chat?.room?.id&&chat?.root==""){reload()}
  val visible=p.root.isEmpty()||rooms.any{it.id==p.ch&&flat(it)}
  if(newer&&p.ch==chat?.room?.id&&p.uid==me&&p.event==null&&visible&&p.time>(posts.firstOrNull()?.time?:0))reload(tail=true)
  if(visible&&(latest[p.ch]?.time?:0)<=p.time)latest[p.ch]=p
  if(visible)rooms=rooms.map{if(it.id==p.ch&&it.time<p.time)it.copy(time=p.time,rootTime=if(p.root.isEmpty())p.time else it.rootTime)else it}
 }
 private fun discardSources(match:(Original)->Boolean){
  for(map in listOf(draftMap,savedDraft)){
   map.toMap().forEach{(k,d)->
    val retained=d.files.filterNot{it.source?.let(match)==true}
    if(retained.size!=d.files.size){map[k]=d.copy(files=retained);persist(k)}
   }
  }
 }
 internal fun actionPost(id:String)=posts.firstOrNull{it.id==id&&it.ch==chat?.room?.id&&!it.deleted&&it.id !in tombstones}
 private val purgeFeedPost:(Post)->Unit=::erase
 private fun erase(p:Post){
  chat?.pendingLive?.remove(p.id)
  for(s in stack)s.pendingLive.remove(p.id)
  sideRows=sideRows.map{if(it.id==p.id)it.tombstone()else it}
  discardSources{it.post==p.id}
  if(posts.any{it.id==p.id&&it.files.any{file->file.id==playback?.id}})playback=null
  receipts.forget(p.ch,p.id);tombstones.add(p.id)
  val files=p.files.mapTo(hashSetOf()){it.id}
  fun collect(list:List<Post>)=list.firstOrNull{it.id==p.id}?.files?.forEach{files.add(it.id)}
  collect(posts);collect(pins);collect(results.posts);latest[p.ch]?.takeIf{it.id==p.id}?.files?.forEach{files.add(it.id)}
  for((k,list) in history.snapshot())if(k.startsWith(p.ch+".")&&list.any{it.id==p.id}){
   collect(list);history.put(k,list.map{if(it.id==p.id)it.tombstone()else it})
  }
  files.forEach{fileInfo.remove(it)}
  fun affected(k:String)=files.any{k=="video-poster/$it"||k.startsWith("files/$it/")||k.startsWith("files/${it}_")}
  images.snapshot().keys.filter(::affected).forEach{images.remove(it)}
  unavailable.keys.filter(::affected).forEach{unavailable.remove(it)}
  if(playback?.id in files)playback=null
  if(picture?.first?.removePrefix("files/") in files)picture=null
  posts=posts.map{if(it.id==p.id)it.tombstone()else it}
  if(latest[p.ch]?.id==p.id)latest[p.ch]=p.tombstone()
  if(picture!=null&&p.files.any{"files/"+it.id==picture?.first})picture=null
  pins=pins.filterNot{it.id==p.id};results=results.copy(posts=results.posts.filterNot{it.id==p.id})
  topics=topics.filterNot{it.root.id==p.id}
  if(forward?.id==p.id)forward=null
  for(map in listOf(savedDraft,draftMap))map.toMap().forEach{(k,v)->
   if(v.edit==p.id){draftMap[k]=savedDraft.remove(k)?:Draft();persist(k)}
   else if(v.reply?.id==p.id||v.pending==p.id){map[k]=v.copy(reply=null,pending="");persist(k)}
  }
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
  if(!remove)updateEmoji(listOf(name)+recentEmoji,favoriteEmoji)
 }
 private fun reaction(id:String,uid:String,name:String,add:Boolean){
  fun update(p:Post):Post{
   if(p.id!=id||p.deleted)return p
   val list=p.reacts[name].orEmpty()-uid
   return p.copy(reacts=if(add)p.reacts+(name to (list+uid))else if(list.isEmpty())p.reacts-name else p.reacts+(name to list))
  }
  posts=posts.map(::update)
  sideRows=sideRows.map(::update)
  chat?.pendingLive?.let{q->q[id]?.let{q[id]=update(it)}}
 }
 var savedNext by mutableIntStateOf(0)
 var collectionBusy by mutableStateOf(false)
 private var collectionSeq=0
 fun collection(flag:Boolean,next:Boolean=false){
  val a=api?:return;val tid=team;val ch=chat?.room?.id
  if(next&&(collectionBusy||savedNext==0||!flag||page!="saved"))return
  val index=if(next)savedNext else 0
  if(!next){page=if(flag)"saved" else "pins";pins=emptyList();savedNext=0}
  val seq=++collectionSeq
  collectionBusy=true
  runTask{
   try{
    val list=io{page(a.get(if(flag)"users/me/posts/flagged?team_id="+tid.seg()+"&page=$index&per_page=80" else "channels/"+ch!!.seg()+"/pinned"))}
    if(seq!=collectionSeq||page!=(if(flag)"saved" else "pins")||chat?.room?.id!=ch)return@runTask
    savedNext=if(flag&&list.size>=80&&list.any{item->pins.none{it.id==item.id}})index+1 else 0
    pins=(pins+list).distinctBy{it.id}.filterNot{it.id in tombstones||it.deleted}
    users(list.flatMap{it.participants()})
   }finally{if(seq==collectionSeq)collectionBusy=false}
  }
 }
 fun search(q:String,invite:Boolean=false,inside:Room?=null,peopleOnly:Boolean=false,limit:Int=30){
  expandPeople=null;morePeople=false
  lookup?.cancel();results=Found();searching=false
  val term=q.trim().trimStart('@');if(term.isBlank())return
  val a=api?:return;val t=team;val ch=chat?.room?.id
  if(inside==null&&!invite)results=Found(users=people.values.filter{it.id!=me&&!it.inactive&&names.policy.matches(it,term)}.take(limit))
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
    val queries=nameQueries(term)
    var partial=false
    for((i,query) in queries.withIndex()){
     val ids=try{io{
      val body=obj("term" to query,"team_id" to t,"limit" to limit,"allow_inactive" to false)
      if(invite)body.put("not_in_channel_id",ch)
      JSONArray(a.raw("users/search","POST",body)).rows().filter{it.optLong("delete_at")==0L}.map(::person)
     }}catch(e:CancellationException){throw e}catch(e:Exception){if(i==0&&queries.size==1)throw e else continue}
     names.accept(ids)
     val merged=(results.users+ids).filter{it.id!=me&&!it.inactive}.distinctBy{it.id}
     results=Found(users=merged.take(limit))
     partial=partial||ids.size>=limit||merged.size>limit
     if(merged.size>=limit&&i<queries.lastIndex){partial=true;break}
    }
    if(partial&&limit<100){
     morePeople=true;expandPeople={search(q,invite,inside,peopleOnly,(limit*2).coerceAtMost(100))}
    }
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
 fun beginEdit(p:Post){if(p.deleted||p.id in tombstones||preparingAttachment)return;if(draft.edit.isEmpty()){flushDraft();savedDraft[key]=draft};draftMap[key]=Draft(text=p.text,edit=p.id)}
 fun cancelEdit(){draftMap[key]=savedDraft.remove(key)?:Draft()}
 fun navigateLink(ctx:Context,url:String){
  val dest=account?.let{destination(it.base,url)}
  if(dest!=null)follow(dest)else if(url.startsWith("mattermost:",true))error="Ссылка не относится к текущему подключению" else browse(ctx,url)
 }
 internal fun follow(dest:Destination){
  if(dest.team.isNotEmpty()&&teams.none{it.id==team&&it.slug==dest.team}){error="Сначала выберите нужную команду";return}
  val id=dest.value
  when(dest.kind){
   "channel"->rooms.find{it.name==id}?.let{open(it)}?:run{error="Канал недоступен в текущей команде"}
   "profile"->mention(id)
   "direct"->{
    val peer=people.values.firstOrNull{it.login==id}
    rooms.firstOrNull{it.kind=="D"&&it.peer==peer?.id}?.let{open(it)}?:mention(id)
   }
   "post","thread"->runTask{
    val a=api?:return@runTask;val n=navId
    val p=io{post(a.get("posts/"+id.seg()))}
    if(n!=navId||a!==api)return@runTask
    val r=rooms.firstOrNull{it.id==p.ch}
    when{
     r==null||p.deleted||p.id!=id->error="Сообщение недоступно"
     dest.kind=="thread"->open(r,p.root.ifBlank{p.id},p.id)
     else->locate(p)
    }
   }
  }
 }
 fun labelUser(id:String,value:String){
  val prefix=account?.scope?:return
  val clean=value.filterNot{it.isISOControl()||it in '\u202a'..'\u202e'||it in '\u2066'..'\u2069'}.trim().take(80)
  val next=if(clean.isBlank())names.aliases-id else names.aliases+(id to clean)
  names.labels(next)
  processScope.launch(disk){store.write(prefix+"localLabels",JSONObject(next).toString())}
 }
 private var mentionJob:Job?=null
 fun mention(login:String){
  mentionJob?.cancel()
  if(login in setOf("all","channel","here")){if(chat!=null)info();return}
  val known=people.values.firstOrNull{it.login==login}
  if(known!=null){profile=known;return}
  val n=navId;val before=page
  mentionJob=runTask{
   val a=api?:return@runTask
   val p=try{io{person(a.get("users/username/"+Uri.encode(login)))}}catch(e:Remote){if(e.status!=404)throw e else null}
   if(n!=navId||page!=before)return@runTask
   if(p!=null){names.accept(p);profile=names.visible(p)}
   else{
    val g=io{a.mentionGroup(login)}
    if(n==navId&&page==before){if(g!=null)tag=g else error="Упоминание недоступно"}
   }
  }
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
  if(target?.type=="favorites"&&r.id !in target.ids){askFavorite(r);return}
  if(target==null&&from==folders.favorites()?.id&&from!=null){askFavorite(r);return}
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
   names.accept(u);open(r);refresh()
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
   members=(members+list).distinctBy{it.id}.sortedBy{it.id !in admins};names.accept(list)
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
 private fun option(id:String)=(account?.scope?:"")+"preferences."+team+"."+id
 var compactRows by mutableStateOf(false)
 var showAvatars by mutableStateOf(true)
 var hideFiled by mutableStateOf(false)
 var hideEmpty by mutableStateOf(false)
 var eventMode by mutableIntStateOf(0)
 private fun restoreListOptions(){
  compactRows=config.getBoolean(option("compact"),!legacy)
  showAvatars=config.getBoolean(option("avatars"),true)
  hideFiled=config.getBoolean(option("filed"),false)
  hideEmpty=config.getBoolean(option("empty"),false)
  eventMode=config.getInt(option("events"),0)
 }
 fun events(value:Int){
  config.edit().putInt(option("events"),value).apply()
  eventMode=value
 }
 fun setListOption(id:String,on:Boolean){
  config.edit().putBoolean(option(id),on).apply()
  restoreListOptions()
 }
 fun editProfile(patch:JSONObject){
  if(busyAction)return
  val a=api?:return
  busyAction=true
  runTask{
   try{
    val u=io{person(JSONObject(a.raw("users/me/patch","PUT",patch)))}
    require(u.id==me)
    names.accept(u)
    if(page=="editProfile")back()
   }finally{if(a===api)busyAction=false}
  }
 }
 fun setPush(r:Room,mode:String){
  val a=api?:return;val uid=me
  require(mode in setOf("default","mention","all","none"))
  runTask{
   io{a.raw("channels/"+r.id.seg()+"/members/"+uid.seg()+"/notify_props","PUT",obj("push" to mode))}
   rooms=rooms.map{if(it.id==r.id)it.copy(push=mode)else it}
   if(mode=="none")clearNotice(r.id)
   refresh()
  }
 }
 fun leave(r:Room){
  if(r.kind !in listOf("O","P"))return
  val a=api?:return;val uid=me
  runTask{
   io{a.raw("channels/"+r.id.seg()+"/members/"+uid.seg(),"DELETE")}
   revoke(r.id);refresh()
  }
 }
 fun remind(post:Post,minutes:Int){
  if(post.deleted||minutes !in 1..43200)return
  val a=api?:return;val uid=me
  val seconds=System.currentTimeMillis()/1000L+60L*minutes
  runTask{
   io{a.raw("users/"+uid.seg()+"/posts/"+post.id.seg()+"/reminder","POST",obj("target_time" to seconds))}
   error="Напоминание создано"
  }
 }
 val following=mutableStateMapOf<String,Boolean>()
 fun follow(root:String,enable:Boolean){
  val a=api?:return;val uid=me;val tid=team
  runTask{
   io{a.raw("users/"+uid.seg()+"/teams/"+tid.seg()+"/threads/"+root.seg()+"/following",if(enable)"PUT" else "DELETE")}
   following[root]=enable
   if(!enable){cards.readThread(root);topics=topics.filterNot{it.root.id==root}}
   error=if(enable)"Вы подписаны на обсуждение" else "Подписка отменена"
   discussions()
  }
 }
 private val previewChecks=mutableMapOf<Direct,Long>()
 suspend fun watchPreview(r:Room,p:Post){
  val a=api?:return
  val dm=Direct.of(r,me)?:return
  if(!dm.eligible(p)||p.root.isNotEmpty())return
  fun active()=a===api&&started&&page=="home"&&tab==0&&peekId.isBlank()&&profile==null&&picture==null&&latest[r.id]?.id==p.id&&receipt(p,r)==Receipt.Sent
  while(active()){
   delay(700)
   if(!active()||dm in denied&&pluginMissing)return
   probeLock.lock()
   try{
    val now=android.os.SystemClock.elapsedRealtime()
    if(active()&&now>=nextProbe&&now>=(previewChecks[dm]?:0L)){
     nextProbe=now+2500
     previewChecks.entries.removeAll{it.value<now-1800000}
     previewChecks[dm]=now+10000
     val batch=dm.roots(listOf(p))
     if(dm !in denied)try{
      val path="channels/"+dm.channel.seg()
      val snapshot=io{a.progressSnapshot(path)}
      if(!active()||!dm.matches(snapshot))return
      val member=io{a.progressSnapshot(path+"/members/"+dm.peer.seg())}
      if(active())dm.resolve(snapshot,member)?.let{receipts.apply(dm,batch,it)}
     }catch(e:Remote){
      if(e.status in setOf(403,404))denied+=dm else throw e
     }
     if(active()&&!pluginMissing)try{
      val edge=io{a.dmBoundary(dm)}
      if(active()&&edge!=null)receipts.apply(dm,batch,edge)
     }catch(e:Remote){
      if(e.status in setOf(401,403,404,405,501))pluginMissing=true else throw e
     }
    }
   }catch(e:CancellationException){throw e}
   catch(e:Exception){
    val now=android.os.SystemClock.elapsedRealtime()
    if(e is Remote&&e.status==429)nextProbe=now+60000
    previewChecks[dm]=maxOf(now+30000,nextProbe)
   }
   finally{probeLock.unlock()}
   delay((maxOf(previewChecks[dm]?:0L,nextProbe)-android.os.SystemClock.elapsedRealtime()-700).coerceAtLeast(600))
  }
 }
 fun mute(r:Room)=runTask {
  val a=api!!;val uid=me
  io{a.raw("channels/"+r.id.seg()+"/members/"+uid.seg()+"/notify_props","PUT",obj("mark_unread" to if(r.muted)"all" else "mention"))}
  refresh()
 }
 fun hide(r:Room){
  hidden=if(r.id in hidden)hidden-r.id else hidden+r.id
  val k=option("hidden");val value=hidden.joinToString(",").ifEmpty{","};runTask{io{store.write(k,value)}}
 }
 private var savingFiles by mutableIntStateOf(0)
 internal suspend fun saveAttachment(action:()->Unit){
  savingFiles++
  try{io(action)}finally{savingFiles--}
 }
 internal fun updateBlock():String?=when{
  sending||busyAction||savingFolder||savingFiles>0||pendingAttachment!=null->"Дождитесь завершения отправки или передачи файлов."
  (draftMap.values+savedDraft.values).any{it.files.isNotEmpty()||it.edit.isNotEmpty()||it.reply!=null}->
   "Завершите редактирование и ответы, отправьте или уберите вложения из черновиков перед обновлением."
  else->null
 }
 internal suspend fun prepareUpdate(){
  flushDraft()
  withContext(disk){Unit} // Drain queued draft writes before Android replaces the process.
 }
 fun download(f:FileRef,uri:Uri){
  if(!canExportFile())return
  val a=api?:return
  runTask{
   saveAttachment{(app.contentResolver.openOutputStream(uri)?:throw IOException()).use{a.download(f.id,it)}}
   error="Файл сохранён"
  }
 }
 internal fun integrations(url:String,pat:String,web:String,options:JiraSettings){
  val host=if(url.isBlank())"" else origin(url)
  val ex=webClientsInput(web).joinToString("\n")
  if(host.isNotBlank())require(pat.isNotBlank()||host==jira?.base)
  options.mappings()
  require(!Lab.testing)
  if(busyAction||!board.ready)return
  val id=account!!.scope+"integrations"
  val prior=jira
  busyAction=true
  runTask{
   var candidate:Api?=null
   try{
    val token=if(host.isBlank())"" else pat.ifBlank{
     val old=io{JSONObject(store.read(id))}
     require(old.s("jira")==host)
     old.s("pat").also{require(it.isNotBlank())}
    }
    candidate=if(host.isBlank())null else Api(host,token,true)
    candidate?.let{client->io{client.get("myself")}}
    val data=obj("jira" to host,"pat" to token,"express" to ex,"fields" to options.fields,"link" to options.linkPeople,"reporter" to options.reporter,"users" to options.users)
    withContext(disk){store.write(id,data.toString())}
    processScope.releaseTransport(null,prior)
    jira=candidate;jiraHost=host;express=ex
    board.restore(data)
    if(page=="connections")page="home"
    error="Подключения сохранены"
   }finally{
    if(candidate!==jira)processScope.releaseTransport(null,candidate)
    if(currentCoroutineContext().isActive)busyAction=false
   }
  }
 }
 fun tickets(){if(jira!=null){page="jira";board.sync()}}
 fun ticket(id:String)=board.open(id)
}