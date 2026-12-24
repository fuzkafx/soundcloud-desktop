# Проверка запуска собранной программы (GitHub Actions, windows-latest):
# страница и свои окна загрузились, окно входа закрывается по window.close(), мини-плеер показывается и прячется,
# настройки открываются и сохраняются, программа выходит по quit.request.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class SmokeWin {
  delegate bool Cb(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(Cb cb, IntPtr p);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  public static int Visible(uint pid) {
    int n = 0;
    EnumWindows((h, p) => { uint o; GetWindowThreadProcessId(h, out o); if (o == pid && IsWindowVisible(h)) n++; return true; }, IntPtr.Zero);
    return n;
  }
}
"@
$cdp = Join-Path $PSScriptRoot 'cdp.mjs'
$failed = @()
function Wait-Until([scriptblock]$cond, [int]$sec) {
  $end = (Get-Date).AddSeconds($sec)
  while ((Get-Date) -lt $end) { try { if (& $cond) { return $true } } catch {} ; Start-Sleep -Milliseconds 500 }
  return $false
}
function Check([string]$name, [bool]$ok) {
  if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name }
}

$env:SCD_EXTRA_ARGS = '--remote-debugging-port=9222'
$p = Start-Process $Exe -PassThru
$env:SCD_EXTRA_ARGS = $null
$pages = { (Invoke-RestMethod http://127.0.0.1:9222/json/list) | Where-Object type -eq 'page' | ForEach-Object url }
Check 'debug port is up' (Wait-Until { $null -ne (& $pages) } 60)
Check 'soundcloud.com page' (Wait-Until { (& $pages) -match '^https://([a-z0-9-]+\.)?soundcloud\.com/' } 60)
Check 'mini player page' (Wait-Until { (& $pages) -match 'tauri\.localhost/widget\.html' } 20)
Check 'menu page' (Wait-Until { (& $pages) -match 'tauri\.localhost/menu\.html' } 20)
node $cdp targets

Start-Sleep 3
$n0 = [SmokeWin]::Visible($p.Id)
node $cdp open 'https://accounts.google.com/'
Check 'sign-in window opens' (Wait-Until { [SmokeWin]::Visible($p.Id) -gt $n0 } 20)
Start-Sleep 3
node $cdp close-popup
Check 'sign-in window closes by window.close()' (Wait-Until { [SmokeWin]::Visible($p.Id) -eq $n0 } 15)

# ссылка «в новом окне» на сам SoundCloud открывается в программе, а не пропадает
node $cdp main "(() => { const a = document.createElement('a'); a.href = 'https://soundcloud.com/charts'; a.target = '_blank'; document.body.append(a); a.click(); })()" | Out-Null
Check 'a new-window link to SoundCloud opens' (Wait-Until { (& $pages) -match 'soundcloud\.com/charts' } 20)

# ---------- Настройки ----------
$settingsFile = "$env:APPDATA\SoundCloud Desktop\settings.json"
function Js([string]$code) { node $cdp settings $code }
Start-Process $Exe -ArgumentList '--settings' -Wait
Check 'settings open by --settings' (Wait-Until { (& $pages) -match 'settings\.html' } 20)
Check 'settings are filled in' (Wait-Until { (Js "document.getElementById('updStatus').textContent") -match '\d+\.\d+\.\d+' } 15)
Check 'no empty labels' ((Js "[...document.querySelectorAll('[data-t]')].filter((e) => !e.textContent || e.textContent === e.dataset.t).map((e) => e.dataset.t).join()") -in '', '""')
New-Item -ItemType Directory -Force shots | Out-Null
foreach ($tab in 'main', 'widget', 'keys') {
  Js "location.hash = '$tab'" | Out-Null
  Start-Sleep 1
  node $cdp shot "shots/settings-$tab.png"
  Check "tab $tab is shown" ((Js "document.getElementById('page-$tab').hidden === false && document.querySelectorAll('.page:not([hidden])').length === 1") -eq 'true')
}
Js "location.hash = 'widget'" | Out-Null
Check 'the preview shows a track' (Wait-Until { (Js "document.getElementById('player').contentDocument.getElementById('titleText').textContent.length > 0") -eq 'true' } 10)
Js "document.querySelector('[name=widgetSize][value=compact]').click()" | Out-Null
Check 'a setting is saved' (Wait-Until { (Get-Content $settingsFile -Raw | ConvertFrom-Json).widgetSize -eq 'compact' } 10)
Js "document.querySelector('.mark.tl').click()" | Out-Null
Check 'the corner is saved' (Wait-Until { (Get-Content $settingsFile -Raw | ConvertFrom-Json).widgetPos.corner -eq 'tl' } 10)

$n1 = [SmokeWin]::Visible($p.Id)
Js "document.getElementById('showWidget').click()" | Out-Null
Check 'the mini player is shown' (Wait-Until { [SmokeWin]::Visible($p.Id) -eq $n1 + 1 } 10)
Start-Sleep 2
Js "document.getElementById('showWidget').click()" | Out-Null
Check 'the mini player is hidden' (Wait-Until { [SmokeWin]::Visible($p.Id) -eq $n1 } 10)
Start-Sleep 3
Check 'the mini player stays hidden' ([SmokeWin]::Visible($p.Id) -eq $n1)
Js "dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))" | Out-Null
Check 'Esc closes the settings' (Wait-Until { -not ((& $pages) -match 'settings\.html') } 10)

Set-Content "$env:APPDATA\SoundCloud Desktop\quit.request" 'quit'
Check 'quits on quit.request' (Wait-Until { $p.HasExited } 15)
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
$log = "$env:LOCALAPPDATA\com.github.soundcloud-desktop\spike.log"
if (Test-Path $log) { '--- spike.log (tail)'; Get-Content $log -Tail 40 }
if ($failed) { throw "smoke test failed: $($failed -join ', ')" }
