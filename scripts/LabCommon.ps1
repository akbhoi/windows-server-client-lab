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

# MySQL password of every seat login (labNN). Students type it when Workbench asks; it is never
# saved in Workbench. Same value as LabConfig::MYSQL_SEAT_PASSWORD in the app.
$LabMySqlSeatPassword = 'password'

function Get-LabSeatNumber {
    # Seat number of a computer: N for <PcPrefix>NN (1 ... PcCount), PcCount + 1 for the server when
    # it is a student seat, 0 for any other computer.
    param([Parameter(Mandatory)]$Lab, [Parameter(Mandatory)][string]$ComputerName)
    $pattern = '^{0}(\d+)$' -f [regex]::Escape([string]$Lab.PcPrefix)
    if ($ComputerName -match $pattern) {
        $number = [int]$Matches[1]
        if ($number -ge 1 -and $number -le [int]$Lab.PcCount) { return $number }
        return 0
    }
    if ($ComputerName -eq [string]$Lab.ServerName -and (Test-LabServerSeat -Lab $Lab)) { return [int]$Lab.PcCount + 1 }
    return 0
}

function Get-LabDefaultProfilePath {
    # The Default user profile (C:\Users\Default): Windows copies it into every new profile.
    $key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList'
    $path = [Environment]::ExpandEnvironmentVariables([string](Get-ItemProperty -LiteralPath $key).Default)
    if (-not $path -or -not (Test-Path -LiteralPath $path)) { throw ('Default user profile not found ({0}).' -f $path) }
    return $path
}

function Get-LabWorkbenchConnectionName {
    # Name of seat N's saved Workbench connection; the desktop shortcut opens it by this name.
    param([Parameter(Mandatory)][ValidateRange(1, 99)][int]$Seat)
    return ('My database (lab{0:D2})' -f $Seat)
}

function Get-LabWorkbenchXml {
    # MySQL Workbench's saved connections file (%APPDATA%\MySQL\Workbench\connections.xml) with one
    # connection: seat N's login labNN on the lab MySQL server (ServerIp, port 3306), default schema
    # labNN. No password is stored, so Workbench asks for it on every connect.
    param([Parameter(Mandatory)]$Lab, [Parameter(Mandatory)][ValidateRange(1, 99)][int]$Seat)
    $login = 'lab{0:D2}' -f $Seat
    $hostName = [System.Security.SecurityElement]::Escape(([string]$Lab.ServerIp).Trim())
    if (-not $hostName) { throw 'ServerIp in lab.json is empty.' }
    # A fixed id per seat, so the file is the same at every start and is only rewritten when it changed.
    $id = '6c61622d-6d79-4573-716c-0000000000{0:D2}' -f $Seat
    return @(
        '<?xml version="1.0"?>',
        '<data grt_format="2.0">',
        '  <value _ptr_="0x10000001" type="list" content-type="object" content-struct-name="db.mgmt.Connection">',
        ('    <value type="object" struct-name="db.mgmt.Connection" id="{0}" struct-checksum="0x96ba47d8">' -f $id),
        '      <link type="object" struct-name="db.mgmt.Driver" key="driver">com.mysql.rdbms.mysql.driver.native</link>',
        ('      <value type="string" key="hostIdentifier">Mysql@{0}:3306</value>' -f $hostName),
        '      <value type="int" key="isDefault">0</value>',
        '      <value _ptr_="0x10000002" type="dict" key="modules"/>',
        '      <value _ptr_="0x10000003" type="dict" key="parameterValues">',
        ('        <value type="string" key="hostName">{0}</value>' -f $hostName),
        '        <value type="int" key="port">3306</value>',
        ('        <value type="string" key="schema">{0}</value>' -f $login),
        ('        <value type="string" key="userName">{0}</value>' -f $login),
        '      </value>',
        ('      <value type="string" key="name">{0}</value>' -f (Get-LabWorkbenchConnectionName -Seat $Seat)),
        '    </value>',
        '  </value>',
        '</data>'
    ) -join "`r`n"
}

