function Get-ReleaseStep {
 param([string]$Base,[string]$Commit,[string]$Main,[string]$Tag,[string]$State,[hashtable]$Assets,[hashtable]$Expected)
 if($Main -cnotin @($Base,$Commit)){throw 'Remote main changed'}
 if($Tag -and $Tag -cne $Commit){throw 'Wrong remote tag'}
 if($State -cnotin 'absent','draft','published'){throw 'Unknown state'}
 if(!$Tag -and $State -ne 'absent'){throw 'Release without verified tag'}
 if($Main -ceq $Commit -and $State -ne 'published'){throw 'Premature main'}
 foreach($name in $Assets.Keys){
  if($name -cnotin $Expected.Keys -or $Expected[$name] -ne $Assets[$name]){throw 'Unexpected remote asset'}
 }
 if(!$Tag){return 'tag'}
 if($State -eq 'absent'){return 'draft'}
 if($Assets.Count -ne $Expected.Count){
   if($State -eq 'published'){throw 'Incomplete public release'}
   return 'upload'
 }
 if($State -eq 'draft'){return 'publish'}
 if($Main -cne $Commit){return 'main'}
 return 'verify'
}
function Get-RequiredChecks {
 'privacy','rights','source','docs','build','integration','ui','drafts','auth','isolation','bannerClick','currentUser','silent','upgrade','uninstall','versions','hashRejection','managedNetwork','packages','security','profileStatus','tray','onboarding','headerUpdate','routes8','lostResponse','policyChange','viewer','runtimeMissing','migration','recovery','editor','schedule','quotedReply','webInterop','sendState','multimedia','unread','startMenu','userSeparation','installedHash','noUac'
}
function Test-Admission {
 param($Record,[string]$Commit,[hashtable]$Expected,[string]$TreeDigest,[string]$ClientDigest)
 if(!$ClientDigest -or $Record.client -cne $ClientDigest -or $Record.installedClient -cne $ClientDigest){throw 'Installed client not verified'}
 if($Record.commit -cne $Commit -or $Record.version -cne '0.1.0' -or $Record.archive -cne $TreeDigest -or $Record.decision -cne 'GO'){throw 'No matching release approval'}
 foreach($item in (Get-RequiredChecks)){
  if($Record.checks.$item -cne 'PASS'){throw "Gate not passed: $item"}
 }
 if(!$Record.checks -or @($Record.checks.PSObject.Properties|Where-Object {$_.Value -cne 'PASS'}).Count){throw 'Open release gates'}
 if(@($Record.assets.PSObject.Properties).Count -ne $Expected.Count){throw 'Unapproved asset count'}
 foreach($k in $Expected.Keys){if($Record.assets.$k -cne $Expected[$k]){throw 'Unapproved asset'}}
}
