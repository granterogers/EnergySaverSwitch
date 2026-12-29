# Installs, uses, upgrades and removes the real installer on a disposable machine.
param([string]$Bin = "target/x86_64-pc-windows-msvc/release")
$ErrorActionPreference = "Stop"
Remove-Item Env:TRAVELMODE_DATA -ErrorAction SilentlyContinue
$setup = (Get-ChildItem dist\*setup.exe).FullName
$dir = "$env:LOCALAPPDATA\Programs\Travel Mode"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$failed = @()
function Check($name, $ok) { if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name } }
function Plan { (powercfg /query SCHEME_CURRENT) -join "`n" }
# A copy left behind by a failed test would answer in place of the installed one.
$left = Get-Process travelmode, travelmode-settings -ErrorAction SilentlyContinue
if ($left) { "Left running by an earlier test: $($left.ProcessName -join ', ')"; $left | Stop-Process -Force; Start-Sleep 2 }
$before = Plan
Check "installs" ((Start-Process $setup /S -Wait -PassThru).ExitCode -eq 0 -and (Test-Path "$dir\travelmode.exe"))
$tray = Start-Process "$dir\travelmode.exe" -PassThru; Start-Sleep 3
if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null } # absent on a fresh account
Set-ItemProperty $run TravelMode "`"$dir\travelmode.exe`""
Start-Process "$dir\travelmode.exe" "--on" -Wait; Start-Sleep 3
Check "travelling" ((Plan) -ne $before)
Check "upgrades" ((Start-Process $setup /S -Wait -PassThru).ExitCode -eq 0)
$tray.Refresh()
Check "upgrade stops the old copy" $tray.HasExited
Check "upgrade restores first" ((Plan) -eq $before)
Check "upgrade keeps sign-in entry" ($null -ne (Get-ItemProperty $run).TravelMode)

# The app updates itself, from a pretend release served by this computer
$site = New-Item -ItemType Directory -Force "$env:TEMP\tm-site"
$nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
if (-not (Test-Path $nsis)) { $nsis = (Get-Command makensis).Source }
& $nsis /V1 /DVERSION=99.0.0 "/DBIN=$(Resolve-Path $Bin)" "/DOUT=$site\TravelMode-99.0.0-setup.exe" packaging\installer.nsi
$good = (Get-FileHash "$site\TravelMode-99.0.0-setup.exe").Hash
function Offer($hash) { [IO.File]::WriteAllText("$site\latest.json", (@{ version = "99.0.0"; sha256 = $hash } | ConvertTo-Json)) }
function Installed { (Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TravelMode).DisplayVersion }
function WaitFor($what, $seconds = 40) { foreach ($i in 1..($seconds * 2)) { if (& $what) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
$log = "$env:TEMP\tm-site.log"
$server = Start-Process python "-m http.server 8799 --bind 127.0.0.1 --directory `"$site`"" -PassThru -WindowStyle Hidden -RedirectStandardError $log
[void](WaitFor { try { (Invoke-WebRequest -UseBasicParsing http://127.0.0.1:8799/).StatusCode -eq 200 } catch { $false } })
$env:TRAVELMODE_UPDATE_BASE = "http://127.0.0.1:8799/"
$original = Installed
$tray = Start-Process "$dir\travelmode.exe" -PassThru; Start-Sleep 3
Offer ("0" * 64)
Start-Process "$dir\travelmode.exe" "--update" -Wait
Check "downloads the offered version" (WaitFor { (Get-Content $log -Raw) -match "setup.exe" })
Start-Sleep 5; $tray.Refresh()
Check "a wrong fingerprint is refused" ((Installed) -eq $original -and -not $tray.HasExited)
Offer $good
Start-Process "$dir\travelmode.exe" "--on" -Wait; Start-Sleep 3
Start-Process "$dir\travelmode.exe" "--update" -Wait; Start-Sleep 8
$tray.Refresh()
Check "an update waits while Power Saving is on" ((Installed) -eq $original -and -not $tray.HasExited)
Start-Process "$dir\travelmode.exe" "--restore" -Wait
$since = Get-Date; $seen = ""
$quick = WaitFor {
  $now = (Get-CimInstance Win32_Process -Filter "Name like '%ravel%ode%' or Name like '%nsis%' or Name like '%Au_%'" | Sort-Object ProcessId | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join " | "
  if ($now -ne $seen) { $script:seen = $now; Write-Host ("  {0:n1} s: {1}" -f ((Get-Date) - $since).TotalSeconds, $now) }
  (Installed) -eq "99.0.0"
}
$took = ((Get-Date) - $since).TotalSeconds; "Update took $([int]$took) s"
$quick = $quick -and $took -lt 40
if (-not $quick) { Get-Content $log }
Check "it installs once switched off" $quick
Check "the new copy starts by itself" (WaitFor { $p = Get-Process travelmode -ErrorAction SilentlyContinue; $p -and $p.Id -ne $tray.Id })
Check "the update leaves the plan alone" ((Plan) -eq $before)
Check "the update keeps the sign-in entry" ($null -ne (Get-ItemProperty $run).TravelMode)
Remove-Item Env:TRAVELMODE_UPDATE_BASE; $server | Stop-Process

Start-Process "$dir\travelmode.exe" "--on" -Wait; Start-Sleep 3
Start-Process "$dir\uninstall.exe" "/S _?=$dir" -Wait
Check "uninstall restores the plan" ((Plan) -eq $before)
if (Test-Path "$dir\travelmode.exe") { Get-Process | Where-Object Path -like "$dir*" | Format-List Id, Path, StartTime, HasExited }
Check "uninstall removes the programs" (-not (Test-Path "$dir\travelmode.exe"))
Check "uninstall removes sign-in entry" ($null -eq (Get-ItemProperty $run -ErrorAction SilentlyContinue).TravelMode)
Check "uninstall removes Start menu entry" (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Travel Mode.lnk"))
if ($failed) { throw "Failed: $($failed -join ', ')" }
