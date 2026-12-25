package io.matterflow.mobile

import org.json.JSONObject

internal fun folded(value:String)=value.lowercase().replace('ё','е').trim().replace(spaces," ")
private val spaces=Regex("\\s+")
private val roman="a b v g d e zh z i y k l m n o p r s t u f kh ts ch sh shch - y - e yu ya".split(" ")
internal fun latinName(text:String)=buildString{
 for(c in folded(text))when(c){
  'ъ','ь'->Unit
  in 'а'..'я'->append(roman[c-'а'])
  else->append(c)
 }
}
internal fun nameQueries(text:String):List<String>{
 val q=text.trim().replace(spaces," ")
 val terms=linkedSetOf(q)
 if(q.contains("ё",true))terms+=q.lowercase().replace('ё','е')
 val latin=latinName(q)
 if(latin!=q.lowercase()){
  terms+=latin
  terms+=latin.replace("ey","ei").replace("iy","ii").replace("ya","ia").replace("yu","iu").replace("kh","h")
  if(q.contains("ьи",true))terms+=latin.replace("li","lyi")
  if(q.contains("кс",true))terms+=latin.replace("ks","x")
 }
 val w=latin.split(" ")
 if(w.size>=2){if(w.size>2)terms+=w.take(2).joinToString(" ");terms+=w[1]+" "+w[0]}
 if(w.size==2)terms+=q.split(" ").asReversed().joinToString(" ")
 return terms.filter{it.isNotBlank()}.distinctBy{it.lowercase()}.take(6)
}

internal data class NameChoice(val mode:Int=1,val translate:Boolean=false,val force:Boolean=false)
internal val NameChoice.cyrillic get()=translate&&mode!=3
internal fun NameChoice.fromGuide(enabled:Boolean,forced:Boolean):NameChoice{
 if(!enabled&&!cyrillic)return this
 return copy(mode=if(enabled&&!cyrillic)1 else mode,translate=enabled,force=enabled&&forced)
}
internal data class DisplayPolicy(val mode:Int=3,val full:Boolean=false,val translate:Boolean=false,val force:Boolean=false){
 fun allowed(p:Person)=full&&mode!=3&&!(mode==2&&p.nick.isNotBlank())
 fun label(p:Person,engine:LocalNames?):String=when{
  mode==2&&p.nick.isNotBlank()->p.nick.trim()
  !allowed(p)->p.login
  translate&&!p.bot&&engine!=null->engine.local(p.first,p.last,force)?:p.original
  else->p.original
 }
 fun original(p:Person)=p.original.takeIf{allowed(p)&&translate&&!p.bot&&it!=p.name}
 fun matches(p:Person,input:String):Boolean{
  val q=folded(input.trim().trimStart('@'))
  if(p.inactive||q.isEmpty())return false
  val fields=listOf(p.login,p.name,if(full&&mode!=3)p.original else "").map(::folded)
  return listOf(q,latinName(q)).any{it.isNotBlank()&&it.split(' ').all{w->fields.any{field->w in field}}}
 }
}
internal fun namePolicy(cfg:JSONObject?,pref:String,choice:NameChoice):DisplayPolicy{
 if(cfg==null)return DisplayPolicy()
 val locked=cfg.optBoolean("LockTeammateNameDisplay")
 val full=cfg.optBoolean("ShowFullName",true)
 val requested=if(!locked&&pref.isNotBlank())pref else cfg.optString("TeammateNameDisplay")
 val mode=if(!locked&&choice.mode in 1..3)choice.mode else when(requested){
  "full_name"->1;"nickname","nickname_full_name"->2;else->3
 }
 return DisplayPolicy(mode,full,choice.translate&&!locked&&full&&mode!=3,choice.force)
}

// Sorted UTF-8 records, indexed by byte offset. Avoid a 140k-entry map of strings on phones.
private class NameLexicon(val bytes:ByteArray){
 private val start=IntArray(bytes.count{it==10.toByte()}+2)
 private var size=0
 init{
  for(i in bytes.indices)if(bytes[i]==10.toByte())start[++size]=i+1
  if(start[size]<bytes.size)start[++size]=bytes.size
 }
 operator fun get(key:String):String?{
  var lo=0;var hi=size
  while(lo<hi){
   val mid=(lo+hi) ushr 1
   val at=start[mid];val end=start[mid+1]
   var i=0
   while(i<key.length&&at+i<end&&bytes[at+i].toInt()==key[i].code)i++
   val b=if(at+i<end)bytes[at+i].toInt() else 0
   if(i==key.length&&b<=32)return bytes.decodeToString(at+i+1,end).trimEnd()
   if(i<key.length&&b<key[i].code)lo=mid+1 else hi=mid
  }
  return null
 }
}

