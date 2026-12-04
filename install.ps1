# pulse installer for Windows
#
# Interactive (winutil-style):
#   irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1 | iex
#
# Non-interactive:
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1))) -Action install -Quiet
#
# Installs per-user into %LOCALAPPDATA%\pulse. No administrator rights required.

param(
    [ValidateSet('menu', 'install', 'update', 'uninstall', 'launch', 'status', 'shortcut')]
    [string]$Action = 'menu',
    [switch]$Quiet,
    [switch]$Force,
    [switch]$DesktopShortcut
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
} catch {
    # Older .NET stacks may not expose Tls12; downloads will still be attempted.
}

$script:Repo = 'fahdan-dev/pulse'
$script:InstallDir = Join-Path $env:LOCALAPPDATA 'pulse'
$script:ExePath = Join-Path $script:InstallDir 'pulse.exe'
$script:VersionFile = Join-Path $script:InstallDir 'version.txt'
$script:StartMenuShortcutPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'Pulse.lnk'
$script:DesktopShortcutPath = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Pulse.lnk'
$script:Latest = $null
$script:LatestError = $null
$script:OriginalBackground = $null
$script:OriginalForeground = $null
$script:OriginalTitle = $null

$script:MenuItems = @(
    [pscustomobject]@{ Key = '1'; Label = 'Install / Update';  Action = 'install';  Desc = 'Download the latest release and add to PATH' }
    [pscustomobject]@{ Key = '2'; Label = 'Launch pulse';      Action = 'launch';   Desc = 'Open the dashboard in a new terminal window' }
    [pscustomobject]@{ Key = '3'; Label = 'Desktop shortcut';  Action = 'shortcut'; Desc = 'Place a Pulse shortcut on your Desktop' }
    [pscustomobject]@{ Key = '4'; Label = 'Status';            Action = 'status';   Desc = 'Show installed version, paths, and update state' }
    [pscustomobject]@{ Key = '5'; Label = 'Uninstall';         Action = 'uninstall'; Desc = 'Remove the binary, shortcuts, and PATH entry' }
    [pscustomobject]@{ Key = '0'; Label = 'Exit';              Action = 'exit';     Desc = 'Close the installer' }
)

# ---------------------------------------------------------------------------
# Theme and presentation
# ---------------------------------------------------------------------------

function Set-InstallerTheme {
    try {
        $script:OriginalBackground = $Host.UI.RawUI.BackgroundColor
        $script:OriginalForeground = $Host.UI.RawUI.ForegroundColor
        $script:OriginalTitle = $Host.UI.RawUI.WindowTitle
        $Host.UI.RawUI.BackgroundColor = 'Black'
        $Host.UI.RawUI.ForegroundColor = 'Gray'
        $Host.UI.RawUI.WindowTitle = 'pulse installer'
    } catch {
        # Non-interactive hosts may not expose RawUI properties.
    }
    try { Clear-Host } catch { }
}

function Restore-InstallerTheme {
    try {
        if ($null -ne $script:OriginalBackground) {
            $Host.UI.RawUI.BackgroundColor = $script:OriginalBackground
        }
        if ($null -ne $script:OriginalForeground) {
            $Host.UI.RawUI.ForegroundColor = $script:OriginalForeground
        }
        if ($null -ne $script:OriginalTitle) {
            $Host.UI.RawUI.WindowTitle = $script:OriginalTitle
        }
    } catch { }
    try { Clear-Host } catch { }
}

function Write-Banner {
    Write-Host ''
    Write-Host '   ____  _   _ _     ____  _____' -ForegroundColor Cyan
    Write-Host '  |  _ \| | | | |   / ___|| ____|' -ForegroundColor Cyan
    Write-Host '  | |_) | | | | |   \___ \|  _|' -ForegroundColor Cyan
    Write-Host '  |  __/| |_| | |___ ___) | |___' -ForegroundColor Cyan
    Write-Host '  |_|    \___/|_____|____/|_____|' -ForegroundColor Cyan
    Write-Host ''
    Write-Host '  terminal system monitor  |  native Windows APIs  |  ~6 MB of RAM' -ForegroundColor DarkGray
    Write-Host ('  ' + ('=' * 76)) -ForegroundColor DarkGray
}

