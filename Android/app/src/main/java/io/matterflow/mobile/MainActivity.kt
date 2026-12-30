@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class,androidx.compose.foundation.ExperimentalFoundationApi::class)
package io.matterflow.mobile

import android.content.*
import androidx.compose.ui.semantics.clearAndSetSemantics
import android.net.Uri
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import java.util.*
import java.text.SimpleDateFormat
import org.json.*

import androidx.activity.enableEdgeToEdge
import androidx.activity.SystemBarStyle
import android.graphics.BitmapFactory
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue

class MainActivity:androidx.activity.ComponentActivity(){
 private val vm get()=(application as FlowApp).flow
 internal val attachments=AttachmentPicker(this){vm}
 @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
 override fun onCreate(state:android.os.Bundle?){
  super.onCreate(state)
  enableEdgeToEdge()
  if(state==null)vm.notice(intent)
  setContent{
   val v=vm
   val light=when(v.dark){1,GRAPHITE->false;2->true;else->!isSystemInDarkTheme()}
   LaunchedEffect(light){
    val bars=if(light)SystemBarStyle.light(0,0) else SystemBarStyle.dark(0)
    enableEdgeToEdge(bars,bars)
   }
   MaterialTheme(colorScheme=remember(light,v.selectedTone,v.dark){flowColors(light,v.selectedTone,v.dark==GRAPHITE)}){
    val snack=remember{SnackbarHostState()}
    v.externalLink?.let{dest->
     Confirm("Открыть ссылку Mattermost?",v.account?.base.orEmpty()+" · "+dest.value,{v.externalLink=null}){
      v.externalLink=null;v.follow(dest)
     }
    }
    LaunchedEffect(v.error){if(v.error.isNotEmpty()){val s=v.error;snack.showSnackbar(s);if(v.error==s)v.error=""}}
    BackHandler(v.peekId.isNotBlank()||v.picture!=null||v.profile!=null||v.page!="home"||v.forward!=null||v.tab!=0){
      v.goBack()
    }
    Box(Modifier.fillMaxSize().background(colors.surface).safeDrawingPadding().imePadding()){
     key(v.account?.scope,v.team){
      when {
       v.account==null||v.page=="login"->BackSurface(v,"login",v.account!=null){Login(v)}
       v.forward!=null->BackSurface(v,"forward",true){Forward(v)}
       else->{
        val screens=androidx.compose.runtime.saveable.rememberSaveableStateHolder()
        if(v.page=="home"||v.page=="chat"){
         Box(M.fillMaxSize().then(if(v.page=="home")M else M.clearAndSetSemantics{})){
          BackSurface(v,"home:"+v.tab,v.page=="home"&&v.tab!=0){screens.SaveableStateProvider("rooms"){Home(v)}}
         }
        }
        AnimatedContent(v.page+if(v.page=="chat")v.key else "",transitionSpec={
          val returning=targetState=="home"||targetState=="info"&&initialState=="invite"||targetState=="jira"&&initialState=="issue"||targetState.startsWith("chat")&&initialState!="home"&&(!initialState.startsWith("chat")||targetState.length<initialState.length)
          if(targetState.startsWith("chat")&&!returning&&v.motion)slideInHorizontally(tween(220,easing=LinearOutSlowInEasing)){it} togetherWith ExitTransition.None
          else if(targetState=="home"||returning&&initialState.startsWith("chat"))EnterTransition.None togetherWith ExitTransition.None
          else if(v.motion)(slideInHorizontally(tween(172)){if(returning)-it/8 else it/5}+fadeIn(tween(118))) togetherWith fadeOut(tween(70))
          else EnterTransition.None togetherWith ExitTransition.None
        },label="screen"){route->
         if(route!="home")BackSurface(v,route+":"+v.tab,true){
         when(route){
          "find"->Find(v)
          "editProfile"->EditProfile(v)
          "dictionary"->Dictionary(v)
          "quick"->ReactionSettings(v)
          "manageFolders"->FolderManager(v)
          "smart"->SmartManager(v)
          "rules"->RulesScreen(v)
          "appearance"->AppearanceScreen(v)
          "diagnostics"->Diagnostics(v)
          "roomOptions"->v.chat?.let{RoomSettings(v,it.room)}
          "planned"->Planned(v)
          "files"->FileSearch(v)
          "drafts"->Drafts(v)
          "info"->ChannelInfo(v)
          "invite","group"->Invite(v,route=="group")
          "channel"->NewChannel(v)
          "pins","saved"->Collection(v,route=="pins")
          "connections","jira","issue"->Services(v,route)
          else->if(route=="chat"+v.key)ChatLayout(v)
         }
         }
        }
        if(v.guide&&!v.loading&&v.page=="home")SetupGuide(v)
        else if(v.offerAlerts&&v.page=="home"&&!v.loading&&v.rooms.isNotEmpty())AlertOffer(v)
        v.folderEditor?.let{Folders(v,it)}
        v.favoritePrompt?.let{request->
         Confirm(if(request.remove)"Убрать из избранного?" else "В избранное Mattermost?",
          if(request.remove)"На всех устройствах чат вернётся в исходную папку, если она доступна, или в стандартный раздел."
          else "Mattermost может убрать чат из прежней папки на других устройствах. Для закрепления только на телефоне выберите «Закрепить на телефоне».",
          {v.favoritePrompt=null}){v.applyFavorite(request)}
        }
        if(v.page=="home"&&v.peekId.isNotBlank())PreviewOverlay(v)
        if(v.page=="chat")v.meeting?.let{MeetingDialog(v,it)}
        v.tag?.let{MentionGroup(v,it)}
        v.profile?.let{Profile(v,it)}
        v.picture?.let{Viewer(v,it)}
        v.playback?.let{Playback(v,it)}
       }
      }
     }
     v.sharing?.let{if(v.account!=null&&v.page!="login")SharePicker(v,it)}
     SnackbarHost(snack,Modifier.align(Alignment.BottomCenter).padding(bottom=64.dp))
    }
   }
  }
 }
 private val network by lazy{getSystemService(android.net.ConnectivityManager::class.java)}
 private val changes=object:android.net.ConnectivityManager.NetworkCallback(){
  private var previous:android.net.Network?=null
  override fun onAvailable(current:android.net.Network){
   val changed=previous!=null&&previous!=current
   previous=current
   if(changed)runOnUiThread{if(!isDestroyed&&!vm.background)vm.networkRestored()}
  }
  override fun onCapabilitiesChanged(current:android.net.Network,caps:android.net.NetworkCapabilities){
   runOnUiThread{if(!isDestroyed)vm.metered=network.isActiveNetworkMetered}
  }
 }
 override fun onStart(){super.onStart();vm.active(true);runCatching{network.registerDefaultNetworkCallback(changes)}}
 override fun onStop(){runCatching{network.unregisterNetworkCallback(changes)};vm.active(false);super.onStop()}
 internal fun updateBlock()=vm.updateBlock()
 override fun onResume(){super.onResume();vm.refreshTrustPolicy();vm.checkPermission();vm.appUpdates.apk.resumed(this)}
 override fun onPause(){vm.appUpdates.apk.paused(this);super.onPause()}
 override fun onNewIntent(intent:Intent){super.onNewIntent(intent);vm.notice(intent)}
}
val night=darkColorScheme(primary=Color(0xFF7CBCFF),background=Color(0xFF121823),surface=Color(0xFF1A2230),surfaceVariant=Color(0xFF242D3A),
 onSurface=Color(0xFFECF1F8),onSurfaceVariant=Color(0xFFA5B5CA),outline=Color(0xFF2B3643),primaryContainer=Color(0xFF25436E),secondaryContainer=Color(0xFF222E3F),tertiaryContainer=Color(0xFF22456C))
