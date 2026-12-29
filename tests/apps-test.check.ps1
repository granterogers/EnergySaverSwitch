# Runs apps-test.ps1 against the published app with stand-in apps and a simulated battery.
param([string]$Case)
$ErrorActionPreference = "Stop"
$setup = (Get-ChildItem download\*setup.exe).FullName
Start-Process $setup /S -Wait
$dir = "$env:LOCALAPPDATA\Programs\Travel Mode"
@'
if ($args[0] -eq '--status') {
  $w = if (Get-Process Sample-AI -ErrorAction SilentlyContinue) { '-20.1' } else { '-14.1' }
  'Battery charge: 88.0 Wh of 91.0 Wh, 95.0 Wh when new'
  "Power now: $w W (minus means discharging)"
  "External power: $(if ($env:TM_PLUGGED) { 'yes' } else { 'no' }). Energy Saver on: no."
} else { & "$PSScriptRoot\travelmode.exe" @args | ForEach-Object { $_ } } # piped, or it would not wait
'@ | Set-Content "$dir\fake.ps1"

# Sample starts Sample-AI, and again whenever it ends. Voice has a window and an
# argument. Letter is somebody else's document, started from Voice.
$bin = (New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\stand in").FullName
$other = (New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\other").FullName
$form = 'using System; using System.Diagnostics; using System.Threading; using System.Windows.Forms; static class P { [STAThread] static void Main(string[] a) { BODY } }'
$sources = @{
  "$bin\Sample-AI.exe" = 'Thread.Sleep(-1);'
  "$bin\Sample.exe" = 'while (true) { if (Process.GetProcessesByName("Sample-AI").Length == 0) Process.Start(AppDomain.CurrentDomain.BaseDirectory + "Sample-AI.exe"); Thread.Sleep(1000); }'
  "$bin\Voice.exe" = 'if (a.Length != 2 || a[1] != "two words") return; if (Process.GetProcessesByName("Letter").Length == 0) Process.Start(a[0]); Application.Run(new Form { Text = "Voice" });'
  "$other\Letter.exe" = 'Application.Run(new Form { Text = "Letter" });'
}
foreach ($s in $sources.GetEnumerator()) { Add-Type -TypeDefinition $form.Replace("BODY", $s.Value).Replace("static class P", "static class P$([Math]::Abs($s.Key.GetHashCode()))") -ReferencedAssemblies System.Windows.Forms -OutputAssembly $s.Key -OutputType WindowsApplication }
if ($Case -ne "none") {
  if ($Case -eq "detached") { Start-Process "$bin\Sample-AI.exe"; Start-Sleep 1 } # not a child, so it has to come back first
  Start-Process "$bin\Sample.exe"
  Start-Process "$bin\Voice.exe" "`"$other\Letter.exe`" `"two words`""
  Start-Sleep 4
  $letter = (Get-Process Letter).Id; $before = Get-Process Sample, Sample-AI, Voice | ForEach-Object Id
}
if ($Case -eq "plugged") { $env:TM_PLUGGED = "1" }
$script = (Get-Content "$PSScriptRoot\apps-test.ps1" -Raw).Replace('$settle = 60; $measure = 120; $every = 5; $patience = 300', '$settle = 2; $measure = 6; $every = 1; $patience = 3').Replace('$app = "$folder\travelmode.exe"', '$app = "$folder\fake.ps1"')
$ErrorActionPreference = "Continue"
$names = "Sample-AI", "Voice"
$out = Invoke-Expression $script *>&1 | Out-String -Width 200
$out
$saved = "$dir\apps-test.txt"
$report = if (Test-Path $saved) { Get-Content $saved -Raw } else { "" }
$report
function Want($name, $ok) { if (-not $ok) { Get-Process Sample*, Voice, Letter -ErrorAction SilentlyContinue | Format-Table Id, Path | Out-Host; throw "Expected: $name" } }
if ($Case -eq "none") { Want "it says so" ($out -match "None of these is running") }
elseif ($Case -eq "plugged") {
  Want "it says so" ($out -match "Still plugged in")
  Want "nothing was closed" (-not (Compare-Object $before @(Get-Process Sample, Sample-AI, Voice | ForEach-Object Id)))
} else {
  foreach ($w in "20.1 W, then 20.1 W", "without them: 14.1 W", "4.5 hours with them, 6.5 without", "RESULT: closing them saves about 6.0 W", "Apps running again: yes", "Normal settings back: yes", "Working hardest:") { Want $w ($report -match [regex]::Escape($w)) }
  Want "one of each, all new" (@(Get-Process Sample).Count -eq 1 -and @(Get-Process Sample-AI).Count -eq 1 -and @(Get-Process Voice).Count -eq 1 -and -not (Get-Process Sample, Sample-AI, Voice | Where-Object Id -in $before))
  Want "the letter was never closed" ((Get-Process Letter).Id -eq $letter)
}
$state = "$env:LOCALAPPDATA\TravelMode\data\state.json"
if (Test-Path $state) { Want "power saving is off" ((Get-Content $state -Raw | ConvertFrom-Json).active -eq "normal") }
"PASS app test script, $Case"
exit 0
