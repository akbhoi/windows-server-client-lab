<#
.SYNOPSIS
    Reports for every lab PC: online or not, its fixed IP address and the last line of its
    startup log. Used by Lab Manager's PCs tab.

.DESCRIPTION
    Prints a human-readable table, then one line starting with LABSTATUS: followed by the
    same data as JSON (Lab Manager reads that line).
#>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
$pcs = Get-LabPcNames -Lab $Lab

# Every PC has a fixed address: NetworkPrefix + (PcIpOffset + PC number), set by Join-LabPC.ps1.
$addresses = @{}
$number = 0
foreach ($pc in $pcs) {
    $number++
    $addresses[$pc] = [string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + $number)
}

# Ping all PCs at the same time (1 second timeout) instead of one after another.
$pending = @{}
foreach ($pc in $pcs) {
    try { $pending[$pc] = (New-Object System.Net.NetworkInformation.Ping).SendPingAsync($pc, 1000) }
    catch { $pending[$pc] = $null }   # name cannot be resolved yet: the PC has not joined the lab
}

$results = foreach ($pc in $pcs) {
    $online = $false
    if ($pending[$pc]) {
        try { $online = ($pending[$pc].GetAwaiter().GetResult().Status -eq 'Success') }
        catch { $online = $false }   # unknown name or network error: report as offline
    }
    $log = Join-Path ([string]$Lab.LogRoot) ($pc + '.log')
    $lastLine = ''
    if (Test-Path -LiteralPath $log) { $lastLine = [string](Get-Content -LiteralPath $log -Tail 1) }
    [pscustomobject]@{
        Name    = $pc
        Online  = $online
        Ip      = $addresses[$pc]
        LastLog = $lastLine
    }
}

$results | Format-Table Name, Online, Ip, LastLog -AutoSize | Out-String -Width 200 | Write-Host
$online = @($results | Where-Object Online).Count
Write-Host ('{0} of {1} PCs online.' -f $online, $pcs.Count)
Write-Output ('LABSTATUS:' + (ConvertTo-Json -InputObject @($results) -Compress -Depth 3))
