# Проверка установщика и деинсталлятора на чистой машине GitHub Actions:
# ставим старую Electron-версию 1.0.11, обновляем до новой, запускаем проверку программы и удаляем.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version, [string]$OldSetup)
$ErrorActionPreference = 'Stop'
$failed = @()
function Check([string]$name, [bool]$ok) {
  if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name }
}
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$old1x = { Get-ChildItem $uninstall -ErrorAction SilentlyContinue | Where-Object { (Get-ItemProperty $_.PSPath).DisplayName -like 'SoundCloud Desktop 1*' } }
function Show-State([string]$title) {
  "--- $title"
  foreach ($root in 'HKCU:', 'HKLM:', 'HKLM:\Software\WOW6432Node') {
    Get-ChildItem "$root\Software\Microsoft\Windows\CurrentVersion\Uninstall" -ErrorAction SilentlyContinue |
      ForEach-Object { Get-ItemProperty $_.PSPath } | Where-Object DisplayName -like '*SoundCloud*' |
      ForEach-Object { "  $root $($_.PSChildName): $($_.DisplayName) $($_.DisplayVersion) at $($_.InstallLocation) | $($_.UninstallString)" }
  }
  Get-ChildItem "$env:LOCALAPPDATA\Programs" -ErrorAction SilentlyContinue | ForEach-Object { "  dir: $($_.FullName)" }
}
$dir = "$env:LOCALAPPDATA\Programs\SoundCloud Desktop"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SoundCloud.lnk"
$updater = "$env:LOCALAPPDATA\soundcloud-desktop-updater"

if ($OldSetup) {
  Start-Process $OldSetup -ArgumentList '/S', '/currentuser' -Wait
  # установщик electron-builder иногда возвращается раньше, чем допишет реестр
  $end = (Get-Date).AddSeconds(60)
  while (-not (& $old1x) -and (Get-Date) -lt $end) { Start-Sleep 1 }
  Start-Sleep 3
  Get-Process 'SoundCloud*' -ErrorAction SilentlyContinue | Stop-Process -Force
  Show-State 'after 1.x install'
  Check '1.x installed' ($null -ne (& $old1x))
  $oldDir = if (& $old1x) { Split-Path ((& $old1x | Get-ItemProperty).UninstallString -replace '^"([^"]+)".*$', '$1') } else { "$env:LOCALAPPDATA\Programs\SoundCloud" }
  New-Item -ItemType Directory -Force $updater | Out-Null
  Set-Content "$updater\installer.exe" 'old 1.x installer copy'
}

$t = [Diagnostics.Stopwatch]::StartNew()
Start-Process $Setup -ArgumentList '/S' -Wait
"installer took $([int]$t.Elapsed.TotalSeconds) s"
Show-State 'after install'
Check 'program installed' (Test-Path "$dir\SoundCloud.exe")
Check 'uninstaller installed' (Test-Path "$dir\uninstall.exe")
Check "registry version $Version" ((Get-ItemProperty "$uninstall\SoundCloudDesktop").DisplayVersion -eq $Version)
Check 'Start menu shortcut' (Test-Path $shortcut)
Check 'no desktop shortcut' (-not (Test-Path "$env:USERPROFILE\Desktop\SoundCloud.lnk"))
if ($OldSetup) {
  Check '1.x removed from the program list' ($null -eq (& $old1x))
  Check '1.x updater cache removed' (-not (Test-Path $updater))
  Check "1.x folder removed ($oldDir)" (-not (Test-Path $oldDir))
}

& (Join-Path $PSScriptRoot 'smoke.ps1') -Exe "$dir\SoundCloud.exe"
& (Join-Path $PSScriptRoot 'update-test.ps1') -Exe "$dir\SoundCloud.exe" -Setup $Setup

# второй запуск того же установщика — обновление поверх, программа на месте
Start-Process $Setup -ArgumentList '/S' -Wait
Check 'reinstall keeps the program' (Test-Path "$dir\SoundCloud.exe")

Start-Process "$dir\uninstall.exe" -ArgumentList '/S', "_?=$dir" -Wait
Check 'program removed' (-not (Test-Path "$dir\SoundCloud.exe"))
Check 'registry entry removed' (-not (Test-Path "$uninstall\SoundCloudDesktop"))
Check 'shortcut removed' (-not (Test-Path $shortcut))
Check 'settings removed' (-not (Test-Path "$env:APPDATA\SoundCloud Desktop"))
Check 'browser profile removed' (-not (Test-Path "$env:LOCALAPPDATA\com.github.soundcloud-desktop"))
Check 'autostart removed' ($null -eq (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).'com.github.soundcloud-desktop')
if ($failed) { throw "install test failed: $($failed -join ', ')" }
