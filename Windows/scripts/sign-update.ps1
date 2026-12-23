#Requires -Version 7.3
[CmdletBinding()]
param(
 [Parameter(Mandatory)][string]$Folder,
 [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
 [ValidatePattern('^\d+\.\d+\.\d+$')][string]$MinimumClient='0.2.2',
 [uint32]$MinimumBuild=17763,
 [switch]$Manual,
 [switch]$VerifyOnly
)
$ErrorActionPreference='Stop'
$pub=[Security.Cryptography.CngKey]::Import([IO.File]::ReadAllBytes("$PSScriptRoot/../assets/update-public.blob"),[Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
$public=[Security.Cryptography.ECDsaCng]::new($pub)
$installer=Get-Item -LiteralPath (Join-Path $Folder "MatterFlow-$Version-Setup-x64.exe")
if($installer.VersionInfo.ProductVersion -cne $Version -or $installer.Length -gt 256MB){throw 'Wrong setup version or size'}
$file=Join-Path $Folder 'MatterFlow-Windows.json'
$hash=(Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if(!$VerifyOnly){
 $key=[Security.Cryptography.CngKey]::Open('MatterFlow-Updates-v1')
 $private=[Security.Cryptography.ECDsaCng]::new($key)
 try {
  if($private.ExportSubjectPublicKeyInfoPem() -cne $public.ExportSubjectPublicKeyInfoPem()){throw 'Unexpected signing key'}
  $info=[ordered]@{format=1;platform='windows-x64';version=$Version;minimum=$MinimumClient;build=$MinimumBuild;manual=$Manual.IsPresent;bytes=$installer.Length;sha256=$hash}
  $json=ConvertTo-Json -InputObject $info -Compress
  $sig=$private.SignData([Text.Encoding]::UTF8.GetBytes($json),[Security.Cryptography.HashAlgorithmName]::SHA256)
  @{payload=$json;signature=[Convert]::ToBase64String($sig)}|ConvertTo-Json -Compress|Set-Content -LiteralPath $file -Encoding utf8NoBOM
 }finally{$private.Dispose();$key.Dispose()}
}
$m=Get-Content -LiteralPath $file -Raw|ConvertFrom-Json
if(!$public.VerifyData([Text.Encoding]::UTF8.GetBytes($m.payload),[Convert]::FromBase64String($m.signature),[Security.Cryptography.HashAlgorithmName]::SHA256)){throw 'Invalid update signature'}
$i=$m.payload|ConvertFrom-Json
if($i.format -ne 1 -or $i.platform -cne 'windows-x64' -or $i.version -cne $Version -or $i.bytes -ne $installer.Length -or $i.sha256 -cne $hash){throw 'Signed package mismatch'}
$public.Dispose()
$pub.Dispose()
