package io.matterflow.mobile

internal class RecentIds(private val capacity:Int){
 private val ids=linkedSetOf<String>()
 operator fun contains(id:String)=id in ids
 fun add(id:String){
  ids.remove(id);ids.add(id)
  if(ids.size>capacity)ids.remove(ids.first())
 }
 fun clear()=ids.clear()
}
