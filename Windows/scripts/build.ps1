#Requires -Version 7.3
param([Parameter(Mandatory)][string]$OutDir, [switch]$SignUpdate, [switch]$ManualUpdate, [string]$MinimumClient="0.2.2", [uint32]$MinimumBuild=17763)
$ErrorActionPreference='Stop'
function Convert-WslPath([string]$path){
 $p=[IO.Path]::GetFullPath($path)
 if($p -notmatch '^[A-Za-z]:\\'){throw 'Use a local drive'}
 "/mnt/"+$p.Substring(0,1).ToLowerInvariant()+$p.Substring(2).Replace('\','/')
}
function New-Installer([string]$binary,[string]$setup,[string]$version){
 $file=(Resolve-Path installer/MatterFlow.nsi).Path
 if(Get-Command makensis.exe -ErrorAction SilentlyContinue){
   & makensis.exe /V2 "/DVERSION=$version" "/DBINDIR=$binary" "/DOUTPUT=$setup" $file
 }else{
   $argsList=@('-d','Ubuntu','--exec','/usr/sbin/runuser','-u','nobody','--')
   if($env:MF_NSIS_ROOT){
    if($env:MF_NSIS_ROOT -notmatch '^/[a-zA-Z0-9._/-]+$'){throw 'Invalid NSIS path'}
    $argsList+=@('/usr/bin/env',"NSISDIR=$env:MF_NSIS_ROOT/usr/share/nsis")
   }
   & wsl.exe @argsList "$env:MF_NSIS_ROOT/usr/bin/makensis" -V2 "-DVERSION=$version" "-DBINDIR=$(Convert-WslPath $binary)" "-DOUTPUT=$(Convert-WslPath $setup)" (Convert-WslPath $file)
 }
 if($LASTEXITCODE -or !(Test-Path -LiteralPath $setup)){throw 'NSIS failed'}
}

Push-Location (Split-Path $PSScriptRoot)
try{
 # The windows entry in versionall.txt controls update offers independently of the local build.
 $meta=cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
 if($LASTEXITCODE){throw 'Cannot determine package version'}
 $package=@($meta.packages | Where-Object { $_.name -eq 'matterflow' })
 if($package.Count -ne 1){throw 'Expected one matterflow package'}
 $version=$package[0].version
 if($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$'){throw 'Invalid version'}
 $bin=Join-Path $OutDir 'client'
 $assets=Join-Path $OutDir 'release'
 $null=New-Item $bin,$assets -ItemType Directory
 $cargoHome=if($env:CARGO_HOME){$env:CARGO_HOME}else{Join-Path $env:USERPROFILE '.cargo'}
 # GNU dlltool cannot read .def files in some non-ASCII directories.
 if(!$env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR=Join-Path $env:LOCALAPPDATA 'MatterFlowBuild\target'}
 $env:CARGO_TARGET_DIR=[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
 if($env:CARGO_TARGET_DIR -match '[^\x00-\x7f]'){throw 'Choose an ASCII-only CARGO_TARGET_DIR for dlltool'}
 $env:CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$env:USERPROFILE=/build"+[char]31+"--remap-path-prefix=$cargoHome=/cargo"+[char]31+"--remap-path-prefix=$pwd=/src"+[char]31+"--remap-path-prefix=$env:CARGO_TARGET_DIR=/target"
 cargo build --release --locked --no-default-features --bin matterflow
 if($LASTEXITCODE){throw 'Cargo failed'}
 $target=(cargo metadata --no-deps --format-version 1 --locked|ConvertFrom-Json).target_directory
 Copy-Item -LiteralPath "$target/release/matterflow.exe" -Destination "$bin/MatterFlow.exe"
 if((Get-Item "$bin/MatterFlow.exe").VersionInfo.ProductVersion -ne $version){throw 'Incorrect PE version'}
 $pe=[IO.File]::ReadAllBytes("$bin/MatterFlow.exe")
 if([BitConverter]::ToUInt16($pe,([BitConverter]::ToInt32($pe,60)+4)) -ne 0x8664){throw 'Expected x64 client'}
 $raw=[Text.Encoding]::ASCII.GetString($pe).Replace([string][char]0,'')
 foreach($s in '127.0.0.1:18073','MatterFlowLab\test-web','fixture-download.bin','FLOW_TEST_PASSWORD','FLOW_TRAY_CHECK','MATTERFLOW_DIAGNOSTICS','support-diagnostics','latest.json'){
   if($raw.Contains($s)){throw 'Test-only settings found in client'}
 }
 Copy-Item ../LICENSE $bin
 & "$PSScriptRoot/notices.ps1" -OutDir $bin
 if(Get-Command makensis.exe -ErrorAction SilentlyContinue){
   $nsisVersion = & makensis.exe /VERSION
 }else{
   $argsVersion = @('-d','Ubuntu','--exec','/usr/sbin/runuser','-u','nobody','--')
   if($env:MF_NSIS_ROOT){$argsVersion+=@('/usr/bin/env',"NSISDIR=$env:MF_NSIS_ROOT/usr/share/nsis")}
   $nsisVersion = & wsl.exe @argsVersion "$env:MF_NSIS_ROOT/usr/bin/makensis" -VERSION
 }
 if($LASTEXITCODE -or $nsisVersion -notmatch '^v?[0-9][.0-9a-zA-Z-]*$'){throw 'Cannot determine NSIS version'}
 & "$PSScriptRoot/sbom.ps1" -OutputFile "$assets/SBOM.json" -NsisVersion $nsisVersion.TrimStart('v')
 $names="MatterFlow-$version-Setup-x64.exe","SBOM.json"
 New-Installer $bin (Join-Path $assets $names[0]) $version
 if($SignUpdate){
  & "$PSScriptRoot/sign-update.ps1" -Folder $assets -Version $version -Manual:$ManualUpdate -MinimumClient $MinimumClient -MinimumBuild $MinimumBuild
  $names+="MatterFlow-Windows.json"
 }
 $names|ForEach-Object{"$((Get-FileHash -LiteralPath (Join-Path $assets $_)).Hash.ToLowerInvariant())  $_"}|Set-Content "$assets/SHA256SUMS.txt" -Encoding ascii
}finally{Pop-Location}
