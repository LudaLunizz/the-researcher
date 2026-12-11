# SPDX-License-Identifier: MIT
# The Researcher: install on Windows (PowerShell 5.1 or 7).
#
#   powershell -ExecutionPolicy Bypass -File install.ps1            # latest release
#   powershell -ExecutionPolicy Bypass -File install.ps1 -Version v0.8.0
#
# 1. Downloads researcher-<version>-x86_64-windows.exe and SHA256SUMS.txt from the GitHub release
#    (or uses the .exe lying next to this script) and checks the SHA-256.
# 2. Puts it in %LOCALAPPDATA%\Programs\researcher\researcher.exe and adds that folder to your
#    user PATH (no admin rights needed).
# 3. Copies the Claude Code skills (researcher, load-context, mark, topic) of the same version into
#    %USERPROFILE%\.claude\skills. -NoSkills skips this. Your config and research are not touched.
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [switch]$NoSkills
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue" # Invoke-WebRequest is very slow with the progress bar
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$Repo = "LudaLunizz/the-researcher"
$Headers = @{ "User-Agent" = "the-researcher-installer" }

if ($Version -eq "latest") {
    $rel = Invoke-RestMethod -Headers $Headers -Uri "https://api.github.com/repos/$Repo/releases/latest"
    $Version = $rel.tag_name
}
if ($Version -notmatch '^v\d+\.\d+\.\d+') { throw "not a version: $Version (expected for example v0.8.0)" }
$ExeName = "researcher-$Version-x86_64-windows.exe"
$Base = "https://github.com/$Repo/releases/download/$Version"

$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("researcher-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
    # ---- the program, checked against SHA256SUMS.txt
    $Sums = Join-Path $Tmp "SHA256SUMS.txt"
    Invoke-WebRequest -UseBasicParsing -Headers $Headers -Uri "$Base/SHA256SUMS.txt" -OutFile $Sums
    $Local = if ($PSScriptRoot) { Join-Path $PSScriptRoot $ExeName } else { "" }
    $Exe = Join-Path $Tmp $ExeName
    if ($Local -and (Test-Path -LiteralPath $Local)) {
        Copy-Item -LiteralPath $Local -Destination $Exe
        Write-Host "Using $Local"
    } else {
        Write-Host "Downloading $ExeName"
        Invoke-WebRequest -UseBasicParsing -Headers $Headers -Uri "$Base/$ExeName" -OutFile $Exe
    }
    $want = $null
    foreach ($line in Get-Content -LiteralPath $Sums) {
        $parts = $line.Trim() -split '\s+', 2
        if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $ExeName) { $want = $parts[0].ToLower() }
    }
    if (-not $want) { throw "$ExeName is not listed in SHA256SUMS.txt" }
    $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $Exe).Hash.ToLower()
    if ($got -ne $want) { throw "checksum mismatch for ${ExeName}: expected $want, got $got" }
    Write-Host "Checksum OK"

    $BinDir = Join-Path $env:LOCALAPPDATA "Programs\researcher"
    New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
    $Target = Join-Path $BinDir "researcher.exe"
    try {
        Copy-Item -LiteralPath $Exe -Destination $Target -Force
    } catch {
        throw "could not replace $Target (is the researcher still running?): $_"
    }
    Write-Host "Installed $Target"

    # ---- the folder on the user PATH (read raw, so %VARIABLES% in it stay as they are)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
    $path = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $kind = if ($key.GetValueNames() -contains "Path") { $key.GetValueKind("Path") } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
    $entries = @($path -split ';' | Where-Object { $_ -ne "" })
    if (-not ($entries | Where-Object { $_.TrimEnd('\') -ieq $BinDir })) {
        $key.SetValue("Path", (($entries + $BinDir) -join ';'), $kind)
        # tell running programs (Explorer) that the environment changed; new terminals see it
        [Environment]::SetEnvironmentVariable("ResearcherInstallTouch", "1", "User")
        [Environment]::SetEnvironmentVariable("ResearcherInstallTouch", $null, "User")
        Write-Host "Added $BinDir to your user PATH (open a new terminal to use it)"
    }
    $key.Close()
    $env:Path = "$env:Path;$BinDir"

    # ---- the skills of the same version
    if (-not $NoSkills) {
        $Zip = Join-Path $Tmp "source.zip"
        Invoke-WebRequest -UseBasicParsing -Headers $Headers -Uri "https://github.com/$Repo/archive/refs/tags/$Version.zip" -OutFile $Zip
        $Src = Join-Path $Tmp "source"
        Expand-Archive -LiteralPath $Zip -DestinationPath $Src
        $Root = Get-ChildItem -LiteralPath $Src -Directory | Select-Object -First 1
        $Skills = Join-Path $env:USERPROFILE ".claude\skills"
        New-Item -ItemType Directory -Force -Path $Skills | Out-Null
        foreach ($s in "researcher", "load-context", "mark", "topic") {
            $from = Join-Path $Root.FullName "skills\$s"
            $to = Join-Path $Skills $s
            if (-not (Test-Path -LiteralPath $from)) {
                # an older release without this skill: keep what is installed
                continue
            }
            if (Test-Path -LiteralPath $to) {
                $item = Get-Item -LiteralPath $to -Force
                if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                    # a link into a clone: leave it (and what it points to) alone
                    Write-Host "Skill $s is a link ($to), left as it is"
                    continue
                }
                Remove-Item -LiteralPath $to -Recurse -Force
            }
            Copy-Item -LiteralPath $from -Destination $to -Recurse
            Write-Host "Skill $s -> $to"
        }
    }

    & $Target --version
    Write-Host ""
    Write-Host "Done. Open a new terminal, start Claude Code and type /researcher."
    Write-Host "On the first load a window asks for your research folder."
} finally {
    Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue
}
