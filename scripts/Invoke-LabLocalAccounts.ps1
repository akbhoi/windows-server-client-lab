<#
.SYNOPSIS
    Lists or removes the extra local user accounts on lab PCs (all of them, or the ones named).

.DESCRIPTION
    "Extra" means every local account except the ones Windows itself needs, recognised by their
    fixed number at the end of the SID (not by name, which can be renamed or translated):
    built-in Administrator (500, managed by LAPS), Guest (501), DefaultAccount (503) and
    WDAGUtilityAccount (504). Domain accounts such as LAB\student are not local and not touched.
      List   - shows the extra accounts on each PC; changes nothing.
      Remove - deletes them. Their profile folders under C:\Users stay (files are not deleted).
    Remove skips a PC whose built-in Administrator has no LAPS password in Active Directory yet,
    so no PC is left without a usable local administrator. -SkipLapsCheck turns that check off.

.EXAMPLE
    .\Invoke-LabLocalAccounts.ps1 -Mode List
.EXAMPLE
    .\Invoke-LabLocalAccounts.ps1 -Mode Remove -ComputerName LAB-07
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('List', 'Remove')][string]$Mode,
    [string[]]$ComputerName,
    [switch]$SkipLapsCheck
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
$serverName = [string]$Lab.ServerName
$ComputerName = @($ComputerName | Where-Object { $_ -ne $serverName })
if ($ComputerName.Count -eq 0) { throw 'No lab PCs to act on (the server is never included).' }

if ($Mode -eq 'Remove' -and -not $SkipLapsCheck) {
    Import-Module LAPS
    $ready = @()
    foreach ($pc in $ComputerName) {
        $entry = $null
        try { $entry = Get-LapsADPassword -Identity $pc }
        catch { Write-Verbose ('{0}: no LAPS entry ({1})' -f $pc, $_.Exception.Message) }   # reported below as skipped
        if ($entry -and $entry.PasswordUpdateTime) { $ready += $pc }
        else { Write-Warning ('{0}: skipped - no LAPS Administrator password stored yet (turn on separate Administrator passwords under step 8 and restart the PC).' -f $pc) }
    }
    $ComputerName = $ready
    if ($ComputerName.Count -eq 0) { throw 'No PC has a LAPS password yet, so no account was removed.' }
}

$remote = {
    param([string]$Mode)
    $ErrorActionPreference = 'Stop'
    $keep = '500', '501', '503', '504'
    $extra = @(Get-LocalUser | Where-Object { $keep -notcontains ([string]$_.SID.Value).Split('-')[-1] })
    if ($extra.Count -eq 0) { return ('{0}: no extra local accounts' -f $env:COMPUTERNAME) }
    $names = @($extra | ForEach-Object { $_.Name })
    if ($Mode -eq 'List') { return ('{0}: {1}' -f $env:COMPUTERNAME, ($names -join ', ')) }
    foreach ($user in $extra) { Remove-LocalUser -SID $user.SID }
    '{0}: removed {1}' -f $env:COMPUTERNAME, ($names -join ', ')
}

$remoteErrors = @()
$done = @(Invoke-Command -ComputerName $ComputerName -ScriptBlock $remote -ArgumentList $Mode `
        -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
$done | Sort-Object | Write-Host
Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('{0}: {1} PC(s) done, {2} not reachable or failed.' -f $Mode, $done.Count, @($remoteErrors).Count)
