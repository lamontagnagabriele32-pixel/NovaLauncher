$ErrorActionPreference="Stop"
$graph = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json -Depth 100
if ($LASTEXITCODE) {throw "cargo metadata failed"}
$licenses = @{}
$items = foreach ($pkg in $graph.packages | Sort-Object name,version) {
 if(!$pkg.source){continue}
 $dir = Split-Path $pkg.manifest_path
 $refs = foreach ($f in Get-ChildItem -LiteralPath $dir -File | Where-Object Name -Match '^(LICEN[SC]E|COPYING|NOTICE|COPYRIGHT)') {
   $hash = (Get-FileHash -LiteralPath $f.FullName).Hash
   if(!$licenses.ContainsKey($hash)){$licenses[$hash]=Get-Content -LiteralPath $f.FullName -Raw}
   $hash
 }
 "$($pkg.name) $($pkg.version)   $($pkg.license)   https://crates.io/crates/$($pkg.name)/$($pkg.version)   $refs"
}
$items | Set-Content docs/THIRD_PARTY.txt
foreach($h in $licenses.Keys | Sort-Object) {Add-Content docs/THIRD_PARTY.txt ("------ "+$h+"`n"+$licenses[$h])}
