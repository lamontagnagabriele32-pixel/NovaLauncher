param(
  [string]$ChannelUrl = '',
  [string]$KeyFile = ''
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Builds the release, signs the update feed and prepares the folder that
# NOVA reads when it looks for a new version.
#
# The signing key lives outside the project, in
# %LOCALAPPDATA%\NovaLauncher\release\release.key. The public key goes into
# .cargo/config.toml so the launcher can verify the feed it downloads.

$key = if ($KeyFile) { $KeyFile } else { Join-Path $env:LOCALAPPDATA 'NovaLauncher\release\release.key' }
$out = Join-Path $PSScriptRoot 'dist\release'
$feed = Join-Path $out 'nova-update.json'
$version = (Select-String -Path crates\gui\Cargo.toml -Pattern '^version="(.+)"$').Matches[0].Groups[1].Value

function Invoke-Nova([string]$Program, [string[]]$Arguments){
  & $Program @Arguments
  if ($LASTEXITCODE) {throw "$Program failed with $LASTEXITCODE"}
}

Write-Output 'Building the release…'
Invoke-Nova 'cargo' @('build','--release','--workspace')
$tool = Join-Path $PSScriptRoot 'target\release\nova-release.exe'

if (-not (Test-Path -LiteralPath $key)) {
  New-Item -ItemType Directory -Force (Split-Path -Parent $key) | Out-Null
  Write-Output 'Creating the release key…'
  $public = & $tool keygen $key
  if ($LASTEXITCODE) {throw "Key generation failed"}
  $public = $public.Trim()
} else {
  $public = (& $tool publickey $key).Trim()
}

if ($ChannelUrl) {
  $url = $ChannelUrl.TrimEnd('/') + '/nova-update.json'
  $dir = $ChannelUrl.TrimEnd('/')
} else {
  $url = 'file:///' + ($feed -replace '\\','/')
  $dir = 'file:///' + ($out -replace '\\','/')
}
New-Item -ItemType Directory -Force (Join-Path $PSScriptRoot '.cargo') | Out-Null
@"
[env]
NOVA_UPDATE_URL = "$url"
NOVA_UPDATE_KEY = "$public"
NOVA_CURSEFORGE_KEY = "$($env:NOVA_CURSEFORGE_KEY)"
"@ | Set-Content -Path (Join-Path $PSScriptRoot '.cargo\config.toml') -Encoding utf8
Write-Output "Release channel: $url"

Write-Output 'Rebuilding with the release channel…'
Invoke-Nova 'cargo' @('clean','-p','nova-core','-p','nova-launcher')
Invoke-Nova 'cargo' @('build','--release','--workspace')

Write-Output 'Packaging the installer…'
& (Join-Path $PSScriptRoot 'package.ps1')
if ($LASTEXITCODE) {throw "Packaging failed"}

Write-Output 'Signing the release…'
Invoke-Nova $tool @('publish',$key,$version,$dir,(Join-Path $PSScriptRoot 'dist\Nova-Setup-x64.exe'),$out)
Get-ChildItem $out -Exclude SHA256SUMS.txt | Get-FileHash -Algorithm SHA256 | ForEach-Object {"$($_.Hash)  $(Split-Path -Leaf $_.Path)"} | Set-Content (Join-Path $out 'SHA256SUMS.txt')
Write-Output "Release $version is ready in $out"
