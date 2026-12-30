package io.matterflow.mobile

import android.content.*
import android.net.Uri
import android.provider.OpenableColumns
import org.json.*
import java.io.*

internal data class SharedMaterial(val text:String,val items:List<Uri>)

internal fun clipboardMaterial(data:android.content.ClipData,own:String):SharedMaterial{
 require(data.itemCount in 1..100)
 val texts=mutableListOf<String>()
 val files=linkedSetOf<Uri>()
 for(i in 0 until data.itemCount){
  val item=data.getItemAt(i)
  item.uri?.let{uri->
   require(uri.scheme=="content"&&!uri.authority.isNullOrBlank()&&uri.authority?.substringAfterLast('@')!=own+".capture")
   files.add(uri)
  }
  item.text?.toString()?.takeIf{it.isNotBlank()&&it!=item.uri?.toString()}?.let{texts.add(it)}
 }
 val text=texts.joinToString("\n")
 require(text.length<=65536&&(files.isNotEmpty()||text.isNotEmpty()))
 return SharedMaterial(text,files.toList())
}

internal fun Intent.shared(own:String):SharedMaterial {
 val text=getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty()
 require(text.length<=65536)
 val uris=linkedSetOf<Uri>()
 @Suppress("DEPRECATION")
 when(action){
  Intent.ACTION_SEND->getParcelableExtra<Uri>(Intent.EXTRA_STREAM)?.let{uris.add(it)}
  Intent.ACTION_SEND_MULTIPLE->getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)?.let{uris.addAll(it)}
 }
 clipData?.let{data->
  require(data.itemCount<=100)
  repeat(data.itemCount){i->data.getItemAt(i).uri?.let{uris.add(it)}}
 }
 require(uris.size<=100&&(text.isNotBlank()||uris.isNotEmpty()))
 require(uris.all{it.scheme=="content"&&!it.authority.isNullOrBlank()&&it.authority?.substringAfterLast('@')!=own+".capture"})
 return SharedMaterial(text,uris.toList())
}

internal fun Context.pickDocument(uri:Uri):Pick {
 require(uri.scheme=="content"&&uri.authority?.substringAfterLast('@')!=packageName+".capture")
 val fields=arrayOf(OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE)
 return contentResolver.query(uri,fields,null,null,null)?.use{c->
  check(c.moveToFirst())
  val size=if(c.isNull(1))-1L else c.getLong(1)
  val name=c.getString(0)?.substringAfterLast('/')?.substringAfterLast('\\')?.take(255).orEmpty().ifBlank{"Файл"}
  Pick(uri,name,size,contentResolver.getType(uri)?:"application/octet-stream")
 }?:throw IOException()
}

private const val HEADER="\u0000MF4:"
internal fun Draft.encodeDraft(grants:Set<Uri>):String{
 val list=JSONArray()
 for(f in files){
  if(f.copyBytes!=null)continue
  val x=obj("name" to f.name,"size" to f.size,"mime" to f.mime)
  val ref=f.source
  if(ref!=null)x.put("file",ref.file).put("post",ref.post).put("channel",ref.channel)
  else if(f.stored!=null)x.put("vault",f.vaultId)
  else if(f.uri in grants)x.put("uri",f.uri.toString()) else continue
  list.put(x)
 }
 val id=reply?.id?:pending
 if(!missing&&id.isEmpty()&&files.isEmpty()&&!text.startsWith(HEADER))return text
 return HEADER+obj("text" to text,"reply" to id,"files" to list,"count" to (files.size+if(missing)1 else 0))
}
internal fun String.decodeDraft(grants:Set<Uri>,dir:File?=null,id:String=""):Draft{
 if(!startsWith(HEADER))return Draft(this)
 val data=JSONObject(removePrefix(HEADER))
 val files=data.a("files").rows().mapNotNull{f->
  val ref=f.s("file").takeIf{it.isNotBlank()}?.let{Original(it,f.s("post"),f.s("channel"))}
  val token=f.s("vault")
  if(token.isNotBlank()){
   val file=dir?.let{vaultFile(it,id,token)}?.takeIf{it.isFile&&it.length()==f.optLong("size",-1)+28}?:return@mapNotNull null
   return@mapNotNull Pick(Uri.fromFile(file),f.s("name"),f.optLong("size"),f.s("mime"),stored=file,vaultId=token)
  }
  val uri=if(ref==null)Uri.parse(f.s("uri")).takeIf{it in grants}?:return@mapNotNull null else Uri.EMPTY
  Pick(uri,f.s("name"),f.optLong("size",-1),f.s("mime"),ref)
 }
 return Draft(data.optString("text",""),files,pending=data.s("reply"),missing=data.optInt("count")>files.size)
}
internal fun Context.readGrants()=runCatching{contentResolver.persistedUriPermissions.filter{it.isReadPermission}.mapTo(hashSetOf()){it.uri}}.getOrDefault(emptySet<Uri>())
