# nvm-rust PowerShell installer — downloads a pre-built binary from GitHub Releases.
# No Rust toolchain required.
#
# Usage: irm https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex
#
# To build from source instead (requires Rust): build.bat

param(
    [string]$Version = "",
    [switch]$Uninstall,
    [switch]$Self
)

$ErrorActionPreference = "Stop"

$RepoOwner = "mose-x"
$RepoName = "nvm-rust"
$BinaryName = "nvm"
# Respect NVM_DIR if set (consistent with nvm.sh, nvm.fish, nvm.psm1)
$NvmBaseDir = if ($env:NVM_DIR) { $env:NVM_DIR } else { Join-Path $env:USERPROFILE ".nvm.rust" }
$InstallDir = Join-Path $NvmBaseDir "bin"

# GitHub mirror for China users
$GithubPrefix = ""
if ($env:GITHUB_MIRROR) {
    if ($env:GITHUB_MIRROR -eq "ghproxy" -or $env:GITHUB_MIRROR -eq "gh-proxy") {
        $GithubPrefix = "https://ghproxy.com/"
    } else {
        $GithubPrefix = $env:GITHUB_MIRROR
    }
}

$GithubApi = "https://api.github.com/repos/$RepoOwner/$RepoName"
$GithubDownload = "https://github.com/$RepoOwner/$RepoName/releases/download"

if ($GithubPrefix) {
    $GithubDownload = "$GithubPrefix$GithubDownload"
}

function Write-Info($msg) {
    Write-Host "[INFO] " -ForegroundColor Cyan -NoNewline
    Write-Host $msg
}

function Write-Success($msg) {
    Write-Host "[OK] " -ForegroundColor Green -NoNewline
    Write-Host $msg
}

function Write-Warn($msg) {
    Write-Host "[WARN] " -ForegroundColor Yellow -NoNewline
    Write-Host $msg
}

function Write-Err {
    param([string]$msg)
    Write-Host "[ERROR] " -ForegroundColor Red -NoNewline
    Write-Host $msg
}

function Get-OS {
    return "windows"
}

function Get-Arch {
    $arch = $env:PROCESSOR_ARCHITECTURE
    switch ($arch) {
        "AMD64"   { return "x64" }
        "x64"     { return "x64" }
        "ARM64"   { return "arm64" }
        default   {
            Write-Err "Unsupported architecture: $arch"
            exit 1
        }
    }
}

function Get-LatestVersion {
    $apiUrl = "$GithubPrefix$GithubApi/releases/latest"
    # Construct HTML fallback URL directly (not from $GithubDownload which
    # already has $GithubPrefix prepended — using it would double-prefix)
    $htmlUrl = "${GithubPrefix}https://github.com/$RepoOwner/$RepoName/releases/latest"

    # Try GitHub API first
    try {
        $response = Invoke-WebRequest -Uri $apiUrl -UseBasicParsing
        $json = $response.Content | ConvertFrom-Json
        return $json.tag_name
    } catch {
        Write-Info "GitHub API unavailable, trying HTML fallback..."
    }

    # Fallback: GitHub API rate-limited.
    # The releases/latest HTML page 302-redirects to releases/tag/<tag>.
    try {
        $response = Invoke-WebRequest -Uri $htmlUrl -UseBasicParsing -MaximumRedirection 0 -ErrorAction SilentlyContinue
        # If no redirect, try following redirects
        $tag = $response.BaseResponse.ResponseUri.AbsolutePath -replace '.*/', ''
        if ($tag) { return $tag }
    } catch {}
    try {
        $response = Invoke-WebRequest -Uri $htmlUrl -UseBasicParsing
        $tag = $response.BaseResponse.ResponseUri.AbsolutePath -replace '.*/', ''
        if ($tag) { return $tag }
    } catch {}

    Write-Err "Failed to get latest version (GitHub API rate-limited?). Try: ./install.ps1 -Version v2.1.2"
    exit 1
}

