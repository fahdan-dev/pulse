# Pulse launcher for Windows PowerShell.
# Usage: .\scripts\pulse.ps1 [--demo] [--once] [--benchmark N] ...
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$candidates = @(
    (Join-Path $root 'dist\pulse.exe'),
    (Join-Path $root 'target\release\pulse.exe')
)
$exe = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1

if (-not $exe) {
    Write-Error "pulse.exe not found. Build it first: cargo build --release"
    exit 1
}

& $exe @args
exit $LASTEXITCODE
