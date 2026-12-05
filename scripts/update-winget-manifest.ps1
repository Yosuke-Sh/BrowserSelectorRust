# Fills packaging/winget/ for a release from dist/SHA256SUMS.txt and writes the result to
# dist/winget/<version>/. Submit that folder to microsoft/winget-pkgs yourself.
# Usage: scripts/update-winget-manifest.ps1 -Version 0.9.1
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$name = "BrowserSelectorRust-Setup-$Version.exe"
$line = Get-Content "$root\dist\SHA256SUMS.txt" | Where-Object { $_ -match "  $([regex]::Escape($name))$" } | Select-Object -First 1
if (-not $line) { throw "$name not found in dist/SHA256SUMS.txt" }
$sha = ($line -split '\s+')[0].ToUpper()
$out = "$root\dist\winget\$Version"
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($f in Get-ChildItem "$root\packaging\winget\*.yaml") {
    (Get-Content $f.FullName -Raw).Replace('__VERSION__', $Version).Replace('__SHA256__', $sha).Replace('__DATE__', (Get-Date -Format 'yyyy-MM-dd')) |
        Set-Content -Path "$out\$($f.Name)" -Encoding utf8NoBOM -NoNewline
}
Write-Host "Wrote $out (validate: winget validate --manifest $out)"
