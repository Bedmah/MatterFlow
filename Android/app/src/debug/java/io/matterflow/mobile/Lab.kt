package io.matterflow.mobile
import okhttp3.mockwebserver.*
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okhttp3.Response
import java.net.InetAddress
import org.json.*
import kotlin.concurrent.thread

// Synthetic, debug APK only. No ADB forwarding or external servers.
object Lab {
 const val testing=true
 private val port=if(BuildConfig.APPLICATION_ID.endsWith(".parityqa"))18124 else 18081
 val base="http://127.0.0.1:"+port
 @Volatile var fixture:Fixture?=null
 private var running=false
 @Synchronized fun start(context:android.content.Context){
  if(running)return
  running=true
  thread(isDaemon=true){TlsChecks.run(context)}
  thread(isDaemon=true){
   val local=Fixture(context)
   MockWebServer().apply{dispatcher=local;start(InetAddress.getByName("127.0.0.1"),Lab.port)}
   fixture=local
  }
 }
}
class Fixture(context:android.content.Context):Dispatcher(){
 val logo=okio.Buffer().apply{
  val image=android.graphics.Bitmap.createBitmap(512,512,android.graphics.Bitmap.Config.ARGB_8888)
  context.getDrawable(R.drawable.mark)!!.apply{setBounds(0,0,512,512);draw(android.graphics.Canvas(image))}
  image.compress(android.graphics.Bitmap.CompressFormat.PNG,100,outputStream())
 }
 fun id(i:Int)=i.toString().padStart(26,'a')
 val now=System.currentTimeMillis()
 @Volatile var clientConfig=obj("EnableCustomUserStatuses" to "true")
 @Volatile var parity=false
 @Volatile var mobile18=false
 @Volatile var sample=ByteArray(0)
 @Volatile var requests18=0
 @Volatile var logoutCount=0
 val me=id(1)
 val team=id(500)
 val users=listOf("Демо Тест","Ева Лесова","Игорь Давыдов","Алиса Озёрная","Денис Яров","Софья Весна","Юрий Тестов","Вера Мирная").mapIndexed{i,name->
  obj("id" to id(i+1),"username" to "demo"+(i+1),"first_name" to name.substringBefore(" "),"last_name" to name.substringAfter(" "),"position" to "Проектирование","email" to "demo$i@example.test","timezone" to obj("automaticTimezone" to "Europe/Moscow"),"props" to obj("customStatus" to if(i==1)obj("emoji" to "lab_logo","text" to "На встрече").toString() else ""))
 }
 val names=listOf("Команда","Ева","Дизайн","Игорь","Общий канал","Разработка","Алиса","Планирование","Лаборатория","Денис","Софья","Идеи","Юрий","Вера","Объявления")
 val texts=listOf("Новая версия готова к проверке 🎉","Посмотрю макет :lab_logo: после встречи :sunny:","Обновила иконки и палитру","Согласовано 👍","Встречаемся в 12:00","Все тесты прошли успешно","Спасибо за помощь!","Что возьмём в следующий спринт?","Первые результаты готовы","Хорошего дня!","Могу взять эту задачу","Обсудим завтра","Уже в пути","Привет!","Новости команды")
 val rooms=names.mapIndexed{i,s->
  val peer=users.find{it.s("first_name")==s}
  obj("id" to id(100+i),"name" to (if(peer!=null)me+"__"+peer.s("id")else "room$i"),"type" to when{peer!=null->"D";i==2->"P";i==7->"G";else->"O"},"display_name" to s,"team_id" to team,"last_post_at" to now-1700000*i,"total_msg_count" to 100,"header" to "Ссылка на [документацию](https://example.test/guide)","purpose" to "Обсуждаем задачи команды")
 }
 val members=rooms.mapIndexed{i,r->obj("user_id" to me,"channel_id" to r.s("id"),"msg_count" to (100-(listOf(1,0,3,0,100).getOrNull(i)?:0)),"mention_count" to if(i==2)1 else 0,"last_viewed_at" to r.optLong("last_post_at")-(if(i==4)9000000L else 50000L),"scheme_admin" to (i==0))}
 val posts=rooms.flatMapIndexed{i,r->
  List(if(i==0||i==4)102 else 4){j->
   val uid=when{r.s("type")=="D"->r.s("name").substringAfter("__");j==2||j==4->me;else->users[(i+j)%7+1].s("id")}
   val msg=listOf(texts[i],"Добавила [инструкцию](https://example.test/docs) для проверки.","Проверю на телефоне. Как открываются обсуждения?","Сегодня тестируем жесты и тёмную тему.","Привет! Какие планы на сегодня?").getOrNull(j)?:"Сообщение для проверки прокрутки № "+j
   obj("id" to id(1000+i*200+j),"channel_id" to r.s("id"),"user_id" to uid,"message" to msg,"create_at" to r.optLong("last_post_at")-j*90000,"root_id" to "","reply_count" to if(j==3)1 else 0,"is_pinned" to (j==3),
    "metadata" to if(j!=1)JSONObject() else obj("reactions" to JSONArray(listOf(obj("emoji_name" to "heart","user_id" to me),obj("emoji_name" to "heart","user_id" to id(4))))))
  }
 }.toMutableList()
 val root=posts[3]
 init{
  val channel=posts.filter{it.s("channel_id")==id(100)}
  fun service(index:Int,uid:Int,type:String,message:String,props:JSONObject){
   channel[index].put("user_id",id(uid)).put("type",type).put("message",message).put("props",props)
    .put("metadata",JSONObject())
  }
  service(0,3,"system_leave_channel","@demo3 left the channel",obj("username" to "demo3"))
  service(2,1,"system_add_to_channel","@demo2 was added by @demo1",obj("addedUserId" to id(2),"addedUsername" to "demo2"))
  service(5,1,"system_displayname_change","The channel was renamed",obj("new_displayname" to "Команда"))
  service(6,5,"system_join_channel","@demo5 joined the channel",obj("username" to "demo5"))
  channel[7].put("message","Когда начинаем?").put("user_id",id(3))
  channel[4].put("message","Собираемся в 12:00")

  posts.first{it.s("channel_id")==id(101)}.put("file_ids",JSONArray(listOf(id(9100)))).put("metadata",obj("files" to JSONArray(listOf(obj("id" to id(9100),"name" to "Макет приложения.png","size" to logo.size,"mime_type" to "image/png")))))
  val dm=posts.first{it.s("channel_id")==id(101)}
  val dialog=posts.filter{it.s("channel_id")==id(101)}
  dialog[2].put("user_id",me).put("message","Пришлю макет через минуту.")
  dialog[1].put("user_id",me).put("message","Проверь, пожалуйста, отступы.")
  dm.put("reply_count",1)
  posts.add(0,JSONObject(dm.toString()).put("id",id(9501)).put("root_id",dm.s("id")).put("message","Ответ в личной переписке :thumbsup:").put("reply_count",0).put("metadata",JSONObject()).put("file_ids",JSONArray()).put("create_at",now))
  posts.add(JSONObject(root.toString()).put("id",id(9500)).put("root_id",root.s("id")).put("message","Я проверю светлую тему").put("reply_count",0).put("create_at",now-10000))}
 val planned=mutableListOf(obj("id" to id(9700),"channel_id" to id(100),"user_id" to me,"message" to "Напомнить о встрече :coffee:","scheduled_at" to now+3600000))
 var seq=10000
 @Volatile var socket:WebSocket?=null
 @Synchronized fun join(){
  val t=System.currentTimeMillis()
  val msg=obj("channel_id" to id(100),"id" to id(seq++),"user_id" to id(3),"message" to "@demo3 joined the channel",
   "type" to "system_join_channel","props" to obj("username" to "demo3"),"create_at" to t)
  rooms[0].put("last_post_at",t)
  posts.add(0,msg)
  event("posted","post",msg)
  event("posted","post",msg)
 }
 @Synchronized fun burst(online:Boolean,count:Int=4,group:Boolean=false,channel:Boolean=false):List<JSONObject>{
  val room=rooms[if(channel)0 else if(group)7 else 1]
  val batch=List(count){i->
   val t=System.currentTimeMillis()+i
   val p=obj("id" to id(seq++),"user_id" to id(if(group)2+i%2 else 2),"channel_id" to room.s("id"),
    "message" to "Тест "+(i+1),"create_at" to t)
   room.put("last_post_at",t).put("total_msg_count",room.optInt("total_msg_count")+1)
   posts.add(0,p)
   if(online){event("posted","post",p);event("posted","post",p)}
   p
  }
  return batch
 }
 @Synchronized fun simulate(){
  val t=System.currentTimeMillis()
  val msg=obj("channel_id" to id(101),"id" to id(seq++),"user_id" to id(2),"message" to "Фоновая проверка","create_at" to t)
  rooms[1].put("last_post_at",t).put("total_msg_count",rooms[1].optInt("total_msg_count")+1)
  posts.add(0,msg)
  event("posted","post",msg)
  event("posted","post",msg)
 }
 fun event(name:String,field:String,value:JSONObject){socket?.send(obj("event" to name,"data" to obj(field to value.toString())).toString())}
 fun ok(body:Any=obj("status" to "OK"))=MockResponse().setHeader("Content-Type","application/json").setBody(body.toString())
 fun list(items:List<JSONObject>)=ok(obj("order" to JSONArray(items.map{it.s("id")}),"posts" to JSONObject(items.associateBy{it.s("id")})))
 private fun category(n:Int,type:String,title:String,vararg channels:Int)=obj(
  "id" to id(n),"team_id" to team,"user_id" to me,"type" to type,"display_name" to title,
  "sort_order" to n,"sorting" to "manual","channel_ids" to JSONArray(channels.map{ id(it) }))
 private val categories=mutableListOf(category(600,"favorites","Favorites",105,101,103),
  category(601,"custom","Проекты",107,102),category(602,"custom","Студия",108,112),
  category(603,"channels","Channels",100,104,111,114),category(604,"direct_messages","Direct messages",106,109,110,113))
 @Volatile var updateCode=200
 @Volatile var androidRelease=BuildConfig.VERSION_NAME
 @Volatile var peerRead=false
 @Synchronized fun remotePin(){
  val fav=categories[0]
  fav.put("channel_ids",JSONArray(fav.a("channel_ids").strings().reversed()))
  event("sidebar_category_updated","category",fav)
 }
 @Volatile var meetingInput:JSONObject?=null
 @Volatile var views=0
 @Volatile var readFailures=0
 @Volatile var checkRequests=0
 @Volatile var collapsedView=false
 @Volatile var threadResult:JSONObject?=null
 @Volatile var threadAt=0L
 val commentOffsets=mutableListOf<Int>()
 @Volatile var lag=false
 @Volatile var inFlight=false
 @Volatile var lastAfter=""
 @Volatile var badPic=0
 @Volatile var failFeed=false
 @Synchronized override fun dispatch(request:RecordedRequest):MockResponse{
  val url=request.requestUrl!!
  val path=url.encodedPath.removePrefix("/api/v4/")
  val parts=path.split("/")
  val r=rooms.find{it.s("id")==parts.getOrNull(1)}
  val p=posts.find{it.s("id")==parts.getOrNull(1)}
  val raw=request.body.readUtf8()
  val b=runCatching{JSONObject(raw)}.getOrDefault(JSONObject())
  return when{
   path=="plugins/webapp"->ok(JSONArray().put(obj("id" to TALK_PLUGIN)))
   path=="/plugins/"+TALK_PLUGIN+"/api/v1/meetings"&&request.method=="POST"->{
    meetingInput=b;ok(obj("meeting_url" to "https://talk.example.test/design"))
   }
   path.contains("/threads/")&&path.contains("/read/")&&request.method=="PUT"->{threadAt=path.substringAfterLast("/").toLong();ok()}
   failFeed&&path.endsWith("/posts")&&url.queryParameter("per_page")=="60"->MockResponse().setResponseCode(503)
   mobile18&&path=="users/me/teams"->ok(JSONArray().put(obj("id" to team,"name" to "studio","display_name" to "Студия")).apply{
    for(i in 501..503)put(obj("id" to id(i),"name" to "project$i","display_name" to "Проект $i"))
   })
   mobile18&&path.startsWith("users/me/teams/"+id(502)+"/")->MockResponse().setResponseCode(503)
   mobile18&&path.startsWith("users/me/teams/"+id(501)+"/")->when{
    path.endsWith("/channels")->ok(JSONArray().put(obj("id" to id(700),"name" to "demo","display_name" to "Новый проект","type" to "O","team_id" to id(501))))
    path.endsWith("/members")->ok(JSONArray().put(obj("channel_id" to id(700),"user_id" to me)))
    else->MockResponse().setResponseCode(404)
   }
   mobile18&&path.startsWith("users/me/teams/"+id(503)+"/")->ok(JSONArray()).setBodyDelay(850,java.util.concurrent.TimeUnit.MILLISECONDS)
   mobile18&&path=="files/"+id(716)+"/info"->ok(JSONObject().put("id",id(716)).put("name","Тест.mp4").put("mime_type","video/mp4").put("size",sample.size))
   mobile18&&path.startsWith("files/"+id(716)+"/")->MockResponse().setResponseCode(404)
   mobile18&&path=="files/"+id(716)->{
    requests18++
    if(request.getHeader("Authorization")!="Bearer synthetic")MockResponse().setResponseCode(403)
    else MockResponse().setHeader("Content-Type","video/mp4").setBody(okio.Buffer().write(sample))
   }
   mobile18&&path=="files/"+id(717)->{
    val from=request.getHeader("Range")!!.substringAfter("bytes=").substringBefore('-').toInt()
    val to=minOf(from+4095,sample.lastIndex)
    MockResponse().setResponseCode(206).setHeader("Content-Range","bytes $from-$to/"+sample.size)
     .setBody(okio.Buffer().write(sample,from,to-from+1))
   }
   parity&&path=="users/username/lab_group"->MockResponse().setResponseCode(404)
   parity&&path=="groups"->ok(obj("groups" to JSONArray().put(obj("id" to id(771),"allow_reference" to true,"name" to "lab_group","display_name" to "Проект","member_count" to 2))))
   parity&&path=="groups/"+id(771)+"/members"->ok(obj("members" to JSONArray(users.take(2))))
   parity&&path=="users/usernames"->ok(JSONArray().put(users[1]))
   path=="files/"+id(9561)->{badPic++;MockResponse().setHeader("Content-Type","image/png").setBody("broken png")}
   path=="files/"+id(9562)->MockResponse().setResponseCode(403)
   parity&&path=="/rest/api/2/issue/LAB-1"->ok(obj("key" to "LAB-1","fields" to obj(
    "summary" to "Длинная заявка для проверки адаптивной разметки и описания", "status" to obj("name" to "В работе"),"reporter" to obj("name" to "demo2","displayName" to "Тестовый автор"),
    "description" to "Пример *выделения* и [ссылки|https://example.test/guide].\n* item *bold*\n{{x || y}}\n||Колонка||Значение||\n|Поле|Тест|",
    "comment" to obj("total" to 3,"comments" to JSONArray()))))
   parity&&path=="/rest/api/2/issue/LAB-1/comment"->{
    val offset=url.queryParameter("startAt")?.toIntOrNull()?:0
    commentOffsets.add(offset)
    ok(obj("startAt" to offset,"total" to 3,"maxResults" to 2,"comments" to JSONArray((offset until minOf(3,offset+2)).map{
     obj("id" to it.toString(),"body" to "Тестовый ответ № "+(it+1),"author" to obj("displayName" to "Демо"),"created" to "2026-01-03T11:24:00.000+0000")
    })))
   }
   parity&&path=="/rest/api/2/search"->ok(obj("startAt" to 0,"total" to 2,"issues" to JSONArray((1..2).map{
    obj("id" to it.toString(),"key" to "LAB-$it","fields" to obj("summary" to "Тестовая задача $it","reporter" to obj("name" to "demo2"),"status" to obj("name" to "В работе","statusCategory" to obj("key" to "indeterminate"))))
   })))
   parity&&path.endsWith("/threads")->{
    val range=if(url.queryParameter("before")==null)1..60 else 61..61
    ok(obj("threads" to JSONArray(range.map{n->obj("post" to JSONObject(root.toString()).put("id",id(78000+n)),"reply_count" to 1,"unread_replies" to 1)})))
   }
   parity&&path.endsWith("/flagged")->{
    val range=if(url.queryParameter("page")=="0")1..80 else 81..81
    list(range.map{n->JSONObject(root.toString()).put("id",id(79000+n))})
   }
   path=="/versionall.txt"->{
    if(request.method!="GET"||request.getHeader("Authorization")!=null||request.getHeader("Cookie")!=null)MockResponse().setResponseCode(401)
    else MockResponse().setResponseCode(updateCode).setBody("windows - \"9.0.0\"\nandroid - \"$androidRelease\"\n")
   }
   path=="users/logout"&&request.method=="POST"&&request.getHeader("Authorization") in setOf("Bearer synthetic","Bearer second")->{
    logoutCount++
    ok(obj("status" to "OK"))
   }
   path=="users/login"&&b.s("password")!="demo"->MockResponse().setResponseCode(401)
   path=="users/login"->ok(users[0]).setHeader("Token","synthetic")
   path=="websocket"->MockResponse().withWebSocketUpgrade(object:WebSocketListener(){
    override fun onOpen(webSocket:WebSocket,response:Response){socket=webSocket;event("hello","data",JSONObject())}
   })
   path=="emoji"->ok(JSONArray().put(obj("id" to id(9600),"name" to "lab_logo")))
   path=="emoji/"+id(9600)+"/image"->MockResponse().setHeader("Content-Type","image/png").setBody(logo.clone())
   path=="config/client"->ok(clientConfig)
   path=="custom_profile_attributes/fields"->ok(JSONArray(listOf("Локация","Дивизион","Компания","Департамент","Должность").mapIndexed{i,n->obj("id" to "f$i","name" to n,"type" to "text","attrs" to obj("visibility" to "when_set"))}))
   path.endsWith("/custom_profile_attributes")->ok(obj("f0" to "Москва","f1" to "Продукты","f2" to "Студия","f3" to "Проектирование","f4" to "Дизайнер"))
   users.any{path=="users/"+it.s("id")}->ok(users.first{path=="users/"+it.s("id")})
   path=="users/me"->ok(users[0])
   path=="users/me/teams"->ok(JSONArray().put(obj("id" to team,"name" to "studio","display_name" to "Студия")))
   path.endsWith("/channels/categories")->when(request.method){
    "PUT"->{
     val patch=JSONArray(raw).rows()
     val next=categories.map{old->patch.find{it.s("id")==old.s("id")}?:old}
     val ids=next.flatMap{it.a("channel_ids").strings()}
     if(patch.any{it.s("team_id")!=team||it.s("user_id")!=me}||ids.distinct().size!=ids.size)MockResponse().setResponseCode(400)
     else{
      categories.clear();categories.addAll(next)
      event("sidebar_category_updated","category",patch.first())
      ok(JSONArray(patch))
     }
    }
    "POST"->{
     val created=b.put("id",id(seq++)).put("sort_order",700)
     categories.forEach{it.put("channel_ids",JSONArray(it.a("channel_ids").strings()-created.a("channel_ids").strings().toSet()))}
     categories.add(created)
     event("sidebar_category_created","category",created)
     ok(created)
    }
    else->ok(obj("categories" to JSONArray(categories),"order" to JSONArray(categories.map{it.s("id")})))
   }
   path=="channels/"+id(101)->ok(rooms[1])
   path=="channels/"+id(101)+"/members/"+id(2)->ok(obj(
    "channel_id" to id(101),"user_id" to id(2),"last_viewed_at" to (rooms[1].optLong("last_post_at")-180000),
    "msg_count" to if(peerRead)100 else 98))
   path.startsWith("/plugins/")->MockResponse().setResponseCode(403)
   path.endsWith("/channels/members")->{
    checkRequests++
    if(readFailures>0){readFailures--;MockResponse().setResponseCode(503)}else ok(JSONArray(members))
   }
   path.endsWith("/channels")->ok(JSONArray(rooms))
   path=="users/ids"->ok(JSONArray(users.filter{it.s("id") in JSONArray(raw).strings()}))
   path=="users/status/ids"->ok(JSONArray(users.mapIndexed{i,u->obj("user_id" to u.s("id"),"status" to if(i%3==0)"away" else "online")}))
   path=="users"->ok(JSONArray(users.take(6)))
   path=="users/search"->ok(JSONArray(users.filter{it.toString().contains(b.s("term"),true)}))
   path.endsWith("/channels/search")||path=="users/me/preferences"->ok(JSONArray())
   path.endsWith("/posts/search")->list(posts.filter{it.s("message").contains(b.s("terms"),true)})
   path.endsWith("/members/ids")->ok(JSONArray(JSONArray(raw).strings().mapIndexed{i,u->obj("user_id" to u,"channel_id" to r?.s("id"),"scheme_admin" to (i==0))}))
   path.endsWith("/stats")->ok(obj("member_count" to 6))
   path=="channels/members/me/view"->{views++;collapsedView=b.optBoolean("collapsed_threads_supported");members.find{it.s("channel_id")==b.s("channel_id")}?.put("msg_count",rooms.find{it.s("id")==b.s("channel_id")}?.optInt("total_msg_count")?:100)?.put("mention_count",0);ok()}
   path.endsWith("/set_unread")->{members.find{it.s("channel_id")==posts.find{it.s("id")==parts[3]}?.s("channel_id")}?.put("msg_count",99);ok()}
   path.endsWith("/threads")&&threadResult!=null->ok(threadResult!!)
   path.endsWith("/threads")->ok(obj("threads" to JSONArray().put(obj("post" to root,"reply_count" to 1,"unread_replies" to 1))))
   path.endsWith("/thread")->list(posts.filter{it.s("id")==parts[1]||it.s("root_id")==parts[1]})
   path.endsWith("/pinned")->list(posts.filter{it.s("channel_id")==parts[1]&&it.optBoolean("is_pinned")})
   path.endsWith("/flagged")->list(posts.take(1))
   path.startsWith("files/"+id(9100))->MockResponse().setHeader("Content-Type","image/png").setBody(logo.clone())
   path.startsWith("users/")&&path.endsWith("/image")->MockResponse().setHeader("Content-Type","image/png").setBody(logo.clone())
   path.endsWith("/image")->MockResponse().setResponseCode(404)
   path.endsWith("/posts/unread")->{
    val items=posts.filter{it.s("channel_id")==parts[3]}
    if(lag)inFlight=true
    ok(obj("posts" to JSONObject(items.drop(60).associateBy{it.s("id")}),"next_post_id" to items[59].s("id"))).apply{if(lag)setBodyDelay(1350,java.util.concurrent.TimeUnit.MILLISECONDS)}
   }
   r!=null&&path.endsWith("/posts")->{
    val items=posts.filter{it.s("channel_id")==parts[1]&&(it.s("root_id").isBlank()||url.queryParameter("collapsedThreads")=="false")}
    if(url.queryParameter("after")!=null)lastAfter=url.queryParameter("after").orEmpty()
    if(url.queryParameter("after")!=null)list(items.takeWhile{it.s("id")!=url.queryParameter("after")}.takeLast(60))else list(items.drop(items.indexOfFirst{it.s("id")==url.queryParameter("before")}+1).take(url.queryParameter("per_page")?.toInt()?:60))
   }
   path.startsWith("posts/scheduled/team/")->ok(obj(team to JSONArray(planned)))
   path=="posts/schedule"->{b.put("id",id(seq++));planned.add(b);ok(b)}
   path.startsWith("posts/schedule/")&&request.method=="DELETE"->{planned.removeAll{it.s("id")==parts.last()};ok()}
   path=="posts"->{if(b.s("message")=="test-slow-file")Thread.sleep(1300);b.put("id",id(seq++)).put("user_id",me).put("create_at",System.currentTimeMillis());posts.add(0,b);event("posted","post",b);ok(b)}
   p!=null&&request.method=="DELETE"->{p.put("delete_at",now).put("message","");event("post_deleted","post",p);ok()}
   p!=null&&path.endsWith("/patch")->{p.put("message",b.s("message")).put("edit_at",now);event("post_edited","post",p);ok(p)}
   p!=null&&path.endsWith("pin")->{p.put("is_pinned",path.endsWith("/pin"));ok()}
   path=="reactions"->{event("reaction_added","reaction",b);ok(b)}
   else->ok()
  }
 }
}
