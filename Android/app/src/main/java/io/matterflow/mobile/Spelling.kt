package io.matterflow.mobile

import java.io.InputStream
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

internal data class Mark(val start:Int,val end:Int,val word:String)

// Compact index over the unmodified dictionaries. Only the single-character PFX/SFX
// flags used by these two files are supported. No native library or system IME API.
internal class Lexicon(dic:InputStream, aff:InputStream){
 private fun fold(word:String)=word.lowercase().replace('ё','е').replace('’','\'')
 private val entries=dic.bufferedReader().use{it.readText()}.trimEnd()+"\n"
 private val index=IntArray(Integer.highestOneBit(entries.substringBefore('\n').trim().toInt()*3)*2)
 private val mask=index.lastIndex
 private data class Rule(val flag:Char,val strip:String,val add:String,val match:Regex,val cross:Boolean)
 private val suffix=mutableMapOf<Char?,MutableList<Rule>>()
 private val prefix=mutableListOf<Rule>()
 init{
  var offset=entries.indexOf('\n')+1
  while(offset<entries.length){
   val end=entries.indexOf('\n',offset)
   val base=fold(entries.substring(offset,end).trim().substringBefore('/'))
   if(base.isNotEmpty()){
    var i=base.hashCode() and mask
    while(index[i]!=0)i=(i+1) and mask
    index[i]=offset
   }
   offset=end+1
  }
  val spaces=Regex("\\s+")
  val cross=mutableSetOf<String>()
  aff.bufferedReader().useLines{lines->lines.forEach{line->
   val p=line.trim().split(spaces)
   if(p.size>=4&&(p[0]=="PFX"||p[0]=="SFX")){
    val key=p[0]+p[1]
    if(p.size==4){if(p[2]=="Y")cross.add(key)}
    else{
     val pre=p[0]=="PFX"
     fun part(i:Int)=if(p[i]=="0")"" else fold(p[i])
     val r=Rule(p[1].single(),part(2),part(3),Regex(if(pre)"^"+fold(p[4]) else fold(p[4])+"$"),key in cross)
     if(pre)prefix.add(r)else suffix.getOrPut(r.add.lastOrNull()){mutableListOf()}.add(r)
    }
   }
  }}
 }
 private fun contains(word:String,a:Char?=null,b:Char?=null):Boolean{
  var i=word.hashCode() and mask
  while(index[i]!=0){
   val offset=index[i]
   val row=entries.substring(offset,entries.indexOf('\n',offset)).trim()
   if(fold(row.substringBefore('/'))==word){
    val flags=row.substringAfter('/',"")
    if((a==null||a in flags)&&(b==null||b in flags))return true
   }
   i=(i+1) and mask
  }
  return false
 }
 private fun inflected(word:String,pre:Rule?=null):Boolean{
  if(contains(word,pre?.flag))return true
  for(last in listOf(word.lastOrNull(),null)){
   for(r in suffix[last].orEmpty()){
    if(pre!=null&&(!pre.cross||!r.cross)||!word.endsWith(r.add))continue
    val root=word.dropLast(r.add.length)+r.strip
    if(contains(root,r.flag,pre?.flag)&&r.match.containsMatchIn(root))return true
   }
  }
  return false
 }
 fun accepts(raw:String):Boolean{
  val word=fold(raw)
  if(inflected(word))return true
  return prefix.any{r->
   if(!word.startsWith(r.add))false else{
    val root=r.strip+word.drop(r.add.length)
    r.match.containsMatchIn(root)&&inflected(root,r)
   }
  }
 }
}