function Download-File($url, $dest) {
    try {
        Invoke-WebRequest -Uri $url -OutFile $dest -UseBasicParsing
        return $true
    } catch {
        Write-Err "Download failed: $_"
        return $false
    }
}

# Install-Completion — auto-install tab-completion for PowerShell.
# Runs `nvm completion powershell` so the binary (single source of truth,
# see src/completions.rs) generates the script, then dot-sources it in
# $PROFILE. Skip on NVM_NO_COMPLETION=1, missing binary, or older binary
# without the `completion` subcommand. Idempotent: checks profile for the
# completion file path before appending.
function Install-Completion {
    param([string]$NvmExePath, [string]$NvmDir)

    if ($env:NVM_NO_COMPLETION -eq "1") {
        Write-Info "NVM_NO_COMPLETION=1, skipping completion"
        return
    }

    if (-not (Test-Path $NvmExePath)) {
        Write-Warn "nvm.exe not found at $NvmExePath, skipping completion"
        return
    }

    $NvmExePath = (Resolve-Path $NvmExePath).Path
    & $NvmExePath completion powershell 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) {
        Write-Info "nvm completion not available, skipping"
        return
    }

    $completionFile = Join-Path $NvmDir "completions\nvm.ps1"
    if (-not (Test-Path $completionFile)) {
        Write-Warn "Completion file was not generated at $completionFile"
        return
    }

    $dotSourceLine = ". `"$completionFile`""

    # $PROFILE can be empty on a locked-down fresh install.
    $profilePath = $PROFILE
    if (-not $profilePath) {
        $profilePath = Join-Path $env:USERPROFILE "Documents\PowerShell\Microsoft.PowerShell_profile.ps1"
    }
    $profileDir = Split-Path $profilePath -Parent
    if (-not (Test-Path $profileDir)) {
        New-Item -ItemType Directory -Path $profileDir -Force | Out-Null
    }

    if (Test-Path $profilePath) {
        $content = Get-Content $profilePath -Raw -ErrorAction SilentlyContinue
        if ($content -and $content.Contains($completionFile)) {
            Write-Info "PowerShell completion already configured"
            return
        }
        Add-Content -Path $profilePath -Value "`n# nvm-rs completion`n$dotSourceLine"
        Write-Success "Added PowerShell completion to $profilePath"
    } else {
        Set-Content -Path $profilePath -Value "# nvm-rs completion`n$dotSourceLine"
        Write-Success "Created profile with nvm completion at $profilePath"
    }
}

