#Requires -Version 7.3
param([Parameter(Mandatory)][string]$OutputFile)
$ErrorActionPreference='Stop'
Push-Location (Split-Path $PSScriptRoot)
try{
 $meta=cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json
 if($LASTEXITCODE){throw 'metadata failed'}
 $packages=@{}; $graph=@{}
 foreach($p in $meta.packages){$packages[$p.id]=$p}
 foreach($n in $meta.resolve.nodes){$graph[$n.id]=$n}
 $q=[Collections.Generic.Queue[string]]::new()
 $q.Enqueue($meta.resolve.root)
 $seen=@{}
 $components=[Collections.Generic.List[object]]::new()
 while($q.Count){
   $id=$q.Dequeue()
   if($seen.ContainsKey($id)){continue}
   $seen[$id]=$true
   foreach($edge in $graph[$id].deps){
     if(@($edge.dep_kinds | Where-Object {$null -eq $_.kind}).Count){$q.Enqueue($edge.pkg)}
   }
   if($id -eq $meta.resolve.root){continue}
   $p=$packages[$id]
   if($p.source -ne 'registry+https://github.com/rust-lang/crates.io-index'){throw 'Unexpected dependency source'}
   $ref="pkg:cargo/$($p.name)@$($p.version)"
   $license=if($p.license){$p.license}else{"See THIRD_PARTY_NOTICES.txt"}
   $components.Add([ordered]@{type='library';'bom-ref'=$ref;name=$p.name;version=$p.version;purl=$ref;licenses=@(@{license=@{name=$license}})})
 }
 foreach($item in @(@('Microsoft.Web.WebView2.Loader.x64','1.0.3800.47','Microsoft WebView2 SDK'),@('lucide-static','1.91.0','ISC AND MIT'))){
   $components.Add(@{type='library';name=$item[0];version=$item[1];licenses=@(@{license=@{name=$item[2]}})})
 }
 $doc=[ordered]@{bomFormat='CycloneDX';specVersion='1.6';version=1;metadata=@{component=@{type='application';name='MatterFlow';version=$packages[$meta.resolve.root].version;licenses=@(@{license=@{id='MIT'}})}};components=@($components | Sort-Object name,version)}
 $doc | ConvertTo-Json -Depth 15 | Set-Content -LiteralPath $OutputFile -Encoding utf8NoBOM
}finally{Pop-Location}
