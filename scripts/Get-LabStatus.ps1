<#
.SYNOPSIS
    Reports for every lab PC: online or not, its fixed IP address, the last line of its
    startup log with the problems of the last start, and the last line of its Windows Update
    log. Used by Lab Manager's PCs tab.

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

function Get-StartupProblem {
    # The ERROR, FATAL and WARNING lines of the last startup run in a PC's log (at most 10).
    param([AllowEmptyCollection()][string[]]$Lines)
    $start = 0
    for ($i = $Lines.Count - 1; $i -ge 0; $i--) {
        if ($Lines[$i] -like '*--- Startup check started ---*') { $start = $i; break }
    }
    $found = @()
    for ($i = $start; $i -lt $Lines.Count; $i++) {
        if ($Lines[$i] -match '^\S+ \S+\s+(ERROR|FATAL|WARNING)\b') { $found += [string]$Lines[$i] }
    }
    return @($found | Select-Object -First 10)
}

# Every PC has a fixed address (Get-LabPcIp), set by Join-LabPC.ps1.
$addresses = @{}
$number = 0
foreach ($pc in $pcs) {
    $number++
    $addresses[$pc] = Get-LabPcIp -Lab $Lab -Number $number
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
    $problems = @()
    if (Test-Path -LiteralPath $log) {
        $tail = @(Get-Content -LiteralPath $log -Tail 300)
        if ($tail.Count -gt 0) { $lastLine = [string]$tail[$tail.Count - 1] }
        $problems = @(Get-StartupProblem -Lines $tail)
    }
    $updateLog = Join-Path ([string]$Lab.LogRoot) ($pc + '-WindowsUpdate.log')
    $updateLine = ''
    if (Test-Path -LiteralPath $updateLog) { $updateLine = [string](Get-Content -LiteralPath $updateLog -Tail 1) }
    [pscustomobject]@{
        Name      = $pc
        Online    = $online
        Ip        = $addresses[$pc]
        LastLog   = $lastLine
        Problems  = [string[]]$problems
        UpdateLog = $updateLine
    }
}

$results | Format-Table Name, Online, Ip, LastLog -AutoSize | Out-String -Width 200 | Write-Host
$online = @($results | Where-Object Online).Count
Write-Host ('{0} of {1} PCs online.' -f $online, $pcs.Count)
Write-Output ('LABSTATUS:' + (ConvertTo-Json -InputObject @($results) -Compress -Depth 3))
