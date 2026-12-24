# Обновление из самой программы: подставляем «вышла версия 9.9.9» (тот же установщик по file://),
# в настройках нажимаем «Проверить» и «Обновить». Программа должна выйти, установщик — тихо поставить
# версию и запустить программу заново (/S /RUN).
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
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
$fake = Join-Path $env:RUNNER_TEMP 'fake-release'
New-Item -ItemType Directory -Force $fake | Out-Null
$setupCopy = Join-Path $fake 'SoundCloud-Desktop-Setup-9.9.9.exe'
Copy-Item $Setup $setupCopy
$fileUrl = 'file:///' + ($setupCopy -replace '\\', '/')
@{ tag_name = 'v9.9.9'; assets = @(@{ name = 'SoundCloud-Desktop-Setup-9.9.9.exe'; browser_download_url = $fileUrl; size = (Get-Item $setupCopy).Length
  digest = 'sha256:' + (Get-FileHash $setupCopy -Algorithm SHA256).Hash.ToLower() }) } |
  ConvertTo-Json -Depth 4 | Set-Content (Join-Path $fake 'latest.json') -Encoding utf8NoBOM
# лишний байт в конце не мешает программе работать, зато видно, что установщик действительно заменил файл
$good = (Get-FileHash $Exe).Hash
$f = [IO.File]::Open($Exe, 'Append'); $f.WriteByte(0); $f.Close()
Check 'the program file differs before the update' ((Get-FileHash $Exe).Hash -ne $good)
$env:SCD_UPDATE_API = 'file:///' + ((Join-Path $fake 'latest.json') -replace '\\', '/')
$env:SCD_EXTRA_ARGS = '--remote-debugging-port=9222'
$p = Start-Process $Exe -PassThru
Check 'app started' (Wait-Until { (Invoke-RestMethod http://127.0.0.1:9222/json/list) -ne $null } 60)
Start-Process $Exe -ArgumentList '--settings' -Wait
Check 'settings open by --settings' (Wait-Until { (Invoke-RestMethod http://127.0.0.1:9222/json/list).url -match 'settings\.html' } 20)
Start-Sleep 2
node $cdp settings "document.getElementById('updBtn').click()" | Out-Null
Check 'update 9.9.9 found' (Wait-Until { (node $cdp settings "document.getElementById('updStatus').textContent") -match '9\.9\.9' } 30)
node $cdp settings "document.getElementById('updBtn').textContent"
node $cdp settings "document.getElementById('updBtn').click()" | Out-Null
Check 'app exits for the update' (Wait-Until { $p.HasExited } 60)
$env:SCD_UPDATE_API = $null
$env:SCD_EXTRA_ARGS = $null
Check 'installer starts the app again' (Wait-Until { Get-Process SoundCloud -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe } } 60)
Check 'the program file was replaced' ((Get-FileHash $Exe).Hash -eq $good)
Check 'no leftovers of the update' (-not (Test-Path "$Exe.old") -and -not (Test-Path "$Exe.new"))
Start-Sleep 5
Set-Content "$env:APPDATA\SoundCloud Desktop\quit.request" 'quit'
Check 'restarted app quits' (Wait-Until { -not (Get-Process SoundCloud -ErrorAction SilentlyContinue) } 20)
Get-Process SoundCloud -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Content "$env:LOCALAPPDATA\com.github.soundcloud-desktop\spike.log" -Tail 25 | Select-String 'update|installer|quit|start'
if ($failed) { throw "update test failed: $($failed -join ', ')" }
