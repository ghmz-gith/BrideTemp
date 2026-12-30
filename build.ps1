# Recompile BrideTemp.exe (Rust). Fermer BrideTemp avant de lancer ce script.
$ErrorActionPreference = 'Stop'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path ([IO.Path]::GetTempPath()) 'BrideTemp-target' }
Push-Location $PSScriptRoot
try {
    cargo build --release --quiet
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    Copy-Item "$env:CARGO_TARGET_DIR\release\BrideTemp.exe" "$PSScriptRoot\BrideTemp.exe" -Force
} finally { Pop-Location }