function Set-LabWorkbenchConnection {
    # Writes the seat's Workbench connection into the profile folder $ProfilePath. Returns $true
    # when the file was written, $false when it was already the same. -OnlyIfMissing keeps a file
    # that exists (connections the user saved in a profile that is not reset).
    param([Parameter(Mandatory)]$Lab, [Parameter(Mandatory)][int]$Seat,
        [Parameter(Mandatory)][string]$ProfilePath, [switch]$OnlyIfMissing)
    $folder = Join-Path $ProfilePath 'AppData\Roaming\MySQL\Workbench'
    $file = Join-Path $folder 'connections.xml'
    $exists = Test-Path -LiteralPath $file
    if ($exists -and $OnlyIfMissing) { return $false }
    $xml = Get-LabWorkbenchXml -Lab $Lab -Seat $Seat
    if ($exists -and (Get-Content -LiteralPath $file -Raw) -eq $xml) { return $false }
    $null = New-Item -ItemType Directory -Path $folder -Force
    # No BOM: Workbench's XML reader (libxml2) does not need one, and the content is ASCII.
    [System.IO.File]::WriteAllText($file, $xml, (New-Object System.Text.ASCIIEncoding))
    return $true
}

function Get-LabPathWithFolder {
    # PATH text $Path with $Folder at the end unless it is there already. Entries inside $Replace
    # (e.g. Program Files\MySQL) other than $Folder are taken out, and empty entries dropped; all
    # other entries are kept unchanged (unexpanded). Compared case-insensitively, after expanding
    # %VARIABLES% and ignoring a trailing backslash.
    param([string]$Path, [Parameter(Mandatory)][string]$Folder, [Parameter(Mandatory)][string]$Replace)
    $prefix = $Replace.TrimEnd('\') + '\'
    $target = $Folder.TrimEnd('\')
    $kept = New-Object System.Collections.Generic.List[string]
    $present = $false
    foreach ($entry in ([string]$Path).Split(';')) {
        if (-not $entry.Trim()) { continue }
        $expanded = [Environment]::ExpandEnvironmentVariables($entry.Trim()).TrimEnd('\')
        if ($expanded -eq $target) { $present = $true }
        elseif ($expanded.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
        $kept.Add($entry)
    }
    if (-not $present) { $kept.Add($target) }
    return ($kept -join ';')
}

function Add-LabMySqlPath {
    # Puts the folder of the MySQL command-line client (mysql.exe) in the system PATH, so "mysql"
    # works in every new command prompt. Uses MySQL Server's bin folder (newest version), or else
    # the MySQL Workbench folder, which has its own mysql.exe. Other folders under Program
    # Files\MySQL in PATH (an older version) are taken out; every other entry is kept as it was.
    # Returns Folder and Changed, or $null when no mysql.exe is installed.
    $root = Join-Path $env:ProgramFiles 'MySQL'
    if (-not (Test-Path -LiteralPath $root)) { return $null }
    $found = @()
    foreach ($pattern in 'MySQL Server*', 'MySQL Workbench*') {
        # Ordered by the version in the folder name (9.1 before 10.0, 8.0.9 before 8.0.11), not alphabetically.
        $found = @(Get-ChildItem -LiteralPath $root -Directory | Where-Object { $_.Name -like $pattern } |
            Sort-Object { if ($_.Name -match '\d+\.\d+(\.\d+){0,2}') { [version]$Matches[0] } else { [version]'0.0' } }, Name |
            ForEach-Object { (Join-Path $_.FullName 'bin\mysql.exe'), (Join-Path $_.FullName 'mysql.exe') } |
            Where-Object { Test-Path -LiteralPath $_ })
        if ($found.Count -gt 0) { break }
    }
    if ($found.Count -eq 0) { return $null }
    $folder = Split-Path -Parent $found[-1]

    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
    if (-not $key) { throw 'The system environment variables key was not found in the registry.' }
    try {
        # Unexpanded, so entries like %SystemRoot%\system32 stay variables.
        $old = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $new = Get-LabPathWithFolder -Path $old -Folder $folder -Replace $root
        $changed = ($new -ne $old)
        if ($changed) { $key.SetValue('Path', $new, [Microsoft.Win32.RegistryValueKind]::ExpandString) }
    }
    finally { $key.Close() }
    return [pscustomobject]@{ Folder = $folder; Changed = $changed }
}

function Get-LabRapidTypingFolder {
    # Folder on the server for the RapidTyping classroom install (shared as RapidTyping): on the
    # same drive as SoftwareRoot, e.g. D:\RapidTyping. Same rule as LabConfig::rapid_typing_dir.
    param([Parameter(Mandatory)]$Lab)
    return (Join-Path (Split-Path -Qualifier ([string]$Lab.SoftwareRoot)) '\RapidTyping')
}

function Get-LabCustomScriptsFolder {
    # Folder on the server with the teacher's own scripts (Custom scripts page), one subfolder per
    # script: on the same drive as SoftwareRoot, e.g. D:\LabScripts. Not shared, and only
    # Administrators and SYSTEM may read it. Same rule as LabConfig::custom_scripts_dir.
    param([Parameter(Mandatory)]$Lab)
    return (Join-Path (Split-Path -Qualifier ([string]$Lab.SoftwareRoot)) '\LabScripts')
}

function Get-LabBackupFolder {
    # Folder on the server for backup files (Backup page): on the same drive as SoftwareRoot, e.g.
    # D:\Backups. Not shared, only Administrators and SYSTEM may read it. Same rule as
    # backup::backups_dir in the app.
    param([Parameter(Mandatory)]$Lab)
    return (Join-Path (Split-Path -Qualifier ([string]$Lab.SoftwareRoot)) '\Backups')
}

function Assert-LabInFolder {
    # Throws unless $Path is a folder strictly inside $Folder (no .. tricks), and returns its full path.
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Folder)
    $full = [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
    $root = [System.IO.Path]::GetFullPath($Folder).TrimEnd('\') + '\'
    if (-not $full.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw ('{0} is not inside {1}.' -f $Path, $Folder)
    }
    return $full
}

function Set-LabAdminOnlyAcl {
    # Only Administrators and SYSTEM (by SID: names depend on the Windows language) may use $Path.
    param([Parameter(Mandatory)][string]$Path)
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetAccessRuleProtection($true, $false)
    foreach ($rule in @($acl.Access)) { $null = $acl.RemoveAccessRule($rule) }
    foreach ($sid in 'S-1-5-32-544', 'S-1-5-18') {
        $identity = New-Object System.Security.Principal.SecurityIdentifier($sid)
        $acl.AddAccessRule((New-Object System.Security.AccessControl.FileSystemAccessRule($identity, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
    }
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Invoke-LabNative {
    # Runs a program and returns its output; throws with the output when the exit code is not 0.
    param([Parameter(Mandatory)][string]$Path, [string[]]$Arguments)
    $ErrorActionPreference = 'Continue'   # PS 5.1 turns stderr lines into errors under Stop
    $output = & $Path @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('{0} {1} failed (exit code {2}): {3}' -f (Split-Path -Leaf $Path), ($Arguments -join ' '), $code, $output.Trim()) }
    return $output
}

function Set-LabDnsForwarder {
    # Points Windows DNS at the given forwarders. Safe to run again: nothing changes when they are
    # already set. Set-DnsServerForwarder only says "Failed to reset forwarders" when the DNS
    # server refuses, so on failure the same change is tried with dnscmd, whose error names the reason.
    param([Parameter(Mandatory)][string[]]$IPAddress, [Parameter(Mandatory)][bool]$UseRootHint)
    $ready = $false
    for ($try = 1; $try -le 30 -and -not $ready; $try++) {
        try { $current = Get-DnsServerForwarder; $ready = $true }
        catch {
            # The DNS service may still be starting after a restart: wait and ask again.
            Write-Verbose ('Windows DNS not answering yet: {0}' -f $_.Exception.Message)
            Start-Sleep -Seconds 1
        }
    }
    if (-not $ready) { throw 'Windows DNS (service DNS) does not answer. Check that the DNS Server service is running.' }
    $have = @($current.IPAddress | ForEach-Object { $_.IPAddressToString })
    $want = @($IPAddress | ForEach-Object { [string]$_ })
    if ((($have -join ',') -eq ($want -join ',')) -and ([bool]$current.UseRootHint -eq $UseRootHint)) {
        Write-Host ('Windows DNS already forwards to {0}.' -f ($want -join ', '))
        return
    }
    try {
        Set-DnsServerForwarder -IPAddress $want -UseRootHint $UseRootHint
    }
    catch {
        Write-Warning ('Set-DnsServerForwarder: {0} Trying dnscmd.' -f $_.Exception.Message)
        $mode = '/Slave'   # /Slave = forwarders only, no root hints
        if ($UseRootHint) { $mode = '/NoSlave' }
        $null = Invoke-LabNative -Path (Join-Path $env:SystemRoot 'System32\dnscmd.exe') -Arguments (@('/ResetForwarders') + $want + @($mode))
    }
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
