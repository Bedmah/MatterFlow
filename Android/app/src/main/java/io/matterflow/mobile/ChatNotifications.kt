package io.matterflow.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person as Sender
import android.content.*
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.ui.graphics.toArgb
import android.graphics.drawable.Icon
import android.os.SystemClock
import android.util.LruCache
import kotlinx.coroutines.*
import java.util.UUID

internal const val QUIET_CHANNEL="messages_quiet"
internal const val CHAT_CHANNEL="chat"
internal const val SERVICE_CHANNEL="connection"

internal fun Context.createNoticeChannels(){
 val nm=getSystemService(NotificationManager::class.java)
 if(nm.getNotificationChannel(QUIET_CHANNEL)==null)
  nm.createNotificationChannel(NotificationChannel(QUIET_CHANNEL,"Без звука",NotificationManager.IMPORTANCE_LOW).apply{setSound(null,null);enableVibration(false)})
 if(nm.getNotificationChannel(CHAT_CHANNEL)==null)
  nm.createNotificationChannel(NotificationChannel(CHAT_CHANNEL,"Сообщения",NotificationManager.IMPORTANCE_HIGH))
 if(nm.getNotificationChannel(SERVICE_CHANNEL)==null)
  nm.createNotificationChannel(NotificationChannel(SERVICE_CHANNEL,"Фоновая связь",NotificationManager.IMPORTANCE_LOW).apply{
   description="Состояние подключения MatterFlow. Уведомления чатов находятся в разделе «Сообщения»."
   setShowBadge(false)
  })
}

internal fun Context.connectionHidden()=getSystemService(NotificationManager::class.java)
 .getNotificationChannel(SERVICE_CHANNEL)?.importance==NotificationManager.IMPORTANCE_NONE

internal fun Context.channelSettingsIntent(id:String)=Intent(android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
 .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,packageName)
 .putExtra(android.provider.Settings.EXTRA_CHANNEL_ID,id)

internal fun Context.openNotificationChannel(id:String){
 createNoticeChannels()
 val intent=channelSettingsIntent(id)
 val fallback=Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
  .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,packageName)
 runCatching{startActivity(intent)}.onFailure{runCatching{startActivity(fallback)}}
}

class NoticeDismiss:BroadcastReceiver(){
 override fun onReceive(context:Context,intent:Intent){
  (context.applicationContext as FlowApp).flow.dismissNotice(intent.action?:return)
 }
}

// MessagingStyle may display either the conversation large icon or a Person icon.
// Mask both in the supplied bitmap. The Android skin can apply another system mask.
internal fun noticePortrait(source:Bitmap?,kind:String,uid:String,name:String):Bitmap{
 val edge=96
 val size=edge.toFloat()
 val radius=if(kind=="D")size/2 else size*.27f
 val out=Bitmap.createBitmap(edge,edge,Bitmap.Config.ARGB_8888)
 val canvas=Canvas(out)
 val paint=Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
 if(source!=null){
  val photo=if(source.config==Bitmap.Config.HARDWARE)source.copy(Bitmap.Config.ARGB_8888,false)else source
  val scale=size/minOf(photo.width,photo.height)
  paint.shader=BitmapShader(photo,Shader.TileMode.CLAMP,Shader.TileMode.CLAMP).apply{
   setLocalMatrix(Matrix().apply{
    setScale(scale,scale)
    postTranslate((size-photo.width*scale)*.5f,(size-photo.height*scale)*.5f)
   })
  }
 }else paint.color=avatarColors[(uid.hashCode() and Int.MAX_VALUE)%avatarColors.size].toArgb()
 canvas.drawRoundRect(0f,0f,size,size,radius,radius,paint)
 if(source==null){
  val initials=name.trim().split(' ').filter{it.isNotBlank()}.take(2)
   .joinToString(""){it.substring(0,Character.charCount(it.codePointAt(0)))}.uppercase()
  paint.color=android.graphics.Color.WHITE;paint.textSize=36f;paint.textAlign=Paint.Align.CENTER
  while(paint.measureText(initials)>size*.8f&&paint.textSize>14)paint.textSize-=2f
  canvas.drawText(initials,size/2,size/2-(paint.ascent()+paint.descent())/2,paint)
 }
 return out
}
private class Portraits(source:Bitmap){
 val direct=noticePortrait(source,"D","","")
 val channel=noticePortrait(source,"G","","")
}
internal fun messageNotice(builder:Notification.Builder,kind:String,title:String?,tag:String,lines:List<NoticeLine>,faces:Boolean=true,portrait:(String)->Bitmap?):Notification{
 val style=Notification.MessagingStyle(Sender.Builder().setName("Вы").build()).setGroupConversation(title!=null)
 title?.let{style.setConversationTitle(it)}
 val senders=mutableMapOf<String,Sender>()
 val icons=mutableMapOf<String,Bitmap>()
 for(line in lines){
  val sender=senders.getOrPut(line.uid){
   Sender.Builder().setName(line.name).apply{
    if(line.uid.isNotBlank()){
     setKey(tag+"-"+line.uid.hashCode())
     if(faces){
      val image=portrait(line.uid)?:noticePortrait(null,kind,line.uid,line.name)
      icons[line.uid]=image
      setIcon(Icon.createWithBitmap(image))
     }
    }
   }.build()
  }
  style.addMessage(line.body,line.time,sender)
 }
 icons[lines.last().uid]?.let{builder.setLargeIcon(it)}
 return builder.setStyle(style).setNumber(lines.size).build()
}

