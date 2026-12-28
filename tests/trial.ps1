& {
  $folder = "$env:USERPROFILE\Downloads\Travel Mode"
  $app = "$folder\travelmode.exe"
  if (-not (Test-Path $app)) { Write-Host "Travel Mode was not found in $folder. Nothing was changed."; return }
  $settings = { & $app --status | Where-Object { $_ -match '^\S.*\s{2,}\S' } }
  $plan = { powercfg /query SCHEME_CURRENT }
  $report = & {
    "Travel Mode trial, $(Get-Date)"
    $s1 = @(& $settings); $p1 = @(& $plan)
    if ($s1.Count -lt 10) { "Could not read the settings, so nothing was changed."; return }
    try {
      ""; "TURNING ON"
      & $app --apply balanced | ForEach-Object { "$_" }
      Start-Sleep 6
      $s2 = @(& $settings)
      ""; "SETTINGS WHILE ON"
      Compare-Object $s1 $s2 | Where-Object SideIndicator -eq "=>" | ForEach-Object { $_.InputObject }
    } finally {
      ""; "TURNING OFF"
      & $app --restore | ForEach-Object { "$_" }
      Start-Sleep 6
    }
    $s3 = @(& $settings); $p3 = @(& $plan)
    $left = @(Compare-Object $s1 $s3) + @(Compare-Object $p1 $p3)
    ""
    if ($left.Count -eq 0) { "RESULT: everything went back to how it was." }
    else { "RESULT: these differ from before:"; $left | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" } }
  }
  $report | Out-Host
  $report | Set-Clipboard
  Write-Host "`nFinished. The result is copied. Paste it into the chat with Ctrl+V."
}