// Kotlin implementation of the macOS name model, using the same four data files.
internal class LocalNames(read:(String)->ByteArray){
 private val cost=read("trigrams.bin").also{require(it.size==35937)}
 private val families=NameLexicon(read("family.txt"))
 private val variants=NameLexicon(read("variants.tsv"))
 private fun index(data:String)=buildMap{
  for(entry in data.trim().split(spaces)){
   val parts=entry.split('=')
   put(latinName(parts.first()),parts.first())
   for(spelling in parts.drop(1))put(spelling,parts.first())
  }
 }
 private val given=buildMap{
  val data=read("given.txt").decodeToString()
  putAll(index(data))
  for(name in data.lines().filter{it.isNotBlank()})putIfAbsent(latinName(name).replace("ya","ia").replace("yu","iu").replace('y','i'),name)
  putAll(index(read("aliases0.txt").decodeToString()))
 }
 private val familyOverrides=index(read("aliases1.txt").decodeToString())
 private val middles=index(read("aliases2.txt").decodeToString())
 private fun known(word:String)=familyOverrides[word]?:families[word]
 private data class Path(val letters:String="",val history:Int=0,val score:Int=0)
 private fun price(history:Int,id:Int)=cost[history*33+id].toInt() and 255
 private val pairs="shch:щ:0 sch:щ:8 zh:ж:0 kh:х:0 ts:ц:0 ch:ч:0 sh:ш:0 yu:ю:0 ya:я:0 yo:е:0 ye:е:4 ia:я:18 iu:ю:16 iy:ий:-15 ii:ий:-12 ei:ей:-10 ai:ай:-8 oi:ой:-8 ye:ье:-6 ie:ье:8 ya:ья:6 ia:ья:12 yu:ью:6 iu:ью:12".split(" ").map{
  val (a,b,c)=it.split(':');Triple(a,b,c.toInt())
 }
 private val single="а б ц д е ф г х и й к л м н о п - р с т у в - кс ы з".split(' ')
 internal fun decode(word:String):String?{
  if(word.length !in 3..40||word.any{it !in 'a'..'z'})return null
  val beam=Array(word.length+1){ArrayList<Path>(7)}
  beam[0].add(Path())
  for(i in word.indices){
   fun extend(n:Int,s:String,penalty:Int){
    val out=beam[i+n]
    for(path in beam[i]){
     var h=path.history;var score=path.score+penalty
     for(letter in s){
      val id=letter-'а'+1
      score+=price(h,id);h=h%33*33+id
     }
     val old=out.indexOfFirst{it.history==h}
     if(old>=0){if(out[old].score<=score)continue;out.removeAt(old)}
     val pos=out.indexOfFirst{it.score>score}.let{if(it<0)out.size else it}
     if(pos<6){out.add(pos,Path(path.letters+s,h,score));if(out.size>6)out.removeAt(6)}
    }
   }
   for((src,dst,w) in pairs)if(word.startsWith(src,i))extend(src.length,dst,w)
   if(i==0&&word[i]=='e')extend(1,"э",18)
   if(word[i]=='y')extend(1,"й",0)
   val letter=single[word[i]-'a']
   if(letter=="-")continue
   extend(1,letter,0)
   if(i>0&&word[i-1] in "lnrtsdz"&&letter !in listOf("а","о","у","ы","й"))extend(1,"ь"+letter,-6)
  }
  val best=beam.last().minByOrNull{it.score+price(it.history,0)}?.letters?:return null
  return best.takeUnless{it.first() in "ьый"||"ьь" in it}?.replaceFirstChar{it.uppercaseChar()}
 }
 private val suffixes="ov ova ev eva in ina yn yna skiy skii tskiy tskii enko chuk yuk yan ian yants ovich evich shvili dze ykh ikh ets chik nik uk iy aya aia ko ich iuk".split(" ")
 private fun family(s:String):String?{
  if(s.length !in 3..40||s in listOf("martin","austin","franklin","kevin","klein"))return null
  known(s)?.let{return it}
  if(s.endsWith('a')&&listOf("ova","eva","ina","yna").any{s.endsWith(it)})known(s.dropLast(1))?.let{return it+"а"}
  for(end in listOf("skaya","skaia","tskaya","tskaia","sky","tsky"))if(s.endsWith(end)){
   val base=s.removeSuffix(end)+(if(end.startsWith('t'))"tskiy" else "skiy")
   val value=known(base)?:decode(base)?:return null
   return if(end.endsWith('a'))value.takeIf{it.endsWith("ий")}?.let{it.dropLast(2)+"ая"} else value
  }
  val stem=s.removeSuffix(suffixes.firstOrNull{s.endsWith(it)}?:return null)
  return if(stem.length>=2&&stem.any{it in "aeiouy"})decode(s) else null
 }
 private fun middle(s:String):String?{
  middles[s]?.let{return it}
  for((end,ru) in listOf("ovich" to "ович","ovna" to "овна","evich" to "евич","evna" to "евна"))if(s.endsWith(end)){
   val stem=s.removeSuffix(end)
   given[stem]?.let{return if(it.last() in "ьй")it.dropLast(1)+(if(end.endsWith("na"))"евна" else "евич") else it+ru}
   if(end.startsWith('e'))for(x in listOf("y","i","iy"))given[stem+x]?.takeIf{it.endsWith('й')}?.let{return it.dropLast(1)+ru}
  }
  return null
 }
 private fun russian(first:String,last:String,force:Boolean):String?{
  if(first.length+last.length>180||(first+last).any{it.code>127})return null
  var a=first.trim().lowercase()
  var b=last.trim().lowercase()
  if(a.isEmpty()||b.isEmpty()){
   val parts=(a+b).split(spaces)
   if(parts.size<2)return null
   if(parts[0] in given){a=parts.dropLast(1).joinToString(" ");b=parts.last()}
   else {a=parts.drop(1).joinToString(" ");b=parts[0]}
  }
  if(!a.any{it.isWhitespace()}&&a !in given&&b.split(spaces).first() in given){val temp=a;a=b;b=temp}
  val w=a.split(spaces)
  if(w.size>2||b.count{it=='-'}>1)return null
  var result=given[w.first()]?:return null
  if(w.size==2)result+=" "+(middle(w[1])?:return null)
  for((idx,part) in b.split('-').withIndex()){
   if(part.any{it !in 'a'..'z'})return null
   val value=family(part)?:return null
   val extra=if(force&&known(part)==null)variants["f"+part] else null
   result+=(if(idx==0)" " else "-")+(extra?.takeIf{folded(it)!=folded(value)}?:value)
  }
  return result
 }
 private val common="Мэтью=matthew Шекспир=shakespeare Чарльз=charles Хосе=jose Алекс=alex Джон=john Джеймс=james Джек=jack Крис=chris Смит=smith Блэк=black Уайт=white Майкл=michael Джордж=george Браун=brown Уильям=william Дэвид=david Джонс=jones Питер=peter Мартин=martin".split(" ").associate{it.substringAfter("=") to it.substringBefore("=")}
 private val phonemes="shch:щ sch:ш tch:ч zh:ж kh:х ch:ч sh:ш th:т ph:ф ck:к ts:ц yu:ю ya:я yo:ё ye:е qu:кв oo:у ee:и ay:ай ey:ей oy:ой".split(" ").map{it.substringBefore(':') to it.substringAfter(':')}
 private val alphabet="а б к д е ф г х и дж к л м н о п к р с т у в в кс и з".split(" ")
 private fun phonetic(s:String)=buildString{
  var i=0
  while(i<s.length){
   val part=phonemes.firstOrNull{s.startsWith(it.first,i)}
   append(part?.second?:alphabet[s[i]-'a']);i+=part?.first?.length?:1
  }
 }.replaceFirstChar{it.uppercaseChar()}
 private val substitutions=buildMap<Char,String>{
  for((letters,dst) in listOf("áàâäãåąā" to "a","éèêëěęē" to "e","íìîïī" to "i","óòôöõøō" to "o","úùûüū" to "u","ñń" to "n","č" to "ch","ćç" to "c","š" to "sh","ž" to "zh","ł" to "l","ß" to "ss"))for(c in letters)put(c,dst)
 }
 private fun forced(first:String,last:String):String?{
  val source=(first.trim()+" "+last.trim()).trim()
  if(source.isEmpty()||source.toByteArray().size>512||source.any{it in "@/\\_:"||it.isDigit()||it.isISOControl()}||
     source.split(spaces).any{'.' in it.trimEnd('.')})return null
  val start=if(first.isNotBlank()&&last.isNotBlank())first.trim().length+1 else source.indexOfLast{it.isWhitespace()}.let{if(it<0)Int.MAX_VALUE else it+1}
  val result=buildString{
   val token=StringBuilder()
   for((i,c) in (source+" ").withIndex()){
    val lower=c.lowercaseChar()
    if(lower in 'a'..'z'||lower in substitutions){token.append(substitutions[lower]?:lower.toString());continue}
    if(token.isNotEmpty()){
     val word=token.toString();token.clear()
     val alt=if(i>start)familyOverrides[word]?:variants["f"+word]?:if(word.endsWith("off")||word.endsWith("eff"))known(word.dropLast(2)+"v") else null else variants["g"+word]
     append(common[word]?:alt?:given[word]?:middle(word)?:family(word)?:phonetic(word))
    }
    append(c)
   }
  }.dropLast(1)
  return result.takeIf{it!=source}
 }
 fun local(first:String,last:String,force:Boolean):String?{
  if(first.length+last.length>512)return null
  return russian(first,last,force)?:if(force)forced(first,last) else null
 }
}