function Get-InstalledVersion {
    if (Test-Path -LiteralPath $script:VersionFile) {
        $value = (Get-Content -LiteralPath $script:VersionFile -Raw).Trim()
        if ($value) { return $value }
    }
    if (Test-Path -LiteralPath $script:ExePath) { return 'unknown' }
    return $null
}

function Write-StatusLine {
    $installed = Get-InstalledVersion
    if ($installed) {
        Write-Host ('  Installed   {0,-9} {1}' -f $installed, $script:ExePath) -ForegroundColor Green
    } else {
        Write-Host '  Installed   not installed' -ForegroundColor Yellow
    }

    if ($script:Latest -and $script:Latest.Version) {
        if ($installed -and $installed -eq $script:Latest.Version) {
            Write-Host ('  Latest      {0,-9} up to date' -f $script:Latest.Version) -ForegroundColor Green
        } elseif ($installed) {
            Write-Host ('  Latest      {0,-9} update available' -f $script:Latest.Version) -ForegroundColor Yellow
        } else {
            Write-Host ('  Latest      {0,-9} ready to install' -f $script:Latest.Version) -ForegroundColor Cyan
        }
    } else {
        Write-Host '  Latest      unavailable (check your connection)' -ForegroundColor DarkGray
    }
}

function Show-Menu {
    param([int]$Selected = 0)

    try { Clear-Host } catch { }
    Write-Banner
    Write-StatusLine
    Write-Host ''

    $border = '  +' + ('-' * 74) + '+'
    Write-Host $border -ForegroundColor DarkGray
    for ($i = 0; $i -lt $script:MenuItems.Count; $i++) {
        $item = $script:MenuItems[$i]
        $marker = if ($i -eq $Selected) { '>' } else { ' ' }
        $inner = (' {0} {1}  {2,-18} {3}' -f $marker, $item.Key, $item.Label, $item.Desc)
        if ($inner.Length -lt 74) { $inner = $inner.PadRight(74) }
        Write-Host '  |' -ForegroundColor DarkGray -NoNewline
        if ($i -eq $Selected) {
            Write-Host $inner -ForegroundColor Black -BackgroundColor Cyan -NoNewline
        } elseif ($item.Action -eq 'exit') {
            Write-Host $inner -ForegroundColor DarkGray -NoNewline
        } else {
            Write-Host $inner -ForegroundColor Gray -NoNewline
        }
        Write-Host '|' -ForegroundColor DarkGray
    }
    Write-Host $border -ForegroundColor DarkGray
    Write-Host ''
    Write-Host '  [Up/Down] Navigate    [Enter] Select    [1-5] Quick select    [Q] Quit' -ForegroundColor DarkGray
    Write-Host ''
}

function Pause-Menu {
    Write-Host ''
    Write-Host '  Press any key to return to the menu...' -ForegroundColor DarkGray
    try {
        [void][Console]::ReadKey($true)
    } catch {
        [void](Read-Host)
    }
}

function Confirm-Action {
    param([string]$Question)
    Write-Host ''
    Write-Host ("  {0} [y/N] " -f $Question) -ForegroundColor Yellow -NoNewline
    try {
        $key = [Console]::ReadKey($true)
    } catch {
        $answer = Read-Host
        return ($answer -match '^(y|yes)$')
    }
    Write-Host ''
    return ($key.KeyChar -eq 'y' -or $key.KeyChar -eq 'Y')
}

# ---------------------------------------------------------------------------
# GitHub release + download helpers
# ---------------------------------------------------------------------------

