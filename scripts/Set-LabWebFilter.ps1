<#
.SYNOPSIS
    Lab-wide web filter in the DNS server on SERVER01. Works for every program on the lab
    PCs (not only Edge), because a blocked site's name simply does not resolve.

.DESCRIPTION
    Modes:
      AllowList - lab PCs can reach ONLY the sites in AllowedSites.txt (and their sub-sites),
                  plus the Microsoft Defender and SmartScreen sites ($RequiredSites).
      BlockList - lab PCs can reach everything EXCEPT the sites in BlockedSites.txt.
      Exam      - exam mode: lab PCs reach nothing outside the lab, only the lab domain and the
                  Microsoft Defender, SmartScreen and update sites ($RequiredSites). Set by the
                  Practical & exam page; it puts the earlier mode back when exam mode ends.
      Off       - no filtering (use during the maintenance window for Windows Update).
      Show      - shows the current filter, then one line starting with LABFILTER: with the
                  mode (AllowList, BlockList, Off or Unknown) and the domain count as JSON
                  (Lab Manager's Websites page reads that line).
    Only the lab PC addresses (FilterSubnets in lab.json) are filtered. The server itself
    and other devices on the network are not affected.
    After editing a list file, run the same mode again to apply it.

.EXAMPLE
    .\Set-LabWebFilter.ps1 -Mode AllowList
.EXAMPLE
    .\Set-LabWebFilter.ps1 -Mode Off
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('AllowList', 'BlockList', 'Exam', 'Off', 'Show')][string]$Mode,
    [string]$AllowFile,
    [string]$BlockFile,
    # Default: FilterSubnets from lab.json (192.168.10.96/27 and .128/28 cover LAB-01 ... LAB-39).
    [string[]]$LabSubnets
)
$ErrorActionPreference = 'Stop'
Import-Module DnsServer
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $AllowFile) { $AllowFile = Join-Path $LabConfigDir 'AllowedSites.txt' }
if (-not $BlockFile) { $BlockFile = Join-Path $LabConfigDir 'BlockedSites.txt' }
if (-not $LabSubnets) { $LabSubnets = @($Lab.FilterSubnets) }
if ($LabSubnets.Count -eq 0) { throw 'No filter subnets: set FilterSubnets in lab.json.' }

# Always allowed in AllowList mode, also when AllowedSites.txt (the teacher's list) lacks them:
# Microsoft Defender virus-definition updates and cloud protection, the Windows Update servers
# they come from, and SmartScreen (Windows, Edge, network protection). Sources: Microsoft Learn,
# "Configure and validate Microsoft Defender Antivirus network connections", "Allow list for
# Microsoft Edge endpoints" and "Windows 11 connection endpoints". The four Windows Update hosts
# on the second line (Delivery Optimization, its traffic shaping, and two update services) let the
# monthly updates download with the filter on; they serve update files only, and Edge still blocks
# every site that is not on the teacher's list.
$RequiredSites = @(
    'definitionupdates.microsoft.com', 'go.microsoft.com', 'download.microsoft.com',
    'prod.do.dsp.mp.microsoft.com', 'tsfe.trafficshaping.dsp.mp.microsoft.com', 'adl.windows.com', 'api.cdp.microsoft.com',
    'update.microsoft.com', 'delivery.mp.microsoft.com', 'windowsupdate.com',
    'crl.microsoft.com', 'wdcp.microsoft.com', 'wdcpalt.microsoft.com', 'wd.microsoft.com',
    'smartscreen.microsoft.com', 'smartscreen-prod.microsoft.com', 'urs.microsoft.com',
    'checkappexec.microsoft.com'
)

$SubnetName = 'LabPCs'
$PolicyName = 'Lab web filter'

