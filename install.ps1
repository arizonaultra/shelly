# Puts the built shelly.exe in the place of a running Smooth. Smooth stays installed, to go back to.
# Run it in a terminal of your own: inside a packaged app Windows keeps changes to AppData private.
$ErrorActionPreference = 'Stop'
$new = Join-Path $PSScriptRoot 'target\release\shelly.exe'
$smooth = "$env:LOCALAPPDATA\Programs\Smooth\smooth.exe"
$from = "$env:LOCALAPPDATA\Smooth"
$to = "$env:LOCALAPPDATA\Shelly"
if (-not (Test-Path $new)) { throw "not built yet: $new" }

if (Get-Process smooth -ErrorAction SilentlyContinue) {
    Start-Process $smooth '--quit' -Wait
    for ($i = 0; $i -lt 50 -and (Get-Process smooth -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 200 }
    if (Get-Process smooth -ErrorAction SilentlyContinue) { throw 'Smooth is still running' }
    'Smooth has ended'
}
# Settings and lists, the first time only. What Smooth remembers about its updates is of no use here.
if ((Test-Path $from) -and -not (Test-Path "$to\config.toml")) {
    New-Item -ItemType Directory -Force $to | Out-Null
    Get-ChildItem $from -Exclude 'update.json', 'crash.txt' | Copy-Item -Destination $to -Recurse -Force
    'settings copied'
}
# Not -Wait: that would also wait for the shell it starts.
(Start-Process $new '--install' -PassThru).WaitForExit(30000) | Out-Null
Start-Sleep 2
# Once more through Explorer, so that it does not depend on this terminal.
$exe = "$env:LOCALAPPDATA\Programs\Shelly\shelly.exe"
(Start-Process $exe '--quit' -PassThru).WaitForExit(15000) | Out-Null
Start-Process explorer.exe "`"$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Shelly.lnk`""
Start-Sleep 4

"installed: $((Test-Path $exe) -and (Get-FileHash $exe).Hash -eq (Get-FileHash $new).Hash)"
"settings:  $(Test-Path "$to\config.toml")"
"shortcut:  $(Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Shelly.lnk")"
"listed:    $(Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Shelly')"
"crash:     $(Test-Path "$to\crash.txt")"
Get-Process shelly, smooth -ErrorAction SilentlyContinue | Select-Object Id, ProcessName, Path | Format-Table | Out-String
'done'
