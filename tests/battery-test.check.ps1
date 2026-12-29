# Runs battery-test.ps1 or check.ps1 against the installed app with a simulated battery.
param([string]$Case)
$ErrorActionPreference = "Stop"
$global:Case = $Case; $global:reads = 0
$setup = (Get-ChildItem got\dist\*setup.exe).FullName
Start-Process $setup /S -Wait
$global:state = "$env:LOCALAPPDATA\TravelMode\data\state.json"
function global:Mode { try { (Get-Content $state -Raw -ErrorAction Stop | ConvertFrom-Json).active } catch { "normal" } }
function global:Get-CimInstance {
  param($Namespace, $ClassName, $ErrorAction)
  if ($Case -eq "fallback") { throw "denied" }
  if ($ClassName -eq "BatteryFullChargedCapacity") { return [pscustomobject]@{ FullChargedCapacity = [uint32]90991 } }
  $global:reads++
  $w = 20000 + (Get-Random -Maximum 1500); if ((Mode) -ne "normal") { $w -= 6000 }
  $left = if ($Case -eq "low") { 50000 } else { 90000 }
  $on = $Case -eq "plugged" -or ($Case -eq "charger-midway" -and $reads -gt 14)
  [pscustomobject]@{ PowerOnline = $on; DischargeRate = [uint32]$w; RemainingCapacity = [uint32]$left }
}
$script = (Get-Content "$PSScriptRoot\battery-test.ps1" -Raw).Replace('$settle = 120; $measure = 300; $every = 5', '$settle = 2; $measure = 8; $every = 1')
if ($Case -like "check*") {
  $script = (Get-Content "$PSScriptRoot\check.ps1" -Raw).Replace('$settle = 40; $measure = 80; $every = 5; $patience = 300', '$settle = 2; $measure = 6; $every = 1; $patience = 3')
}
if ($Case -in "fallback", "check") {
  # The app's own reading, as a laptop on battery would print it
  $dir = "$env:LOCALAPPDATA\Programs\Travel Mode"
  @'
& "$PSScriptRoot\travelmode.exe" @args | Where-Object { $_ -notmatch '^(Battery|Power now|External power)' }
if ($args[0] -eq '--status') {
  $w = if ((Mode) -ne 'normal') { '-14.1' } else { '-20.1' }
  'Battery level: 97%'
  'Battery charge: 88.0 Wh of 91.0 Wh, 95.0 Wh when new'
  "Power now: $w W (minus means discharging)"
  'External power: no. Energy Saver on: no.'
}
'@ | Set-Content "$dir\fake.ps1"
  $script = $script.Replace('$app = "$folder\travelmode.exe"', '$app = "$folder\fake.ps1"')
}
$ErrorActionPreference = "Continue"
$out = Invoke-Expression $script *>&1 | Out-String -Width 200
$out
# The report goes straight to the screen, so read the copy the script saves.
$saved = "$env:LOCALAPPDATA\Programs\Travel Mode\battery-test.txt"
if (Test-Path $saved) { $out += Get-Content $saved -Raw }
if ($Case -like "check*") {
  $out = Get-Content "$env:LOCALAPPDATA\Programs\Travel Mode\check.txt" -Raw; $out
  foreach ($want in "Switched on: yes", "Turn display off after: ", "Everything back as it was: yes", $(if ($Case -eq "check") { "Power use: 20.1 W normally, 14.1 W saving" } else { "Power use: not measured" })) {
    if ($out -notmatch [regex]::Escape($want)) { throw "Expected: $want" }
  }
}
$want = switch ($Case) {
  "plugged" { "Unplug the charger" }
  "low" { "Charge it to at least 75%" }
  "charger-midway" { "STOPPED EARLY: the charger was connected" }
  { $_ -like "check*" } { "Travel Mode check" }
  default { "RESULT: Power Saving used less power" }
}
if ($out -notmatch [regex]::Escape($want)) { throw "Expected: $want" }
if ($Case -in "wmi", "fallback", "charger-midway" -and $out -notmatch "Settings are back to how they were") { throw "Settings were not restored" }
if ((Mode) -ne "normal") { throw "Power Saving was left on" }
"PASS battery script, $Case"
