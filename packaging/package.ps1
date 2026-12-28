# Builds the installer and the portable zip into dist.
param([string]$Bin = "target/x86_64-pc-windows-msvc/release")
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\.."
$bin = Resolve-Path $Bin
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([\d.]+)"').Groups[1].Value
$dist = New-Item -ItemType Directory -Force "$root\dist"
$nsis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $nsis) { $nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
& $nsis /V2 "/DVERSION=$version" "/DBIN=$bin" "/DOUT=$dist\TravelMode-$version-setup.exe" "$PSScriptRoot\installer.nsi"
if ($LASTEXITCODE) { throw "makensis failed" }
$p = New-Item -ItemType Directory -Force "$root\target\portable\Travel Mode"
Copy-Item "$bin\travelmode.exe", "$bin\travelmode-settings.exe", "$root\docs\recovery.md", "$PSScriptRoot\THIRD-PARTY-NOTICES.txt" $p
Set-Content "$p\portable.txt" "Keeps settings in the data folder beside this file. Delete it to use your Windows profile instead."
Compress-Archive $p "$dist\TravelMode-$version-portable.zip" -Force
Get-ChildItem $dist | ForEach-Object { "{0}  {1:N2} MB  {2}" -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_).Hash }
