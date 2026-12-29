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
function Check($name, $ok) { if ($ok) { "PASS $name" } else { "FAIL $name"; $script:failed += $name; if ($ui) { Explain } } }
# What the programs are doing when a check on the window fails
function Explain {
  foreach ($p in $ui, $tray) {
    $p.Refresh()
    if ($p.HasExited) { "  exited with $($p.ExitCode) at $($p.ExitTime)"; continue }
    "  $($p.ProcessName) responding: $($p.Responding), CPU $([int]$p.TotalProcessorTime.TotalMilliseconds) ms, threads: $(($p.Threads | ForEach-Object { "$($_.ThreadState)/$($_.WaitReason)" } | Group-Object | ForEach-Object { "$($_.Count) $($_.Name)" }) -join ', ')"
  }
  "  now $((Get-Date).ToString("HH:mm:ss.fff")), window $(Edges), in front: $(Front) (ours $($ui.MainWindowHandle))"
  "  state: $((Get-Content $state -Raw) -replace '\s+', ' ')".Substring(0, 300)
  Get-WinEvent -FilterHashtable @{ LogName = "Application"; StartTime = (Get-Date).AddMinutes(-3); Level = 2 } -ErrorAction SilentlyContinue | Where-Object Message -match "travelmode" | ForEach-Object { "  event: $($_.Message -replace '\s+', ' ')" }
  Shot "fail-$($failed.Count)"
}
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

# What people see: the window
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Tm -Name Win -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string n);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
[DllImport("user32.dll")] public static extern int GetWindowRgnBox(IntPtr h, int[] r);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, int[] p);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
"@
function Front {
  $w = [Tm.Win]::GetForegroundWindow(); $id = [uint32]0; [void][Tm.Win]::GetWindowThreadProcessId($w, [ref]$id)
  "$w $((Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName)"
}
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
Check "saving switches on" ((Invoke-App --on) -eq 0 -and (WaitFor { (State).active -eq "endurance" }))
Start-Sleep 2; Shot "notification"

