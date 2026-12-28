& {
  $folder = "$env:LOCALAPPDATA\Programs\Travel Mode"
  $app = "$folder\travelmode.exe"
  $settle = 120; $measure = 300; $every = 5
  $order = "Normal", "Saving", "Saving", "Normal", "Normal", "Saving", "Saving", "Normal"

  if (-not (Test-Path $app)) { Write-Host "Travel Mode is not installed yet. Run TravelMode-0.2.0-setup.exe first. Nothing was changed."; return }
  if (-not (& $app --help | Select-String "--on" -SimpleMatch)) { Write-Host "This needs Travel Mode 0.2.0. Run TravelMode-0.2.0-setup.exe first. Nothing was changed."; return }
  if ("$($ExecutionContext.SessionState.LanguageMode)" -ne "FullLanguage") { Write-Host "This computer restricts PowerShell, so the test cannot run. Nothing was changed."; return }

  function Read-Battery {
    try {
      $b = @(Get-CimInstance -Namespace root\wmi -ClassName BatteryStatus -ErrorAction Stop)
      $f = @(Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity -ErrorAction Stop)
      $full = ($f | Measure-Object FullChargedCapacity -Sum).Sum
      if ($b.Count -and $full -gt 0) {
        return [pscustomobject]@{ Plugged = [bool]($b | Where-Object PowerOnline); Watts = ($b | Measure-Object DischargeRate -Sum).Sum / 1000
          Percent = 100 * ($b | Measure-Object RemainingCapacity -Sum).Sum / $full; Full = $full / 1000 }
      }
    } catch { }
    # Otherwise ask Travel Mode itself
    $t = (& $app --status | ForEach-Object { "$_" }) -join " " # piped, or PowerShell would not wait
    $get = { param($p) if ($t -match $p) { [double]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture) } }
    [pscustomobject]@{ Plugged = $t -notmatch "External power: no"; Watts = -(& $get "Power now: ([+-][\d.]+) W")
      Percent = & $get "Battery level: (\d+)%"; Full = & $get "Wh of ([\d.]+) Wh" }
  }
  $settings = { & $app --status | Where-Object { $_ -match '^\S.*\s{2,}\S' } }
  $dimmed = { $_ -notmatch "^Brightness" } # Energy Saver dims the screen by itself
  $switch = { param($n) if ($n -eq "Normal") { & $app --restore | Out-Null } else { & $app --on | Out-Null } }

  $b = Read-Battery
  if ($b.Plugged) { Write-Host "Unplug the charger, then paste this again. Nothing was changed."; return }
  if ($b.Percent -lt 75) { Write-Host ("The battery is at {0:N0}%. Charge it to at least 75% first. Nothing was changed." -f $b.Percent); return }

  Add-Type -Namespace TmTest -Name Awake -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
  $data = New-Object byte[] (32MB)
  $sha = [Security.Cryptography.SHA256]::Create()
  $results = @(); $notes = @(); $stopped = $null
  $minutes = [math]::Ceiling($order.Count * ($settle + $measure) / 60)
  Write-Host "Battery test started. It takes about $minutes minutes."
  Write-Host "Leave the laptop alone, unplugged, lid open. To stop early press Ctrl+C.`n"
  try {
    [void][TmTest.Awake]::SetThreadExecutionState(2147483651) # keep the screen on
    & $switch "Normal"; Start-Sleep 6
    $start = @(& $settings)
    $n = 0
    foreach ($mode in $order) {
      $n++
      & $switch $mode; Start-Sleep 6
      $set = @(& $settings)
      $changed = @(Compare-Object @($start | Where-Object $dimmed) @($set | Where-Object $dimmed)).Count -gt 0
      if ($changed -ne ($mode -eq "Saving")) { $stopped = "the $mode mode did not take effect in part $n"; break }
      $watts = @(); $clock = [Diagnostics.Stopwatch]::StartNew(); $tick = 0
      while ($clock.Elapsed.TotalSeconds -lt $settle + $measure) {
        [void]$sha.ComputeHash($data) # the same small task in every part
        $b = Read-Battery
        if ($b.Plugged) { $stopped = "the charger was connected in part $n"; break }
        if ($b.Percent -lt 35) { $stopped = "the battery fell below 35% in part $n"; break }
        if ($clock.Elapsed.TotalSeconds -ge $settle -and $b.Watts -gt 0 -and $b.Watts -lt 500) { $watts += $b.Watts }
        $tick++
        $wait = $tick * $every - $clock.Elapsed.TotalSeconds
        if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
      }
      if ($stopped) { break }
      if ($watts.Count -lt 5) { $stopped = "the battery did not report its power use"; break }
      if (@(Compare-Object @($set | Where-Object $dimmed) @(& $settings | Where-Object $dimmed)).Count) { $notes += "Part ${n}: something else changed a setting during the test." }
      if (Get-Process LogonUI -ErrorAction SilentlyContinue) { $notes += "Part ${n}: the laptop was locked." }
      $r = [pscustomobject]@{ Part = $n; Mode = $mode; Watts = ($watts | Measure-Object -Average).Average; Percent = $b.Percent }
      $results += $r
      Write-Host ("Part {0} of {1}  {2,-9} {3:N1} W  battery {4:N0}%" -f $n, $order.Count, $mode, $r.Watts, $r.Percent)
    }
  } finally {
    [void][TmTest.Awake]::SetThreadExecutionState(2147483648)
    & $switch "Normal"
    Write-Host "`nYour normal settings are back."
  }
  Start-Sleep 6
  $report = & {
    "Travel Mode battery test, $(Get-Date)"
    foreach ($r in $results) { "Part {0}  {1,-9} {2:N2} W  battery {3:N0}%" -f $r.Part, $r.Mode, $r.Watts, $r.Percent }
    $notes
    if ($stopped) { "STOPPED EARLY: $stopped." }
    $a = @($results | Where-Object Mode -eq "Normal" | ForEach-Object Watts)
    $c = @($results | Where-Object Mode -eq "Saving" | ForEach-Object Watts)
    if (-not $stopped -and $a.Count -ge 2 -and $c.Count -ge 2) {
      $var = { param($x) $m = ($x | Measure-Object -Average).Average; ($x | ForEach-Object { ($_ - $m) * ($_ - $m) } | Measure-Object -Sum).Sum / ($x.Count - 1) / $x.Count }
      $ma = ($a | Measure-Object -Average).Average; $mc = ($c | Measure-Object -Average).Average
      $error95 = 2.45 * [math]::Sqrt((& $var $a) + (& $var $c)); $d = $ma - $mc
      "Normal:   {0:N1} W, a full battery lasts about {1:N1} hours" -f $ma, ($b.Full / $ma)
      "Saving:   {0:N1} W, a full battery lasts about {1:N1} hours" -f $mc, ($b.Full / $mc)
      "Difference: {0:N1} W, give or take {1:N1} W ({2:N0}%)" -f $d, $error95, (100 * $d / $ma)
      if ($d -gt $error95) { "RESULT: Power Saving used less power." }
      elseif (-$d -gt $error95) { "RESULT: Power Saving used MORE power." }
      else { "RESULT: no clear difference." }
    }
    if (@(Compare-Object $start @(& $settings)).Count) { "WARNING: some settings differ from the start." } else { "Settings are back to how they were." }
  }
  $report | Out-Host
  $report | Set-Content "$folder\battery-test.txt"
  try { $report | Set-Clipboard } catch { }
  Write-Host "`nFinished. The result is copied. Paste it into the chat with Ctrl+V."
}
