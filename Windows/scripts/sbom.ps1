#Requires -Version 7.3
param([Parameter(Mandatory)][string]$OutputFile,[string]$NsisVersion)
$ErrorActionPreference='Stop'
Push-Location (Split-Path $PSScriptRoot)
try{
 $meta=cargo metadata --no-default-features --locked --format-version 1 --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json
 if($LASTEXITCODE){throw 'metadata failed'}
 # Metadata can unify features from dev/build dependencies. Intersect the
 # resolved graph with the normal edges of the actual release target.
 $normal=@{}
 $lines=cargo tree --locked --no-default-features --target x86_64-pc-windows-gnu --edges normal --prefix none --format '{p}'
 if($LASTEXITCODE){throw 'release dependency tree failed'}
 foreach($line in $lines){
   if($line -notmatch '^(\S+) v(\S+)'){throw 'unexpected dependency record'}
   $normal["$($Matches[1])@$($Matches[2])"]=$true
 }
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
   if(!$normal.ContainsKey("$($p.name)@$($p.version)")){continue}
   $ref="pkg:cargo/$($p.name)@$($p.version)"
   $license=if($p.license){$p.license}else{"See THIRD_PARTY_NOTICES.txt"}
   $components.Add([ordered]@{type='library';'bom-ref'=$ref;name=$p.name;version=$p.version;purl=$ref;licenses=@(@{license=@{name=$license}})})
 }
 if($components.Count+1 -ne $normal.Count){throw 'incomplete dependency list'}
 foreach($item in @(@('Microsoft.Web.WebView2.Loader.x64','1.0.3800.47','Microsoft WebView2 SDK'),@('lucide-static','1.91.0','ISC AND MIT'),@('Hunspell','1.7.3','MPL-1.1'),@('FrequencyWords RU + EN','2018','CC-BY-SA-4.0'),@('LibreOffice en_US','2020.12.07','SCOWL'),@('LibreOffice ru_RU','2012.08.24','BSD-style'),@('danakt/russian-words','d68c007','MIT'),@('words/russian-given-names','4ac756f','MIT'),@('artemmarus/translit-names','1073730','MIT'),@('open-dict-data/wikidict-ru','4d88a4a','CC0-1.0'))){
   $components.Add(@{type='library';name=$item[0];version=$item[1];licenses=@(@{license=@{name=$item[2]}})})
 }
 if($NsisVersion){$components.Add(@{type='application';name='NSIS installer runtime';version=$NsisVersion;licenses=@(@{license=@{name='zlib/libpng (NSIS core)'}})})}
 $doc=[ordered]@{bomFormat='CycloneDX';specVersion='1.6';version=1;metadata=@{component=@{type='application';name='MatterFlow';version=$packages[$meta.resolve.root].version;licenses=@(@{license=@{id='MIT'}})}};components=@($components | Sort-Object name,version)}
 $doc | ConvertTo-Json -Depth 15 | Set-Content -LiteralPath $OutputFile -Encoding utf8NoBOM
}finally{Pop-Location}
