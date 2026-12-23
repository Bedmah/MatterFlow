package io.matterflow.mobile

import java.io.Closeable
import java.io.IOException
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class LogoutTest {
 @Test fun releaseDoesNotBlockCallerAndClosesBothClients()=runBlocking {
  val caller=Thread.currentThread()
  val calls=mutableListOf<Thread>()
  val finished=releaseTransport(null,Closeable{calls.add(Thread.currentThread());throw IOException()},null,
   Closeable{calls.add(Thread.currentThread())})
  finished.join()
  assertTrue(finished.isCompleted && !finished.isCancelled)
  assertEquals(2,calls.size)
  assertTrue(calls.none{it===caller})
 }
 @Test fun manifestSelectsOnlyAndroid(){
  val version=androidVersion("windows - \"0.2.1\"\nandroid - \"0.0.2\"\nmacos - \"0.0.2\"\n")
  assertEquals("0.0.2",version)
  assertTrue(newerVersion(version!!,"0.0.1"))
  assertFalse(newerVersion(version,"0.0.2"))
 }
}