internal class ChatNotifications(private val app:Context) {
 private val nm=app.getSystemService(NotificationManager::class.java)
 private class Card(val key:Conversation,val kind:String,val title:String?,val mode:NoticeMode,val nonce:String,val look:NoticeLook,val account:String?){
  var group:String?=null
  val tag=UUID.randomUUID().toString()
  val lines=NoticeWindow()
  var render:Job?=null
  var published=false
  var alert=false
  var silent=false
 }
 private val cards=linkedMapOf<Conversation,Card>()
 private val avatars=LruCache<String,Portraits>(40)
 private val failures=LruCache<String,Long>(64)
 private val lookups=mutableMapOf<String,Job>()
 private val workers=Dispatchers.IO.limitedParallelism(2)
 // Group identifiers are opaque and live only while related cards are active.
 private fun groupFor(card:Card):String?{
  val mode=card.look.grouping
  if(mode!=Bundling.ACCOUNT&&mode!=Bundling.CHAT)return null
  return cards.values.firstOrNull{
   it.nonce==card.nonce&&it.look.grouping==mode&&(mode==Bundling.ACCOUNT||it.key.channel==card.key.channel)
  }?.group?:UUID.randomUUID().toString()
 }
 private fun cap(){
  while(cards.size>(if(cards.values.firstOrNull()?.look?.grouping==Bundling.SINGLE)8 else 32)){
   val old=cards.values.firstOrNull{it.kind !in listOf("D","G")&&it.lines.messages.none{line->line.id==":mentions"}}?:cards.values.first()
   drop(old)
  }
 }
 fun revise(scope:CoroutineScope,p:Post,body:String){
  cards.values.filter{it.key.channel==p.ch&&it.mode.textVisible}.forEach{card->
   val old=card.lines.messages.find{it.id==p.id}?:return@forEach
   card.lines.remove(p.id);card.lines.add(old.copy(body=body));queue(scope,card,false)
  }
 }
 private fun drop(card:Card,cancel:Boolean=true){
  card.render?.cancel()
  cards.remove(card.key)
  if(cancel&&card.published)nm.cancel(card.tag,2)
  card.group?.let{group->if(cards.values.none{it.group==group&&it.published})nm.cancel(group,6)}
 }
 fun dismiss(tag:String){cards.values.firstOrNull{it.tag==tag}?.let{drop(it,false)}}
 val pending get()=cards.isNotEmpty()
 val roots get()=cards.keys.mapNotNull{it.root.takeIf(String::isNotEmpty)}.toSet()
 fun through(scope:CoroutineScope,ch:String,root:String,at:Long){
  if(at<=0)return
  cards.values.filter{it.key.channel==ch&&it.key.root==root}.forEach{card->
   if(card.lines.through(at)){
    if(card.lines.messages.isEmpty())drop(card)else queue(scope,card,false)
   }
  }
 }
 // After process death Android still owns the old notifications. Use an opaque
 // account-scoped marker, never room IDs or message text in the routing extras.
 private fun marker(nonce:String,key:Conversation)=android.util.Base64.encodeToString(
  java.security.MessageDigest.getInstance("SHA-256").digest((nonce+"|"+key.channel+"|"+key.root).toByteArray()),android.util.Base64.NO_WRAP)
 fun reconcileOrphans(nonce:String,rooms:List<Room>,topics:List<Topic>,extra:Map<Conversation,Long> = emptyMap()){
  val active=runCatching{nm.activeNotifications}.getOrNull()?:return
  val old=active.filter{n->n.id==2&&n.tag!=null&&cards.values.none{it.tag==n.tag}}
  if(old.isEmpty())return
  val markers=old.mapNotNull{it.notification.extras?.getString("mf.scope")}.toSet()
  val through=mutableMapOf<String,Long>()
  for(r in rooms){
   val m=marker(nonce,Conversation(r.id,""))
   if(m in markers)through[m]=if(r.muted||r.push=="none")Long.MAX_VALUE else if(r.unread==0)maxOf(r.seen,r.time)else r.seen
  }
  for(topic in topics){
   val m=marker(nonce,Conversation(topic.root.ch,topic.root.id))
   if(m in markers)through[m]=if(topic.unread==0)maxOf(topic.lastReply,topic.viewed)else topic.viewed
  }
  extra.forEach{(key,edge)->through[marker(nonce,key)]=edge}
  val removed=old.filter{n->
   val m=n.notification.extras?.getString("mf.scope")
   m==null||n.notification.`when`<=(through[m]?:-1L)
  }
  removed.forEach{nm.cancel(it.tag,2)}
  active.filter{it.id==6&&it.tag!=null}.forEach{g->
   if(active.none{it.id==2&&it !in removed&&it.notification.group==g.tag})nm.cancel(g.tag,6)
  }
 }
 fun readThread(root:String){cards.values.filter{it.key.root==root}.forEach{drop(it)}}
 fun clear(channel:String,root:String?=null){
  cards.values.filter{it.key.channel==channel&&(root==null||it.key.root==root)}.forEach{drop(it)}
 }
 fun clearAll(){
  lookups.values.toList().forEach{it.cancel()};lookups.clear()
  avatars.evictAll();failures.evictAll()
  cards.values.toList().forEach{drop(it)}
  nm.activeNotifications.filter{(it.id==2||it.id==6)&&it.tag!=null}.forEach{nm.cancel(it.tag,it.id)}
 }
 fun remove(scope:CoroutineScope,ch:String,id:String){
  for(card in cards.values.filter{it.key.channel==ch}){
   if(card.key.root==id){drop(card);continue}
   if(!card.lines.remove(id))continue
   if(card.lines.messages.isEmpty())drop(card)else queue(scope,card,false)
  }
 }
 // The server can confirm a count without revealing which individual posts mentioned us.
 fun mentionSummary(scope:CoroutineScope,nonce:String,room:Room,mode:NoticeMode,silent:Boolean=false,look:NoticeLook=NoticeLook(),account:String?=null,root:String=""){
  val key=look.grouping.key(room.id,root,":mentions")
  val previous=cards[key]
  if(previous?.lines?.messages?.any{it.id==":mentions"&&it.time>=room.time}==true)return
  val title=if(mode==NoticeMode.FULL&&look.title)room.title.take(80).ifBlank{"Канал"} else null
  val card=previous?:Card(key,room.kind,title,mode,nonce,look,account)
  card.lines.remove(":mentions")
  if(card.group==null)card.group=groupFor(card)
  cards[key]=card;card.silent=silent
  val text=if(mode.textVisible)"Есть непрочитанные упоминания" else "Новое сообщение"
  card.lines.add(NoticeLine(":mentions","",room.time,"MatterFlow",text))
  cap();if(cards[key]===card)queue(scope,card,true)
 }
 fun add(scope:CoroutineScope,api:Api,nonce:String,room:Room,p:Post,root:String,
         mode:NoticeMode,name:String,content:NoticeText,cached:Bitmap?,label:(Person)->String,silent:Boolean=false,look:NoticeLook=NoticeLook(),account:String?=null){
  val key=look.grouping.key(p.ch,root,p.id)
  val full=mode==NoticeMode.FULL&&look.title
  val title=when{
   !full->null
   root.isNotEmpty()->if(room.kind=="D")"Обсуждение" else "Обсуждение · "+room.title.take(65)
   room.kind!="D"->room.title.take(80).ifBlank{"Групповой чат"}
   else->null
  }
  val old=cards[key]
  if(old!=null&&(old.mode!=mode||old.nonce!=nonce))drop(old)
  val card=cards.remove(key)?:Card(key,room.kind,title,mode,nonce,look,account)
  if(card.group==null)card.group=groupFor(card)
  cards[key]=card;card.silent=silent
  cap();if(cards[key]!==card)return
  val identify=mode.identify&&p.event==null
  val uid=if(identify)p.uid else ""
  val sender=when{
   !identify->"MatterFlow"
   name.isNotBlank()->name.take(80)
   else->"Пользователь"
  }
  if(!card.lines.add(NoticeLine(p.id,uid,p.time,sender,content.body)))return
  queue(scope,card,true)
  if(uid.isNotEmpty()&&(look.avatars||name.isBlank()))resolve(scope,api,uid,name.isBlank(),cached,label,look.avatars)
 }

