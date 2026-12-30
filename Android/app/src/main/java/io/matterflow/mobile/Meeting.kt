package io.matterflow.mobile

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import org.json.JSONObject

internal const val TALK_PLUGIN="com.yadro.ktalk-yadro-plugin"
internal const val TALK_EVENT="custom_"+TALK_PLUGIN+"_ktalk_meeting_started"

internal fun meetingLink(raw:String):String?{
 if(raw.length>4096||!raw.startsWith("https://",true)||raw.any{it.isWhitespace()||it.isISOControl()||it=='\\'})return null
 if('@' in raw.drop(8).takeWhile{it !in "/?#"})return null
 val url=raw.toHttpUrlOrNull()?:return null
 if(url.username.isNotBlank()||url.password.isNotBlank()||url.encodedPath.trim('/').isBlank())return null
 val domain=url.host
 if('.' !in domain||domain.endsWith('.')||':' in domain||domain.substringAfterLast('.').none{it.isLetter()})return null
 return url.toString()
}
internal fun meetingResponse(body:String):String?{
 if(body.isBlank())return null
 val json=JSONObject(body)
 require(json.isNull("error")||json.opt("error")==false||json.opt("error")=="")
 if(json.isNull("meeting_url")||json.opt("meeting_url")=="")return null
 return requireNotNull(meetingLink(json.getString("meeting_url")))
}
internal fun meetingPost(o:JSONObject):String?{
 if(o.s("type")!="custom_ktalk_meeting"||o.optLong("delete_at")>0)return null
 val props=o.o("props")
 if(props.optBoolean("is_sensitive")||props.optBoolean("is_burn_on_read"))return null
 return meetingLink(props.s("meeting_link"))
}

internal data class Meeting(val state:ChatState,val pending:Boolean=false,val done:Boolean=false,
 val candidate:String?=null,val url:String?=null,val failed:Boolean=false)
