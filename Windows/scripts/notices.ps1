#Requires -Version 7.0
param([Parameter(Mandatory)][string]$OutDir,[string]$Target = 'x86_64-pc-windows-gnu',[switch]$UpdateList)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot)
try {
    $metadata = cargo metadata --format-version 1 --filter-platform $Target --locked | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'cargo metadata failed'}
    $output = [Text.StringBuilder]::new()
    $summary = [Text.StringBuilder]::new()
    $null = $summary.AppendLine("# Сторонние зависимости").AppendLine().AppendLine("Cargo.lock · $Target · включая build и dev").AppendLine()
    $null = $summary.AppendLine("| Crate | Версия | Лицензия из Cargo |").AppendLine("|---|---|---|")
    $null = $output.AppendLine("MatterFlow $($metadata.packages.Where({!$_.source})[0].version) · Third-party notices · $Target")
    $groups = [ordered]@{}
    foreach ($package in ($metadata.packages | Where-Object source | Sort-Object name, version)) {
        $root = Split-Path $package.manifest_path
        $name = $package.name + ' ' + $package.version
        $url = "https://crates.io/crates/" + $package.name + "/" + $package.version
        $null = $summary.AppendLine("| [$($package.name)]($url) | $($package.version) | $($package.license) |")
        $null = $output.AppendLine("$name   $($package.license)   $url")
        $files = @(Get-ChildItem -LiteralPath $root -File | Sort-Object Name | Where-Object Name -Match 'LICENSE|LICENCE|COPYING|NOTICE')
        if (!$files.Count) {
            $commit = (Get-Content -LiteralPath "$root/.cargo_vcs_info.json" -Raw | ConvertFrom-Json).git.sha1
            $files = @(Get-ChildItem -Path "../Docs/Windows/licenses/$commit-*" -File)
        }
        if (!$files.Count) { throw "No license text for $name" }
        if ($package.name -eq 'epaint_default_fonts') {
            $files += @(Get-ChildItem -LiteralPath $root -Recurse -File -Filter '*.txt')
        }
        foreach ($file in $files) {
            $hash = (Get-FileHash -LiteralPath $file.FullName).Hash
            if (!$groups.Contains($hash)) {
                $groups[$hash] = @{content=(Get-Content -LiteralPath $file.FullName -Raw -Encoding utf8); packages=@()}
            }
            $groups[$hash].packages += $name
        }
    }
    $null = $summary.AppendLine().AppendLine('WebView2Loader.dll x64 · Microsoft.Web.WebView2 1.0.3800.47 · [лицензия](licenses/WebView2-LICENSE.txt) · [уведомления](licenses/WebView2-NOTICE.txt)')
    $null = $output.AppendLine('Microsoft.Web.WebView2 1.0.3800.47 · WebView2Loader.dll')
    foreach ($notice in 'LICENSE','NOTICE') { $null = $output.AppendLine((Get-Content "../Docs/Windows/licenses/WebView2-$notice.txt" -Raw)) }
    $null = $summary.AppendLine('Lucide Static 1.91.0 · [лицензия ISC и MIT](licenses/Lucide.txt)')
    $null = $output.AppendLine('Lucide Static 1.91.0').AppendLine((Get-Content '../Docs/Windows/licenses/Lucide.txt' -Raw))
    $null = $output.AppendLine('Mattermost is a trademark of Mattermost, Inc. eXpress and its logo belong to their respective owner. MatterFlow is independent.')
    foreach ($g in $groups.Values) {
        $null = $output.AppendLine().AppendLine('--------------------------------------------------------')
        $null = $output.AppendLine(($g.packages -join ', ')).AppendLine().AppendLine($g.content)
    }
    if($UpdateList){Set-Content -LiteralPath '../Docs/Windows/DEPENDENCIES.md' -Value $summary.ToString().TrimEnd() -Encoding utf8NoBOM}
    elseif ((Get-Content '../Docs/Windows/DEPENDENCIES.md' -Raw).Replace("`r","").TrimEnd() -cne $summary.ToString().Replace("`r","").TrimEnd()){throw "Dependency list is stale"}
    [void]$output.AppendLine("Hunspell 1.7.3 (MPL 1.1), modified FileMgr for embedded data. Source included in Windows/assets/spell/hunspell. https://github.com/hunspell/hunspell/releases/tag/v1.7.3")
    [void]$output.AppendLine("Unmodified dictionaries from https://github.com/LibreOffice/dictionaries (ru_RU, en/en_US)")
    foreach($part in 'COPYING.MPL','README_ru_RU.txt','README_en_US.txt','FREQUENCY.txt'){[void]$output.AppendLine((Get-Content "assets/spell/$part" -Raw))}
    $null=$output.AppendLine([IO.File]::ReadAllText((Join-Path $PWD 'assets/names/NAMES-LICENSE.txt')))
    Set-Content -LiteralPath "$OutDir/THIRD_PARTY_NOTICES.txt" -Value $output.ToString() -Encoding utf8NoBOM
} finally {
    Pop-Location
}
