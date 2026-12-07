#Requires -Version 5.1
<#
.SYNOPSIS
    Installs and starts Novel Factory as a persistent Windows Scheduled Task
    (ExecutionTimeLimit = PT0S, auto-restart on failure, Private LAN Firewall rule).
.DESCRIPTION
    Run from an elevated PowerShell prompt (or an account with Scheduled Task &
    Firewall privileges) inside the extracted Novel Factory directory.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = "",
    [int]$Port = 8080,
    [string]$TaskName = "NovelFactory",
    [switch]$SkipFirewall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    $scriptDir = Split-Path -Parent $PSCommandPath
    if (Test-Path (Join-Path $scriptDir "novel-factory.exe")) {
        $InstallDir = $scriptDir
    } else {
        $InstallDir = (Resolve-Path (Join-Path $scriptDir "..\..")).Path
    }
}

$exePath = Join-Path $InstallDir "novel-factory.exe"
$startScript = Join-Path $InstallDir "deploy\windows\start-novel-factory.ps1"
if (-not (Test-Path $exePath)) {
    throw "novel-factory.exe not found in $InstallDir"
}
if (-not (Test-Path $startScript)) {
    throw "start-novel-factory.ps1 not found at $startScript"
}

$ownerAccount = (& whoami.exe).Trim()
if ([string]::IsNullOrWhiteSpace($ownerAccount)) {
    $ownerAccount = "${env:COMPUTERNAME}\${env:USERNAME}"
}

# Lock down `.env` ACL to current user + SYSTEM only (if present)
$envFile = Join-Path $InstallDir ".env"
if (Test-Path $envFile) {
    & icacls.exe $envFile /inheritance:r /grant:r "${ownerAccount}:(F)" "SYSTEM:(F)" | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "icacls failed securing $envFile (exit $LASTEXITCODE)"
    }
    Write-Host "Secured .env ACL for $ownerAccount and SYSTEM."
}

# Configure Windows Firewall inbound TCP rule on Private/Domain profiles only (never Public)
$fwRuleName = "NovelFactory-TCP-$Port"
if (-not $SkipFirewall) {
    try {
        $existingRule = Get-NetFirewallRule -DisplayName $fwRuleName -ErrorAction SilentlyContinue
        if ($existingRule) {
            Set-NetFirewallRule -DisplayName $fwRuleName -Enabled True -Direction Inbound -Action Allow -Profile Private,Domain | Out-Null
        } else {
            New-NetFirewallRule `
                -DisplayName $fwRuleName `
                -Description "Allow LAN/Private access to Novel Factory Web Workbench and API" `
                -Direction Inbound `
                -Protocol TCP `
                -LocalPort $Port `
                -Action Allow `
                -Profile Private,Domain | Out-Null
        }
        Write-Host "Configured Windows Firewall rule '$fwRuleName' (TCP $Port, Private/Domain)."
    } catch {
        Write-Warning "Could not update Windows Firewall rule '$fwRuleName' (requires Administrator): $($_.Exception.Message)"
    }
}

# Stop existing task & novel-factory.exe cleanly before re-registering
$existingTask = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
if ($existingTask) {
    Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
}
Get-Process -Name "novel-factory" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500

# Register Scheduled Task with ExecutionTimeLimit = PT0S (zero 72h auto-kill!)
$action = New-ScheduledTaskAction `
    -Execute "powershell.exe" `
    -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$startScript`" -AppRoot `"$InstallDir`"" `
    -WorkingDirectory $InstallDir

$triggers = @(
    (New-ScheduledTaskTrigger -AtStartup),
    (New-ScheduledTaskTrigger -AtLogOn -User $ownerAccount)
)

$settings = New-ScheduledTaskSettingsSet `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -RestartCount 999 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -StartWhenAvailable `
    -MultipleInstances IgnoreNew

$principal = New-ScheduledTaskPrincipal `
    -UserId $ownerAccount `
    -LogonType S4U `
    -RunLevel Highest

try {
    Register-ScheduledTask `
        -TaskName $TaskName `
        -Action $action `
        -Trigger $triggers `
        -Settings $settings `
        -Principal $principal `
        -Description "Novel Factory — Stateless Rust World-Simulation & Narrative Craft Engine" `
        -Force | Out-Null
} catch {
    # Fallback when S4U/AtStartup requires elevated admin token: register interactive logon task
    Write-Warning "S4U/AtStartup registration unavailable ($($_.Exception.Message)); falling back to Interactive AtLogOn principal."
    $fallbackPrincipal = New-ScheduledTaskPrincipal `
        -UserId $ownerAccount `
        -LogonType Interactive
    Register-ScheduledTask `
        -TaskName $TaskName `
        -Action $action `
        -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $ownerAccount) `
        -Settings $settings `
        -Principal $fallbackPrincipal `
        -Description "Novel Factory — Stateless Rust World-Simulation & Narrative Craft Engine" `
        -Force | Out-Null
}

# MANDATORY READBACK GATE: Prove ExecutionTimeLimit == PT0S
$registered = Get-ScheduledTask -TaskName $TaskName
$readbackLimit = $registered.Settings.ExecutionTimeLimit
Write-Host "READBACK ExecutionTimeLimit=$readbackLimit"
if ($readbackLimit -ne "PT0S") {
    throw "FATAL: Scheduled Task ExecutionTimeLimit readback is '$readbackLimit' (expected 'PT0S')!"
}

# Start task and verify /api/v1/health
Start-ScheduledTask -TaskName $TaskName

$healthUrl = "http://127.0.0.1:$Port/api/v1/health"
$healthy = $false
for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 500
    try {
        $resp = Invoke-RestMethod -Uri $healthUrl -TimeoutSec 2
        if ($resp.status -eq "ok") {
            $healthy = $true
            Write-Host "HEALTH_OK: $($resp | ConvertTo-Json -Compress)"
            break
        }
    } catch {
        # Still starting up
    }
}

if (-not $healthy) {
    $errLog = Join-Path $InstallDir "logs\novel-factory.err.log"
    if (Test-Path $errLog) {
        Write-Warning "Recent stderr log:"
        Get-Content -Tail 30 $errLog
    }
    throw "Novel Factory did not pass health check at $healthUrl within 15 seconds."
}

Write-Host "Novel Factory installed and running cleanly on port $Port (ExecutionTimeLimit=$readbackLimit)."
