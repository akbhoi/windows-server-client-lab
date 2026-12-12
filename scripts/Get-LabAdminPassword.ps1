<#
.SYNOPSIS
    Shows the current local Administrator password of lab PCs, as stored in Active Directory by
    Windows LAPS (setup step "Laps").

.DESCRIPTION
    Prints the password on screen only; it is not written to a file. Windows LAPS gives the PC a
    new password 24 hours after the password was used, and every 30 days.

.EXAMPLE
    .\Get-LabAdminPassword.ps1 -ComputerName LAB-07
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string[]]$ComputerName)
$ErrorActionPreference = 'Stop'
Import-Module LAPS
. (Join-Path $PSScriptRoot 'LabCommon.ps1')

foreach ($pc in $ComputerName) {
    try {
        $entry = Get-LapsADPassword -Identity $pc -AsPlainText
    }
    catch {
        Write-Warning ('{0}: password not readable ({1}). Run the LAPS setup step and restart the PC.' -f $pc, $_.Exception.Message)
        continue
    }
    if (-not $entry -or -not $entry.Password) {
        Write-Warning ('{0}: no password stored yet. Restart the PC after the LAPS setup step.' -f $pc)
        continue
    }
    Write-Host ('{0}  account: {1}  password: {2}  (changes on {3:yyyy-MM-dd HH:mm}, or 24 hours after it is used)' -f `
            $pc, $entry.Account, $entry.Password, $entry.ExpirationTimestamp)
}
