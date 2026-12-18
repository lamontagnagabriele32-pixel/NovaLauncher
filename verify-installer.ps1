$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$testRoot = Join-Path (Resolve-Path target).Path ("setup-" + [guid]::NewGuid())
$registered = 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\NovaLauncherDesktop_is1'
if (Test-Path -LiteralPath $registered) {throw "Existing NOVA installation detected, isolated installation test skipped."}
$setup = (Resolve-Path 'dist/Nova-Setup-x64.exe').Path
function Invoke-NovaTestProcess([string]$File, [string[]]$Arguments){
 $process=Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
 if ($process.ExitCode -ne 0) {throw "$File failed with $($process.ExitCode)"}
}
$flags = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS')
Invoke-NovaTestProcess $setup ($flags + @("/DIR=""$testRoot""", "/LOG=""$PSScriptRoot\target\setup.log"""))
$exe=Join-Path $testRoot 'nova-launcher.exe'
$uninstall=Join-Path $testRoot 'unins000.exe'
try {
 if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash 'dist/nova-launcher.exe').Hash) {throw "Mismatched installed executable"}
 if (!(Test-Path -LiteralPath (Join-Path $testRoot 'docs/SECURITY.md'))) {throw "Missing security documentation"}
 Invoke-NovaTestProcess $exe @('--smoke-test')
 Write-Output 'Installed file matches release. GUI smoke test passed.'
} finally {
 if((Test-Path -LiteralPath $uninstall) -and (Split-Path (Resolve-Path -LiteralPath $uninstall).Path) -eq $testRoot){
   Invoke-NovaTestProcess $uninstall $flags
 }
}
if ((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $registered)) {throw "Uninstall verification failed"}
Write-Output 'Uninstall passed.'
