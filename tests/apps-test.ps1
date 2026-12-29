# Measures what the named apps cost while power saving is on: with them, without
# them, and with them again. Then it starts them again and switches back.
# Usage: set $names to program names without .exe, then run this.
& {
  $folder = "$env:LOCALAPPDATA\Programs\Travel Mode"
  $app = "$folder\travelmode.exe"
  $data = "$env:LOCALAPPDATA\TravelMode\data"
  $settle = 60; $measure = 120; $every = 5; $patience = 300

  if (-not (Test-Path $app)) { Write-Host "Travel Mode is not installed yet. Nothing was changed."; return }
  if ("$($ExecutionContext.SessionState.LanguageMode)" -ne "FullLanguage") { Write-Host "This computer restricts PowerShell, so the test cannot run. Nothing was changed."; return }

  function State { try { Get-Content "$data\state.json" -Raw -ErrorAction Stop | ConvertFrom-Json } catch { } }
  function WaitFor($seconds, $what) { $c = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $what)) { if ($c.Elapsed.TotalSeconds -gt $seconds) { return $false }; Start-Sleep -Milliseconds 500 }; $true }
  function Number($text, $pattern) { if ($text -match $pattern) { [double]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture) } }
  function Battery {
    $t = @(& $app --status | ForEach-Object { "$_" }) -join "`n"
    [pscustomobject]@{ Plugged = $t -notmatch "External power: no"; Watts = Number $t "Power now: -([\d.]+) W"; Full = Number $t "Wh of ([\d.]+) Wh" }
  }
  # Average power use, or nothing if it could not be measured
  function Watts {
    Start-Sleep $settle
    $w = foreach ($i in 1..[int]($measure / $every)) {
      $b = Battery
      if ($b.Plugged) { return }
      if ($b.Watts) { $b.Watts }
      Start-Sleep $every
    }
    if (@($w).Count -ge 3) { ($w | Measure-Object -Average).Average }
  }

  # The named programs with what belongs to them, the ones to start again marked
  function Stem($p) { [IO.Path]::GetFileNameWithoutExtension($p.Name) }
  function Belongs($child, $parent) {
    $c = (Split-Path $child.ExecutablePath) + "\"; $p = (Split-Path $parent.ExecutablePath) + "\"
    (Stem $child) -like "$(Stem $parent)*" -or $c.StartsWith($p, "OrdinalIgnoreCase") -or $p.StartsWith($c, "OrdinalIgnoreCase")
  }
  function Find($names) {
    $session = (Get-Process -Id $PID).SessionId
    $all = @(Get-CimInstance Win32_Process | Where-Object { $_.SessionId -eq $session -and $_.ExecutablePath -and -not $_.ExecutablePath.StartsWith("$env:windir\", "OrdinalIgnoreCase") })
    $by = @{}; foreach ($p in $all) { $by[$p.ProcessId] = $p }
    function Up($p) { $u = $by[$p.ParentProcessId]; if ($u -and $u.ProcessId -ne $p.ProcessId -and $u.CreationDate -le $p.CreationDate) { $u } }
    $mine = @{}; $p = $by[[uint32]$PID]; while ($p) { $mine[$p.ProcessId] = $true; $p = Up $p }
    $top = @{}
    foreach ($p in $all | Where-Object { (Stem $_) -in $names }) {
      while (($u = Up $p) -and (Belongs $p $u)) { $p = $u }
      $top[$p.ProcessId] = $p
    }
    foreach ($p in $all) {
      $root = $null; $q = $p
      while ($q) { if ($top[$q.ProcessId]) { $root = $q }; $q = Up $q }
      if (-not $root -or $mine[$p.ProcessId]) { continue }
      $isRoot = $p.ProcessId -eq $root.ProcessId
      # Something with a window of its own that merely was started from there stays
      $window = (Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue).MainWindowHandle
      if (-not $isRoot -and -not (Belongs $p $root) -and $window) { continue }
      [pscustomobject]@{ Id = $p.ProcessId; Stem = Stem $p; Path = $p.ExecutablePath; Line = "$($p.CommandLine)"; Root = $isRoot }
    }
  }
  function Close($found) {
    $live = { $found | ForEach-Object { Get-Process -Id $_.Id -ErrorAction SilentlyContinue | Where-Object ProcessName -eq $_.Stem } }
    & $live | Where-Object MainWindowHandle -ne 0 | ForEach-Object { [void]$_.CloseMainWindow() }
    [void](WaitFor 6 { -not @(& $live | Where-Object MainWindowHandle -ne 0).Count })
    foreach ($f in $found | Sort-Object Root -Descending) { Get-Process -Id $f.Id -ErrorAction SilentlyContinue | Where-Object ProcessName -eq $f.Stem | Stop-Process -Force -ErrorAction SilentlyContinue }
    Start-Sleep 8 # some start again by themselves
  }
  function Reopen($roots) {
    foreach ($r in $roots | Sort-Object { $_.Stem.Length }) {
      if (Get-Process $r.Stem -ErrorAction SilentlyContinue) { continue }
      $rest = if ($r.Line -match '^"[^"]*"\s*(.*)$') { $Matches[1] } elseif ($r.Line.StartsWith($r.Path, "OrdinalIgnoreCase")) { $r.Line.Substring($r.Path.Length).Trim() } else { ($r.Line -split '\s+', 2)[1] }
      $how = @{ FilePath = $r.Path; WorkingDirectory = Split-Path $r.Path }
      if ($rest) { $how.ArgumentList = $rest }
      try { Start-Process @how } catch { Write-Host "Could not start $($r.Stem): $_" }
      Start-Sleep 10 # it may start the others itself
    }
  }

  $first = @(Find $names)
  $store = @($first | Where-Object { $_.Root -and $_.Path -like "*\WindowsApps\*" })
  if (-not $first.Count) { Write-Host "None of these is running: $($names -join ', '). Start them first. Nothing was changed."; return }
  if ($store.Count) { Write-Host "$($store.Stem -join ', ') comes from the Microsoft Store and cannot be started again from here. Nothing was changed."; return }
  $apps = @($first.Stem | Sort-Object -Unique)
  $missing = @($names | Where-Object { $_ -notin $apps })
  $minutes = [Math]::Ceiling((3 * ($settle + $measure) + 60) / 60)
  Write-Host "`nMeasuring what these apps cost: $($apps -join ', ')"
  Write-Host "This takes about $minutes minutes. The apps are closed for a third of it and then start again."
  Write-Host "Wi-Fi and Bluetooth go off and come back. Please leave the laptop alone.`n"
  if ((Battery).Plugged) {
    Write-Host "Please unplug the charger now."
    if (-not (WaitFor $patience { -not (Battery).Plugged })) { Write-Host "Still plugged in, so there is nothing to measure. Nothing was changed."; return }
  }

  $closed = @(); $notes = @(); $with = $without = $again = $null; $left = ""
  Add-Type -Namespace TmApps -Name Awake -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
  try {
    [void][TmApps.Awake]::SetThreadExecutionState(2147483651) # keep the screen on
    if (-not (Get-Process travelmode -ErrorAction SilentlyContinue)) { Start-Process $app; Start-Sleep 3 }
    & $app --on | Out-Null
    if (-not (WaitFor 30 { (State).active -eq "endurance" })) { $notes += "Power saving did not switch on." }
    Write-Host "1 of 3  Power saving on, apps running."
    $with = Watts

    Write-Host "2 of 3  Apps closed."
    $closed = @(Find $names)
    Close $closed
    $back = @(Find $names)
    if ($back.Count) {
      # Whatever carries the start of the same name probably watches over it
      $more = @(Get-Process | ForEach-Object ProcessName | Sort-Object -Unique | Where-Object { $n = $_; $n.Length -ge 5 -and ($names | Where-Object { $_ -like "$n*" }) })
      $second = @(Find ($names + $more)); $closed += $second
      Close $second
      $back = @(Find $names)
    }
    if ($back.Count) { $notes += "Came back by itself while it should be closed: $(@($back.Stem | Sort-Object -Unique) -join ', ')" }
    $without = Watts
    $left = @(& $app --apps | ForEach-Object { "$_" }) -join " "

    Write-Host "3 of 3  Apps running again."
    Reopen @($closed | Where-Object Root)
    $again = Watts
  } finally {
    if ($closed.Count) { Reopen @($closed | Where-Object Root) }
    & $app --restore | Out-Null
    [void][TmApps.Awake]::SetThreadExecutionState(2147483648)
  }
  $normal = WaitFor 60 { $s = State; $s.active -eq "normal" -and -not @($s.journal).Count }
  $gone = @($apps | Where-Object { -not (Get-Process $_ -ErrorAction SilentlyContinue) })
  $report = @("Travel Mode app test, $((Get-Item $app).VersionInfo.FileVersion), $(Get-Date -Format 'yyyy-MM-dd HH:mm')", "Closed for the test: $(@($closed.Stem | Sort-Object -Unique) -join ', ')")
  if ($missing.Count) { $report += "Not running, so not tested: $($missing -join ', ')" }
  if ($with -and $without -and $again) {
    $mean = ($with + $again) / 2; $less = $mean - $without; $doubt = [Math]::Abs($with - $again)
    $full = (Battery).Full
    $report += "Power saving with the apps: {0:N1} W, then {1:N1} W" -f $with, $again
    $report += "Power saving without them: {0:N1} W" -f $without
    if ($full) { $report += "A full battery: about {0:N1} hours with them, {1:N1} without" -f ($full / $mean), ($full / $without) }
    $report += if ($less -gt $doubt -and $less -gt 0.5) { "RESULT: closing them saves about {0:N1} W" -f $less } else { "RESULT: no clear difference" }
  } else { $report += "RESULT: not measured. Was the charger connected?" }
  $report += "While they were closed: $left"
  $report += $notes
  $report += if ($gone.Count) { "Apps running again: NOT $($gone -join ', ')" } else { "Apps running again: yes" }
  $report += "Normal settings back: $(if ($normal) { 'yes' } else { 'NO' })"
  Write-Host ""
  $report | Out-Host
  try { $report | Set-Content "$folder\apps-test.txt" } catch { }
  try { $report -join "`r`n" | Set-Clipboard; Write-Host "`nFinished. The report is copied. Paste it into the chat with Ctrl+V." } catch { Write-Host "`nFinished. Copy the report above into the chat." }
  if ($gone.Count) { Write-Host "Please start these yourself: $($gone -join ', ')" }
}
