<#
.SYNOPSIS
    Run once on each student PC: gives the PC its fixed lab address and its lab name, and
    joins it to the lab domain.

.DESCRIPTION
    Lab Manager puts this script, with LabCommon.ps1, lab.json and "Join this PC.cmd", in the
    JoinPC folder of the Software share. Copy that folder to a USB stick, or open
    \\<server address>\Software\JoinPC on the PC, and double-click "Join this PC.cmd".

    The script asks for the PC number (7 = LAB-07) and then:
      1. sets the fixed address NetworkPrefix + (PcIpOffset + number), e.g. 192.168.10.107,
         with the router as gateway and the server as DNS server;
      2. checks that the server answers for the lab domain;
      3. renames the PC and joins it to the domain (asks for the lab admin password);
      4. restarts the PC.
    The lab has no DHCP server of its own: the router keeps handing out addresses to other
    devices, so these fixed addresses must lie outside the router's DHCP range.

.EXAMPLE
    .\Join-LabPC.ps1                         # asks for the PC number
.EXAMPLE
    .\Join-LabPC.ps1 -Number 7 -WhatIf       # show what would happen for LAB-07, change nothing
#>
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSReviewUnusedParameter', 'AdapterName',
    Justification = 'Read by Select-LabAdapter through the script scope.')]
[CmdletBinding(SupportsShouldProcess)]
param(
    [ValidateRange(1, 999)]
    [int]$Number,
    [string]$AdapterName,
    # Set by the copy that restarted itself as administrator: wait for Enter before the window closes.
    [switch]$KeepOpen
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

function Test-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    return (New-Object Security.Principal.WindowsPrincipal $identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Start-Elevated {
    # A network share opened in this window is not visible to the administrator window, so run
    # a local copy of the JoinPC folder (Scripts and Config) from the temp folder.
    $kit = Split-Path -Parent $PSScriptRoot
    $local = Join-Path $env:TEMP 'LabJoinPC'
    if (Test-Path -LiteralPath $local) { Remove-Item -LiteralPath $local -Recurse -Force }
    foreach ($folder in 'Scripts', 'Config') {
        $null = New-Item -ItemType Directory -Path (Join-Path $local $folder)
        Copy-Item -Path (Join-Path (Join-Path $kit $folder) '*') -Destination (Join-Path $local $folder) -Recurse
    }
    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
        ('"{0}"' -f (Join-Path (Join-Path $local 'Scripts') 'Join-LabPC.ps1')), '-KeepOpen')
    if ($Number) { $arguments += @('-Number', [string]$Number) }
    if ($AdapterName) { $arguments += @('-AdapterName', ('"{0}"' -f $AdapterName)) }
    Start-Process -FilePath 'powershell.exe' -Verb RunAs -ArgumentList $arguments
    Write-Host 'Continue in the administrator window that has just opened.'
}

function Read-PcNumber {
    $count = [int]$Lab.PcCount
    while ($true) {
        $answer = Read-Host ('Number of this PC (1 - {0}; for example 7 for {1}07)' -f $count, $Lab.PcPrefix)
        $parsed = 0
        if ([int]::TryParse($answer.Trim(), [ref]$parsed) -and $parsed -ge 1 -and $parsed -le $count) { return $parsed }
        Write-Warning ('Type a number from 1 to {0}.' -f $count)
    }
}

function Select-LabAdapter {
    $all = @(Get-NetAdapter | Sort-Object Name)
    if ($AdapterName) {
        $named = @($all | Where-Object Name -eq $AdapterName)
        if ($named.Count -eq 0) { throw ('There is no network adapter called "{0}".' -f $AdapterName) }
        return $named[0]
    }
    $up = @($all | Where-Object { $_.Status -eq 'Up' -and $_.HardwareInterface })
    if ($up.Count -eq 0) { throw 'No connected network adapter found. Plug in the network cable and try again.' }
    if ($up.Count -eq 1) { return $up[0] }
    Write-Host 'This PC has more than one connected network adapter:'
    for ($i = 0; $i -lt $up.Count; $i++) {
        Write-Host ('  {0}. {1} ({2})' -f ($i + 1), $up[$i].Name, $up[$i].InterfaceDescription)
    }
    while ($true) {
        $answer = Read-Host 'Number of the adapter that is plugged into the lab network'
        $parsed = 0
        if ([int]::TryParse($answer.Trim(), [ref]$parsed) -and $parsed -ge 1 -and $parsed -le $up.Count) { return $up[$parsed - 1] }
        Write-Warning ('Type a number from 1 to {0}.' -f $up.Count)
    }
}

function Set-LabAddress {
    [CmdletBinding(SupportsShouldProcess)]
    param([Parameter(Mandatory)]$Adapter, [Parameter(Mandatory)][string]$Ip)
    $index = $Adapter.ifIndex
    $server = [string]$Lab.ServerIp
    # Filter with Where-Object: Get-NetIPAddress/Get-NetRoute with a filter that matches nothing is an error.
    $current = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $index -and $_.IPAddress -eq $Ip })
    if ($current.Count -gt 0) {
        Write-Host ('{0} already has {1}.' -f $Adapter.Name, $Ip)
    }
    else {
        $inUse = (New-Object System.Net.NetworkInformation.Ping).Send($Ip, 1000).Status -eq 'Success'
        if ($inUse) { throw ('Another device already answers on {0}. Check the PC number, or find that device and give it another address.' -f $Ip) }
        $what = 'fixed address {0}/24, gateway {1}' -f $Ip, $Lab.Gateway
        if ($PSCmdlet.ShouldProcess($Adapter.Name, ('Set {0}' -f $what))) {
            Set-NetIPInterface -InterfaceIndex $index -Dhcp Disabled
            @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object InterfaceIndex -eq $index) |
                Remove-NetIPAddress -Confirm:$false
            @(Get-NetRoute -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $index -and $_.DestinationPrefix -eq '0.0.0.0/0' }) |
                Remove-NetRoute -Confirm:$false
            $null = New-NetIPAddress -InterfaceIndex $index -IPAddress $Ip -PrefixLength 24 -DefaultGateway ([string]$Lab.Gateway)
            Write-Host ('{0}: {1}.' -f $Adapter.Name, $what)
        }
    }
    if ($PSCmdlet.ShouldProcess($Adapter.Name, ('Use the server {0} as DNS server' -f $server))) {
        Set-DnsClientServerAddress -InterfaceIndex $index -ServerAddresses $server
        Write-Host ('{0}: DNS server {1}.' -f $Adapter.Name, $server)
    }
}

