package io.matterflow.mobile
import android.net.Uri
import android.content.ContentValues
import android.database.MatrixCursor
class SlowDocument:android.content.ContentProvider(){
 companion object{@Volatile var started=false;@Volatile var ended=false}
 override fun onCreate()=true
 override fun getType(uri:Uri)="text/plain"
 override fun query(uri:Uri,p:Array<out String>?,s:String?,args:Array<out String>?,sort:String?):android.database.Cursor {
  started=true
  Thread.sleep(640)
  ended=true
  return MatrixCursor(arrayOf("_display_name","_size")).apply{addRow(arrayOf<Any>("тестовый файл.txt",23L))}
 }
 override fun insert(uri:Uri,v:ContentValues?):Uri?=null
 override fun update(uri:Uri,v:ContentValues?,s:String?,a:Array<out String>?)=0
 override fun delete(uri:Uri,s:String?,a:Array<out String>?)=0
}