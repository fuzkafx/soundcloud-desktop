# Проверка запуска собранной программы (GitHub Actions, windows-latest):
# страница и свои окна загрузились, окно входа закрывается по window.close(), программа выходит по quit.request.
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

Set-Content "$env:APPDATA\SoundCloud Desktop\quit.request" 'quit'
Check 'quits on quit.request' (Wait-Until { $p.HasExited } 15)
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
$log = "$env:LOCALAPPDATA\com.github.soundcloud-desktop\spike.log"
if (Test-Path $log) { '--- spike.log (tail)'; Get-Content $log -Tail 40 }
if ($failed) { throw "smoke test failed: $($failed -join ', ')" }
