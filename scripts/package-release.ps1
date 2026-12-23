# Produces the release asset set in dist/ (used locally and by release.yml):
#   browser-selector-<ver>-x64.zip, BrowserSelectorRust-Setup-<ver>.exe, SHA256SUMS.txt
# Usage: scripts/package-release.ps1 [-SkipBuild]
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$version = (Select-String -Path "$root\crates\bs-app\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

& "$PSScriptRoot\build-installer.ps1" -SkipBuild:$SkipBuild
$dist = "$root\dist"
$zip = "$dist\browser-selector-$version-x64.zip"
Compress-Archive -Path "$root\target\release\browser-selector.exe", "$root\LICENSE", "$dist\THIRD-PARTY-LICENSES.txt" -DestinationPath $zip -Force

# "<hex>  <file name>", same format as the WPF release (the updater parses it).
$assets = @("browser-selector-$version-x64.zip", "BrowserSelectorRust-Setup-$version.exe")
$lines = $assets | ForEach-Object { "$((Get-FileHash -Algorithm SHA256 -Path "$dist\$_").Hash.ToLower())  $_" }
# LF endings, UTF-8 without BOM
[IO.File]::WriteAllText("$dist\SHA256SUMS.txt", ($lines -join "`n") + "`n")
Get-Content "$dist\SHA256SUMS.txt"
