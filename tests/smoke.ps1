# Drives the real programs on a disposable Windows machine. It changes power
# settings and kills the app, so do not run it on a computer you use.
param([string]$Bin = "target/release", [int]$IdleSeconds = 60)
$ErrorActionPreference = "Stop"
$bin = Resolve-Path $Bin
$out = New-Item -ItemType Directory -Force target/smoke
$env:TRAVELMODE_DATA = Join-Path $env:RUNNER_TEMP "tm-data"
$exe = "$bin\travelmode.exe"
$state = "$env:TRAVELMODE_DATA\state.json"
$failed = @()
function Check($name, $ok) { if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name } }
function Invoke-App { $p = Start-Process $exe -ArgumentList $args -Wait -PassThru -RedirectStandardOutput "$out\cli.txt"; Get-Content "$out\cli.txt" | Out-Host; $p.ExitCode }
function State { Get-Content $state -Raw | ConvertFrom-Json }
function Plan { (powercfg /query SCHEME_CURRENT) -join "`n" }
function WaitFor($what) { foreach ($i in 1..60) { if (& $what) { return $true }; Start-Sleep -Milliseconds 250 }; $false }

$before = Plan
Check "status" ((Invoke-App --status) -eq 0)

$sw = [Diagnostics.Stopwatch]::StartNew()
$tray = Start-Process $exe -PassThru
Check "tray starts" (WaitFor { $tray.Refresh(); $tray.WaitForInputIdle(100) })
"Startup: $($sw.ElapsedMilliseconds) ms"
Start-Sleep 2

Check "command reaches tray" ((Invoke-App --on) -eq 0)
Check "profile active" (WaitFor { (Test-Path $state) -and (State).active -eq "endurance" -and -not ((State).journal | Where-Object status -ne "applied") })
Check "plan changed" ((Plan) -ne $before)

# Kill it mid-travel. The next start must know what to restore.
Stop-Process $tray -Force; Start-Sleep 1
Check "journal survives a kill" ((State).journal.Count -gt 0)
$tray = Start-Process $exe -PassThru; Start-Sleep 3
Check "restarts after a kill" (-not $tray.HasExited)
Check "still travelling" ((State).active -eq "endurance")
[void](Invoke-App --restore)
Check "restored" (WaitFor { (State).active -eq "normal" -and @((State).journal).Count -eq 0 })
Check "plan identical to the start" ((Plan) -eq $before)

# Idle cost
Start-Sleep 5; $tray.Refresh()
$cpu = $tray.TotalProcessorTime.TotalMilliseconds
Start-Sleep $IdleSeconds; $tray.Refresh()
$used = ($tray.TotalProcessorTime.TotalMilliseconds - $cpu) / ($IdleSeconds * 1000) * 100
"Idle: {0:N3}% of one core, working set {1:N1} MB, private {2:N1} MB, handles {3}" -f $used, ($tray.WorkingSet64 / 1MB), ($tray.PrivateMemorySize64 / 1MB), $tray.HandleCount | Tee-Object "$out\idle.txt"
Check "idle CPU under 0.1%" ($used -lt 0.1)
Check "working set under 30 MB" ($tray.WorkingSet64 -lt 30MB)

# Restoring without any running tray, then uninstalling
Stop-Process $tray -Force; Start-Sleep 1
Check "apply without a tray" ((Invoke-App --on) -eq 0)
Check "uninstall restores" ((Invoke-App --uninstall) -eq 0)
Check "plan identical after uninstall" ((Plan) -eq $before)

# What people see: the tray menu and the settings window
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Tm -Name Win -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string n);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
"@
function Shot($file) {
  $b = [Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
  [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$out\$file.png")
}
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2

$tray = Start-Process $exe -PassThru; Start-Sleep 3
$h = [Tm.Win]::FindWindowW("TravelMode.Tray.Window", [NullString]::Value)
[void][Tm.Win]::SetCursorPos(700, 650)
# The same message Explorer sends for a right-click on the icon
[void][Tm.Win]::PostMessageW($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x7B); Start-Sleep 2
Shot "menu"
# Keys go straight to the menu's thread: a scripted open does not get the
# keyboard focus that a real click grants. Down x3 passes the battery line.
foreach ($key in 0x28, 0x28, 0x28, 0x0D) {
  [void][Tm.Win]::PostMessageW($h, 0x100, [IntPtr]$key, [IntPtr]1); Start-Sleep -Milliseconds 200
}
Check "tray menu switches Power Saving on" (WaitFor { (State).active -eq "endurance" })
Start-Sleep 2; Shot "notification"

$ui = Start-Process "$bin\travelmode-settings.exe" -PassThru
Start-Sleep 6; $ui.Refresh()
Check "settings window stays open" (-not $ui.HasExited)
"Settings window: {0} MB while open" -f [int]($ui.WorkingSet64 / 1MB)
Shot "settings"
# Fresh ARM test machines show Windows' first-run privacy screen over
# everything. A fully covered window draws nothing and so ignores clicks.
if ($env:GITHUB_ACTIONS) {
  $cover = Get-Process WWAHost, CloudExperienceHost*, UserOOBEBroker -ErrorAction SilentlyContinue
  "First-run screen processes: $(@($cover).ForEach({ $_.ProcessName }) -join ', ')"
  $cover | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 3
}
"Windows on screen: $((Get-Process | Where-Object MainWindowTitle | ForEach-Object { "$($_.ProcessName) '$($_.MainWindowTitle)'" }) -join '; ')"
Shot "uncovered"
# Click the slider's middle stop while Power Saving is on
$w = $ui.MainWindowHandle; $at = [IntPtr]((350 -shl 16) -bor 320)
foreach ($m in @(0x200, 0), @(0x201, 1), @(0x202, 0)) { [void][Tm.Win]::PostMessageW($w, $m[0], [IntPtr]$m[1], $at); Start-Sleep -Milliseconds 300 }
$config = Join-Path (Split-Path $state) "config.json"
Check "slider saves the stop" (WaitFor { (Test-Path $config) -and (Get-Content $config -Raw | ConvertFrom-Json).level -eq 2 })
Check "slider takes effect at once" (WaitFor { ((State).journal | Where-Object { $_.setting -eq "processor_epp" -and $_.scope -eq "battery" }).applied -eq 70 })
Start-Sleep 1; Shot "slider"
[void]$ui.CloseMainWindow()
Check "settings window exits when closed" ($ui.WaitForExit(5000))
Check "quit restores and exits" ((Invoke-App --quit) -eq 0 -and $tray.WaitForExit(5000) -and (Plan) -eq $before)
if ($failed) { throw "Failed: $($failed -join ', ')" }
