$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release --locked
if ($LASTEXITCODE) {throw "Release build failed"}
./notices.ps1
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target/release/nova-launcher.exe dist/nova-launcher.exe
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Q nova.iss
if ($LASTEXITCODE) {throw "Inno Setup failed"}
Get-ChildItem dist/*.exe | Get-FileHash -Algorithm SHA256 | ForEach-Object {"$($_.Hash)  $(Split-Path -Leaf $_.Path)"} | Set-Content dist/SHA256SUMS.txt
