$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
$files = @('assets','crates','docs','Cargo.toml','Cargo.lock','README.md','LICENSE','.gitignore','package.ps1','notices.ps1','verify-installer.ps1','source.ps1','nova.iss')
$destination = 'dist/Nova-Source.zip'
New-Item -ItemType Directory -Force dist | Out-Null
Compress-Archive -LiteralPath $files -DestinationPath $destination -Force
$zip=[System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $destination))
try {
 foreach ($path in @('Cargo.lock','Cargo.toml','crates/gui/src/main.rs','crates/core/src/lib.rs','assets/nova.ico','docs/STATUS.md')) {
  if (!$zip.GetEntry($path)) {throw "Missing $path"}
 }
 if ($zip.Entries | Where-Object FullName -Match '\.(exe|jar|sqlite|pem|key)$') {throw 'Unexpected file in source archive'}
 "Source archive contains $($zip.Entries.Count) entries"
} finally {$zip.Dispose()}
Get-ChildItem dist/*.exe,dist/*.zip | Get-FileHash -Algorithm SHA256 | ForEach-Object {"$($_.Hash)  $(Split-Path -Leaf $_.Path)"} | Set-Content dist/SHA256SUMS.txt