val day=lightColorScheme(primary=Color(0xFF09539C),background=Color(0xFFF6F8FC),surface=Color.White,surfaceVariant=Color(0xFFEBF1F8),
 onSurface=Color(0xFF1B2A3D),onSurfaceVariant=Color(0xFF485D76),outline=Color(0xFFD6E0ED),primaryContainer=Color(0xFFCFE4FE),secondaryContainer=Color.White,tertiaryContainer=Color(0xFFCAE4FF))
val colors:ColorScheme @Composable get()=MaterialTheme.colorScheme
val fg:Color @Composable get()=colors.onSurface
val sub:Color @Composable get()=colors.onSurfaceVariant
val accent:Color @Composable get()=colors.primary
val blue:Color @Composable get()=colors.secondary
val round=RoundedCornerShape(16.dp)
val M=Modifier
private val dates=ThreadLocal.withInitial{mutableMapOf<String,SimpleDateFormat>()}
fun stamp(ms:Long,format:String="HH:mm"):String=if(ms<=0)"" else dates.get()!!.getOrPut(format){SimpleDateFormat(format,Locale.forLanguageTag("ru-RU"))}.apply{timeZone=TimeZone.getDefault()}.format(Date(ms))
fun dateLabel(ms:Long):String {
 val today=stamp(System.currentTimeMillis(),"yyyyMMdd")
 return stamp(ms,if(stamp(ms,"yyyyMMdd")==today)"HH:mm" else "dd.MM")
}
fun bytes(n:Long)=when{n<=0->"";n<1024->"$n Б";n<1048576->(n/1024).toString()+" КБ";else->"%.1f МБ".format(n/1048576.0)}
fun browse(ctx:Context,url:String){
 val u=Uri.parse(url)
 if(u.scheme in listOf("https","http")&&!u.host.isNullOrBlank()&&u.userInfo==null)
  runCatching{ctx.startActivity(Intent(Intent.ACTION_VIEW,u).addCategory(Intent.CATEGORY_BROWSABLE))}
}
fun copy(ctx:Context,text:String){ctx.getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("MatterFlow",text))}
@Composable fun Line(s:String,mod:Modifier=M,size:Int=15,color:Color=fg,bold:Boolean=false,n:Int=1){
 Text(s,mod,color=color,fontSize=size.sp,fontWeight=if(bold)FontWeight.SemiBold else FontWeight.Normal,maxLines=n,overflow=TextOverflow.Ellipsis,lineHeight=(size+5).sp)
}
@Composable fun Ico(icon:ImageVector,desc:String,tint:Color=sub,click:()->Unit){
 IconButton(onClick=click,modifier=M.size(48.dp)){Icon(icon,desc,tint=tint,modifier=M.size(23.dp))}
}
@Composable fun Bar(name:String,back:(()->Unit)?=null,actions:@Composable RowScope.()->Unit={}){
 Row(M.fillMaxWidth().heightIn(min=56.dp).padding(horizontal=6.dp),verticalAlignment=Alignment.CenterVertically){
  if(back!=null)Ico(Icons.Outlined.ArrowBack,"Назад",click=back)else Spacer(M.width(10.dp))
  Line(name,M.weight(1f),20,fg,true,n=2);actions()
 }
}
@Composable fun RowItem(icon:ImageVector,title:String,detail:String="",color:Color=fg,action:()->Unit){
 Row(M.fillMaxWidth().clickable(onClick=action).heightIn(min=50.dp).padding(horizontal=18.dp,vertical=10.dp),verticalAlignment=Alignment.CenterVertically){
  Icon(icon,null,tint=if(color==fg)accent else color,modifier=M.size(22.dp));Spacer(M.width(16.dp))
  Column(M.weight(1f)){Line(title,size=16,color=color,n=4);if(detail.isNotBlank())Line(detail,size=13,color=sub,n=5)}
 }
}
@Composable fun Field(value:String,hint:String,secret:Boolean=false,enabled:Boolean=true,update:(String)->Unit){
 OutlinedTextField(value,update,M.fillMaxWidth(),enabled=enabled,singleLine=true,shape=RoundedCornerShape(14.dp),label={Text(hint)},
  colors=OutlinedTextFieldDefaults.colors(unfocusedBorderColor=colors.outline,unfocusedContainerColor=colors.surface,focusedContainerColor=colors.surface,unfocusedLabelColor=sub),
  keyboardOptions=KeyboardOptions(keyboardType=if(secret)KeyboardType.Password else KeyboardType.Text,autoCorrectEnabled=false),
  visualTransformation=if(secret)PasswordVisualTransformation() else VisualTransformation.None)
}
@Composable fun Primary(text:String,enabled:Boolean=true,action:()->Unit){
 Button(action,enabled=enabled,shape=round,colors=ButtonDefaults.buttonColors(containerColor=blue,contentColor=Color.White),modifier=M.fillMaxWidth().heightIn(min=50.dp)){Text(text,fontSize=16.sp)}
}
@Composable fun Empty(text:String,icon:ImageVector=Icons.Outlined.Forum){
 Column(M.fillMaxWidth().padding(32.dp),horizontalAlignment=Alignment.CenterHorizontally,verticalArrangement=Arrangement.spacedBy(12.dp)){
  Icon(icon,null,tint=sub,modifier=M.size(38.dp));Text(text,color=sub,textAlign=TextAlign.Center)
 }
}
@Composable fun Login(v:Flow){
 val browser=LocalContext.current
 var oauth by remember{mutableStateOf(false)}
 var clientId by remember{mutableStateOf("")}
 var url by remember{mutableStateOf(Lab.base)}
 var login by remember{mutableStateOf(if(Lab.testing)"demo" else "")};var pass by remember{mutableStateOf(if(Lab.testing)"demo" else "")}
 var otp by remember{mutableStateOf("")};var useToken by remember{mutableStateOf(false)}
 var embedded by remember(url,v.embeddedAllowed){mutableStateOf(false)}
 val allowRoot=v.embeddedAllowed
 val keyboard=LocalSoftwareKeyboardController.current
 val focus=LocalFocusManager.current
 val scroll=rememberScrollState()
 val visible=remember{androidx.compose.foundation.relocation.BringIntoViewRequester()}
 var probing by remember{mutableStateOf(false)}
 DisposableEffect(Unit){onDispose{if((browser as? android.app.Activity)?.isChangingConfigurations!=true)v.cancelLogin()}}
 LaunchedEffect(v.loginNote){if(v.loginNote.isNotEmpty()){delay(120);visible.bringIntoView()}}
 fun submit(probe:Boolean){
  focus.clearFocus();keyboard?.hide()
  probing=probe
  v.login(url,if(probe)"" else login,if(probe||useToken)"" else pass,if(probe||useToken)"" else otp,
   if(!probe&&useToken)pass else "",allowRoot&&embedded,probe)
 }
 Column(M.fillMaxSize().background(colors.background).verticalScroll(scroll).padding(horizontal=24.dp,vertical=14.dp),
  horizontalAlignment=Alignment.CenterHorizontally,verticalArrangement=Arrangement.spacedBy(10.dp)){
  if(v.account!=null)Bar("Добавить аккаунт",v::back)
  Spacer(M.height(6.dp))
  Image(painterResource(R.drawable.mark),"MatterFlow",M.size(60.dp))
  Line("MatterFlow",size=26,bold=true)
  Line(if(Lab.testing)"Локальный стенд" else "Вход в Mattermost",size=16,color=sub)
  Field(url,"Адрес сервера",enabled=!v.loading){v.cancelLogin();url=it}
  if(allowRoot)Row(M.fillMaxWidth().clip(round).clickable(enabled=!v.loading&&url.isNotBlank()){embedded=!embedded;v.loginNote=""}.padding(vertical=3.dp),
   verticalAlignment=Alignment.CenterVertically){
   Column(M.weight(1f).padding(end=8.dp)){
    Text("Сертификат Минцифры РФ",color=fg,fontSize=15.sp,fontWeight=FontWeight.Medium)
    Text(if(url.isBlank())"Сначала укажите адрес сервера" else "Только для этого сервера и аккаунта",color=sub,fontSize=12.sp,lineHeight=16.sp)
   }
   Switch(embedded,{embedded=it;v.loginNote=""},enabled=!v.loading&&url.isNotBlank(),colors=SwitchDefaults.colors(checkedTrackColor=blue,checkedThumbColor=Color.White,uncheckedTrackColor=colors.surfaceVariant,uncheckedThumbColor=sub,uncheckedBorderColor=Color.Transparent))
  }
  if(oauth){
   Field(clientId,"ID публичного OAuth-приложения",enabled=!v.loading){v.cancelLogin();clientId=it}
   Text("Нужна регистрация OAuth с PKCE в Mattermost. Укажите этот адрес возврата. Браузер использует собственные сертификаты.",color=sub,fontSize=13.sp)
   Text(APP_CALLBACK,M.clickable{copy(browser,APP_CALLBACK)}.padding(8.dp),color=accent,fontSize=14.sp)
   Primary("Продолжить в браузере",!v.loading&&url.isNotBlank()&&clientId.isNotBlank()){v.startSSO(browser,url,clientId,allowRoot&&embedded)}
  }else{
  if(!useToken)Field(login,"Логин или почта",enabled=!v.loading){login=it;v.loginNote=""}
  Field(pass,if(useToken)"Токен доступа" else "Пароль",true,enabled=!v.loading){pass=it;v.loginNote=""}
  if(!useToken)Field(otp,"Код MFA, если требуется",true,enabled=!v.loading){otp=it;v.loginNote=""}
  }
  if(v.loginNote.isNotBlank()){
   val ink=if(v.loginSuccess)accent else colors.error
   Row(M.fillMaxWidth().bringIntoViewRequester(visible).background(ink.copy(.1f),round).padding(12.dp),verticalAlignment=Alignment.CenterVertically){
    Icon(if(v.loginSuccess)Icons.Outlined.CheckCircle else Icons.Outlined.Info,null,tint=ink,modifier=M.size(20.dp))
    Text(v.loginNote,M.padding(start=10.dp),color=ink,fontSize=14.sp,lineHeight=19.sp)
   }
  }
  if(!oauth)Primary(if(!v.loading)"Войти" else if(probing)"Проверка сервера…" else "Подключение…",!v.loading&&url.isNotBlank()&&pass.isNotBlank()&&(useToken||login.isNotBlank())){submit(false)}
  if(!Lab.testing)TextButton(onClick={v.cancelLogin();oauth=!oauth;pass="";otp=""},enabled=!v.loading){Text(if(oauth)"Назад ко входу" else "Войти через браузер · SSO")}
  if(!Lab.testing)OutlinedButton({submit(true)},enabled=!v.loading&&url.isNotBlank(),modifier=M.fillMaxWidth(),shape=round){
   Text("Проверить сервер без пароля")
  }
  if(!oauth)TextButton({useToken=!useToken;pass="";otp="";v.loginNote=""},enabled=!v.loading){Text(if(useToken)"Войти с паролем" else "Войти по токену")}
  Line("Android · "+BuildConfig.VERSION_NAME,size=12,color=sub)
 }
}
private val imageLimit=kotlinx.coroutines.sync.Semaphore(4)
@Composable fun networkImage(v:Flow,path:String,max:Int):ImageBitmap?{
 val a=v.api
 val cacheKey=path+"_"+max
 var b by remember(a,cacheKey){mutableStateOf(v.images.get(cacheKey)?.asImageBitmap())}
 val allowed=max>900||!path.startsWith("files/")||v.fetchMedia
 LaunchedEffect(a,cacheKey,allowed){
  if(!allowed)return@LaunchedEffect
  if(b!=null||a==null||(v.unavailable[cacheKey]?:0L)>System.currentTimeMillis())return@LaunchedEffect
  imageLimit.acquire()
  try{
   v.images.get(cacheKey)?.let{b=it.asImageBitmap();return@LaunchedEffect}
   val bitmap=withContext(Dispatchers.IO){
    val bytes=a.picture(path)
    val opts=BitmapFactory.Options().apply{inJustDecodeBounds=true}
    BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)
    opts.inJustDecodeBounds=false;opts.inSampleSize=1
    while(maxOf(opts.outWidth,opts.outHeight)/opts.inSampleSize>max)opts.inSampleSize*=2
    BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)
   }
   if(bitmap==null)throw java.io.IOException()
   if(a===v.api){v.unavailable.remove(cacheKey);if(max<=900)v.images.put(cacheKey,bitmap);b=bitmap.asImageBitmap()}
  }catch(e:CancellationException){throw e}catch(_:Exception){if(a===v.api)v.unavailable[cacheKey]=System.currentTimeMillis()+60000}finally{imageLimit.release()}
 }
 return b
}
val avatarColors=listOf(Color(0xFF2878BC),Color(0xFF9460C1),Color(0xFF218781),Color(0xFFC76B48),Color(0xFF546CD0),Color(0xFFBD557B))
@Composable fun Avatar(v:Flow,id:String,title:String,size:Int=48,kind:String="D",click:(()->Unit)?=null){
 DisposableEffect(v.api,id){val stop=v.observe(id);onDispose{stop()}}
 val user=kind=="D";val shape=if(user)CircleShape else RoundedCornerShape((size*0.32f).dp)
 val image=if(user&&id.isNotBlank())networkImage(v,"users/"+id+"/image",256)else null
 val tag=if(user)accent else avatarColors[(title.hashCode() and Int.MAX_VALUE)%avatarColors.size]
 Box(M.size(size.dp).then(if(click!=null)M.clickable(onClick=click)else M)){
  Box(M.fillMaxSize().clip(shape).background(if(user)avatarColors[(id.hashCode() and Int.MAX_VALUE)%avatarColors.size] else lerp(colors.surface,tag,.2f)),contentAlignment=Alignment.Center){
   if(image!=null)Image(image,null,M.fillMaxSize(),contentScale=ContentScale.Crop)
   else if(user){
    val initials=title.split(" ").filter{it.isNotBlank()}.take(2).joinToString(""){it.substring(0,Character.charCount(it.codePointAt(0)))}.uppercase()
    Text(initials,color=Color.White,fontWeight=FontWeight.SemiBold,maxLines=1,fontSize=with(LocalDensity.current){(size*.37f).dp.toSp()})
   }
   else Icon(when(kind){"P"->Icons.Outlined.Lock;"G"->Icons.Outlined.Groups;else->Icons.Outlined.Tag},null,tint=if(fg.luminance()>.5f)lerp(tag,Color.White,.52f)else lerp(tag,Color.Black,.22f),modifier=M.size((size*.50f).dp))
  }
  val state=v.presence[id]
  if(user&&state!=null&&state!="offline"&&size>=36)Box(M.align(Alignment.BottomEnd).size((size*0.29f).dp).background(when(state){"away"->Color(0xFFEDB347);"dnd","ooo"->Color(0xFFEC6869);else->Color(0xFF55D1A8)},CircleShape).border(2.dp,colors.surface,CircleShape))
 }
}
@Composable fun PersonRow(v:Flow,u:Person,detail:String="@"+u.login,activeAccount:Boolean=true,onClick:()->Unit){
 Row(M.fillMaxWidth().clickable(onClick=onClick).padding(horizontal=16.dp,vertical=9.dp),verticalAlignment=Alignment.CenterVertically){
  val display=if(activeAccount)v.names.visible(u).name else u.login
  Avatar(v,if(activeAccount)u.id else "",display,42);Column(M.padding(start=12.dp).weight(1f)){NameLine(v,display,if(activeAccount)u.id else "",16);Line(detail,size=13,color=sub)}
 }
}
@Composable fun Count(n:Int,hot:Boolean=false,muted:Boolean=false,compact:Boolean=false){
 if(n<=0)return
 val shape=if(compact)M.widthIn(min=with(androidx.compose.ui.platform.LocalDensity.current){25.sp.toDp()}).heightIn(min=17.dp)
  else M.defaultMinSize(minWidth=21.dp,minHeight=21.dp)
 val tint=if(muted)Color(0xFF627181)else if(hot)Color(0xFFBE3458)else if(compact)Color(0xff196ab4) else blue
 Box(shape.background(tint,CircleShape).padding(horizontal=if(compact)2.dp else 6.dp),contentAlignment=Alignment.Center){
  Line(if(n>99)"99+" else n.toString(),size=if(compact)11 else 12,color=Color.White,bold=true)
 }
}
fun status(s:String?)=when(s){"online"->"В сети";"away"->"Отошёл";"dnd"->"Не беспокоить";"offline"->"Не в сети";"ooo"->"Вне офиса";else->"Личный диалог"}
