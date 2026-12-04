# Builds the release exe and the Inno Setup installer into dist/.
# Usage: scripts/build-installer.ps1 [-SkipBuild]
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

$version = (Select-String -Path "$root\crates\bs-app\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$numeric = ($version -replace '-.*$', '') + '.0'

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'ISCC.exe not found. Install: winget install --id JRSoftware.InnoSetup -e' }

if (-not $SkipBuild) {
    Push-Location $root
    try { cargo build --release -p bs-app; if ($LASTEXITCODE) { throw 'cargo build failed' } } finally { Pop-Location }
}
New-Item -ItemType Directory -Force "$root\dist" | Out-Null
& $iscc "/DMyAppVersion=$version" "/DMyAppNumericVersion=$numeric" "$root\installer\BrowserSelectorRust.iss"
if ($LASTEXITCODE) { throw 'ISCC failed' }
Write-Host "Installer: $root\dist\BrowserSelectorRust-Setup-$version.exe"
