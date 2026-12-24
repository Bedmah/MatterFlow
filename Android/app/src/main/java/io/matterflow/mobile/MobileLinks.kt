package io.matterflow.mobile

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

internal data class Destination(val kind:String,val value:String,val team:String)
private val slug=Regex("[a-zA-Z0-9_.-]{1,64}")
private val key26=Regex("[a-z0-9]{26}")
internal fun destination(server:String,raw:String):Destination?{
 if(raw.length !in 1..2048||raw.any{it.isWhitespace()||it.isISOControl()||it=='\\'}||raw.contains(Regex("""(?i)%2e|%2f|%5c|/\.\.?(/|$)""")))return null
 val site=server.toHttpUrlOrNull()?:return null
 val link=(if(raw.startsWith("mattermost://",true))site.scheme+"://"+raw.substringAfter("://") else raw).toHttpUrlOrNull()?:return null
 if(link.scheme!=site.scheme||link.host!=site.host||link.port!=site.port||link.username.isNotBlank()||link.password.isNotBlank())return null
 val prefix=site.pathSegments.filter(String::isNotBlank)
 if(link.pathSegments.take(prefix.size)!=prefix)return null
 val parts=link.pathSegments.drop(prefix.size).dropLastWhile{it.isEmpty()}
 if(parts.size !in 2..4)return null
 val team=if(parts.size==2||parts.first()=="_redirect")"" else parts.first()
 if(team.isNotEmpty()&&!slug.matches(team))return null
 val item=parts.last()
 if(parts.size==4)return if(parts[1] in listOf("channels","messages")&&slug.matches(parts[2].removePrefix("@"))&&key26.matches(item))Destination("post",item,team)else null
 val action=parts[parts.lastIndex-1]
 val name=item.removePrefix("@")
 if(!slug.matches(name))return null
 return when(action){
  "pl","thread","threads"->if(!key26.matches(item))null else Destination(if(action=="pl")"post" else "thread",item,team)
  "channels","channel"->Destination("channel",item,team)
  "user","profile"->Destination("profile",name,team)
  "messages"->Destination(if(item.startsWith("@"))"direct" else "channel",name,team)
  else->null
 }
}
