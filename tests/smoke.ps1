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

Check "command reaches tray" ((Invoke-App --apply endurance) -eq 0)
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
Check "apply without a tray" ((Invoke-App --apply balanced) -eq 0)
Check "uninstall restores" ((Invoke-App --uninstall) -eq 0)
Check "plan identical after uninstall" ((Plan) -eq $before)

if (Test-Path "$bin\travelmode-settings.exe") {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $ui = Start-Process "$bin\travelmode-settings.exe" -PassThru
  Start-Sleep 6; $ui.Refresh()
  Check "settings window stays open" (-not $ui.HasExited)
  if (-not $ui.HasExited) {
    "Settings window: $($ui.MainWindowTitle), $([int]($ui.WorkingSet64 / 1MB)) MB"
    $b = [Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$out\settings.png")
    Stop-Process $ui -Force
  }
}
if ($failed) { throw "Failed: $($failed -join ', ')" }
