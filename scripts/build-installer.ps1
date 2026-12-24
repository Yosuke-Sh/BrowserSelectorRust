# Builds the release exe, the third-party licence file and the Inno Setup installer into dist/.
# Needs cargo-about: cargo install cargo-about --locked --version 0.9.3 --features cli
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

# cargo-about only warns (even with --fail) when it has to leave a licence text out, so look for that.
$ErrorActionPreference = 'Continue'
$about = cargo about generate --locked --fail -m "$root\crates\bs-app\Cargo.toml" -c "$root\about.toml" `
    -o "$root\dist\THIRD-PARTY-LICENSES.txt" "$root\about.hbs" 2>&1 | ForEach-Object { "$_" }
$aboutExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
$about | Write-Host
if ($aboutExit -or ($about -match 'has no license file')) { throw 'cargo about failed: see the messages above' }

& $iscc "/DMyAppVersion=$version" "/DMyAppNumericVersion=$numeric" "$root\installer\BrowserSelectorRust.iss"
if ($LASTEXITCODE) { throw 'ISCC failed' }
Write-Host "Installer: $root\dist\BrowserSelectorRust-Setup-$version.exe"
