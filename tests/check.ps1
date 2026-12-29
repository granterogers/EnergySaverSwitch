# Tries Travel Mode once from start to finish and copies a short report.
# It changes nothing for good: normal settings come back at the end.
& {
  $folder = "$env:LOCALAPPDATA\Programs\Travel Mode"
  $app = "$folder\travelmode.exe"
  $data = "$env:LOCALAPPDATA\TravelMode\data"
  $settle = 40; $measure = 80; $every = 5; $patience = 300

  if (-not (Test-Path $app)) { Write-Host "Travel Mode is not installed yet. Nothing was changed."; return }
  if ("$($ExecutionContext.SessionState.LanguageMode)" -ne "FullLanguage") { Write-Host "This computer restricts PowerShell, so the check cannot run. Nothing was changed."; return }

  function Status {
    $s = [ordered]@{}
    foreach ($l in @(& $app --status | ForEach-Object { "$_" })) { if ("$l" -match '^(\S.*?)\s{2,}(\S.*)$') { $s[$Matches[1]] = $Matches[2] } elseif ("$l" -match '^(Power mode in effect|External power|Power now): (.*)$') { $s[$Matches[1]] = $Matches[2] } }
    $s
  }
  # Moves by itself, so it says nothing about our settings
  $own = "Power now", "External power", "Refresh rates offered"
  function Differences($a, $b) { foreach ($k in $a.Keys) { if ($k -notin $own -and $a[$k] -ne $b[$k]) { "  ${k}: $($a[$k]) -> $($b[$k])" } } }
  function State { try { Get-Content "$data\state.json" -Raw -ErrorAction Stop | ConvertFrom-Json } catch { } }
  function WaitFor($seconds, $what) { $c = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $what)) { if ($c.Elapsed.TotalSeconds -gt $seconds) { return $null }; Start-Sleep -Milliseconds 500 }; $c.Elapsed.TotalSeconds }
  function Plugged { (Status)["External power"] -notmatch "^no" }
  # Average power use, or nothing if the battery does not say
  function Watts {
    if ($plugged) { return }
    Start-Sleep $settle
    $w = foreach ($i in 1..[int]($measure / $every)) {
      $s = Status
      if ($s["External power"] -notmatch "^no") { return }
      if ($s["Power now"] -match '^-([\d.]+) W') { [double]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture) }
      Start-Sleep $every
    }
    if (@($w).Count -ge 3) { ($w | Measure-Object -Average).Average }
  }

  Write-Host "`nChecking Travel Mode. This takes about 5 minutes."
  Write-Host "Your Wi-Fi goes off for part of it and comes back by itself.`n"
  $plugged = Plugged
  if ($plugged) {
    Write-Host "Please unplug the charger now, so the check can measure power use."
    $plugged = $null -eq (WaitFor $patience { -not (Plugged) })
    if ($plugged) { Write-Host "Still plugged in, so power use is left out." }
  }
  $report = @("Travel Mode check, $((Get-Item $app).VersionInfo.FileVersion), $(Get-Date -Format 'yyyy-MM-dd HH:mm')")
  $before = $saving = $after = $null
  Add-Type -Namespace TmCheck -Name Awake -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
  try {
    [void][TmCheck.Awake]::SetThreadExecutionState(2147483651) # keep the screen on
    if (-not (Get-Process travelmode -ErrorAction SilentlyContinue)) { Start-Process $app; Start-Sleep 3 }
    & $app --restore | Out-Null
    [void](WaitFor 30 { $s = State; -not $s -or ($s.active -eq "normal" -and -not @($s.journal).Count) })
    Start-Sleep 3
    $before = Status
    Write-Host "1 of 3  Measuring normal use. Please leave the laptop alone."
    $normal = Watts

    Write-Host "2 of 3  Power saving on. If a box asks about the screen, click Yes if it looks right."
    & $app --on | Out-Null
    $took = WaitFor 30 { (State).active -eq "endurance" }
    Start-Sleep 20 # the question about the screen waits 15 seconds
    $saving = Status
    $s = State
    $chip = @(& $app --graphics | ForEach-Object { "$_" }) -join " "
    $slowed = @($s.journal | Where-Object setting -eq "process_efficiency").Count
    $report += if ($null -ne $took) { "Switched on: yes" } else { "Switched on: NO" }
    $report += "Changed while saving:"
    $report += @(Differences $before $saving)
    $report += "Background apps slowed down: $slowed"
    $report += "Second graphics chip: $chip"
    foreach ($l in $s.last_report) { if ($l.outcome.result -in "failed", "unresolved", "skipped") { $report += "  Not done: $($l.setting), $($l.outcome.result), $($l.outcome.info | ConvertTo-Json -Compress)" } }
    $less = Watts
  } finally {
    Write-Host "3 of 3  Switching back to normal."
    & $app --restore | Out-Null
    [void][TmCheck.Awake]::SetThreadExecutionState(2147483648)
  }
  $back = WaitFor 60 { $s = State; $s.active -eq "normal" -and -not @($s.journal).Count -and -not @(Differences $before (Status)).Count }
  $after = Status
  foreach ($r in "Wi-Fi", "Bluetooth") { $report += "${r}: $($before[$r]) before, $($saving[$r]) while saving, $($after[$r]) afterwards" }
  if ($null -ne $back) { $report += "Everything back as it was: yes, after $([int]$back) s" }
  else { $report += "Everything back as it was: NO"; $report += @(Differences $before $after); $report += "  Still to restore: $(@((State).journal | ForEach-Object setting) -join ', ')" }
  if ($normal -and $less) { $report += "Power use: {0:N1} W normally, {1:N1} W saving (one short try, so only a rough guide)" -f $normal, $less }
  else { $report += "Power use: not measured" }
  # Names of tools that draw frames or pins on other programs' windows
  $tools = @(Get-Process -ErrorAction SilentlyContinue | Where-Object ProcessName -match "PowerToys|AlwaysOnTop|FancyZones|DeskPins|TurboTop|Dell.*(Display|Peripheral)|DisplayFusion|Snagit|ShareX|Greenshot" | ForEach-Object ProcessName | Sort-Object -Unique)
  $report += "Tools that may outline windows: $(if ($tools) { $tools -join ', ' } else { 'none found' })"

  Write-Host ""
  $report | Out-Host
  try { $report | Set-Content "$folder\check.txt" } catch { }
  try { $report -join "`r`n" | Set-Clipboard; Write-Host "`nFinished. The report is copied. Paste it into the chat with Ctrl+V." } catch { Write-Host "`nFinished. Copy the report above into the chat." }
  if ($null -eq $back) { Write-Host "If Wi-Fi is still off, turn it on from the network icon by the clock." }
}