 private fun resolve(scope:CoroutineScope,api:Api,id:String,needName:Boolean,cached:Bitmap?,label:(Person)->String,faces:Boolean){
  if(id in lookups||lookups.size>=10||!needName&&avatars.get(id)!=null)return
  if((failures.get(id)?:0L)>SystemClock.elapsedRealtime())return
  val job=scope.launch(start=CoroutineStart.LAZY){
   val (avatar,name)=withContext(workers){
    val picture=if(!faces)null else runCatching{
     val bitmap=cached?:run{
      val data=api.noticeAvatar(id)
      val opts=BitmapFactory.Options().apply{inJustDecodeBounds=true}
      BitmapFactory.decodeByteArray(data,0,data.size,opts)
      require(opts.outWidth in 1..8192&&opts.outHeight in 1..8192)
      opts.inJustDecodeBounds=false
      opts.inSampleSize=1
      while(maxOf(opts.outWidth,opts.outHeight)/opts.inSampleSize>192)opts.inSampleSize*=2
      BitmapFactory.decodeByteArray(data,0,data.size,opts)?:return@runCatching null
     }
     Portraits(bitmap)
    }.getOrNull()
    val author=if(needName)runCatching{api.people(listOf(id)).firstOrNull{it.id==id}?.let(label)}.getOrNull() else null
    picture to author
   }
   if(avatar!=null)avatars.put(id,avatar) else if(faces)failures.put(id,SystemClock.elapsedRealtime()+120000)
   for(card in cards.values.filter{c->c.lines.messages.any{it.uid==id}}){
    if(name!=null)card.lines.author(id,name)
    if(avatar!=null||name!=null)queue(scope,card,false)
   }
  }
  lookups[id]=job
  job.invokeOnCompletion{scope.launch{lookups.remove(id,job)}}
  job.start()
 }

