package io.matterflow.mobile

import org.json.JSONObject

// One roster for the active view. All times are elapsed realtime.
internal class TypingRoster{
 private val deadlines=linkedMapOf<String,Long>()
 fun note(uid:String,now:Long){deadlines[uid]=now+5000L}
 fun remove(uid:String){deadlines.remove(uid)}
 fun clear(){deadlines.clear()}
 fun participants(now:Long):List<String>{
  deadlines.entries.removeAll{it.value<=now}
  return deadlines.keys.toList()
 }
 fun nextDelay(now:Long)=deadlines.values.minOrNull()?.let{(it-now).coerceAtLeast(1L)}
}

internal fun typingSender(e:JSONObject,me:String,channel:String,root:String,inline:Boolean):String?{
 val d=e.o("data")
 val user=d.s("user_id")
 val dest=e.o("broadcast").s("channel_id")
 val id=d.s("channel_id").ifBlank{dest}
 if(user.isBlank()||user==me||id.isBlank()||id!=channel||dest.isNotBlank()&&dest!=id)return null
 val parent=d.s("parent_id").ifBlank{d.s("root_id")}
 return user.takeIf{parent==root||inline&&root.isEmpty()}
}

internal class TypingThrottle{
 private var previous:Pair<String,String>?=null
 private var at=0L
 fun reset(){previous=null}
 fun send(channel:String,root:String,now:Long):Boolean{
  val target=channel to root
  if(target==previous&&now-at<3000L)return false
  previous=target;at=now
  return true
 }
}

