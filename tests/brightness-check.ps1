& {
  $app = "$env:LOCALAPPDATA\Programs\Travel Mode\travelmode.exe"
  $look = {
    param($label)
    $s = @(& $app --status | ForEach-Object { "$_" })
    $level = "$($s -match '^Brightness')" -replace '^Brightness\s+', ''
    $power = "$($s -match '^External power')"
    "{0}  {1,-8} brightness {2}  {3}" -f (Get-Date -Format "HH:mm:ss"), $label, $level, $power
  }
  $all = & {
    & $look "before"
    try {
      & $app --on | ForEach-Object { "$_" }
      foreach ($i in 1..8) { & $look "on"; Start-Sleep 1 }
    } finally {
      & $app --restore | ForEach-Object { "$_" }
    }
    foreach ($i in 1..15) { & $look "off"; Start-Sleep 1 }
    $state = Get-Content "$env:LOCALAPPDATA\TravelMode\data\state.json" -Raw | ConvertFrom-Json
    "Last switch:"; $state.last_report | ConvertTo-Json -Depth 6 -Compress
    "Still to restore: $(@($state.journal).Count)"
  }
  $all | Out-Host
  $all | Set-Clipboard
  Write-Host "`nFinished. The result is copied. Paste it into the chat with Ctrl+V."
}