function Main {
    Write-Info "Installing nvm-rust..."

    $os = Get-OS
    $arch = Get-Arch
    Write-Info "Detected OS: $os, Architecture: $arch"

    $offline = $false
    $sourceDir = ""
    $tmpDir = $null

    # Offline detection: if the script sits next to a bundled nvm.exe
    # (extracted release zip), use it directly — no download. When piped
    # via `irm | iex`, $PSScriptRoot is empty and we fall through to online.
    if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot "nvm.exe"))) {
        $offline = $true
        $sourceDir = $PSScriptRoot
        Write-Info "Found bundled binary at $PSScriptRoot (offline install)"
        if (-not $Version) {
            $bundledExe = Join-Path $PSScriptRoot "nvm.exe"
            $verOutput = & $bundledExe --version 2>$null
            if ($verOutput) {
                $Version = $verOutput.Trim()
                Write-Success "Detected version: $Version"
            } else {
                $Version = "unknown"
            }
        } else {
            Write-Info "Using specified version: $Version"
        }
    } else {
        # Online mode: fetch latest release zip from GitHub.
        if (-not $Version) {
            Write-Info "Checking latest version..."
            $Version = Get-LatestVersion
            Write-Success "Latest version: $Version"
        } else {
            Write-Info "Using specified version: $Version"
        }

        $versionNum = $Version -replace '^v', ''
        $archive = "nvm-$versionNum-windows-$arch.zip"
        $downloadUrl = "$GithubDownload/$Version/$archive"

        Write-Info "Downloading $archive..."
        Write-Info "URL: $downloadUrl"

        $tmpDir = Join-Path $env:TEMP "nvm-rs-install-$(Get-Random)"
        New-Item -ItemType Directory -Path $tmpDir | Out-Null

        $archivePath = Join-Path $tmpDir $archive

        if (-not (Download-File $downloadUrl $archivePath)) {
            Write-Err "Failed to download $archive"
            Remove-Item $tmpDir -Recurse -Force
            exit 1
        }
        Write-Success "Download complete"

        Write-Info "Extracting..."
        Expand-Archive -Path $archivePath -DestinationPath $tmpDir -Force
        $sourceDir = $tmpDir
    }

    # Install binary — simple admin check: if running as admin, install to
    # Program Files\nvm-rust\ (system path, EDR trusts). No probe. If not
    # admin, fall back to user dir with a warning to run as admin.
    $isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

    $exeSource = Join-Path $sourceDir "nvm.exe"

    if ($isAdmin) {
        # Install directly to system path (no probe)
        $systemDir = Join-Path $env:ProgramFiles "nvm-rust"
        if (-not (Test-Path $systemDir)) {
            New-Item -ItemType Directory -Path $systemDir -Force | Out-Null
        }
        $exeDest = Join-Path $systemDir "nvm.exe"
        Copy-Item -Path $exeSource -Destination $exeDest -Force
        Write-Success "Installed to $exeDest (system path, EDR-safe)"

        # Also create user bin dir (for nvm.sh/shell scripts that reference
        # ~/.nvm.rust/bin/) and put a copy there too (Windows can't symlink
        # without admin/developer mode, so we copy).
        if (-not (Test-Path $InstallDir)) {
            New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        }
        $userExe = Join-Path $InstallDir "nvm.exe"
        Copy-Item -Path $exeSource -Destination $userExe -Force

        # Add system dir to user PATH (if not already there)
        $pathKey = [Environment]::GetEnvironmentVariable("Path", "User")
        $pathElements = if ($pathKey) { $pathKey -split ';' } else { @() }
        if (-not ($pathElements -contains $systemDir)) {
            $newPath = @($systemDir) + $pathElements
            $newPathStr = $newPath -join ';'
            [Environment]::SetEnvironmentVariable("Path", $newPathStr, "User")
            $env:Path = "$systemDir;$env:Path"
            Write-Success "Added $systemDir to PATH"
        }
    } else {
        # Fallback: user dir (EDR risk)
        if (-not (Test-Path $InstallDir)) {
            New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        }
        $exeDest = Join-Path $InstallDir "nvm.exe"
        Copy-Item -Path $exeSource -Destination $exeDest -Force
        Write-Success "Installed to $exeDest"
        Write-Warn "Run as admin for system path (EDR-safe)"
    }

    # Install shell integration scripts shipped inside the tarball.
    # The release archive includes `shell/nvm.psm1` so we copy it from the
    # local extraction — no extra network round-trip to raw.githubusercontent.com
    # (which would fail behind proxies, on offline machines, or for users who
    # deleted the repo's `main` branch tag). Fall back to a raw download only
    # if the bundled file is missing (e.g. an older / hand-rolled zip).
    $nvmDir = $NvmBaseDir
    $shellDir = Join-Path $nvmDir "shell"

    if (-not (Test-Path $shellDir)) {
        New-Item -ItemType Directory -Path $shellDir -Force | Out-Null
    }

    Write-Info "Installing shell integration scripts..."
    $bundledShell = Join-Path $sourceDir "shell"
    if (Test-Path $bundledShell) {
        $psm1Source = Join-Path $bundledShell "nvm.psm1"
        $psm1Dest = Join-Path $shellDir "nvm.psm1"
        Copy-Item -Path $psm1Source -Destination $psm1Dest -Force
        Write-Success "Shell integration scripts installed (bundled)"
    } elseif ($offline) {
        Write-Warn "Bundle has no shell/ dir; skipping shell integration"
    } else {
        # Legacy fallback: zip without bundled shell/ dir.
        Write-Warn "Tarball does not contain shell/ dir, falling back to download"
        $rawBase = "https://raw.githubusercontent.com/$RepoOwner/$RepoName"
        if ($GithubPrefix) {
            $rawBase = "$GithubPrefix$rawBase"
        }
        $ps1Url = "$rawBase/$Version/shell/nvm.psm1"
        if (-not $Version) {
            $ps1Url = "$rawBase/main/shell/nvm.psm1"
        }
        try {
            $shellDest = Join-Path $shellDir "nvm.psm1"
            Invoke-WebRequest -Uri $ps1Url -OutFile $shellDest -UseBasicParsing
            if (Test-Path $shellDest) {
                Write-Success "Shell integration scripts installed (downloaded)"
            } else {
                Write-Warn "Could not download shell scripts, but nvm binary is installed"
            }
        } catch {
            Write-Warn "Could not download shell scripts, but nvm binary is installed"
        }
    }

    # Create shim scripts for node/npm/npx/corepack
    $shimsDir = Join-Path $nvmDir "shims"
    if (-not (Test-Path $shimsDir)) {
        New-Item -ItemType Directory -Path $shimsDir -Force | Out-Null
    }
    Write-Info "Creating shim scripts..."
    $shimScript = @"