internal class Spelling(private val open:(String)->InputStream){
 private fun load(id:String)=Lexicon(open("$id.dic"),open("$id.aff"))
 private val ru by lazy{load("ru_RU")}
 private val en by lazy{load("en_US")}
 private fun common(lang:String)=open("frequency-"+lang+".txt").bufferedReader().useLines{lines->
  lines.take(12000).associate{it.substringBefore(' ') to it.substringAfter(' ').toInt()}
 }
 private val ruCommon by lazy{common("ru")}
 private val enCommon by lazy{common("en")}
 private fun lex(s:String)=if(s.first().lowercaseChar() in 'а'..'я'||s.first().lowercaseChar()=='ё')ru else en
 private val terms="android ios linux macos windows git github gitlab telegram matterflow mattermost express jira hunspell api vpn url dns tcp http https json xml ssh rdp usb wifi sql ldap tls pdf png jpg gif docx xlsx apk ip sdk adb cpu gpu чат чаты чате чата тред треды треде эмодзи скрин скриншот".split(' ').toSet()
 private val tokens=Regex("""(?m)^\s*/[a-zA-Z][^\n]*|\x60{3}[\s\S]*?(?:\x60{3}|\z)|\x60[^\x60\n]*(?:\x60|$)|(?:[a-zA-Z]+://|www\.|[a-zA-Z]:[\\/]|\\\\|/)\S+|[\w.+-]+@[\w.-]+|[@#~][\p{L}\d._-]+|:[\w+-]+:|[\p{L}\d_-]+(?:\.[\p{L}\d_-]+)+(?:/\S*)?|[\p{L}\d_]+(?:['’-][\p{L}\d_]+)*""")
 private val word=Regex("""(?:[А-Яа-яЁё]+|[a-zA-Z]+(?:['’][a-zA-Z]+)?)""")
 suspend fun check(text:String,ignoreTechnical:Boolean=true):List<Mark>{
  val seen=hashMapOf<String,Boolean>()
  val bad=mutableListOf<Mark>()
  for(m in tokens.findAll(text)){
   currentCoroutineContext().ensureActive()
   val italic=m.value.length>2&&m.value.first()=='_'&&m.value.last()=='_'
   val s=if(italic)m.value.drop(1).dropLast(1) else m.value
   if(s.length !in 2..48||!word.matches(s)||ignoreTechnical&&(s.length<=6&&s.all{it.isUpperCase()}||s.lowercase() in terms))continue
   val start=m.range.first+if(italic)1 else 0
   if(!seen.getOrPut(s){lex(s).accepts(s)})bad.add(Mark(start,start+s.length,s))
  }
  return bad
 }
 // Generate candidates only on an explicit tap. Do not retain words or drafts.
 suspend fun suggest(raw:String):List<String>{
  val s=raw.lowercase()
  if(s.length !in 2..24)return emptyList()
  val dict=lex(s)
  val rows=if(dict===ru)listOf("йцукенгшщзхъ","фывапролджэ","ячсмитьбюё")else listOf("qwertyuiop","asdfghjkl","zxcvbnm")
  val alphabet=rows.joinToString("")
  val choices=linkedMapOf<String,Int>()
  fun offer(w:String,rank:Int){
   if(w!=s&&w.length>1&&(choices[w]?:99)>rank&&dict.accepts(w))choices[w]=rank
  }
  for(i in 0..s.length){
   currentCoroutineContext().ensureActive()
   if(i+1<s.length)offer(s.replaceRange(i,i+2,""+s[i+1]+s[i]),0)
   if(i<s.length)offer(s.removeRange(i,i+1),if(i>0&&s[i]==s[i-1])0 else 2)
   for(c in alphabet){
    if(i<s.length){
     val a=rows.indexOfFirst{s[i] in it};val b=rows.indexOfFirst{c in it}
     val nearby=a>=0&&b>=0&&kotlin.math.abs(a-b)<=1&&kotlin.math.abs(rows[a].indexOf(s[i])-rows[b].indexOf(c))<=1
     offer(s.replaceRange(i,i+1,c.toString()),if(nearby)1 else 3)
    }
    offer(s.replaceRange(i,i,c.toString()),if(s.getOrNull(i)==c||s.getOrNull(i-1)==c)0 else 2)
   }
  }
  val usage=if(dict===ru)ruCommon else enCommon
  return choices.keys.sortedByDescending{
   kotlin.math.ln(1.0+(usage[it]?:0))-choices.getValue(it)*1.15
  }.take(5).map{w->when{
   raw.all{it.isUpperCase()}->w.uppercase()
   raw.first().isUpperCase()->w.replaceFirstChar{it.uppercase()}
   else->w
  }}
 }
}