function Wait-LabDomain {
    # The new address needs a few seconds before it can be used.
    $domain = [string]$Lab.Domain
    for ($try = 1; $try -le 10; $try++) {
        try {
            $null = Resolve-DnsName -Name $domain -Server ([string]$Lab.ServerIp) -Type A -DnsOnly -QuickTimeout
            Write-Host ('The server answers for {0}.' -f $domain)
            return
        }
        catch {
            Write-Verbose ('Try {0}: {1}' -f $try, $_.Exception.Message)   # not reachable yet: wait and try again
            Start-Sleep -Seconds 2
        }
    }
    throw ('The server {0} does not answer for {1}. Check the network cable, and that the server is on and has finished the setup steps up to "Accounts".' -f $Lab.ServerIp, $domain)
}

function Join-LabDomain {
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Name)
    $domain = [string]$Lab.Domain
    $system = Get-CimInstance -ClassName Win32_ComputerSystem
    $joined = $system.PartOfDomain -and ([string]$system.Domain -eq $domain)
    if ($joined -and $env:COMPUTERNAME -eq $Name) {
        Write-Host ('This PC is already {0} in {1}.' -f $Name, $domain)
        return $false
    }
    $action = if ($joined) { 'Rename to {0}' -f $Name } else { 'Join {0} as {1}' -f $domain, $Name }
    if (-not $PSCmdlet.ShouldProcess($env:COMPUTERNAME, $action)) { return $false }
    $user = '{0}\{1}' -f $Lab.NetBios, $Lab.AdminUser
    $credential = Get-Credential -UserName $user -Message ('Password of {0} (the lab admin account)' -f $user)
    if (-not $credential) { throw 'No password entered - nothing was changed.' }
    if ($joined) {
        Rename-Computer -NewName $Name -DomainCredential $credential -Force
    }
    else {
        $join = @{ DomainName = $domain; Credential = $credential; Force = $true }
        if ($env:COMPUTERNAME -ne $Name) { $join.NewName = $Name }
        Add-Computer @join
    }
    Write-Host ('{0}: done.' -f $action)
    return $true
}

try {
    if (-not (Test-Administrator) -and -not $WhatIfPreference) {
        Start-Elevated
        return
    }
    $count = [int]$Lab.PcCount
    if (-not $Number) { $Number = Read-PcNumber }
    if ($Number -gt $count) { throw ('PC number {0} is higher than the number of lab PCs ({1}).' -f $Number, $count) }
    if (([string]$Lab.NetworkPrefix).Split('.').Count -ne 4) { throw 'NetworkPrefix in lab.json must look like 192.168.10.' }
    $name = '{0}{1:D2}' -f $Lab.PcPrefix, $Number
    $ip = [string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + $Number)
    Write-Host ('This PC becomes {0} with the fixed address {1}.' -f $name, $ip)

    $adapter = Select-LabAdapter
    Set-LabAddress -Adapter $adapter -Ip $ip
    if ($WhatIfPreference) {
        Write-Host ('What if: check that the server {0} answers for {1}.' -f $Lab.ServerIp, $Lab.Domain)
    }
    else {
        Wait-LabDomain
    }
    if (Join-LabDomain -Name $name) {
        $null = Read-Host 'Press Enter to restart the PC now'
        Restart-Computer -Force
    }
}
catch {
    if (-not $KeepOpen) { throw }
    # The administrator window: show the error plainly, then wait (finally) so it can be read.
    Write-Host ''
    Write-Host ('Error: {0}' -f $_.Exception.Message) -ForegroundColor Red
}
finally {
    if ($KeepOpen) { $null = Read-Host 'Press Enter to close this window' }
}
