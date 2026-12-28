# Installs, uses, upgrades and removes the real installer on a disposable machine.
$ErrorActionPreference = "Stop"
Remove-Item Env:TRAVELMODE_DATA -ErrorAction SilentlyContinue
$setup = (Get-ChildItem dist\*setup.exe).FullName
$dir = "$env:LOCALAPPDATA\Programs\Travel Mode"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$failed = @()
function Check($name, $ok) { if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name } }
function Plan { (powercfg /query SCHEME_CURRENT) -join "`n" }
$before = Plan
Check "installs" ((Start-Process $setup /S -Wait -PassThru).ExitCode -eq 0 -and (Test-Path "$dir\travelmode.exe"))
$tray = Start-Process "$dir\travelmode.exe" -PassThru; Start-Sleep 3
if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null } # absent on a fresh account
Set-ItemProperty $run TravelMode "`"$dir\travelmode.exe`""
Start-Process "$dir\travelmode.exe" "--apply endurance" -Wait; Start-Sleep 3
Check "travelling" ((Plan) -ne $before)
Check "upgrades" ((Start-Process $setup /S -Wait -PassThru).ExitCode -eq 0)
$tray.Refresh()
Check "upgrade stops the old copy" $tray.HasExited
Check "upgrade restores first" ((Plan) -eq $before)
Check "upgrade keeps sign-in entry" ($null -ne (Get-ItemProperty $run).TravelMode)
Start-Process "$dir\travelmode.exe"; Start-Sleep 3
Start-Process "$dir\travelmode.exe" "--apply endurance" -Wait; Start-Sleep 3
Start-Process "$dir\uninstall.exe" "/S _?=$dir" -Wait
Check "uninstall restores the plan" ((Plan) -eq $before)
Check "uninstall removes the programs" (-not (Test-Path "$dir\travelmode.exe"))
Check "uninstall removes sign-in entry" ($null -eq (Get-ItemProperty $run -ErrorAction SilentlyContinue).TravelMode)
Check "uninstall removes Start menu entry" (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Travel Mode.lnk"))
if ($failed) { throw "Failed: $($failed -join ', ')" }
