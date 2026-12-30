package io.matterflow.mobile

import androidx.test.platform.app.InstrumentationRegistry
import java.io.IOException
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test

class TrustChange005Test {
 @Test fun delayedCallsRetiredAndApiRetained(){
  val app=InstrumentationRegistry.getInstrumentation().targetContext
  check(app.packageName.endsWith(".parityqa")&&Lab.testing)
  assumeTrue(embeddedRootAllowed(app))
  val base="https://127.0.0.1:1"
  val file=FileRef("fixture","sample",1,false)
  val api=Api(base,trustContext=app)
  api.use{
   val before=api.mediaCall(file,0)
   assertFalse(api.rotateTrust(true))
   assertTrue(api.rotateTrust(false))
   assertFalse(api.rotateTrust(false))
   val offline=api.mediaCall(file,0)
   assertTrue(api.rotateTrust(true))
   assertFalse(api.rotateTrust(true))
   val identity=api.base
   for(call in listOf(before,offline)){
    val failure=runCatching{call.execute().use{it.code}}.exceptionOrNull()
    assertTrue(failure is IOException)
    assertEquals("Transport retired",failure?.message)
   }
   assertEquals(base,identity)
  }
  assertFalse(api.rotateTrust(false))
  Api(base).use{assertFalse(it.rotateTrust(true));assertFalse(it.rotateTrust(false))}
  Api(base,jira=true).use{assertFalse(it.rotateTrust(true));assertFalse(it.rotateTrust(false))}
 }
}