 // Coalesce bursts. Avatar completion may update a card but must not revive it after dismissal.
 private var nextSlot=0L
 private fun queue(scope:CoroutineScope,card:Card,alert:Boolean){
  card.alert=card.alert||alert
  if(card.render?.isActive==true)return
  card.render=scope.launch{
   delay(165)
   val now=SystemClock.elapsedRealtime()
   val slot=maxOf(nextSlot,now)
   nextSlot=slot+245
   delay(slot-now)
   if(cards[card.key]!==card)return@launch
   val ring=card.alert
   card.alert=false
   if(!app.canNotify()){drop(card);return@launch}
   if(card.published&&nm.activeNotifications.none{it.id==2&&it.tag==card.tag}){
    if(!ring){drop(card,false);return@launch}
   }
   try{
    nm.notify(card.tag,2,notification(card,ring))
    card.published=true
    // Keep thread routes and quick actions independent under an Android group.
    card.group?.let{group->
     val count=cards.values.count{it.group==group&&it.published}
     if(count>=2){
      val summary=Notification.Builder(app,if(card.silent)QUIET_CHANNEL else CHAT_CHANNEL)
       .setGroup(group).setGroupSummary(true).setOnlyAlertOnce(true)
       .setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN)
       .setVisibility(Notification.VISIBILITY_SECRET).setSmallIcon(R.drawable.notice)
       .setContentTitle("MatterFlow").setContentText("Новые сообщения")
       .setContentIntent(PendingIntent.getActivity(app,6,Intent(app,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE))
      runCatching{nm.notify(group,6,summary.build())}
     }
    }
   }catch(_:RuntimeException){drop(card)}
  }
 }
 private fun notification(card:Card,ring:Boolean):Notification{
  val intent=Intent(app,MainActivity::class.java).setAction(card.tag).putExtra("notice",card.nonce)
   .putExtra("room",card.key.channel).putExtra("root",card.key.root).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP)
  intent.putExtra("post",card.lines.messages.last().id.takeUnless{it.startsWith(":")})
  val flags=PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
  val pi=PendingIntent.getActivity(app,0,intent,flags)
  val dismiss=PendingIntent.getBroadcast(app,0,Intent(app,NoticeDismiss::class.java).setAction(card.tag),flags)
  val safe=Notification.Builder(app,CHAT_CHANNEL).setSmallIcon(R.drawable.notice)
   .setContentTitle("MatterFlow").setContentText("Новое сообщение").build()
  val lines=card.lines.messages
  val result=Notification.Builder(app,if(card.silent)QUIET_CHANNEL else CHAT_CHANNEL).setSmallIcon(R.drawable.notice)
   .setCategory(Notification.CATEGORY_MESSAGE).setVisibility(if(card.look.secret)Notification.VISIBILITY_SECRET else Notification.VISIBILITY_PRIVATE)
   .setPublicVersion(safe).setAutoCancel(true).setContentIntent(pi).setDeleteIntent(dismiss)
   .addExtras(android.os.Bundle().apply{putString("mf.scope",marker(card.nonce,card.key))})
   .setOnlyAlertOnce(!ring).setWhen(lines.last().time)
  card.group?.let{result.setGroup(it).setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN)}
  if(card.mode.identify)card.account?.let{result.setSubText(it)}
  val latest=lines.last()
  fun action(reply:Boolean):Notification.Action{
   val i=Intent(app,NoticeAction::class.java).setAction(card.tag+":"+reply+":"+latest.id)
    .putExtra("tag",card.tag).putExtra("room",card.key.channel).putExtra("root",card.key.root)
    .putExtra("nonce",card.nonce).putExtra("reply",reply).putExtra("at",latest.time)
   val opts=if(!reply)flags else PendingIntent.FLAG_UPDATE_CURRENT or (if(android.os.Build.VERSION.SDK_INT>=31)PendingIntent.FLAG_MUTABLE else 0)
   val piAction=PendingIntent.getBroadcast(app,0,i,opts)
   val b=Notification.Action.Builder(null as Icon?,if(reply)"Ответить" else "Прочитано",piAction)
   if(android.os.Build.VERSION.SDK_INT>=31)b.setAuthenticationRequired(true)
   if(reply)b.addRemoteInput(android.app.RemoteInput.Builder("answer").setLabel("Ответ").build())
   return b.build()
  }
  if(card.look.actions){
   if(card.mode==NoticeMode.FULL&&!latest.id.startsWith(":"))result.addAction(action(true))
   result.addAction(action(false))
  }else if(android.os.Build.VERSION.SDK_INT>=29)result.setAllowSystemGeneratedContextualActions(false)
  if(card.mode==NoticeMode.HIDDEN)
   return result.setContentTitle("MatterFlow").setContentText("Новое сообщение").build()
  return messageNotice(result,card.kind,card.title,card.tag,lines,card.look.avatars){uid->
   avatars.get(uid)?.let{if(card.kind=="D")it.direct else it.channel}
  }
 }
}
