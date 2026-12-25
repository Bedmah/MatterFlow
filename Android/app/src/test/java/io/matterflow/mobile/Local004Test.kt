package io.matterflow.mobile

import org.junit.Assert.*
import org.junit.Test
import org.json.JSONObject

class Local004Test {
 @Test fun oldAndEncryptedPayload(){
  val old="Строка\n🙂"
  assertEquals(Draft(old),old.decodeDraft(emptySet()))
  val d=Draft(old,pending="id43")
  assertEquals(d,d.encodeDraft(emptySet()).decodeDraft(emptySet()))
  val reply=post(JSONObject("""{"id":"id43","channel_id":"channel","message":"private body"}"""))
  val encoded=d.copy(reply=reply).encodeDraft(emptySet())
  assertFalse(encoded.contains("private body"))
  assertEquals(d,encoded.decodeDraft(emptySet()))
 }
 @Test fun deletionBoundAndRepeat(){
  val ids=RecentIds(3)
  for(x in listOf("1","2","3","1","4"))ids.add(x)
  assertTrue("1" in ids&&"3" in ids&&"4" in ids)
  assertFalse("2" in ids)
  ids.clear()
  assertFalse("1" in ids)
 }
 @Test fun multiRoleBadges(){
  val direct=Room("a","D","","",1,"a",7,1,0,false,false,"","","")
  val muted=direct.copy(id="b",muted=true,mentions=2)
  val rows=listOf(direct,direct,muted,muted.copy(id="c",mentions=0))
  assertEquals(2,folderBadge(rows))
  assertEquals(9,folderBadge(rows,true))
 }
 @Test fun quietWrapAndBoundary(){
  assertTrue(quietMinute(1320,480,1320))
  assertTrue(quietMinute(1320,480,0))
  assertFalse(quietMinute(1320,480,480))
  assertFalse(quietMinute(0,0,45))
  assertTrue(quietMinute(480,600,599))
 }
 @Test fun nameForms(){
  val options=nameQueries("  Артём   Котов  ")
  assertTrue(options.contains("артем котов"))
  assertTrue(options.contains("Котов Артём"))
  assertTrue(options.any{it.startsWith("kotov ")})
  assertEquals(options.size,options.distinctBy{it.lowercase()}.size)
 }
 @Test fun boundedDecode(){
  assertEquals(4,jiraSample(8000,4000,2048))
  assertThrows(IllegalArgumentException::class.java){jiraSample(0,120,384)}
  assertThrows(IllegalArgumentException::class.java){jiraSample(80000,50,384)}
 }
 @Test fun updateOnlyAndroid(){
  val v=androidVersion("windows - \"9.0.0\"\nandroid - \"0.0.4\"\nmacos - \"0.0.7\"")!!
  assertTrue(newerVersion(v,"0.0.3"))
  assertFalse(newerVersion(v,"0.0.4"))
  assertFalse(newerVersion("0.0.3",v))
 }
}
