#Requires -Version 5.1
<#
.SYNOPSIS
    Starts Novel Factory natively on Windows with local `.env` loading and
    non-destructive first-boot template seeding.
#>
[CmdletBinding()]
param(
    [string]$AppRoot = "",
    [switch]$Foreground
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Resolve installation root whether invoked from <AppRoot>\deploy\windows\ or <AppRoot>\
if ([string]::IsNullOrWhiteSpace($AppRoot)) {
    $scriptDir = Split-Path -Parent $PSCommandPath
    if (Test-Path (Join-Path $scriptDir "novel-factory.exe")) {
        $AppRoot = $scriptDir
    } else {
        $AppRoot = (Resolve-Path (Join-Path $scriptDir "..\..")).Path
    }
}

$exePath = Join-Path $AppRoot "novel-factory.exe"
if (-not (Test-Path $exePath)) {
    throw "novel-factory.exe not found at $exePath"
}

# Load local `.env` (kept strictly outside Git; never echo values to logs)
$envFile = Join-Path $AppRoot ".env"
if (Test-Path $envFile) {
    foreach ($rawLine in Get-Content -Path $envFile -Encoding UTF8) {
        $line = $rawLine.Trim()
        if ([string]::IsNullOrWhiteSpace($line) -or $line.StartsWith("#")) {
            continue
        }
        $eqIdx = $line.IndexOf("=")
        if ($eqIdx -lt 1) {
            continue
        }
        $key = $line.Substring(0, $eqIdx).Trim()
        $val = $line.Substring($eqIdx + 1).Trim()
        if ($val.Length -ge 2) {
            if (($val.StartsWith('"') -and $val.EndsWith('"')) -or ($val.StartsWith("'") -and $val.EndsWith("'"))) {
                $val = $val.Substring(1, $val.Length - 2)
            }
        }
        [System.Environment]::SetEnvironmentVariable($key, $val, "Process")
    }
}

# Set deterministic defaults if not overridden in .env
$dataDir = [System.Environment]::GetEnvironmentVariable("NOVEL_FACTORY_DATA_DIR", "Process")
if ([string]::IsNullOrWhiteSpace($dataDir)) {
    $dataDir = Join-Path $AppRoot "data"
}
$hostAddr = [System.Environment]::GetEnvironmentVariable("NOVEL_FACTORY_HOST", "Process")
if ([string]::IsNullOrWhiteSpace($hostAddr)) { $hostAddr = "0.0.0.0" }

$port = [System.Environment]::GetEnvironmentVariable("NOVEL_FACTORY_PORT", "Process")
if ([string]::IsNullOrWhiteSpace($port)) { $port = "8080" }

$bindAddr = [System.Environment]::GetEnvironmentVariable("NOVEL_FACTORY_BIND", "Process")
if ([string]::IsNullOrWhiteSpace($bindAddr)) { $bindAddr = "${hostAddr}:${port}" }

$seedDir = [System.Environment]::GetEnvironmentVariable("NOVEL_FACTORY_CONFIG_SEED_DIR", "Process")
if ([string]::IsNullOrWhiteSpace($seedDir)) {
    $seedDir = Join-Path $AppRoot "config-templates"
}

$rustLog = [System.Environment]::GetEnvironmentVariable("RUST_LOG", "Process")
if ([string]::IsNullOrWhiteSpace($rustLog)) { $rustLog = "info" }

[System.Environment]::SetEnvironmentVariable("NOVEL_FACTORY_DATA_DIR", $dataDir, "Process")
[System.Environment]::SetEnvironmentVariable("NOVEL_FACTORY_HOST", $hostAddr, "Process")
[System.Environment]::SetEnvironmentVariable("NOVEL_FACTORY_PORT", $port, "Process")
[System.Environment]::SetEnvironmentVariable("NOVEL_FACTORY_BIND", $bindAddr, "Process")
[System.Environment]::SetEnvironmentVariable("NOVEL_FACTORY_CONFIG_SEED_DIR", $seedDir, "Process")
[System.Environment]::SetEnvironmentVariable("RUST_LOG", $rustLog, "Process")

# Ensure runtime directories exist
$requiredDirs = @(
    (Join-Path $dataDir "config\prompts"),
    (Join-Path $dataDir "config\skills"),
    (Join-Path $dataDir "config\genres"),
    (Join-Path $dataDir "books"),
    (Join-Path $dataDir "reference_library"),
    (Join-Path $AppRoot "logs")
)
foreach ($d in $requiredDirs) {
    if (-not (Test-Path $d)) {
        New-Item -ItemType Directory -Force -Path $d | Out-Null
    }
}

# Non-destructive first-boot template seeding (never overwrites user edits)
if (Test-Path $seedDir) {
    $modelsDest = Join-Path $dataDir "config\models.yaml"
    $modelsSrc = Join-Path $seedDir "models.example.yaml"
    if ((-not (Test-Path $modelsDest)) -and (Test-Path $modelsSrc)) {
        Copy-Item -Path $modelsSrc -Destination $modelsDest
    }

    $promptsSrc = Join-Path $seedDir "prompts"
    if (Test-Path $promptsSrc) {
        Get-ChildItem -Path $promptsSrc -Filter "*.md" -File | ForEach-Object {
            $dst = Join-Path $dataDir "config\prompts\$($_.Name)"
            if (-not (Test-Path $dst)) { Copy-Item -Path $_.FullName -Destination $dst }
        }
    }

    $genresSrc = Join-Path $seedDir "genres"
    if (Test-Path $genresSrc) {
        Get-ChildItem -Path $genresSrc -Filter "*.toml" -File | ForEach-Object {
            $dst = Join-Path $dataDir "config\genres\$($_.Name)"
            if (-not (Test-Path $dst)) { Copy-Item -Path $_.FullName -Destination $dst }
        }
    }

    $skillsSrc = Join-Path $seedDir "skills"
    if (Test-Path $skillsSrc) {
        Get-ChildItem -Path $skillsSrc -Directory | ForEach-Object {
            $dst = Join-Path $dataDir "config\skills\$($_.Name)"
            if (-not (Test-Path $dst)) { Copy-Item -Recurse -Path $_.FullName -Destination $dst }
        }
    }
}

Set-Location -Path $AppRoot

if ($Foreground) {
    & $exePath
    exit $LASTEXITCODE
}

$logFile = Join-Path $AppRoot "logs\novel-factory.log"
$errFile = Join-Path $AppRoot "logs\novel-factory.err.log"

# Rotate logs above 10 MiB to bound disk growth
foreach ($lf in @($logFile, $errFile)) {
    if ((Test-Path $lf) -and ((Get-Item $lf).Length -gt 10MB)) {
        Move-Item -Force -Path $lf -Destination "${lf}.1"
    }
}

$proc = Start-Process -FilePath $exePath `
    -WorkingDirectory $AppRoot `
    -NoNewWindow `
    -RedirectStandardOutput $logFile `
    -RedirectStandardError $errFile `
    -PassThru

$proc.WaitForExit()
exit $proc.ExitCode
