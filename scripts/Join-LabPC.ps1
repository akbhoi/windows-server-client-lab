<#
.SYNOPSIS
    Run once on each student PC: gives the PC its fixed lab address and its lab name, and
    joins it to the lab domain.

.DESCRIPTION
    Lab Manager puts this script, with LabCommon.ps1, lab.json and "Join this PC.cmd", in the
    JoinPC folder of the Software share. Copy that folder to a USB stick, or open
    \\<server address>\Software\JoinPC on the PC, and double-click "Join this PC.cmd".

    The script asks for the PC number (7 = LAB-07) and then:
      1. sets the fixed address from lab.json (Get-LabPcIp), e.g. 192.168.10.107,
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

function Read-LabAnswer {
    # Read-Host returns nothing when the input has ended (no keyboard): stop instead of asking forever.
    param([Parameter(Mandatory)][string]$Prompt)
    $answer = Read-Host $Prompt
    if ($null -eq $answer) { throw 'No answer typed - nothing was changed.' }
    return $answer.Trim()
}

function Read-PcNumber {
    $count = [int]$Lab.PcCount
    while ($true) {
        $answer = Read-LabAnswer ('Number of this PC (1 - {0}; for example 7 for {1}07)' -f $count, $Lab.PcPrefix)
        $parsed = 0
        if ([int]::TryParse($answer, [ref]$parsed) -and $parsed -ge 1 -and $parsed -le $count) { return $parsed }
        Write-Warning ('Type a number from 1 to {0}.' -f $count)
    }
}

function Confirm-LabChoice {
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Question)
    while ($true) {
        $answer = Read-LabAnswer ('{0} Type Y for yes or N for no' -f $Question)
        if ($answer -eq 'y' -or $answer -eq 'yes') { return $true }
        if ($answer -eq 'n' -or $answer -eq 'no') { return $false }
        Write-Warning 'Type Y or N.'
    }
}

function Test-LabAddressInUse {
    # Another device on the address? Lab PCs answer ping only from the server (firewall), so the
    # ARP entry counts too: a device that is switched on answers ARP even when it ignores ping.
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Ip)
    $own = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $Ip)
    if ($own.Count -gt 0) { return $false }
    if ((New-Object System.Net.NetworkInformation.Ping).Send($Ip, 1000).Status -eq 'Success') { return $true }
    $neighbor = @(Get-NetNeighbor -AddressFamily IPv4 | Where-Object { $_.IPAddress -eq $Ip -and $_.State -eq 'Reachable' })
    return ($neighbor.Count -gt 0)
}

function Get-LabNameOwner {
    # The address the lab DNS has for this PC name: another PC already joined under this name?
    # Returns the address, '' when the name is free, $null when the server cannot be asked yet.
    param([Parameter(Mandatory)][string]$Name)
    try {
        $records = @(Resolve-DnsName -Name ('{0}.{1}' -f $Name, $Lab.Domain) -Server ([string]$Lab.ServerIp) -Type A -DnsOnly -QuickTimeout -ErrorAction Stop |
                Where-Object Type -eq 'A')
        return (($records | ForEach-Object { $_.IPAddress }) -join ', ')
    }
    catch {
        if ($_.FullyQualifiedErrorId -like 'DNS_ERROR_RCODE_NAME_ERROR*') { return '' }   # name not in the domain yet
        Write-Verbose ('DNS check not possible yet: {0}' -f $_.Exception.Message)
        return $null
    }
}

function Assert-LabNameFree {
    # The name check that Select-LabPc could not do before the address change (server not
    # reachable from the old address). Stops before joining if the user does not confirm.
    param([Parameter(Mandatory)][string]$Name)
    $owner = Get-LabNameOwner -Name $Name
    if (-not $owner -or $env:COMPUTERNAME -eq $Name) { return }
    Write-Warning ('{0} is already in the domain (address {1}). Joining takes over that name: the other PC called {0} would stop working in the domain.' -f $Name, $owner)
    if (-not (Confirm-LabChoice -Question 'Join anyway?')) {
        throw ('Stopped before joining. This PC keeps its new address; run Join this PC again with the right number.')
    }
}

