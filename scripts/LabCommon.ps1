<#
    Shared helpers for the lab scripts. Each script loads this file with:
        . (Join-Path $PSScriptRoot 'LabCommon.ps1')
    Settings come from ..\Config\lab.json next to the Scripts folder
    (on the server: D:\Software\Config\lab.json, written by Lab Manager).
#>

$LabConfigDir = Join-Path (Split-Path -Parent $PSScriptRoot) 'Config'

function Get-LabConfig {
    param([string]$Name = 'lab.json')
    $path = Join-Path $LabConfigDir $Name
    if (-not (Test-Path -LiteralPath $path)) { throw ('Configuration file not found: {0}' -f $path) }
    return (Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json)
}

function Get-LabPcNames {
    param([Parameter(Mandatory)]$Lab)
    if ([int]$Lab.PcCount -lt 1) { throw 'PcCount in lab.json must be at least 1.' }
    return @(1..[int]$Lab.PcCount | ForEach-Object { '{0}{1:D2}' -f $Lab.PcPrefix, $_ })
}

function Get-LabPcIp {
    # The fixed address of PC number N: its entry in PcAddresses (changed in the app), otherwise
    # NetworkPrefix + (PcIpOffset + N). Same rule as LabConfig::pc_ip in the app.
    param([Parameter(Mandatory)]$Lab, [Parameter(Mandatory)][int]$Number)
    $table = $Lab.PSObject.Properties['PcAddresses']
    if ($table -and $table.Value) {
        $entry = $table.Value.PSObject.Properties[[string]$Number]
        if ($entry -and ([string]$entry.Value).Trim()) { return ([string]$entry.Value).Trim() }
    }
    return [string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + $Number)
}

function Test-LabServerSeat {
    # True when students may also use the server as a seat (ServerIsStudentSeat). lab.json files
    # from before Lab Manager 1.5.0 do not have the setting: the server was always a seat then.
    param([Parameter(Mandatory)]$Lab)
    $setting = $Lab.PSObject.Properties['ServerIsStudentSeat']
    if (-not $setting) { return $true }
    return [bool]$setting.Value
}

function Get-LabRapidTypingFolder {
    # Folder on the server for the RapidTyping classroom install (shared as RapidTyping): on the
    # same drive as SoftwareRoot, e.g. D:\RapidTyping. Same rule as LabConfig::rapid_typing_dir.
    param([Parameter(Mandatory)]$Lab)
    return (Join-Path (Split-Path -Qualifier ([string]$Lab.SoftwareRoot)) '\RapidTyping')
}

function Write-LabRemoteError {
    # Prints the errors collected by Invoke-Command -ErrorVariable, one line per PC.
    param($ErrorList)
    foreach ($err in @($ErrorList)) {
        if (-not $err) { continue }
        $pc = $err.OriginInfo.PSComputerName
        if (-not $pc) { $pc = $err.TargetObject }
        Write-Warning ('{0}: {1}' -f $pc, $err.Exception.Message)
    }
}

function Get-LabMacTable {
    # MAC addresses of the lab PCs (name -> "AA-BB-CC-DD-EE-FF"), needed to switch them on with
    # Wake-on-LAN. Get-LabStatus.ps1 records them whenever a PC is seen online.
    $path = Join-Path $LabConfigDir 'pc-mac.json'
    $table = @{}
    if (-not (Test-Path -LiteralPath $path)) { return $table }
    $data = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($data) {
        foreach ($property in $data.PSObject.Properties) { $table[$property.Name] = [string]$property.Value }
    }
    return $table
}

function Save-LabMacTable {
    param([Parameter(Mandatory)][hashtable]$Table)
    $path = Join-Path $LabConfigDir 'pc-mac.json'
    $sorted = [ordered]@{}
    foreach ($name in @($Table.Keys | Sort-Object)) { $sorted[$name] = $Table[$name] }
    # Write a new file and swap it in, so a script reading the table never sees half a file.
    $temp = $path + '.new'
    Set-Content -LiteralPath $temp -Value (ConvertTo-Json -InputObject $sorted) -Encoding UTF8
    Move-Item -LiteralPath $temp -Destination $path -Force
}

function Get-LabNeighborMac {
    # The MAC addresses the server currently knows (IPv4 address -> "AA-BB-CC-DD-EE-FF"), read
    # once from its neighbour table. Ping the PCs first so their entries are fresh.
    $table = @{}
    $entries = @(Get-NetNeighbor -AddressFamily IPv4 | Where-Object {
            $_.LinkLayerAddress -and $_.LinkLayerAddress -ne '00-00-00-00-00-00' -and
            $_.LinkLayerAddress -ne 'FF-FF-FF-FF-FF-FF' -and
            $_.State -ne 'Unreachable' -and $_.State -ne 'Incomplete'
        })
    foreach ($entry in $entries) { $table[[string]$entry.IPAddress] = ([string]$entry.LinkLayerAddress).ToUpper() }
    return $table
}
