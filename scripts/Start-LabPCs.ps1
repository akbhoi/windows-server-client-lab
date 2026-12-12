<#
.SYNOPSIS
    Switches lab PCs on with Wake-on-LAN (all of them, or the ones named).

.DESCRIPTION
    Sends "magic packets" from the server to the lab network (UDP ports 9 and 7, to the
    network's broadcast address and to 255.255.255.255), three times per PC.
    Needs the MAC address of each PC: Get-LabStatus.ps1 (Refresh status on the PCs page) records
    it whenever a PC is online, in Config\pc-mac.json. A PC that was never seen online cannot be
    switched on yet.
    The PC itself must allow it: Wake-on-LAN on in the BIOS/UEFI, ErP / deep sleep off, a network
    cable (not Wi-Fi). The lab startup script turns on "Wake on Magic Packet" in Windows and the
    lab Group Policy turns Fast Startup off.

.EXAMPLE
    .\Start-LabPCs.ps1                          # all lab PCs
.EXAMPLE
    .\Start-LabPCs.ps1 -ComputerName LAB-07     # one PC
#>
[CmdletBinding()]
param([string[]]$ComputerName)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }

function ConvertTo-MacBytes {
    param([Parameter(Mandatory)][string]$Mac)
    $hex = $Mac -replace '[-:\.\s]', ''
    if ($hex -notmatch '^[0-9A-Fa-f]{12}$') { throw ('"{0}" is not a MAC address.' -f $Mac) }
    return [byte[]](0..5 | ForEach-Object { [Convert]::ToByte($hex.Substring($_ * 2, 2), 16) })
}

function New-MagicPacket {
    # 6 bytes 0xFF, then the MAC address 16 times (102 bytes).
    param([Parameter(Mandatory)][byte[]]$MacBytes)
    $packet = New-Object byte[] 102
    for ($i = 0; $i -lt 6; $i++) { $packet[$i] = 0xFF }
    for ($i = 1; $i -le 16; $i++) { [Array]::Copy($MacBytes, 0, $packet, $i * 6, 6) }
    return , $packet
}

function Get-LabBroadcast {
    # The directed broadcast address of the lab network, from the server's own address and
    # prefix length. Get-NetIPAddress -IPAddress errors when nothing matches, so filter afterwards.
    $serverIp = [string]$Lab.ServerIp
    $address = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $serverIp) | Select-Object -First 1
    if (-not $address) { throw ('This computer does not have the server address {0}. Run this on the lab server.' -f $serverIp) }
    $ipBytes = [System.Net.IPAddress]::Parse($serverIp).GetAddressBytes()
    $prefix = [int]$address.PrefixLength
    $broadcast = New-Object byte[] 4
    for ($i = 0; $i -lt 4; $i++) {
        $bits = [math]::Max(0, [math]::Min(8, $prefix - ($i * 8)))
        $mask = [byte]((0xFF -shl (8 - $bits)) -band 0xFF)
        $broadcast[$i] = [byte]($ipBytes[$i] -bor ((-bnot $mask) -band 0xFF))
    }
    return (New-Object System.Net.IPAddress (, $broadcast))
}

$macs = Get-LabMacTable
$targets = @()
$unknown = @()
foreach ($pc in $ComputerName) {
    if ($macs.ContainsKey($pc) -and $macs[$pc]) { $targets += $pc } else { $unknown += $pc }
}
if ($targets.Count -eq 0) {
    throw ('No MAC address known for {0}. Switch the PC(s) on by hand once and press Refresh status, then this works.' -f ($unknown -join ', '))
}

$broadcast = Get-LabBroadcast
# Send from the server's lab address, so the packets leave on the lab network card even when
# the server has a second address (AdGuard Home).
$local = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse([string]$Lab.ServerIp)), 0
$client = New-Object System.Net.Sockets.UdpClient $local
try {
    $client.EnableBroadcast = $true
    $destinations = @()
    foreach ($port in 9, 7) {
        $destinations += New-Object System.Net.IPEndPoint $broadcast, $port
        $destinations += New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Broadcast), $port
    }
    foreach ($round in 1..3) {
        foreach ($pc in $targets) {
            $packet = New-MagicPacket -MacBytes (ConvertTo-MacBytes -Mac $macs[$pc])
            foreach ($destination in $destinations) {
                # One failed destination (e.g. no route to 255.255.255.255) must not stop the others.
                try { $null = $client.Send($packet, $packet.Length, $destination) }
                catch { Write-Warning ('{0}: could not send to {1}: {2}' -f $pc, $destination, $_.Exception.Message) }
            }
        }
        Start-Sleep -Milliseconds 300
    }
}
finally {
    $client.Close()
}

foreach ($pc in ($targets | Sort-Object)) { Write-Host ('{0}: switch-on signal sent ({1})' -f $pc, $macs[$pc]) }
if ($unknown.Count -gt 0) {
    Write-Warning ('No MAC address known yet, not switched on: {0}. Switch them on by hand once and press Refresh status.' -f ($unknown -join ', '))
}
Write-Host ('Switch-on signal sent to {0} PC(s) via {1}. PCs take about a minute to start; PCs whose BIOS has Wake-on-LAN off stay off.' -f $targets.Count, $broadcast)
