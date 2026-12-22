package io.matterflow.mobile

import org.junit.Assert.*
import org.junit.Test

class UiTest {
 @Test fun directionLock(){
  assertFalse(isSideways(2f,0f,8f))
  assertFalse(isSideways(-150f,2f,8f))
  assertFalse(isSideways(43f,89f,8f))
  assertFalse(isSideways(30f,26f,8f))
  assertTrue(isSideways(72f,-12f,8f))
 }
 @Test fun distanceAndFlick(){
  for(scale in listOf(1f,1.5f,2.5f,3.5f)){
   fun back(dp:Int,speed:Int)=canReturn(dp*scale,400*scale,scale,speed*scale)
   assertTrue(back(100,50))
   assertTrue(back(46,800))
   assertFalse(back(22,1200))
   assertFalse(back(46,90))
   assertFalse(back(100,-800))
   assertFalse(back(0,0))
  }
 }
 @Test fun label(){
  assertEquals("1 ответ",replyLabel(1))
  assertEquals("11 ответов",replyLabel(11))
  assertEquals("22 ответа",replyLabel(22))
  assertEquals("114 ответов",replyLabel(114))
 }
}

