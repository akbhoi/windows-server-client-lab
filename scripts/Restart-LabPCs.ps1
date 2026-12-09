<#
.SYNOPSIS
    Restarts lab PCs (all of them, or the ones named) after a 30-second warning.

.EXAMPLE
    .\Restart-LabPCs.ps1                         # all lab PCs
.EXAMPLE
    .\Restart-LabPCs.ps1 -ComputerName LAB-07    # one PC
#>
[CmdletBinding()]
param([string[]]$ComputerName)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }

$remoteErrors = @()
$done = @(Invoke-Command -ComputerName $ComputerName -ErrorAction SilentlyContinue -ErrorVariable remoteErrors -ScriptBlock {
        $output = & shutdown.exe /r /t 30 /c 'This PC restarts in 30 seconds (lab maintenance).' 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0) { throw ('shutdown.exe failed: {0}' -f $output.Trim()) }
        '{0}: restarting in 30 seconds' -f $env:COMPUTERNAME
    })
$done | Sort-Object | Write-Host
Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('{0} PC(s) restarting, {1} not reachable or failed.' -f $done.Count, @($remoteErrors).Count)