# Fresh ARM test machines show Windows' first-run privacy screen over
# everything. A fully covered window draws nothing and so ignores clicks.
if ($env:GITHUB_ACTIONS) {
  $cover = Get-Process WWAHost, CloudExperienceHost*, UserOOBEBroker -ErrorAction SilentlyContinue
  "First-run screen processes: $(@($cover).ForEach({ $_.ProcessName }) -join ', ')"
  $cover | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 3
  if ($cover) { [Windows.Forms.SendKeys]::SendWait("{ESC}"); Start-Sleep 1 } # the Start menu opens next
}
# A real pointer and button press, at a place inside the window
function Click($ui, $x, $y, $rest = 300) {
  $scale = [Tm.Win]::GetDpiForWindow($ui.MainWindowHandle) / 96
  [int[]]$p = ($x * $scale), ($y * $scale)
  [void][Tm.Win]::ClientToScreen($ui.MainWindowHandle, $p)
  # By way of a point nearby, like a hand would. Coming back to the very pixel
  # it left from does not count as a move, and then the click is lost too.
  [void][Tm.Win]::SetCursorPos($p[0] - 6, $p[1] - 3); Start-Sleep -Milliseconds 60
  [void][Tm.Win]::SetCursorPos($p[0], $p[1]); Start-Sleep -Milliseconds 300
  [Tm.Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 100
  [Tm.Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds $rest
}
$config = Join-Path (Split-Path $state) "config.json"
function Ticked($name) { $null -ne (Get-Content $config -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json).profiles[0].settings.$name }
function Applied($name) { ((State).journal | Where-Object { $_.setting -eq $name -and $_.scope -eq "battery" }).applied }
# Visible part of the window on the screen: left, top, right, bottom
function Edges {
  [int[]]$w = 0, 0, 0, 0; [void][Tm.Win]::GetWindowRect($ui.MainWindowHandle, $w)
  [int[]]$r = 0, 0, 0, 0; [void][Tm.Win]::GetWindowRgnBox($ui.MainWindowHandle, $r)
  ($w[0] + $r[0]), ($w[1] + $r[1]), ($w[0] + $r[2]), ($w[1] + $r[3])
}

# An app outside the Windows folder, started before saving is switched on
$python = (Get-Command python).Source
$app = Start-Process $python '-c "import time; time.sleep(600)"' -PassThru -WindowStyle Hidden
[void](Invoke-App --restore)
[void](WaitFor { (State).active -eq "normal" -and @((State).journal).Count -eq 0 })
# These machines open an offer to update WSL at odd moments. It takes the focus,
# and our window closes then, as it should.
# Some test machines offer to update WSL now and then, in a window that takes the
# focus. Have a program that does nothing start in its place.
if ($env:GITHUB_ACTIONS) {
  $k = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\wsl.exe"
  [void](New-Item $k -Force); Set-ItemProperty $k Debugger "$env:windir\System32\systray.exe"
}
function Quiet { Get-Process wsl -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
Quiet
# What Explorer sends for a click on the icon: 0x7B right, 0x400 left
function Open-Panel($button) {
  [void][Tm.Win]::PostMessageW($h, 0x8001, [IntPtr]::Zero, [IntPtr]$button)
  foreach ($i in 1..60) { # emulated programs start slowly
    Start-Sleep -Milliseconds 500
    $p = Get-Process travelmode-settings -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($p.MainWindowTitle -eq "Travel Mode panel") { return $p }
  }
}
$ui = Open-Panel 0x7B; Start-Sleep 2
$right = [bool]$ui
if ($ui) { [void]$ui.CloseMainWindow(); [void]$ui.WaitForExit(15000); $ui = $null }
Check "a right-click opens the same window" $right
Quiet
$ui = Open-Panel 0x400
Start-Sleep 3
Check "a click on the tray icon opens the window" ($ui.MainWindowTitle -eq "Travel Mode panel")
if ($ui) {
"Window: {0} MB while open" -f [int]($ui.WorkingSet64 / 1MB)
"On screen: $((Get-Process | Where-Object MainWindowTitle | ForEach-Object { "$($_.ProcessName) '$($_.MainWindowTitle)'" }) -join '; ')"
Shot "closed"
$small = Edges
function Whole { [int[]]$w = 0, 0, 0, 0; [void][Tm.Win]::GetWindowRect($ui.MainWindowHandle, $w); $w -join " " }
Check "the window is no larger than what shows" ((Whole) -eq ($small -join " "))
# The gear rolls the tick boxes up. Film it.
Click $ui 220 36 0
$film = foreach ($i in 1..16) {
  $e = Edges
  $f = New-Object Drawing.Bitmap 400, 560
  [Drawing.Graphics]::FromImage($f).CopyFromScreen(($small[2] - 390), ($small[3] - 550), 0, 0, $f.Size)
  [pscustomobject]@{ Top = $e[1]; Bottom = $e[3]; Image = $f }
}
$n = 0; foreach ($f in $film) { $f.Image.Save("$out\film-{0:d2}.png" -f $n++) }
foreach ($i in 1..5) { Start-Sleep -Milliseconds 200; $front = Front }; $big = Edges
"In front after rolling up: $front"
"Heights while rolling up: $(($film | ForEach-Object { $_.Bottom - $_.Top }) -join ' ')"
Check "the gear rolls the settings up" (($big[3] - $big[1]) -gt 3 * ($small[3] - $small[1]))
# The knob, the track and the card beside them, in every picture
# A height of nothing means the outline was being replaced while it was read.
$looks = @($film | ForEach-Object { $i = $_.Image; "$($i.GetPixel(331, 512)) $($i.GetPixel(352, 512)) $($i.GetPixel(230, 538))" } | Select-Object -Unique)
Check "and nothing flickers on the way" ($looks.Count -eq 1)
if ($looks.Count -ne 1) { $looks }
Check "the switch stays where it is" (-not ($film | Where-Object { $_.Bottom -gt $_.Top -and $_.Bottom -ne $small[3] }) -and $big[3] -eq $small[3])
Shot "open"
Click $ui 100 147
Check "a tick box is saved at once" (WaitFor { (Test-Path $config) -and -not (Ticked "display_timeout") -and (Ticked "processor_epp") })
Check "and changes nothing while off" ((State).active -eq "normal" -and (Plan) -eq $before)
Click $ui 274 390
Check "the switch turns power saving on" (WaitFor { (State).active -eq "endurance" -and (Applied "processor_epp") -eq 100 })
Check "an unticked setting is left alone" ($null -eq (Applied "display_timeout"))
# The apps in the background: this one is not part of Windows
function Rests { @((State).journal | Where-Object { $_.setting -eq "process_efficiency" -and $_.target -like "$($app.Id):*" }).Count }
Check "a background app is slowed down" (WaitFor { (Rests) -eq 1 })
"Slowed: $(((State).journal | Where-Object setting -eq "process_efficiency" | ForEach-Object { ($_.target -split ":")[2] } | Group-Object | ForEach-Object { "$($_.Count) $($_.Name)" }) -join ', ')"
Check "Windows itself is not" (-not ((State).journal | Where-Object { $_.setting -eq "process_efficiency" -and $_.target -match "explorer|dwm|svchost|sihost|travelmode" }))
Start-Sleep 1; Shot "on"
Click $ui 100 147
Check "a tick applies right away while on" (WaitFor { (Applied "display_timeout") -eq 60 })
Click $ui 274 390
Check "the switch turns it off" (WaitFor { (State).active -eq "normal" -and @((State).journal).Count -eq 0 })
Check "and everything is back" ((Plan) -eq $before)
Click $ui 220 390; Start-Sleep 1
Check "the gear rolls them away again" (((Edges) -join " ") -eq ($small -join " ") -and (Whole) -eq ($small -join " "))
[void]$ui.CloseMainWindow()
Check "the window's process exits when closed" ($ui.WaitForExit(15000))
$ui = $null
}
$app | Stop-Process -ErrorAction SilentlyContinue

# Costly apps: one closes when asked, the other stays as if asking about unsaved work
$folder = New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\heavy"
foreach ($name in "Polite", "Stubborn") {
  $refuse = if ($name -eq "Stubborn") { "f.TopMost = true; f.StartPosition = FormStartPosition.Manual; f.Location = new System.Drawing.Point(20, 200); f.FormClosing += (s, e) => { e.Cancel = true; };" }
  Set-Content "$folder\$name.cs" @"
using System.Threading; using System.Windows.Forms;
static class P { [System.STAThread] static void Main() {
  new Thread(() => { while (true) { } }) { IsBackground = true }.Start();
  var f = new Form { Text = "$name", Width = 240, Height = 140 }; $refuse Application.Run(f); } }
"@
  powershell -NoProfile -Command "Add-Type -TypeDefinition (Get-Content '$folder\$name.cs' -Raw) -ReferencedAssemblies System.Windows.Forms, System.Drawing -OutputAssembly '$folder\$name.exe' -OutputType WindowsApplication"
  Start-Process "$folder\$name.exe" -WindowStyle $(if ($name -eq "Stubborn") { "Normal" } else { "Minimized" })
}
$apps = "$env:TRAVELMODE_DATA\apps.json"; $closed = "$env:TRAVELMODE_DATA\closed.json"
function Runs($name) { [bool](Get-Process $name -ErrorAction SilentlyContinue) }
function Gone { @(Get-Content $closed -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json | ForEach-Object { $_ } | ForEach-Object { [IO.Path]::GetFileNameWithoutExtension($_.path) } | Sort-Object) -join " " }
Start-Sleep 2; Quiet
foreach ($try in 1..4) { # something else may take the focus, which closes the window
  $ui = Open-Panel 0x400; Start-Sleep 3
  if (-not $ui.HasExited) { Click $ui 274 36 }
  if (-not $ui.HasExited -and (WaitFor { (State).active -eq "endurance" -or $ui.HasExited }) -and -not $ui.HasExited) { break }
  "The window closed because this took the focus: $(Front)"
  [void](Invoke-App --restore); Start-Sleep 1; Quiet
}
Check "costly apps are offered after switching on" ((WaitFor { Test-Path $apps }) -and (WaitFor { ((Edges)[3] - (Edges)[1]) -gt 200 }))
Start-Sleep 1; Shot "apps"
$heavy = @((Get-Content $apps -Raw | ConvertFrom-Json).heavy | ForEach-Object { [IO.Path]::GetFileNameWithoutExtension($_.path) })
"Heaviest: $($heavy -join ', ')"
Check "both busy programs are in the list" ("Polite" -in $heavy -and "Stubborn" -in $heavy)
# The list may have been renewed since the window took it, so its height counts.
# These two are by far the busiest and so come first, in either order.
$rows = [Math]::Round((((Edges)[3] - (Edges)[1]) / ([Tm.Win]::GetDpiForWindow($ui.MainWindowHandle) / 96) - 76 - 108) / 30)
"Rows: $rows"
$button = 30 * $rows + 81
Click $ui 100 69; Click $ui 100 99
Shot "apps-ticked"
Click $ui 257 $button
Click (Get-Process Stubborn) 100 50
Check "one closes when asked" (WaitFor { -not (Runs "Polite") })
Check "the other is left running" (Runs "Stubborn")
Check "what closed is remembered" (WaitFor { (Gone) -eq "Polite" })
Start-Sleep 3; Quiet; Shot "apps-force"
"In front while closing: $(Front)"
Check "the window waits while another app is in front" (-not $ui.HasExited)
Click $ui 257 $button
Check "forcing ends the other" (WaitFor { -not (Runs "Stubborn") })
Check "nothing else was closed" (@($heavy | Where-Object { $_ -notin "Polite", "Stubborn" -and -not (Runs $_) }).Count -eq 0)
[void](WaitFor { ((Edges)[3] - (Edges)[1]) -lt 100 -and (Gone) -eq "Polite Stubborn" }); Start-Sleep 1
Check "they are ticked next time" (@((Get-Content $config -Raw | ConvertFrom-Json).close_apps).Count -eq 2)
Click $ui 274 32
Check "switching off offers them again" (WaitFor { ((Edges)[3] - (Edges)[1]) -gt 200 })
Start-Sleep 1; Shot "apps-reopen"
Click $ui 257 141
Check "and they start again" (WaitFor { (Runs "Polite") -and (Runs "Stubborn") -and (Gone) -eq "" })
Check "with the plan as it was" (WaitFor { (Plan) -eq $before })
[void]$ui.CloseMainWindow(); [void]$ui.WaitForExit(15000); $ui = $null
Get-Process Polite, Stubborn -ErrorAction SilentlyContinue | Stop-Process -Force

# A click brings an app forward and back to full speed. A click elsewhere slows it.
# Other windows out of the way: they take the focus, and what the app in front
# started is spared with it, which here includes this test.
$id = $PID; $chain = while ($id -and ($c = Get-CimInstance Win32_Process -Filter "ProcessId = $id")) { $c.Name; $id = $c.ParentProcessId }
"Started by: $($chain -join ' < ')"
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
$script = "$env:RUNNER_TEMP\front.py"
Set-Content $script "import tkinter as t`nr = t.Tk(); r.title('tm-front'); r.geometry('260x160+40+40'); r.attributes('-topmost', 1)`nr.mainloop()"
$app = Start-Process ($python -replace "python.exe$", "pythonw.exe") "`"$script`"" -PassThru # no console of its own
[void](WaitFor { $app.Refresh(); $app.MainWindowTitle -eq "tm-front" })
function Press($x, $y) {
  [void][Tm.Win]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 200
  [Tm.Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 100
  [Tm.Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
}
Press 130 56
[void](Invoke-App --on); [void](WaitFor { (State).active -eq "endurance" }); Start-Sleep 2
Check "the app in front keeps its speed" ((Rests) -eq 0)
Press 80 600 # the desktop
Start-Sleep 1; "Now in front: $(Front)"
Check "it slows down once another comes forward" (WaitFor { (Rests) -eq 1 })
Press 130 56
Start-Sleep 1
"In front: $([Tm.Win]::GetForegroundWindow()), the app: $($app.MainWindowHandle)"
Check "and recovers when it returns" (WaitFor { (Rests) -eq 0 })
Shot "front"
$cpu = $tray.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $tray.Refresh()
"Tray while saving: $([int]($tray.TotalProcessorTime.TotalMilliseconds - $cpu)) ms of processor time in 10 s, $([int]($tray.WorkingSet64 / 1MB)) MB"
$app | Stop-Process
[void](WaitFor { (State).active -eq "endurance" })
foreach ($try in 1..3) {
  Quiet
  $ui = Open-Panel 0x400; Start-Sleep 3
  if (-not $ui.HasExited) { Click $ui 220 36; Start-Sleep 1; Shot "quit" }
  if (-not $ui.HasExited) { break }
  "The window closed because this took the focus: $(Front)"
}
Click $ui 288 331
Check "Quit in the window restores and exits" ($tray.WaitForExit(15000) -and (Plan) -eq $before -and @((State).journal).Count -eq 0)
Check "and closes the window" ($ui.WaitForExit(15000))
$ui = $null
if ($failed) { throw "Failed: $($failed -join ', ')" }