function Read-SiteList {
    param([Parameter(Mandatory)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { throw ('List file not found: {0}' -f $Path) }
    $valid = '^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$'
    $sites = @(Get-Content -LiteralPath $Path |
            ForEach-Object { ($_ -replace '#.*$', '').Trim().ToLower().TrimEnd('.') } |
            Where-Object { $_ -ne '' } | Sort-Object -Unique)
    foreach ($site in $sites) {
        if ($site -notmatch $valid) { throw ('"{0}" in {1} is not a valid domain name (write it like example.com).' -f $site, $Path) }
    }
    if ($sites.Count -eq 0) { throw ('{0} contains no domain names.' -f $Path) }
    # Each name and every sub-name: example.com and *.example.com
    return @($sites | ForEach-Object { $_; ('*.{0}' -f $_) })
}

function Remove-LabFilter {
    # With no policies at all the cmdlet reports an error instead of returning nothing.
    $existing = @(Get-DnsServerQueryResolutionPolicy -ErrorAction SilentlyContinue | Where-Object Name -eq $PolicyName)
    if ($existing.Count -gt 0) { Remove-DnsServerQueryResolutionPolicy -Name $PolicyName -Force }
}

function Set-LabSubnet {
    $existing = @(Get-DnsServerClientSubnet -ErrorAction SilentlyContinue | Where-Object Name -eq $SubnetName)
    if ($existing.Count -gt 0) { Remove-DnsServerClientSubnet -Name $SubnetName -Force }
    $null = Add-DnsServerClientSubnet -Name $SubnetName -IPv4Subnet $LabSubnets
}

switch ($Mode) {
    'Show' {
        $policy = @(Get-DnsServerQueryResolutionPolicy -ErrorAction SilentlyContinue | Where-Object Name -eq $PolicyName)
        if ($policy.Count -eq 0) {
            Write-Host 'Web filter is OFF.'
            Write-Output ('LABFILTER:' + (ConvertTo-Json -InputObject ([pscustomobject]@{ Mode = 'Off'; Count = 0 }) -Compress))
            return
        }
        $policy | Format-List Name, Action, IsEnabled, Criteria | Out-Host
        # Which list is in use: the FQDN criterion is 'NE,<names>' for the allow-list and
        # 'EQ,<names>' for the block-list (see AllowList / BlockList below). Each domain is
        # listed twice (d and *.d).
        $first = $policy[0]
        $fqdn = @($first.Criteria | Where-Object { [string]$_.CriteriaType -eq 'Fqdn' }) | Select-Object -First 1
        $liveMode = 'Unknown'
        $count = 0
        if (-not $first.IsEnabled) {
            $liveMode = 'Off'
        }
        elseif ($null -ne $fqdn) {
            $text = [string]$fqdn.Criteria
            if ($text.StartsWith('NE,')) { $liveMode = 'AllowList' }
            elseif ($text.StartsWith('EQ,')) { $liveMode = 'BlockList' }
            if ($liveMode -ne 'Unknown') {
                $count = [int][math]::Floor(@($text.Substring(3).Split(',')).Count / 2)
            }
        }
        switch ($liveMode) {
            'AllowList' { Write-Host ('Web filter is ON (allow-list): lab PCs can reach only {0} listed domain(s).' -f $count) }
            'BlockList' { Write-Host ('Web filter is ON (block-list): {0} domain(s) are blocked for the lab PCs.' -f $count) }
            'Off' { Write-Host 'Web filter is OFF (the policy exists but is disabled).' }
            default { Write-Host 'Web filter policy found, but its mode could not be read (see above).' }
        }
        Write-Output ('LABFILTER:' + (ConvertTo-Json -InputObject ([pscustomobject]@{ Mode = $liveMode; Count = $count }) -Compress))
        return
    }
    'Off' {
        Remove-LabFilter
        Clear-DnsServerCache -Force
        Write-Host 'Web filter is OFF: lab PCs can reach every site. Remember to switch it back on.'
    }
    'AllowList' {
        $names = @(@(Read-SiteList -Path $AllowFile) + @($RequiredSites | ForEach-Object { $_; ('*.{0}' -f $_) }) |
                Sort-Object -Unique)
        Remove-LabFilter
        Set-LabSubnet
        try {
            $null = Add-DnsServerQueryResolutionPolicy -Name $PolicyName -Action DENY -Condition AND -ProcessingOrder 1 `
                -ClientSubnet ('EQ,{0}' -f $SubnetName) -Fqdn ('NE,' + ($names -join ','))
        }
        catch { throw ('Could not apply the filter - the web filter is now OFF: {0}' -f $_.Exception.Message) }
        Clear-DnsServerCache -Force
        Write-Host ('Web filter is ON (allow-list): lab PCs can reach only {0} listed domain(s).' -f ($names.Count / 2))
    }
    'Exam' {
        # The lab domain is listed too, so sign-in, shares and policies keep working.
        $domain = ([string]$Lab.Domain).ToLower().TrimEnd('.')
        $names = @(@($RequiredSites + @($domain)) | ForEach-Object { $_; ('*.{0}' -f $_) } | Sort-Object -Unique)
        Remove-LabFilter
        Set-LabSubnet
        try {
            $null = Add-DnsServerQueryResolutionPolicy -Name $PolicyName -Action DENY -Condition AND -ProcessingOrder 1 `
                -ClientSubnet ('EQ,{0}' -f $SubnetName) -Fqdn ('NE,' + ($names -join ','))
        }
        catch { throw ('Could not apply the exam filter - the web filter is now OFF: {0}' -f $_.Exception.Message) }
        Clear-DnsServerCache -Force
        Write-Host 'Web filter is in EXAM mode: lab PCs reach no website.'
    }
    'BlockList' {
        $names = Read-SiteList -Path $BlockFile
        Remove-LabFilter
        Set-LabSubnet
        try {
            $null = Add-DnsServerQueryResolutionPolicy -Name $PolicyName -Action DENY -Condition AND -ProcessingOrder 1 `
                -ClientSubnet ('EQ,{0}' -f $SubnetName) -Fqdn ('EQ,' + ($names -join ','))
        }
        catch { throw ('Could not apply the filter - the web filter is now OFF: {0}' -f $_.Exception.Message) }
        Clear-DnsServerCache -Force
        Write-Host ('Web filter is ON (block-list): {0} domain(s) blocked for the lab PCs.' -f ($names.Count / 2))
    }
}
Write-Host 'Lab PCs notice the change within a few minutes (or run ipconfig /flushdns on a PC).'
