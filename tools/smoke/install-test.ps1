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
  # установщик electron-builder иногда возвращается раньше, чем допишет реестр, а на сервере часто падает при запуске (0xC0000005) — тогда пробуем снова
  for ($try = 1; $try -le 12 -and -not (& $old1x); $try++) {
    $o = Start-Process $OldSetup -ArgumentList '/S', '/currentuser' -Wait -PassThru
    "1.x installer, try ${try}: exit code $($o.ExitCode)"
    if ($o.ExitCode -ne 0) { Start-Sleep 2; continue }
    $end = (Get-Date).AddSeconds(30)
    while (-not (& $old1x) -and (Get-Date) -lt $end) { Start-Sleep 1 }
  }
  Start-Sleep 3
  Get-Process 'SoundCloud*' -ErrorAction SilentlyContinue | Stop-Process -Force
  Show-State 'after 1.x install'
  Check '1.x installed' ($null -ne (& $old1x))
  $oldDir = if (& $old1x) { Split-Path ((& $old1x | Get-ItemProperty).UninstallString -replace '^"([^"]+)".*$', '$1') } else { "$env:LOCALAPPDATA\Programs\SoundCloud" }
  New-Item -ItemType Directory -Force $updater | Out-Null
  Set-Content "$updater\installer.exe" 'old 1.x installer copy'
}

# чужая программа с таким же названием: наш установщик и деинсталлятор её не трогают
$foreign = "$uninstall\1d3752b9-0555-5cfd-ac51-957cbadc34ef"
New-Item -Force $foreign | Out-Null
Set-ItemProperty $foreign DisplayName 'SoundCloud Desktop 1.4.0'
Set-ItemProperty $foreign UninstallString "cmd /c echo x> `"$env:TEMP\foreign-removed.txt`""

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
  Check '1.x removed from the program list' ($null -eq (& $old1x | Where-Object PSChildName -ne (Split-Path $foreign -Leaf)))
  Check '1.x updater cache removed' (-not (Test-Path $updater))
  Check "1.x folder removed ($oldDir)" (-not (Test-Path $oldDir))
}

& (Join-Path $PSScriptRoot 'smoke.ps1') -Exe "$dir\SoundCloud.exe"
& (Join-Path $PSScriptRoot 'update-test.ps1') -Exe "$dir\SoundCloud.exe" -Setup $Setup

# второй запуск того же установщика — обновление поверх, программа на месте
Start-Process $Setup -ArgumentList '/S' -Wait
Check 'reinstall keeps the program' (Test-Path "$dir\SoundCloud.exe")

# файл программы занят: обновление не проходит, но прежняя программа остаётся и запускается снова
$before = (Get-FileHash "$dir\SoundCloud.exe").Hash
$lock = [IO.File]::Open("$dir\SoundCloud.exe", 'Open', 'Read', 'Read')
# не -Wait: он ждёт и программу, которую запустил установщик
$s = Start-Process $Setup -ArgumentList '/S', '/RUN', '/HIDDEN' -PassThru
$null = $s.Handle # иначе ExitCode останется пустым
Check 'a failed update ends by itself' ($s.WaitForExit(60000))
"installer with a locked file: exit code $($s.ExitCode)"
Check 'a failed update reports an error' ($s.ExitCode -ne 0)
Check 'a failed update keeps the old program' ((Get-FileHash "$dir\SoundCloud.exe").Hash -eq $before)
Check 'a failed update leaves no files' (-not (Test-Path "$dir\SoundCloud.exe.new"))
$end = (Get-Date).AddSeconds(20)
while (-not (Get-Process SoundCloud -ErrorAction SilentlyContinue) -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 500 }
Check 'a failed update starts the old program again' ($null -ne (Get-Process SoundCloud -ErrorAction SilentlyContinue))
$lock.Close()
Start-Sleep 3

Start-Process "$dir\uninstall.exe" -ArgumentList '/S', "_?=$dir" -Wait
Check 'a program with the same name is untouched' ((Test-Path $foreign) -and -not (Test-Path "$env:TEMP\foreign-removed.txt"))
Check 'program removed' (-not (Test-Path "$dir\SoundCloud.exe"))
Check 'registry entry removed' (-not (Test-Path "$uninstall\SoundCloudDesktop"))
Check 'shortcut removed' (-not (Test-Path $shortcut))
Check 'settings removed' (-not (Test-Path "$env:APPDATA\SoundCloud Desktop"))
Check 'browser profile removed' (-not (Test-Path "$env:LOCALAPPDATA\com.github.soundcloud-desktop"))
Check 'autostart removed' ($null -eq (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).'com.github.soundcloud-desktop')
if ($failed) { throw "install test failed: $($failed -join ', ')" }