@echo off
setlocal
if not defined NVM_DIR set NVM_DIR=%USERPROFILE%\.nvm.rust
set CMD=%~n0
set CURRENT=
if exist "%NVM_DIR%\current" for /f "delims=" %%a in (%NVM_DIR%\current) do set CURRENT=%%a
if "%CURRENT%"=="none" (
    echo nvm: deactivated. Run 'nvm use ^<version^>' to reactivate.
    exit /b 1
)
call :resolve
if not defined BIN (
    "%NVM_DIR%\bin\nvm.exe" auto --silent 2>nul
    set CURRENT=
    if exist "%NVM_DIR%\current" for /f "delims=" %%a in (%NVM_DIR%\current) do set CURRENT=%%a
    call :resolve
)
if not defined BIN (
    echo nvm: %CMD% not found. Run 'nvm use ^<version^>' or 'nvm install ^<version^>'.
    exit /b 1
)
"%BIN%" %*
goto :eof

:resolve
REM Windows Node archives put executables at the version dir ROOT (no bin\);
REM check the root first, keep bin\ as a fallback for custom layouts.
set BIN=
if not "%CURRENT%"=="" (
    if exist "%NVM_DIR%\%CURRENT%\%CMD%.exe" set "BIN=%NVM_DIR%\%CURRENT%\%CMD%.exe"
    if not defined BIN if exist "%NVM_DIR%\%CURRENT%\%CMD%.cmd" set "BIN=%NVM_DIR%\%CURRENT%\%CMD%.cmd"
    if not defined BIN if exist "%NVM_DIR%\%CURRENT%\bin\%CMD%.exe" set "BIN=%NVM_DIR%\%CURRENT%\bin\%CMD%.exe"
    if not defined BIN if exist "%NVM_DIR%\%CURRENT%\bin\%CMD%.cmd" set "BIN=%NVM_DIR%\%CURRENT%\bin\%CMD%.cmd"
)
goto :eof
"@
    foreach ($cmd in @("node", "npm", "npx", "corepack")) {
        $shimFile = Join-Path $shimsDir "$cmd.cmd"
        Set-Content -Path $shimFile -Value $shimScript -Encoding ascii
    }
    Write-Success "Shim scripts created in $shimsDir"

    # Add to user PATH (shims dir + bin dir) — use element-by-element
    # comparison instead of substring -notlike to avoid false matches
    # (e.g. "shims-old" would match "*shims*").
    $pathKey = [Environment]::GetEnvironmentVariable("Path", "User")
    $pathElements = if ($pathKey) { $pathKey -split ';' } else { @() }
    $hasShims = $pathElements -contains $shimsDir
    $hasBin = $pathElements -contains $InstallDir
    if (-not $hasShims -or -not $hasBin) {
        $newPath = @()
        if (-not $hasShims) { $newPath += $shimsDir }
        $newPath += $pathElements
        if (-not $hasBin) { $newPath += $InstallDir }
        $newPathStr = $newPath -join ';'
        [Environment]::SetEnvironmentVariable("Path", $newPathStr, "User")
        $env:Path = "$shimsDir;$env:Path;$InstallDir"
        Write-Success "Added to user PATH"
    } else {
        Write-Info "PATH already configured"
    }

    # Ensure PowerShell can load the profile (and thus our module).
    # Default Windows policy is Restricted, which silently blocks the
    # profile script this installer just wrote below, so `nvm` in a new
    # PowerShell window does nothing.
    $currentPolicy = Get-ExecutionPolicy
    if ($currentPolicy -eq 'Restricted') {
        Write-Warn "PowerShell execution policy is 'Restricted' — profile (and thus nvm) won't load in new shells."
        Write-Info "Changing to 'RemoteSigned' (CurrentUser scope) so nvm works in new PowerShell windows."
        Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser -Force
        Write-Success "PowerShell execution policy set to RemoteSigned"
    } else {
        Write-Info "PowerShell execution policy: $currentPolicy"
    }

    # Clean up legacy PowerShell profile injection.
    # Pre-2.4.0 installers added `Import-Module nvm.psm1` to the profile;
    # that module exported an `nvm` function which shadowed nvm.exe and
    # broke `nvm -v`/exit codes. The binary is on PATH permanently now —
    # no profile hook is needed for normal use.
    $profilePath = $PROFILE
    if (-not $profilePath) {
        $profilePath = Join-Path $env:USERPROFILE "Documents\PowerShell\Microsoft.PowerShell_profile.ps1"
    }
    if (Test-Path $profilePath) {
        $profileContent = Get-Content $profilePath -Raw -ErrorAction SilentlyContinue
        if ($profileContent -and $profileContent -like "*nvm.psm1*") {
            # Remove only the installer's marker+import pair (matches the
            # binary's ps_repair logic). Bare imports — added by the user to
            # opt into the cd auto-switch hook — are kept.
            $lines = $profileContent -split "`r?`n"
            $keep = New-Object System.Collections.Generic.List[string]
            $changed = $false
            for ($i = 0; $i -lt $lines.Count; $i++) {
                if ($lines[$i].Trim() -eq '# nvm-rs' -and ($i + 1) -lt $lines.Count `
                        -and $lines[$i + 1].Trim() -match '^Import-Module\s+.*nvm\.psm1') {
                    $i++
                    $changed = $true
                    continue
                }
                $keep.Add($lines[$i])
            }
            if ($changed) {
                Copy-Item -Path $profilePath -Destination "$profilePath.bak-nvm" -Force
                Set-Content -Path $profilePath -Value ($keep -join "`r`n")
                Write-Success "Removed legacy nvm.psm1 import from profile (backup: $profilePath.bak-nvm)"
            } else {
                Write-Info "PowerShell profile clean (no legacy nvm.psm1 injection)"
            }
        }
    }

    # Auto-install tab-completion for PowerShell.
    $nvmExePath = Join-Path $InstallDir "nvm.exe"
    Install-Completion -NvmExePath $nvmExePath -NvmDir $nvmDir

    Write-Host ""
    Write-Success "nvm-rust $Version installed successfully!"
    Write-Host ""
    Write-Info "Open a new terminal (PowerShell/CMD) and run 'nvm' — it is on PATH."
    Write-Host ""
    Write-Info "Optional: auto-switch Node version on 'cd' via .nvmrc (PowerShell only):"
    Write-Host "  Add-Content `$PROFILE 'Import-Module `"$shellDir\nvm.psm1`"'"
    Write-Host ""
    Write-Info "Quick start:"
    Write-Host "  nvm install 20          # Install Node.js 20"
    Write-Host "  nvm use 20             # Switch to Node.js 20"
    Write-Host "  nvm ls                 # List installed versions"
    if (-not $offline) {
        Write-Host ""
        Write-Info "For China users, use mirror for faster downloads:"
        Write-Host "  `$env:GITHUB_MIRROR = 'ghproxy'"
        Write-Host "  irm https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex"
    }

    if ($tmpDir) {
        Remove-Item $tmpDir -Recurse -Force
    }
}

function Uninstall-Self {
    $nvmDir = $NvmBaseDir

    Write-Warn "This will remove nvm itself (binary, nvm.sh, shims, shell config)."
    Write-Info "Node versions and config will be preserved at $nvmDir"
    $confirm = Read-Host "Continue? [y/N]"
    if ($confirm -ne "y" -and $confirm -ne "Y") {
        Write-Host "Cancelled."
        return
    }

    $binDir = Join-Path $nvmDir "bin"
    Remove-Item (Join-Path $binDir "nvm.exe") -Force -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $binDir "nvm.sh") -Force -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $nvmDir "shims") -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $nvmDir "current") -Force -ErrorAction SilentlyContinue
    # Also remove system-path binary (EDR-safe layout) if it exists.
    # May require admin; try silently and warn if it can't be removed.
    $systemDir = Join-Path $env:ProgramFiles "nvm-rust"
    if (Test-Path $systemDir) {
        Remove-Item $systemDir -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $systemDir) {
            Write-Warn "Could not remove $systemDir (needs admin). Run as admin to remove."
        }
    }
    Clean-ShellConfig
    Clean-UserPath

    Write-Success "nvm uninstalled. Node versions preserved at $nvmDir"
    Write-Info "Reinstall: irm https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex"
}

