package io.matterflow.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SidebarTest {
 private fun category(id:String,type:String,vararg channels:String)=obj(
  "id" to id,"team_id" to "team","user_id" to "me","type" to type,"display_name" to id,
  "collapsed" to true,"muted" to false,"sorting" to "manual","channel_ids" to JSONArray(channels.toList()))
 private fun snapshot()=obj("categories" to JSONArray(listOf(
  category("work","custom","b","a"),category("fav","favorites","d","hidden","c"),
  category("main","channels","e"),category("dm","direct_messages"),category("policy","managed","z"))),
  "order" to JSONArray(listOf("fav","work","main","dm","policy")))
 private val folders=sidebar(snapshot(),"me","team")
 private val rows=listOf("a","b","c","d","e").mapIndexed{i,id->room(obj("id" to id,"type" to if(id=="c")"D" else "O","last_post_at" to 10-i),JSONObject(),"me").copy(unread=2)}
 private fun patch(edit:SidebarEdit)=sidebarPatch(snapshot(),"me","team",edit).rows().associateBy{it.s("id")}
 @Test fun favoriteRoundTrip(){
  val a=rows.first()
  val original=snapshot()
  val change=sidebarPatch(original,"me","team",SidebarEdit.Favorite(a,"work",null)).rows().associateBy{it.s("id")}
  assertEquals(setOf("work","fav"),change.keys)
  assertEquals(listOf("b"),change.getValue("work").a("channel_ids").strings())
  assertEquals(listOf("d","hidden","c","a"),change.getValue("fav").a("channel_ids").strings())
  original.put("categories",JSONArray(original.a("categories").rows().map{change[it.s("id")]?:it}))
  val restored=sidebarPatch(original,"me","team",SidebarEdit.Favorite(a,"fav","work",1)).rows().associateBy{it.s("id")}
  assertEquals(listOf("b","a"),restored.getValue("work").a("channel_ids").strings())
  assertEquals(listOf("d","hidden","c"),restored.getValue("fav").a("channel_ids").strings())
  assertTrue(runCatching{patch(SidebarEdit.Favorite(a,"other",null))}.exceptionOrNull() is FolderConflict)
 }
 @Test fun tabsKeepPositionsAndOnlyAcceptLegalMoves(){
  val tabs=editorTabs(folders)
  assertEquals(listOf("all","fav","work","new","dm","channels"),tabs.map{it.first})
  assertEquals(tabs,editorTabs(folders.map{it.copy(ids=emptyList())}))
  assertEquals(listOf("all","fav"),tabs.map{it.first}.filter{canDrop(it,"work",folders)})
  assertEquals(listOf("fav","work"),tabs.map{it.first}.filter{canDrop(it,null,folders)})
  assertFalse(canDrop("policy","work",folders))
  assertFalse(canDrop("missing",null,folders))
 }
 @Test fun onlyRowsBetweenStartAndDestinationMove(){
  assertEquals(listOf(0,-68,-68,0),(0..3).map{rowShift(it,0,2,68)})
  assertEquals(listOf(0,68,68,0),(0..3).map{rowShift(it,3,1,68)})
  assertTrue((0..3).all{rowShift(it,1,-1,68)==0})
 }
 @Test fun edgeScrollingStopsOutsideAndInCenter(){
  fun speed(x:Int)=edgePressure(x.toFloat(),300f,30f)
  assertTrue(listOf(-1,30,150,270,301).all{speed(it)==0f})
  assertEquals(-1f,speed(0),.001f)
  assertEquals(.5f,speed(285),.001f)
  assertEquals(1f,speed(300),.001f)
 }
 @Test fun favoritesLeadWithoutDuplicatingUnread(){
  val ordered=orderedRooms("all",rows,folders,"recent"){it.id}
  assertEquals(listOf("d","c","a","b","e"),ordered.map{it.id})
  assertEquals(5,folderBadge(ordered))
  assertEquals(listOf("fav","work"),folders.filter{it.editable}.map{it.id})
  assertEquals(listOf("b","a"),orderedRooms("work",folderRows("work",rows,folders,emptySet()),folders,"alpha"){it.id}.map{it.id})
  assertEquals(listOf("d","a","b","e"),orderedRooms("new",folderRows("new",rows,folders,setOf("c")),folders,"alpha"){it.id}.map{it.id})
 }
 @Test fun dragSavesOnlyVisibleSlots(){
  val edit=reorderVisible(folders.first(),listOf(rows[3],rows[2]),"d","c")!!
  val changes=patch(edit)
  assertEquals(setOf("fav"),changes.keys)
  assertEquals(listOf("c","hidden","d"),changes.getValue("fav").a("channel_ids").strings())
  assertTrue(changes.getValue("fav").getBoolean("collapsed"))
  assertNull(reorderVisible(folders.first(),rows,"d","a"))
  assertNull(reorderVisible(folders.first(),rows,"d","d"))
 }
 @Test fun moveIsAtomic(){
  val changes=patch(SidebarEdit.Move(rows[0],"work","fav"))
  assertEquals(setOf("work","fav"),changes.keys)
  assertEquals(listOf("b"),changes.getValue("work").a("channel_ids").strings())
  assertEquals(listOf("d","hidden","c","a"),changes.getValue("fav").a("channel_ids").strings())
  assertEquals(setOf("fav","dm"),patch(SidebarEdit.Move(rows[2],"fav",null)).keys)
  assertEquals(setOf("main","fav"),patch(SidebarEdit.Move(rows[4],null,"fav")).keys)
 }
 @Test fun staleEditsNeverOverwriteServer(){
  assertThrows(FolderConflict::class.java){patch(SidebarEdit.Move(rows[0],null,"fav"))}
  assertThrows(FolderConflict::class.java){patch(SidebarEdit.Move(rows[0],"work","gone"))}
  assertThrows(FolderConflict::class.java){patch(SidebarEdit.Move(rows[0].copy(id="z"),null,"work"))}
  assertThrows(FolderConflict::class.java){patch(SidebarEdit.Order(folders.first().copy(ids=listOf("c","d")),listOf("d","c")))}
  assertThrows(FolderConflict::class.java){sidebar(snapshot(),"other","team")}
  assertThrows(FolderConflict::class.java){sidebar(snapshot(),"me","different")}
 }
 @Test fun sortPreservesMembership(){
  val update=patch(SidebarEdit.Sort(folders.first(),"alpha")).getValue("fav")
  assertEquals("alpha",update.s("sorting"))
  assertEquals(folders.first().ids,update.a("channel_ids").strings())
  val alpha=folders.map{it.copy(sorting="alpha")}
  assertEquals(listOf("c","d","a","b","e"),orderedRooms("all",rows,alpha,"recent"){it.id}.map{it.id})
 }
}
