package io.matterflow.mobile

import java.io.IOException
import org.junit.Assert.*
import org.junit.Test
import org.json.JSONObject

class Update18Test {
 @Test fun handlesBoundedAndUnknownSizeResponses(){
  assertEquals(VideoSpan(1024,4096),videoSpan("bytes 1024-2047/4096",1024,4096,1024))
  assertEquals(VideoSpan(1,901),videoSpan("Bytes 900-900/901",900,-1,-1))
 }
 @Test fun rejectsMisalignedTruncatedOrChangedMedia(){
  for(header in listOf(null,"bytes 5-7/8","bytes 4-3/8","bytes 4-8/8","bytes 4-7/9","bytes 4-7/*","bytes 4-6/8","bytes 4-7/999999999999999999999")){
   assertThrows(IOException::class.java){videoSpan(header,4,8,4)}
  }
 }
 @Test fun recognisesVideosWithoutSizeAndWithGenericMimeType(){
  val basic=FileRef("a","Вложение",0,false)
  assertFalse(basic.playable())
  for(ext in listOf("Mp4","MKV","WebM","mov","3gp","avi","TS")){
   assertTrue(basic.copy(name="Клип 1.$ext",mime="application/octet-stream").video())
  }
  assertTrue(basic.copy(mime="VIDEO/MP4").playable())
  assertFalse(basic.copy(name="clip.mp4.txt").playable())
  assertFalse(basic.copy(name="sound.OPUS").video())
  assertTrue(basic.copy(name="sound.OPUS").playable())
 }
 @Test fun parsesSameAttachmentFromPostAndInfo(){
  val id="a".repeat(26)
  val info=JSONObject().put("id",id).put("name","Ролик.mkv").put("mime_type","video/x-matroska").put("size",2048)
  val p=JSONObject().put("id","p").put("channel_id","r").put("file_ids",org.json.JSONArray().put(id))
  assertFalse(post(p).files.single().playable())
  p.put("metadata",JSONObject().put("files",org.json.JSONArray().put(info)))
  assertEquals(attachment(id,info),post(p).files.single())
 }
}
