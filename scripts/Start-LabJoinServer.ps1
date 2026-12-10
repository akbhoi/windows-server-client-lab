<#
.SYNOPSIS
    Starts (or with -Stop, stops) the join web server on the server, so that a student PC can
    join with one command in PowerShell:  irm <server address>/join | iex

.DESCRIPTION
    Start: registers and starts the scheduled task "Lab Join Server" (SYSTEM), which runs
    Invoke-LabJoinServer.ps1 on port 80 for -Hours hours, and opens port 80 in the firewall for
    the local subnet only. Then it checks that the server answers.
    -Stop: stops and removes the task and the firewall rule.

    The server uses plain HTTP: start it only while PCs are being joined and stop it afterwards.

.EXAMPLE
    .\Start-LabJoinServer.ps1            # for 4 hours
.EXAMPLE
    .\Start-LabJoinServer.ps1 -Stop
#>
[CmdletBinding()]
param(
    [switch]$Stop,
    [ValidateRange(1, 12)]
    [int]$Hours = 4
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$taskName = 'Lab Join Server'
$ruleName = 'Lab - Join server (HTTP)'

function Stop-LabJoinServer {
    # Get-ScheduledTask -TaskName and Get-NetFirewallRule -DisplayName error when nothing matches.
    $task = @(Get-ScheduledTask | Where-Object TaskName -eq $taskName)
    if ($task.Count -gt 0) {
        Stop-ScheduledTask -TaskName $taskName
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
        Write-Host 'Join web server stopped.'
    }
    $rules = @(Get-NetFirewallRule | Where-Object DisplayName -eq $ruleName)
    if ($rules.Count -gt 0) {
        $rules | Remove-NetFirewallRule
        Write-Host 'Firewall: port 80 closed again.'
    }
    if ($task.Count -eq 0 -and $rules.Count -eq 0) { Write-Host 'The join web server was not running.' }
}

Stop-LabJoinServer
if ($Stop) { return }

$server = Join-Path $PSScriptRoot 'Invoke-LabJoinServer.ps1'
$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument ('-NoProfile -ExecutionPolicy Bypass -File "{0}" -Hours {1}' -f $server, $Hours)
$principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
# The script stops itself after -Hours; the task limit is a second stop 10 minutes later.
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Hours $Hours -Minutes 10) -AllowStartIfOnBatteries
$null = Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal -Settings $settings -Force
$null = New-NetFirewallRule -DisplayName $ruleName -Direction Inbound -Protocol TCP -LocalPort 80 `
    -RemoteAddress LocalSubnet -Action Allow -Profile Any
Start-ScheduledTask -TaskName $taskName

# Give the server a few seconds, then ask it for the join script as a PC would.
$answered = $false
$lastError = ''
for ($try = 0; $try -lt 10 -and -not $answered; $try++) {
    Start-Sleep -Seconds 1
    try {
        $reply = Invoke-WebRequest -UseBasicParsing -Uri 'http://127.0.0.1/join' -TimeoutSec 3
        $answered = ([string]$reply.Content).Contains('Join-LabPC.ps1')
    }
    catch {
        # Expected while the task is still starting; the last message is shown if it never answers.
        $lastError = $_.Exception.Message
    }
}
if (-not $answered) {
    $log = Join-Path ([string]$Lab.LogRoot) 'JoinServer.log'
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 3 | Write-Host }
    Stop-LabJoinServer
    throw ('The join web server did not answer ({0}). Is another program using port 80?' -f $lastError)
}

Write-Host ('Join web server running until {0:HH:mm}.' -f (Get-Date).AddHours($Hours))
Write-Host 'On each student PC, open PowerShell (as its local administrator) and type:'
Write-Host ''
Write-Host ('    irm {0}/join | iex' -f $Lab.ServerIp)
Write-Host ''
Write-Host 'Stop the join web server when all PCs have joined.'
