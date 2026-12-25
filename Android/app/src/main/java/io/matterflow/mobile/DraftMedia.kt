package io.matterflow.mobile

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import java.io.*

private const val MEDIA_LIMIT=12L*1024*1024
private const val STORE_LIMIT=64L*1024*1024
internal val Context.vault get()=File(noBackupFilesDir,"draft-media")
internal fun vaultFile(dir:File,id:String,token:String):File{
 require(token==java.util.UUID.fromString(token).toString())
 val digest=java.security.MessageDigest.getInstance("SHA-256").digest(id.toByteArray())
 return File(dir,android.util.Base64.encodeToString(digest,11)+"-"+token)
}

// Called on the serial draft dispatcher. The authenticated name binds a blob to one draft.
internal fun Draft.stage(ctx:Context,store:SafeStore,id:String,grants:Set<Uri>):Draft{
 val saved=files.mapNotNull{f->
  if(f.source!=null||f.stored!=null||f.copyBytes==null&&f.uri in grants)return@mapNotNull f
  runCatching{
   val dir=ctx.vault.apply{mkdirs()}
   val out=vaultFile(dir,id,f.vaultId)
   if(!out.exists()){
    val budget=minOf(MEDIA_LIMIT,STORE_LIMIT-dir.listFiles()!!.sumOf{it.length()}-28)
    require(f.size<=budget&&budget>0)
    val part=File(dir,out.name+".tmp")
    try{
     val c=store.mediaCipher(out)
     var total=0L
     (f.copyBytes?.inputStream()?:requireNotNull(ctx.contentResolver.openInputStream(f.uri))).use{input->
      part.outputStream().use{output->
       output.write(c.iv)
       val buf=ByteArray(65536)
       while(true){
        val n=input.read(buf)
        if(n<0)break
        total+=n
        require(n>0&&total<=budget)
        c.update(buf,0,n)?.let{output.write(it)}
       }
       require(f.size<0||total==f.size)
       output.write(c.doFinal())
       output.fd.sync()
      }
     }
     check(part.renameTo(out))
    }finally{part.delete()}
   }
   f.copy(stored=out,copyBytes=null,size=out.length()-28)
  }.getOrNull()
 }
 return copy(files=saved,missing=missing||files.size!=saved.size)
}
internal fun Pick.mediaBytes(ctx:Context):ByteArray?{
 val file=stored?:return copyBytes
 require(file.length() in 28..MEDIA_LIMIT+28)
 val encrypted=file.readBytes()
 return (ctx.applicationContext as FlowApp).flow.store.mediaCipher(file,encrypted.copyOf(12))
  .doFinal(encrypted,12,encrypted.size-12)
}
internal fun Pick.previewDescriptor(ctx:Context):ParcelFileDescriptor?{
 if(stored==null)return ctx.contentResolver.openFileDescriptor(uri,"r")
 val data=requireNotNull(mediaBytes(ctx))
 val tmp=File.createTempFile("frame",null,ctx.cacheDir)
 return try{
  RandomAccessFile(tmp,"rw").use{
   // Unlink before writing any plaintext. Renderer receives only a seekable descriptor.
   check(tmp.delete())
   it.write(data);it.seek(0)
   ParcelFileDescriptor.dup(it.fd)
  }
 }finally{tmp.delete()}
}
