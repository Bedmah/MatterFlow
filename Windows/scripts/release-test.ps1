#Requires -Version 7.3
# Only local, disposable Git objects and synthetic API responses. No publisher.
$ErrorActionPreference='Stop'
. "$PSScriptRoot/release-state.ps1"
$dir=Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString('N'))
$null=New-Item $dir -ItemType Directory
Push-Location $dir
try{
 git init -q --bare remote.git
 git init -q -b main fixture
 Set-Location fixture
 git config user.name Fixture
 git config user.email fixture@example.invalid
 Set-Content LICENSE "Test only"
 git add -- LICENSE
 git commit -q -m Base
 $base=git rev-parse HEAD
 git push -q ../remote.git main
 Set-Content version.txt '0.1.0'
 git add -- version.txt
 git commit -q -m Candidate
 $sha=git rev-parse HEAD
 if(!$sha -or $sha -eq $base){throw 'Fixture creation'}
 $assets=@{'a'='00';'b'='11';'c'='22'}
 function Assert-Refused([scriptblock]$Action){try{& $Action}catch{return};throw 'Expected rejection'}
 Assert-Refused {Test-Admission @{} $sha $assets 'digest'}
 $checks=@{}
 foreach($k in (Get-RequiredChecks)){$checks[$k]='PASS'}
 $mock=[pscustomobject]@{commit=$sha;version='0.1.0';client='app';installedClient='app';decision='GO';archive='digest';assets=[pscustomobject]$assets;checks=[pscustomobject]$checks}
 Test-Admission $mock $sha $assets 'digest' 'app'
 Assert-Refused {Test-Admission $mock $sha $assets 'digest' 'wrong-client'}
 Assert-Refused {Test-Admission $mock $sha @{a='00';b='11';c='wrong'} 'digest' 'app'}
 foreach($k in (Get-RequiredChecks)){
  $mock.checks.$k='BLOCKED'
  Assert-Refused {Test-Admission $mock $sha $assets 'digest' 'app'}
  $mock.checks.$k='PASS'
 }
 Assert-Refused {Get-ReleaseStep $base $sha $base $base 'published' @{} $assets}
 Assert-Refused {Get-ReleaseStep $base $sha $base $sha 'published' @{} $assets}
 Assert-Refused {Get-ReleaseStep $base $sha $base $sha 'draft' @{a='bb'} $assets}
 Assert-Refused {Get-ReleaseStep $base $sha 'other' '' 'absent' @{} $assets}
 $api=@{state='absent';files=@{}}
 foreach($step in 'tag','draft','upload','upload','publish','main','verify'){
  $branch=git --git-dir=../remote.git rev-parse main
  $tag=if(git --git-dir=../remote.git tag --list){git --git-dir=../remote.git rev-parse 'v0.1.0^{commit}'}else{''}
  $next=Get-ReleaseStep $base $sha $branch $tag $api.state $api.files $assets
  if($next -ne $step){throw "Unexpected step $next"}
  switch($next){
   tag {git tag -a v0.1.0 -m Fixture;git push -q ../remote.git refs/tags/v0.1.0}
   draft {$api.state='draft'}
   upload {if(!$api.files.Count){$api.files.a='00'}else{$api.files=$assets.Clone()}}
   publish {$api.state='published'}
   main {git push -q ../remote.git main}
  }
  if($LASTEXITCODE){throw 'Local git error'}
 }
 Write-Output 'PASS local refusal, interrupted upload, tag first, main last, resume.'
}finally{Pop-Location}