function Uninstall-All {
    $nvmDir = $NvmBaseDir

    Write-Warn "This will remove nvm AND ALL installed Node versions."
    Write-Info "Everything in $nvmDir will be deleted."
    $confirm = Read-Host "Continue? [y/N]"
    if ($confirm -ne "y" -and $confirm -ne "Y") {
        Write-Host "Cancelled."
        return
    }

    Remove-Item $nvmDir -Recurse -Force -ErrorAction SilentlyContinue
    # Also remove system-path binary (EDR-safe layout) if it exists.
    # May require admin; try silently and warn if it can't be removed.
    $systemDir = Join-Path $env:ProgramFiles "nvm-rust"
    if (Test-Path $systemDir) {
        Remove-Item $systemDir -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $systemDir) {
            Write-Warn "Could not remove $systemDir (needs admin). Run as admin to remove."
        }
    }
    Clean-ShellConfig
    Clean-UserPath

    Write-Success "nvm and all Node versions uninstalled."
}

function Clean-UserPath {
    # Remove nvm entries from the user PATH so uninstall does not leave
    # dangling shims/bin directories shadowing future commands.
    $p = [Environment]::GetEnvironmentVariable('PATH','User')
    if (-not $p) { return }
    $np = ($p.Split(';') | Where-Object { $_ -and ($_ -notlike '*nvm.rust*') }) -join ';'
    if ($np -ne $p) {
        [Environment]::SetEnvironmentVariable('PATH',$np,'User')
        Write-Info "User PATH cleaned of nvm entries"
    }
}

function Clean-ShellConfig {
    $profilePath = $PROFILE.CurrentUserCurrentHost
    if (-not (Test-Path $profilePath)) { return }
    Copy-Item $profilePath "$profilePath.bak" -Force -ErrorAction SilentlyContinue
    $content = Get-Content $profilePath
    $filtered = $content | Where-Object { $_ -notmatch "nvm\.rust|nvm\.sh|nvm-rs|NVM_HOME|_nvm|NVM Rust" }
    $filtered | Set-Content $profilePath
    Write-Info "Shell config cleaned: $profilePath"
}

if ($Uninstall) {
    if ($Self) {
        Uninstall-Self
    } else {
        Uninstall-All
    }
    exit 0
}

Main