function Get-LatestRelease {
    param([switch]$Refresh)

    if ($script:Latest -and -not $Refresh) { return $script:Latest }

    $headers = @{
        'User-Agent' = 'pulse-installer'
        'Accept'     = 'application/vnd.github+json'
    }

    try {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$($script:Repo)/releases/latest" -Headers $headers -TimeoutSec 10
        $exeAsset = $release.assets | Where-Object { $_.name -eq 'pulse.exe' } | Select-Object -First 1
        $shaAsset = $release.assets | Where-Object { $_.name -eq 'pulse.exe.sha256' } | Select-Object -First 1

        $script:Latest = [pscustomobject]@{
            Version = $release.tag_name
            ExeUrl  = if ($exeAsset) { $exeAsset.browser_download_url } else { "https://github.com/$($script:Repo)/releases/latest/download/pulse.exe" }
            ShaUrl  = if ($shaAsset) { $shaAsset.browser_download_url } else { "https://github.com/$($script:Repo)/releases/latest/download/pulse.exe.sha256" }
        }
        $script:LatestError = $null
    } catch {
        $script:LatestError = $_.Exception.Message
        $script:Latest = [pscustomobject]@{
            Version = $null
            ExeUrl  = "https://github.com/$($script:Repo)/releases/latest/download/pulse.exe"
            ShaUrl  = "https://github.com/$($script:Repo)/releases/latest/download/pulse.exe.sha256"
        }
    }

    return $script:Latest
}

# ---------------------------------------------------------------------------
# PATH and shortcut helpers
# ---------------------------------------------------------------------------

function Get-UserPathEntries {
    $raw = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $raw) { return @() }
    return @($raw -split ';' | Where-Object { $_.Trim() -ne '' })
}

