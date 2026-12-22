#Requires -Version 7.3
[CmdletBinding()]
param([string]$OutDir,[switch]$Publish,[string]$Admission)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-state.ps1"
function Invoke-GitChecked {
 $v = & git @args
 if($LASTEXITCODE){throw 'git failed'}
 $v
}
function Invoke-GhChecked {
 $v = & gh @args
 if($LASTEXITCODE){throw 'GitHub request failed. Check remote state before resuming.'}
 $v
}
function Get-Digest([string]$Path){(Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()}
function Compare-Sources([string]$Archive,[string]$Root,[string]$Subdir){
 $zip=[IO.Compression.ZipFile]::OpenRead($Archive)
 try{
  $entries=@($zip.Entries|Where-Object Name)
  if($entries.Count -ne $files.Count){throw 'Archive file count mismatch'}
  $seen=[Collections.Generic.HashSet[string]]::new()
  foreach($entry in $entries){
   if(!$entry.FullName.StartsWith($Subdir,[StringComparison]::Ordinal)){throw 'Archive prefix'}
   $name=$entry.FullName.Substring($Subdir.Length)
   if(!$seen.Add($name) -or $name -cnotin $files){throw 'Archive path mismatch'}
   $stream=$entry.Open()
   try{$h=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))}finally{$stream.Dispose()}
   if($h -ne (Get-Digest (Join-Path $Root $name))){throw "Archive mismatch $name"}
  }
 }finally{$zip.Dispose()}
}
Push-Location "$PSScriptRoot/../.."
try{
 $root=$pwd.Path
 $id='Bedmah/MatterFlow'
 $base='35d0640772c7c69c51c457131b51009d329bd718'
 $url="https://github.com/$id"
 $v=(Get-Content version.txt -Raw)
 if($v -cnotmatch '\A0\.1\.0\n?\z' -or [IO.File]::ReadAllBytes("$root/version.txt")[0] -ne 48){throw 'Unexpected release version'}
 $v=$v.TrimEnd()
 $tag="v$v"
 $sha=Invoke-GitChecked rev-parse HEAD
 if((Invoke-GitChecked rev-list --parents -n1 HEAD) -cne "$sha $base"){throw 'Expected one import on the reviewed main'}
 Invoke-GitChecked merge-base --is-ancestor 2774033cdb6df8ee495358ef97e2bb8bce9cc681 $base
 if(Invoke-GitChecked status --porcelain --untracked-files=all){throw 'Uncommitted files'}
 if(Invoke-GitChecked diff --name-only $base HEAD -- LICENSE){throw 'License was changed'}
 $identity=Invoke-GitChecked show -s --format=%an:%ae $base
 if((Invoke-GitChecked show -s --format=%an:%ae:%cn:%ce HEAD) -cne "$identity`:$identity"){throw 'Review author'}
 if((Invoke-GitChecked diff --check $base $sha)){throw 'Invalid import'}
 $files=@(Invoke-GitChecked -c core.quotepath=false ls-tree -r --name-only HEAD)
 foreach($f in $files){
   if($f -cnotmatch '^(LICENSE|README\.md|CHANGELOG\.md|version\.txt|\.gitignore|\.gitattributes|Docs/(licenses/[\w.-]+|[\w.-]+\.(md|svg))|Source/(Cargo\.toml|Cargo\.lock|deny\.toml|build\.rs|(?:src|tests|examples|assets)/[\w./-]+\.rs|scripts/[\w-]+\.ps1|installer/MatterFlow\.nsi|examples/fixture\.html|assets/(icons\.png|app\.rc)))$'){throw "Path outside manifest: $f"}
 }
 if((Invoke-GitChecked ls-tree -r HEAD)|Where-Object {$_ -notmatch '^100644 blob '}){throw 'Unsupported tree mode'}
 $download="$url/releases/download/$tag/MatterFlow-$v-Setup-x64.exe"
 $news="$url/releases/tag/$tag"
 foreach($f in 'README.md','Docs/README.en.md'){
   $readme=Get-Content $f -Raw
   if(!$readme.Contains("https://t.me/bebmah") -or !$readme.Contains("]($download)") -or !$readme.Contains("]($news)") -or $readme.IndexOf($download) -gt $readme.IndexOf($news)){throw 'Stale README'}
 }
 if(!$OutDir){$OutDir=Join-Path $env:LOCALAPPDATA ("MatterFlowBuild/"+$sha.Substring(0,12)+'-'+(Get-Date -Format yyyyMMddHHmmss))}
 $OutDir=[IO.Path]::GetFullPath($OutDir)
 if($OutDir.StartsWith($root,[StringComparison]::OrdinalIgnoreCase)){throw 'Choose a private output folder outside git'}
 $archive=Join-Path $OutDir 'source.zip'
 $manifest=Join-Path $OutDir 'build.json'
 if(!$Publish){
  if(Test-Path -LiteralPath $OutDir){throw 'Output already exists. Choose a new folder.'}
  $null=New-Item $OutDir -ItemType Directory
  Invoke-GitChecked archive --format=zip "--output=$archive" $sha
  Compare-Sources $archive $root ''
  & "$PSScriptRoot/build.ps1" -OutDir $OutDir
 }else{
  if(!$Admission -or !(Test-Path -LiteralPath $Admission -PathType Leaf)){throw 'No private admission record'}
  Compare-Sources $archive $root ''
 }
 $folder=Join-Path $OutDir release
 $names=@("MatterFlow-$v-Setup-x64.exe","SBOM.json","SHA256SUMS.txt")
 $found=@(Get-ChildItem -LiteralPath $folder -Force)
 if($found.Count -ne 3 -or @($found | Where-Object {$_.Name -cnotin $names -or $_.Attributes -band [IO.FileAttributes]::ReparsePoint}).Count){throw 'Asset list mismatch'}
 $hashes=@{}
 foreach($k in $names){$hashes[$k]=Get-Digest (Join-Path $folder $k)}
 $lines=@(Get-Content "$folder/SHA256SUMS.txt")
 if($lines.Count -ne 2){throw 'Wrong checksum count'}
 foreach($k in $names[0..1]){if("$($hashes[$k])  $k" -cnotin $lines){throw 'Checksum mismatch'}}
 $digest=Get-Digest $archive
 if(!$Publish){
  @{commit=$sha;version=$v;assets=$hashes;archive=$digest;client=(Get-Digest "$OutDir/client/MatterFlow.exe")} |ConvertTo-Json|Set-Content $manifest
  Write-Output "Local build only. $OutDir"
  return
 }
 if(([IO.Path]::GetFullPath($Admission)).StartsWith($root,[StringComparison]::OrdinalIgnoreCase)){throw 'Private approval required'}
 $record=Get-Content -LiteralPath $Admission -Raw|ConvertFrom-Json
 Test-Admission $record $sha $hashes $digest (Get-Digest "$OutDir/client/MatterFlow.exe")
 $build=Get-Content -LiteralPath $manifest -Raw|ConvertFrom-Json
 if($build.version -cne $v -or $build.commit -cne $sha -or $build.archive -cne $digest -or $build.client -cne (Get-Digest "$OutDir/client/MatterFlow.exe")){throw 'Build provenance mismatch'}
 foreach($k in $names){if($build.assets.$k -cne $hashes[$k]){throw 'Build digest mismatch'}}
 foreach($remote in @((Invoke-GitChecked remote get-url origin),(Invoke-GitChecked remote get-url --push origin))){
   if($remote -cne "$url.git"){throw 'Wrong origin'}
 }
 $env:GH_HOST='github.com'
 if((Invoke-GhChecked api user --jq '.login') -cne 'Bedmah'){throw 'Wrong publisher'}
 if((Invoke-GhChecked api "repos/$id" --jq '.permissions.push') -cne 'true'){throw 'No push access'}
 if((Invoke-GitChecked var GIT_COMMITTER_IDENT) -notmatch '^Bedmah <49407188\+Bedmah@users\.noreply\.github\.com> '){throw 'Check tagger identity'}
 $env:GH_PROMPT_DISABLED='1'
 $notes='Docs/Windows/RELEASE.md'
 for($i=0;$i -lt 12;$i++){
  $refs=@(Invoke-GitChecked ls-remote origin refs/heads/main "refs/tags/$tag" "refs/tags/$tag^{}")
  $main=($refs|Where-Object {$_ -match 'refs/heads/main$'}) -split '\s+'|Select-Object -First 1
  $rawTag=@($refs|Where-Object {$_ -match 'refs/tags/[^{}^]+$'})
  $target=''
  if($rawTag.Count){
   $target=($refs|Where-Object {$_ -match '\^\{\}$'}) -split '\s+'|Select-Object -First 1
   $tagInfo=Invoke-GitChecked for-each-ref '--format=%(taggername) %(taggeremail) %(contents)' "refs/tags/$tag"
   if(($tagInfo -join '').Trim() -cne "Bedmah <49407188+Bedmah@users.noreply.github.com> MatterFlow $v Beta"){throw 'Check remote tag metadata'}
   if(!$target -or ($rawTag[0] -split '\s+')[0] -cne (Invoke-GitChecked rev-parse "refs/tags/$tag")){throw 'Unknown remote tag'}
  }
  $releases=@((Invoke-GhChecked api "repos/$id/releases?per_page=100"|ConvertFrom-Json)|Where-Object tag_name -CEQ $tag)
  $state='absent';$assets=@{}
  if($releases.Count){
   $rel=$releases[0]
   if($releases.Count -ne 1 -or !$rel.prerelease -or $rel.name -cne "MatterFlow $v Beta" -or $rel.body.Replace("`r","").Trim() -cne (Get-Content $notes -Raw).Replace("`r","").Trim()){throw 'Release metadata conflict'}
   $state=if($rel.draft){'draft'}else{'published'}
   foreach($a in $rel.assets){
    if($a.state -ne 'uploaded' -or !$a.digest -or $assets.ContainsKey($a.name)){throw 'Incomplete or duplicate upload'}
    $assets[$a.name]=$a.digest -replace '^sha256:',''
   }
  }
  $step=Get-ReleaseStep $base $sha $main $target $state $assets $hashes
  switch($step){
   'tag'{
    if($tag -cnotin @(Invoke-GitChecked tag --list)){Invoke-GitChecked tag -a $tag -m "MatterFlow $v Beta" $sha}
    if((Invoke-GitChecked rev-parse "$tag^{commit}") -cne $sha -or (Invoke-GitChecked cat-file -t $tag) -cne 'tag'){throw 'Local tag conflict'}
    $tagInfo=Invoke-GitChecked for-each-ref '--format=%(taggername) %(taggeremail) %(contents)' "refs/tags/$tag"
    if(($tagInfo -join '').Trim() -cne "Bedmah <49407188+Bedmah@users.noreply.github.com> MatterFlow $v Beta"){throw 'Check tag before push'}
    if((Invoke-GitChecked rev-parse HEAD) -cne $sha -or (Invoke-GitChecked status --porcelain --untracked-files=all)){throw 'Checkout changed'}
    foreach($k in $names){if((Get-Digest (Join-Path $folder $k)) -cne $hashes[$k]){throw 'Changed asset before tag'}}
    if((Invoke-GitChecked ls-remote origin refs/heads/main) -notmatch "^$base\s"){throw 'Remote branch changed'}
    Invoke-GitChecked -c push.followTags=false push origin "refs/tags/${tag}:refs/tags/$tag"
   }
   'draft'{Invoke-GhChecked release create $tag --repo $id --verify-tag --draft --prerelease --latest=false --title "MatterFlow $v Beta" --notes-file $notes}
   'upload'{foreach($k in $names){if(!$assets.ContainsKey($k)){if((Get-Digest (Join-Path $folder $k)) -cne $hashes[$k]){throw 'Changed asset before upload'};Invoke-GhChecked release upload $tag (Join-Path $folder $k) --repo $id}}}
   'publish'{Invoke-GhChecked release edit $tag --repo $id --draft=false --prerelease --latest=false}
   {$_ -in 'main','verify'}{
    $check=New-Item -ItemType Directory -Path (Join-Path $OutDir ([guid]::NewGuid().ToString('N')))
    $null=Invoke-WebRequest $news
    $public=Invoke-RestMethod "https://api.github.com/repos/$id/releases/tags/$tag"
    if($public.draft -or !$public.prerelease -or $public.tag_name -cne $tag -or $public.assets.Count -ne 3){throw 'Public release metadata mismatch'}
    $ref=Invoke-RestMethod "https://api.github.com/repos/$id/git/ref/tags/$tag"
    if($ref.object.type -cne 'tag' -or $ref.object.sha -cne (Invoke-GitChecked rev-parse "refs/tags/$tag")){throw 'Public tag mismatch'}
    foreach($k in $names){
     Invoke-WebRequest "$url/releases/download/$tag/$k" -OutFile "$check/$k"
     if((Get-Digest "$check/$k") -cne $hashes[$k]){throw 'Public asset mismatch'}
    }
    Invoke-WebRequest "$url/archive/refs/tags/$tag.zip" -OutFile "$check/public.zip"
    Compare-Sources "$check/public.zip" $root "MatterFlow-$v/"
    if($step -eq 'main'){
      if((Invoke-GitChecked ls-remote origin refs/heads/main) -notmatch "^$base\s"){throw 'Remote branch changed'}
      Invoke-GitChecked -c push.followTags=false push origin "${sha}:refs/heads/main"
    }else{
      $desc='Lightweight Windows desktop client for Mattermost and eXpress. Multiple accounts, one workspace.'
      if((Invoke-GhChecked api "repos/$id" --jq .description) -cne $desc){$null=Invoke-GhChecked api --method PATCH "repos/$id" -f "description=$desc"}
      if((Invoke-GhChecked api "repos/$id" --jq .description) -cne $desc){throw 'About verification failed'}
      foreach($f in 'version.txt','README.md','Docs/README.en.md','LICENSE'){
       for($retry=0;$retry -lt 12;$retry++){
        try{
         Invoke-WebRequest "https://raw.githubusercontent.com/$id/main/$f" -Headers @{'Cache-Control'='no-cache'} -OutFile "$check/current"
         if((Get-Digest "$check/current") -ceq (Get-Digest $f)){break}
        }catch{if($retry -eq 11){throw}}
        Start-Sleep -Seconds 30
       }
       if($retry -ge 12){throw 'Public main pending or different'}
      }
      foreach($page in $url,"$url/blob/main/Docs/README.en.md"){
       $html=(Invoke-WebRequest $page).Content
       if(!$html.Contains($download) -or !$html.Contains($news)){throw 'Check rendered download links'}
      }
      if((Invoke-GitChecked ls-remote origin refs/heads/main) -notmatch "^$sha\s"){throw 'Final main mismatch'}
      Write-Output "Published $sha";return
    }
   }
  }
 }
 throw 'Release did not converge. Inspect remote state.'
}finally{Pop-Location}
