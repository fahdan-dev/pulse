# Installs the `pulse` PowerShell function and a Desktop shortcut.
# Re-running this script is safe: the profile block is replaced, not duplicated.
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$launcher = Join-Path $PSScriptRoot 'pulse.ps1'
$exe = Join-Path $root 'dist\pulse.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    $exe = Join-Path $root 'target\release\pulse.exe'
}
if (-not (Test-Path -LiteralPath $exe)) {
    throw "pulse.exe not found. Build it first: cargo build --release"
}

# --- PowerShell profile function -------------------------------------------
$profilePath = $PROFILE
$profileDir = Split-Path -Parent $profilePath
if (-not (Test-Path -LiteralPath $profileDir)) {
    New-Item -ItemType Directory -Force -Path $profileDir | Out-Null
}

$existing = if (Test-Path -LiteralPath $profilePath) {
    [System.IO.File]::ReadAllText($profilePath)
} else {
    ''
}

$escapedRoot = $root.Replace("'", "''")
$block = @"
# >>> pulse >>>
function pulse {
    `$pulseRoot = '$escapedRoot'
    `$pulseExe = Join-Path `$pulseRoot 'dist\pulse.exe'
    if (-not (Test-Path -LiteralPath `$pulseExe)) {
        `$pulseExe = Join-Path `$pulseRoot 'target\release\pulse.exe'
    }
    if (-not (Test-Path -LiteralPath `$pulseExe)) {
        Write-Error "pulse.exe not found under `$pulseRoot. Run: cargo build --release"
        return
    }
    & `$pulseExe @args
}
# <<< pulse <<<
"@

$pattern = '(?s)# >>> pulse >>>.*?# <<< pulse <<<'
$cleaned = [System.Text.RegularExpressions.Regex]::Replace($existing, $pattern, '').TrimEnd()
$updated = if ($cleaned.Length -gt 0) { $cleaned + "`r`n`r`n" + $block } else { $block }
[System.IO.File]::WriteAllText($profilePath, $updated, [System.Text.UTF8Encoding]::new($false))
Write-Host "Installed 'pulse' function in $profilePath"

# --- Desktop shortcut -------------------------------------------------------
$desktop = [Environment]::GetFolderPath('Desktop')
$shortcutPath = Join-Path $desktop 'Pulse.lnk'
$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'

$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $powershell
$shortcut.Arguments = "-NoLogo -NoExit -ExecutionPolicy Bypass -File `"$launcher`""
$shortcut.WorkingDirectory = $root
$shortcut.IconLocation = "$exe,0"
$shortcut.Description = 'Launch Pulse system monitor'
$shortcut.WindowStyle = 1
$shortcut.Save()
Write-Host "Created Desktop shortcut: $shortcutPath"

Write-Host ''
Write-Host 'Try it:'
Write-Host '  pulse            # from any PowerShell window'
Write-Host '  pulse --demo     # synthetic preview'
Write-Host '  pulse --once     # one-shot text report'