function Select-LabPc {
    # Asks for the PC number (unless -Number was given), shows name and address with the checks
    # that need no change on this PC, and asks for confirmation. Returns the confirmed number.
    [OutputType([int])]
    param([int]$Given)
    $count = [int]$Lab.PcCount
    $pcNumber = $Given
    while ($true) {
        if (-not $pcNumber) { $pcNumber = Read-PcNumber }
        if ($pcNumber -gt $count) { throw ('PC number {0} is higher than the number of lab PCs ({1}).' -f $pcNumber, $count) }
        $name = '{0}{1:D2}' -f $Lab.PcPrefix, $pcNumber
        $ip = Get-LabPcIp -Lab $Lab -Number $pcNumber
        Write-Host ''
        Write-Host ('This PC becomes {0} with the fixed address {1}.' -f $name, $ip)
        if (Test-LabAddressInUse -Ip $ip) {
            $problem = 'Another device already uses {0}. Check the PC number, or find that device and give it another address.' -f $ip
            if ($Given) { throw $problem }
            Write-Warning $problem
            $pcNumber = 0
            continue
        }
        $owner = Get-LabNameOwner -Name $name
        $script:NameChecked = ($null -ne $owner)
        if ($null -eq $owner) {
            Write-Host ('(The server cannot be asked yet whether {0} is already in use; that is checked before joining.)' -f $name)
        }
        elseif ($owner -and $env:COMPUTERNAME -ne $name) {
            Write-Warning ('{0} is already in the domain (address {1}). Continue only if this PC replaces it: the other PC called {0} would stop working in the domain.' -f $name, $owner)
        }
        if (Confirm-LabChoice -Question 'Is this right?') { return $pcNumber }
        if ($Given) { throw 'Stopped - nothing was changed.' }
        $pcNumber = 0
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
        $answer = Read-LabAnswer 'Number of the adapter that is plugged into the lab network'
        $parsed = 0
        if ([int]::TryParse($answer, [ref]$parsed) -and $parsed -ge 1 -and $parsed -le $up.Count) { return $up[$parsed - 1] }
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
        $what = 'fixed address {0}/24, gateway {1}' -f $Ip, $Lab.Gateway
        if ($PSCmdlet.ShouldProcess($Adapter.Name, ('Set {0}' -f $what))) {
            try {
                Set-NetIPInterface -InterfaceIndex $index -Dhcp Disabled
                # Old addresses and default routes go from the saved (persistent) settings too:
                # a saved default route left over from an earlier fixed address makes
                # New-NetIPAddress -DefaultGateway fail.
                @(Get-NetIPAddress -PolicyStore PersistentStore | Where-Object { $_.InterfaceIndex -eq $index -and $_.AddressFamily -eq 'IPv4' }) |
                    Remove-NetIPAddress -Confirm:$false
                @(Get-NetRoute -PolicyStore PersistentStore | Where-Object { $_.InterfaceIndex -eq $index -and $_.DestinationPrefix -eq '0.0.0.0/0' }) |
                    Remove-NetRoute -Confirm:$false
                @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object InterfaceIndex -eq $index) |
                    Remove-NetIPAddress -Confirm:$false
                @(Get-NetRoute -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $index -and $_.DestinationPrefix -eq '0.0.0.0/0' }) |
                    Remove-NetRoute -Confirm:$false
                $null = New-NetIPAddress -InterfaceIndex $index -IPAddress $Ip -PrefixLength 24 -DefaultGateway ([string]$Lab.Gateway)
            }
            catch {
                # Do not leave the PC without any address: go back to an address from the router,
                # so the network works again and this can simply be run again.
                $failure = $_.Exception.Message
                @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $index -and $_.PrefixOrigin -eq 'Manual' }) |
                    Remove-NetIPAddress -Confirm:$false
                Set-NetIPInterface -InterfaceIndex $index -Dhcp Enabled
                Set-DnsClientServerAddress -InterfaceIndex $index -ResetServerAddresses
                throw ('Could not set the fixed address ({0}). {1} gets its address from the router again; run Join this PC once more.' -f $failure, $Adapter.Name)
            }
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
    if (([string]$Lab.NetworkPrefix).Split('.').Count -ne 4) { throw 'NetworkPrefix in lab.json must look like 192.168.10.' }
    $pcNumber = Select-LabPc -Given $Number
    $name = '{0}{1:D2}' -f $Lab.PcPrefix, $pcNumber
    $ip = Get-LabPcIp -Lab $Lab -Number $pcNumber

    $adapter = Select-LabAdapter
    Set-LabAddress -Adapter $adapter -Ip $ip
    if ($WhatIfPreference) {
        Write-Host ('What if: check that the server {0} answers for {1}.' -f $Lab.ServerIp, $Lab.Domain)
    }
    else {
        Wait-LabDomain
        if (-not $script:NameChecked) { Assert-LabNameFree -Name $name }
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