function Test-InUserPath {
    param([string]$Directory)
    $needle = $Directory.TrimEnd('\')
    foreach ($entry in Get-UserPathEntries) {
        if ($entry.TrimEnd('\') -ieq $needle) { return $true }
    }
    return $false
}

function Add-ToUserPath {
    param([string]$Directory)
    if (Test-InUserPath $Directory) { return $false }

    $entries = @(Get-UserPathEntries) + $Directory
    [Environment]::SetEnvironmentVariable('Path', ($entries -join ';'), 'User')

    $current = @($env:Path -split ';' | Where-Object { $_ -ne '' })
    if (-not ($current | Where-Object { $_.TrimEnd('\') -ieq $Directory.TrimEnd('\') })) {
        $env:Path = ($current + $Directory) -join ';'
    }
    return $true
}

function Remove-FromUserPath {
    param([string]$Directory)
    $needle = $Directory.TrimEnd('\')
    $entries = @(Get-UserPathEntries | Where-Object { $_.TrimEnd('\') -ine $needle })
    [Environment]::SetEnvironmentVariable('Path', ($entries -join ';'), 'User')
    $env:Path = (@($env:Path -split ';' | Where-Object { $_ -ne '' -and $_.TrimEnd('\') -ine $needle })) -join ';'
}

function New-PulseShortcut {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $script:ExePath)) {
        throw 'pulse.exe is not installed yet.'
    }

    $parent = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }

    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)

    $wt = Get-Command wt.exe -ErrorAction SilentlyContinue
    if ($wt) {
        $shortcut.TargetPath = $wt.Source
        $shortcut.Arguments = '"{0}"' -f $script:ExePath
    } else {
        $shortcut.TargetPath = $script:ExePath
        $shortcut.Arguments = ''
    }

    $shortcut.WorkingDirectory = $script:InstallDir
    $shortcut.IconLocation = '{0},0' -f $script:ExePath
    $shortcut.Description = 'Pulse terminal system monitor'
    $shortcut.WindowStyle = 1
    $shortcut.Save()
}

# ---------------------------------------------------------------------------
# Actions
# ---------------------------------------------------------------------------

function Install-Pulse {
    param([switch]$QuietMode)

    $release = Get-LatestRelease -Refresh
    $versionLabel = if ($release.Version) { $release.Version } else { 'latest' }

    if (-not $QuietMode) {
        Write-Host ''
        Write-Host ("  Installing pulse {0}..." -f $versionLabel) -ForegroundColor Cyan
    }

    New-Item -ItemType Directory -Force -Path $script:InstallDir | Out-Null
    $tempExe = Join-Path $env:TEMP ('pulse-' + [guid]::NewGuid().ToString('N') + '.exe')

    try {
        Invoke-WebRequest -Uri $release.ExeUrl -OutFile $tempExe -UseBasicParsing -TimeoutSec 120

        $shaText = $null
        try {
            $shaResp = Invoke-RestMethod -Uri $release.ShaUrl -Headers @{ 'User-Agent' = 'pulse-installer' } -TimeoutSec 15
            if ($shaResp -is [byte[]]) {
                $shaText = [System.Text.Encoding]::UTF8.GetString($shaResp)
            } else {
                $shaText = [string]$shaResp
            }
        } catch {
            # The checksum asset is optional; older releases may not have it.
        }

        $verified = $false
        if ($shaText) {
            $expected = ($shaText.TrimStart([char]0xFEFF) -split '\s+')[0].Trim().ToLowerInvariant()
            if ($expected -match '^[0-9a-f]{64}$') {
                $actual = (Get-FileHash -LiteralPath $tempExe -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($actual -ne $expected) {
                    throw "SHA-256 mismatch. Expected $expected but downloaded $actual."
                }
                $verified = $true
                if (-not $QuietMode) {
                    Write-Host '  SHA-256 verified' -ForegroundColor Green
                }
            }
        }
        if (-not $verified -and -not $QuietMode) {
            Write-Host '  Warning: checksum unavailable; install continues without verification' -ForegroundColor Yellow
        }

        # Stop only a running copy that lives in the install directory.
        Get-Process -Name pulse -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -and $_.Path -ieq $script:ExePath } |
            Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 200

        Move-Item -LiteralPath $tempExe -Destination $script:ExePath -Force

        $storedVersion = if ($release.Version) { $release.Version } else { 'unknown' }
        Set-Content -LiteralPath $script:VersionFile -Value $storedVersion -Encoding ASCII

        $pathAdded = Add-ToUserPath $script:InstallDir
        New-PulseShortcut -Path $script:StartMenuShortcutPath
        if ($DesktopShortcut) {
            New-PulseShortcut -Path $script:DesktopShortcutPath
        }

        if (-not $QuietMode) {
            $size = [math]::Round((Get-Item -LiteralPath $script:ExePath).Length / 1MB, 2)
            Write-Host ("  Installed  {0}  ({1} MiB)" -f $script:ExePath, $size) -ForegroundColor Green
            if ($pathAdded) {
                Write-Host '  Added to your user PATH (new terminals can run: pulse)' -ForegroundColor Green
            } else {
                Write-Host '  Already present in your user PATH' -ForegroundColor DarkGray
            }
            Write-Host '  Created Start Menu shortcut: Pulse' -ForegroundColor DarkGray
            if ($DesktopShortcut) {
                Write-Host '  Created Desktop shortcut: Pulse' -ForegroundColor DarkGray
            }
            Write-Host ''
            Write-Host '  Run now or in any terminal:  pulse' -ForegroundColor Cyan
            Write-Host '  Try synthetic preview mode:  pulse --demo' -ForegroundColor Cyan
        }
    } finally {
        if (Test-Path -LiteralPath $tempExe) {
            Remove-Item -LiteralPath $tempExe -Force -ErrorAction SilentlyContinue
        }
    }
}

function Launch-Pulse {
    if (-not (Test-Path -LiteralPath $script:ExePath)) {
        Write-Host ''
        Write-Host '  pulse is not installed yet. Choose Install / Update first.' -ForegroundColor Yellow
        return
    }

    $wt = Get-Command wt.exe -ErrorAction SilentlyContinue
    if ($wt) {
        Start-Process -FilePath $wt.Source -ArgumentList ('"{0}"' -f $script:ExePath) | Out-Null
    } else {
        Start-Process -FilePath $script:ExePath | Out-Null
    }

    Write-Host ''
    Write-Host '  Launched pulse in a new window.' -ForegroundColor Green
}

function Show-Details {
    $installed = Get-InstalledVersion
    $latest = Get-LatestRelease -Refresh

    Write-Host ''
    Write-Host '  Installation status' -ForegroundColor Cyan
    Write-Host ('  ' + ('-' * 72)) -ForegroundColor DarkGray
    Write-Host ('  Binary       {0}' -f $(if (Test-Path -LiteralPath $script:ExePath) { $script:ExePath } else { '(not installed)' }))
    Write-Host ('  Version      {0}' -f $(if ($installed) { $installed } else { 'not installed' }))
    Write-Host ('  Latest       {0}' -f $(if ($latest.Version) { $latest.Version } else { 'unavailable' }))
    Write-Host ('  PATH         {0}' -f $(if (Test-InUserPath $script:InstallDir) { 'configured' } else { 'not configured' }))
    Write-Host ('  Start Menu   {0}' -f $(if (Test-Path -LiteralPath $script:StartMenuShortcutPath) { 'installed' } else { 'missing' }))
    Write-Host ('  Desktop      {0}' -f $(if (Test-Path -LiteralPath $script:DesktopShortcutPath) { 'installed' } else { 'not created' }))
    Write-Host ('  Config       {0}' -f (Join-Path $env:APPDATA 'pulse\config.toml'))
    Write-Host ('  Repository   https://github.com/{0}' -f $script:Repo)

    if ($script:LatestError) {
        Write-Host ''
        Write-Host ('  Note: {0}' -f $script:LatestError) -ForegroundColor DarkGray
    }
}

function Uninstall-Pulse {
    param([switch]$ForceRemove)

    $installed = Get-InstalledVersion
    $hasFiles = (Test-Path -LiteralPath $script:ExePath) -or
        (Test-Path -LiteralPath $script:StartMenuShortcutPath) -or
        (Test-Path -LiteralPath $script:DesktopShortcutPath) -or
        (Test-InUserPath $script:InstallDir)

    if (-not $installed -and -not $hasFiles) {
        Write-Host ''
        Write-Host '  pulse is not installed.' -ForegroundColor Yellow
        return
    }

    if (-not $ForceRemove) {
        if (-not (Confirm-Action 'Remove pulse, its shortcuts, and its PATH entry?')) {
            Write-Host '  Cancelled.' -ForegroundColor DarkGray
            return
        }
    }

    Get-Process -Name pulse -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path -ieq $script:ExePath } |
        Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 200

    foreach ($file in @($script:ExePath, $script:VersionFile)) {
        if (Test-Path -LiteralPath $file) {
            Remove-Item -LiteralPath $file -Force -ErrorAction SilentlyContinue
        }
    }
    if (Test-Path -LiteralPath $script:InstallDir) {
        Remove-Item -LiteralPath $script:InstallDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    foreach ($shortcut in @($script:StartMenuShortcutPath, $script:DesktopShortcutPath)) {
        if (Test-Path -LiteralPath $shortcut) {
            Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
        }
    }
    Remove-FromUserPath $script:InstallDir

    Write-Host ''
    Write-Host '  pulse was uninstalled.' -ForegroundColor Green
}

function Invoke-MenuAction {
    param([string]$Name)

    switch ($Name) {
        'install' {
            $installed = Get-InstalledVersion
            $latest = Get-LatestRelease -Refresh
            if ($installed -and $latest.Version -and $installed -eq $latest.Version) {
                Write-Host ''
                Write-Host ("  pulse {0} is already installed." -f $installed) -ForegroundColor Green
                if (-not (Confirm-Action 'Reinstall anyway?')) { return $true }
            }
            Install-Pulse
        }
        'launch' {
            Launch-Pulse
        }
        'shortcut' {
            if (-not (Test-Path -LiteralPath $script:ExePath)) {
                Write-Host ''
                Write-Host '  Install pulse first, then create the shortcut.' -ForegroundColor Yellow
                return $true
            }
            New-PulseShortcut -Path $script:DesktopShortcutPath
            Write-Host ''
            Write-Host ('  Desktop shortcut created: {0}' -f $script:DesktopShortcutPath) -ForegroundColor Green
        }
        'status' {
            Show-Details
        }
        'uninstall' {
            Uninstall-Pulse
        }
        'exit' {
            return $false
        }
    }

    return $true
}

function Invoke-Menu {
    Set-InstallerTheme
    $selected = 0
    $running = $true

    try {
        [void](Get-LatestRelease)

        while ($running) {
            Show-Menu -Selected $selected

            $key = $null
            try {
                $key = [Console]::ReadKey($true)
            } catch {
                $answer = Read-Host '  Select an option'
                $key = [pscustomobject]@{
                    Key     = [ConsoleKey]::NoName
                    KeyChar = if ($answer) { $answer[0] } else { [char]0 }
                }
            }

            switch ($key.Key) {
                'UpArrow' {
                    $selected = ($selected + $script:MenuItems.Count - 1) % $script:MenuItems.Count
                }
                'DownArrow' {
                    $selected = ($selected + 1) % $script:MenuItems.Count
                }
                'Enter' {
                    try {
                        $running = Invoke-MenuAction -Name $script:MenuItems[$selected].Action
                    } catch {
                        Write-Host ''
                        Write-Host ('  error: {0}' -f $_.Exception.Message) -ForegroundColor Red
                        $running = $true
                    }
                    if ($running) { Pause-Menu }
                }
                default {
                    $char = [string]$key.KeyChar
                    if ($char -eq 'q' -or $char -eq 'Q' -or $key.Key -eq 'Escape') {
                        $running = $false
                        break
                    }
                    if ($char -eq 'k' -or $char -eq 'K') {
                        $selected = ($selected + $script:MenuItems.Count - 1) % $script:MenuItems.Count
                        break
                    }
                    if ($char -eq 'j' -or $char -eq 'J') {
                        $selected = ($selected + 1) % $script:MenuItems.Count
                        break
                    }
                    $match = $script:MenuItems | Where-Object { $_.Key -eq $char } | Select-Object -First 1
                    if ($match) {
                        $selected = [array]::IndexOf($script:MenuItems, $match)
                        try {
                            $running = Invoke-MenuAction -Name $match.Action
                        } catch {
                            Write-Host ''
                            Write-Host ('  error: {0}' -f $_.Exception.Message) -ForegroundColor Red
                            $running = $true
                        }
                        if ($running) { Pause-Menu }
                    }
                }
            }
        }
    } finally {
        Restore-InstallerTheme
    }
}

# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------

try {
    switch ($Action) {
        'menu' {
            Invoke-Menu
        }
        'install' {
            Install-Pulse -QuietMode:$Quiet
        }
        'update' {
            Install-Pulse -QuietMode:$Quiet
        }
        'uninstall' {
            Uninstall-Pulse -ForceRemove:($Force -or $Quiet)
        }
        'launch' {
            Launch-Pulse
        }
        'status' {
            Show-Details
        }
        'shortcut' {
            New-PulseShortcut -Path $script:DesktopShortcutPath
            Write-Host ('  Desktop shortcut created: {0}' -f $script:DesktopShortcutPath) -ForegroundColor Green
        }
    }
} catch {
    Write-Host ''
    Write-Host ('  error: {0}' -f $_.Exception.Message) -ForegroundColor Red
    if ($Action -ne 'menu') { exit 1 }
    Pause-Menu
}
