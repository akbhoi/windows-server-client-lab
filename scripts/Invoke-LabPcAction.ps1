<#
.SYNOPSIS
    Restarts, powers off, signs out or locks lab PCs (all of them, or the ones named).

.DESCRIPTION
    Restart and PowerOff are forced: open programs are closed without asking, so unsaved work
    is lost. The PCs go down about 3 seconds after the command, which gives the remote session
    time to report back before the network goes away.
    SignOut closes the student's programs and signs out; the student is signed in again
    automatically with a fresh session (the profile itself is reset only at a restart).
    Lock switches the PC to the sign-in screen. The student's programs keep running; the
    student password (or a restart) opens the PC again.
    The server is never included: only the lab PC names (Get-LabPcNames) are used by default.

.EXAMPLE
    .\Invoke-LabPcAction.ps1 -Action Restart                          # all lab PCs
.EXAMPLE
    .\Invoke-LabPcAction.ps1 -Action PowerOff -ComputerName LAB-07    # one PC
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Restart', 'PowerOff', 'SignOut', 'Lock')][string]$Action,
    [string[]]$ComputerName
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
$serverName = [string]$Lab.ServerName
$ComputerName = @($ComputerName | Where-Object { $_ -ne $serverName })
if ($ComputerName.Count -eq 0) { throw 'No lab PCs to act on (the server is never included).' }

$remote = {
    param([string]$Action)
    $ErrorActionPreference = 'Stop'

    function Invoke-Native {
        # Runs a program and throws with its output when the exit code is not 0.
        param([string]$Path, [string[]]$Arguments)
        $ErrorActionPreference = 'Continue'   # PS 5.1 turns stderr lines into errors under Stop
        $output = & $Path @Arguments 2>&1 | Out-String
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -ne 0) { throw ('{0} failed (exit code {1}): {2}' -f (Split-Path -Leaf $Path), $code, $output.Trim()) }
    }

    function Get-StudentSession {
        # Session ids of the signed-in users, read from their Explorer processes (no text
        # parsing of quser, whose output depends on the Windows language).
        return @(Get-CimInstance -ClassName Win32_Process -Filter "Name='explorer.exe'" |
                ForEach-Object { [int]$_.SessionId } | Where-Object { $_ -gt 0 } | Sort-Object -Unique)
    }

    $system32 = Join-Path $env:WINDIR 'System32'
    switch ($Action) {
        'Restart' {
            Invoke-Native (Join-Path $system32 'shutdown.exe') @('/r', '/f', '/t', '3', '/d', 'p:4:1')
            '{0}: restarting now' -f $env:COMPUTERNAME
        }
        'PowerOff' {
            Invoke-Native (Join-Path $system32 'shutdown.exe') @('/s', '/f', '/t', '3', '/d', 'p:4:1')
            '{0}: powering off now' -f $env:COMPUTERNAME
        }
        'SignOut' {
            $sessions = Get-StudentSession
            if ($sessions.Count -eq 0) { return ('{0}: nobody signed in' -f $env:COMPUTERNAME) }
            foreach ($id in $sessions) { Invoke-Native (Join-Path $system32 'logoff.exe') @([string]$id) }
            '{0}: signed out' -f $env:COMPUTERNAME
        }
        'Lock' {
            $sessions = Get-StudentSession
            if ($sessions.Count -eq 0) { return ('{0}: nobody signed in' -f $env:COMPUTERNAME) }
            # tsdiscon shows the sign-in screen; it also works while the student policy
            # "Remove Lock Computer" (DisableLockWorkstation) is on.
            foreach ($id in $sessions) { Invoke-Native (Join-Path $system32 'tsdiscon.exe') @([string]$id) }
            '{0}: locked' -f $env:COMPUTERNAME
        }
    }
}

$remoteErrors = @()
$done = @(Invoke-Command -ComputerName $ComputerName -ScriptBlock $remote -ArgumentList $Action `
        -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
$done | Sort-Object | Write-Host
Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('{0}: {1} PC(s) done, {2} not reachable or failed.' -f $Action, $done.Count, @($remoteErrors).Count)
