<#
.SYNOPSIS
    Shares a printer that is connected to the server (USB cable) with the lab PCs, and manages
    its print queue. Used by Lab Manager's Printers page.

.DESCRIPTION
    The printer and its driver are installed on the server by hand (the maker's software).
    Actions:
      List      - read only: the printers on the server (programs that only make files, such
                  as Microsoft Print to PDF, are left out), their state, driver, sharing, the
                  student permission and the print queue. Ends with a LABPRINTERS:{json} line.
      Share     - shares -Name as -ShareName; only lab accounts may print (Lab Students print,
                  Lab Teachers print and manage every document, Administrators manage the
                  printer); copies the driver package to <SoftwareRoot>\Printers\Drivers so the
                  PCs install the same driver; allows printing in the server's firewall from
                  FilterSubnets (the lab PCs); records the printer in Config\printers.json.
                  The startup script adds every printer in that list to each lab PC.
      Unshare   - stops sharing; the PCs remove the printer at their next restart.
      Students  - -Allow:$true or -Allow:$false: lets the student group print, or not.
      Default   - -Allow:$true makes -Name the students' default printer on the lab PCs
                  (only one printer is the default); -Allow:$false clears it.
      Pause, Resume, TestPage, CancelAll, CancelJob (-JobId) - the print queue of -Name.

.EXAMPLE
    .\Set-LabPrinter.ps1 -Action Share -Name 'Lab Printer' -ShareName LabPrinter
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('List', 'Share', 'Unshare', 'Students', 'Default', 'Pause', 'Resume', 'TestPage', 'CancelAll', 'CancelJob')]
    [string]$Action,
    [string]$Name = '',
    [string]$ShareName = '',
    [bool]$Allow = $true,
    [int]$JobId = 0
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
Import-Module PrintManagement

$ListPath = Join-Path $LabConfigDir 'printers.json'
$DriverRoot = 'Printers\Drivers'
$TeacherGroup = 'Lab Teachers'
# Ports of programs that only make files or fax, not of a printer.
$SoftwarePorts = @('PORTPROMPT:', 'FILE:', 'NUL:', 'SHRFAX:', 'XPSPORT:')
# Printer rights in SDDL (winspool access masks): manage the printer, print, manage documents.
$AceManagePrinter = '(A;;LCSWSDRCWDWO;;;{0})'
$AcePrint = '(A;;SWRC;;;{0})'
$AceManageDocuments = '(A;OIIO;RPWPSDRCWDWO;;;{0})'

function Get-RealPrinter {
    # Local printers on this server, without file and fax printers.
    return @(Get-Printer | Where-Object {
            [string]$_.Type -eq 'Local' -and [string]$_.DeviceType -eq 'Print' -and
            $SoftwarePorts -notcontains ([string]$_.PortName).ToUpperInvariant() -and
            ([string]$_.PortName) -notlike '*OneNote*'
        })
}

function Get-OnePrinter {
    param([AllowEmptyString()][string]$PrinterName)
    if (-not $PrinterName) { throw 'Name the printer (-Name).' }
    $printer = @(Get-RealPrinter | Where-Object Name -eq $PrinterName) | Select-Object -First 1
    if (-not $printer) { throw ('There is no printer called "{0}" on this server. Click Refresh on the Printers page.' -f $PrinterName) }
    return $printer
}

function Get-PrinterList {
    # Config\printers.json: the printers the lab PCs add at every start.
    if (-not (Test-Path -LiteralPath $ListPath)) { return @() }
    $data = Get-LabConfig -Name 'printers.json'
    return @($data.Printers | Where-Object { $_ })
}

function Save-PrinterList {
    param([AllowEmptyCollection()][object[]]$Entries)
    $json = ConvertTo-Json -InputObject ([pscustomobject]@{ Printers = @($Entries) }) -Depth 4
    $temp = $ListPath + '.tmp'
    Set-Content -LiteralPath $temp -Value $json -Encoding UTF8
    Move-Item -LiteralPath $temp -Destination $ListPath -Force
}

function Get-ConnectionText {
    param([string]$Port)
    if ($Port -like 'USB*' -or $Port -like 'DOT4*') { return 'USB cable' }
    if ($Port -like 'WSD*' -or $Port -like 'IP_*' -or $Port -match '^\d+\.\d+\.\d+\.\d+') { return 'Network' }
    return $Port
}

function Get-GroupSid {
    param([Parameter(Mandatory)][string]$Group)
    $found = @(Get-ADGroup -Filter ('Name -eq "{0}"' -f $Group)) | Select-Object -First 1
    if (-not $found) { return $null }
    return $found.SID.Value
}

function Get-DriverInfo {
    # The printer's driver: its version (3 or 4), and whether the PCs can install it from a copy
    # of its driver package. An inbox driver (in C:\Windows\INF) is already on every PC.
    param([Parameter(Mandatory)][string]$DriverName)
    $driver = @(Get-PrinterDriver | Where-Object { $_.Name -eq $DriverName -and [string]$_.PrinterEnvironment -eq 'Windows x64' }) | Select-Object -First 1
    if (-not $driver) {
        return [pscustomobject]@{ Version = 0; Inf = ''; Inbox = $false; Ready = $false
            Note = 'No 64-bit driver for this printer on the server. Install the newest x64 driver from the maker.' }
    }
    $inf = [string]$driver.InfPath
    $store = Join-Path $env:WINDIR 'System32\DriverStore\FileRepository'
    $inbox = $inf -and ($inf -like (Join-Path $env:WINDIR 'INF\*'))
    $packaged = $inf -and ($inf -like ($store + '\*'))
    $ready = $inbox -or ($packaged -and (Test-Path -LiteralPath $inf))
    $note = ''
    if (-not $ready) { $note = 'The driver package was not found on the server, so the PCs cannot install it. Reinstall the printer software from the maker.' }
    return [pscustomobject]@{ Version = [int]$driver.MajorVersion; Inf = $inf; Inbox = [bool]$inbox; Ready = [bool]$ready; Note = $note }
}

function Test-StudentsCanPrint {
    param([AllowEmptyString()][string]$Sddl, [AllowNull()][string]$StudentSid)
    if (-not $StudentSid) { return $false }
    if ($Sddl -match '\(A;;[A-Z]*SW[A-Z]*;;;WD\)') { return $true }   # Everyone may print (not yet shared by Lab Manager)
    return $Sddl -match ('\(A;;[A-Z]*SW[A-Z]*;;;{0}\)' -f [regex]::Escape($StudentSid))
}

function Set-LabPrinterPermission {
    # Replaces the printer's permissions: lab accounts only (no Everyone).
    param([Parameter(Mandatory)][string]$PrinterName, [Parameter(Mandatory)][bool]$Students)
    $studentSid = Get-GroupSid -Group ([string]$Lab.StudentGroup)
    if (-not $studentSid) { throw ('The group {0} does not exist. Run setup step 4 (accounts) first.' -f $Lab.StudentGroup) }
    $teacherSid = Get-GroupSid -Group $TeacherGroup
    $aces = @(
        ($AceManagePrinter -f 'BA'), ($AceManageDocuments -f 'BA'),
        ($AceManagePrinter -f 'SY'), ($AceManageDocuments -f 'SY'),
        ($AceManageDocuments -f 'CO')
    )
    if ($teacherSid) { $aces += ($AcePrint -f $teacherSid), ($AceManageDocuments -f $teacherSid) }
    if ($Students) { $aces += ($AcePrint -f $studentSid) }
    Set-Printer -Name $PrinterName -PermissionSDDL ('O:BAG:SYD:' + ($aces -join ''))
}

function Copy-DriverPackage {
    # Copies the driver package folder from the DriverStore to the share; returns the .inf path
    # relative to SoftwareRoot ('' for an inbox driver, which every PC already has).
    param([Parameter(Mandatory)]$Info, [Parameter(Mandatory)][string]$DriverName)
    if ($Info.Inbox) { return '' }
    if (-not $Info.Ready) { throw $Info.Note }
    $source = Split-Path -Parent $Info.Inf
    $folder = Join-Path $DriverRoot (Split-Path -Leaf $source)
    $target = Join-Path ([string]$Lab.SoftwareRoot) $folder
    $null = New-Item -ItemType Directory -Path $target -Force
    $ErrorActionPreference = 'Continue'
    $output = & robocopy.exe $source $target /MIR /R:1 /W:1 /NP /NJH /NJS 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ge 8) { throw ('Copying the driver to {0} failed (robocopy {1}): {2}' -f $target, $code, $output.Trim()) }
    Write-Host ('Driver "{0}" copied to {1}' -f $DriverName, $target)
    return (Join-Path $folder (Split-Path -Leaf $Info.Inf))
}

function Set-PrintFirewall {
    # The lab PCs reach the print spooler over RPC over TCP (Windows 11 22H2 and later): the
    # endpoint mapper (TCP 135) and the spooler's dynamic RPC port. Only from the lab PCs.
    $subnets = @($Lab.FilterSubnets | ForEach-Object { [string]$_ } | Where-Object { $_ })
    if ($subnets.Count -eq 0) { throw 'FilterSubnets in lab.json is empty: cannot limit printing to the lab PCs.' }
    $rules = @(
        @{ DisplayName = 'Lab - Printing from lab PCs (spooler RPC)'; Protocol = 'TCP'; LocalPort = 'RPC'; Program = '%SystemRoot%\system32\spoolsv.exe' },
        @{ DisplayName = 'Lab - Printing from lab PCs (RPC endpoint mapper)'; Protocol = 'TCP'; LocalPort = 'RPCEPMap'; Program = '%SystemRoot%\system32\svchost.exe'; Service = 'RpcSs' }
    )
    $existing = @(Get-NetFirewallRule | ForEach-Object { $_.DisplayName })
    foreach ($rule in $rules) {
        if ($existing -contains $rule.DisplayName) { Remove-NetFirewallRule -DisplayName $rule.DisplayName }
        $null = New-NetFirewallRule -Direction Inbound -Action Allow -Profile Domain -RemoteAddress $subnets @rule
    }
    Write-Host ('Firewall: printing allowed from {0}' -f ($subnets -join ', '))
}

function Write-PrinterState {
    $studentSid = Get-GroupSid -Group ([string]$Lab.StudentGroup)
    $listed = Get-PrinterList
    $printers = @()
    foreach ($printer in (Get-RealPrinter | Sort-Object Name)) {
        $full = Get-Printer -Name $printer.Name -Full
        $driver = Get-DriverInfo -DriverName ([string]$printer.DriverName)
        $entry = @($listed | Where-Object { $_.Name -eq $printer.Name }) | Select-Object -First 1
        $jobs = @()
        # Win32_PrintJob names the PC a job came from (HostPrintQueue, e.g. \\LAB-07).
        # Win32_PrintJob.Name is "<printer>, <job id>"; the printer name itself may hold a comma.
        $cimJobs = @(Get-CimInstance -ClassName Win32_PrintJob | Where-Object {
                $jobName = [string]$_.Name
                $cut = $jobName.LastIndexOf(',')
                $cut -gt 0 -and $jobName.Substring(0, $cut) -eq $printer.Name
            })
        foreach ($job in $cimJobs) {
            $submitted = ''
            if ($job.TimeSubmitted) { $submitted = ([datetime]$job.TimeSubmitted).ToString('HH:mm') }
            $jobs += [pscustomobject]@{
                Id = [int]$job.JobId
                Document = [string]$job.Document
                Pc = ([string]$job.HostPrintQueue).TrimStart('\')
                Pages = [int]$job.TotalPages
                Status = [string]$job.Status
                JobStatus = [string]$job.JobStatus
                Submitted = $submitted
            }
        }
        $printers += [pscustomobject]@{
            Name = [string]$printer.Name
            Status = [string]$printer.PrinterStatus
            Connection = Get-ConnectionText -Port ([string]$printer.PortName)
            DriverName = [string]$printer.DriverName
            DriverVersion = $driver.Version
            DriverReady = $driver.Ready
            DriverNote = $driver.Note
            Shared = [bool]$printer.Shared
            ShareName = [string]$printer.ShareName
            StudentsCanPrint = Test-StudentsCanPrint -Sddl ([string]$full.PermissionSDDL) -StudentSid $studentSid
            OnLabPcs = [bool]($entry -and $entry.Enabled)
            Default = [bool]($entry -and $entry.Enabled -and $entry.Default)
            Jobs = @($jobs)
        }
        Write-Host ('{0}: {1}, {2}, shared: {3}, {4} document(s) waiting' -f $printer.Name, $printer.PrinterStatus, $printer.PortName, $printer.Shared, $jobs.Count)
    }
    if ($printers.Count -eq 0) { Write-Host 'No printer is connected to this server.' }
    $result = [pscustomobject]@{ Server = [string]$Lab.ServerName; Printers = @($printers) }
    Write-Output ('LABPRINTERS:' + (ConvertTo-Json -InputObject $result -Compress -Depth 5))
}

function Get-Win32Printer {
    param([Parameter(Mandatory)][string]$PrinterName)
    $found = @(Get-CimInstance -ClassName Win32_Printer | Where-Object Name -eq $PrinterName) | Select-Object -First 1
    if (-not $found) { throw ('Printer "{0}" not found.' -f $PrinterName) }
    return $found
}

function Invoke-PrinterMethod {
    param([Parameter(Mandatory)][string]$PrinterName, [Parameter(Mandatory)][string]$Method)
    $result = Invoke-CimMethod -InputObject (Get-Win32Printer -PrinterName $PrinterName) -MethodName $Method
    if ($result.ReturnValue -ne 0) { throw ('{0} on "{1}" failed with code {2}.' -f $Method, $PrinterName, $result.ReturnValue) }
}

switch ($Action) {
    'List' {
        Write-PrinterState
    }
    'Share' {
        $printer = Get-OnePrinter -PrinterName $Name
        $share = $ShareName.Trim()
        if ($share -notmatch '^[A-Za-z0-9._-]{1,80}$') { throw 'The share name may use letters, digits, dot, dash and underscore (at most 80).' }
        $taken = @(Get-Printer | Where-Object { $_.Shared -and $_.ShareName -eq $share -and $_.Name -ne $printer.Name })
        if ($taken.Count -gt 0) { throw ('The share name {0} is already used by "{1}".' -f $share, $taken[0].Name) }
        $driver = Get-DriverInfo -DriverName ([string]$printer.DriverName)
        $inf = Copy-DriverPackage -Info $driver -DriverName ([string]$printer.DriverName)
        $spooler = Get-Service -Name Spooler
        if ([string]$spooler.StartType -ne 'Automatic') { Set-Service -Name Spooler -StartupType Automatic }
        if ([string]$spooler.Status -ne 'Running') { Start-Service -Name Spooler }
        Set-Printer -Name $printer.Name -Shared $true -ShareName $share -Published $false
        Set-LabPrinterPermission -PrinterName $printer.Name -Students $true
        Set-PrintFirewall
        $entries = @(Get-PrinterList | Where-Object { $_.Name -ne $printer.Name })
        $isDefault = @($entries | Where-Object { $_.Enabled -and $_.Default }).Count -eq 0
        $entries += [pscustomobject]@{
            Name = [string]$printer.Name; ShareName = $share; Enabled = $true; Default = $isDefault
            DriverName = [string]$printer.DriverName; DriverInf = $inf
        }
        Save-PrinterList -Entries $entries
        Write-Host ('"{0}" is shared as \\{1}\{2}. Lab PCs add it at their next restart.' -f $printer.Name, $Lab.ServerName, $share)
        Write-PrinterState
    }
    'Unshare' {
        $printer = Get-OnePrinter -PrinterName $Name
        Set-Printer -Name $printer.Name -Shared $false
        $entries = @(Get-PrinterList | ForEach-Object {
                if ($_.Name -eq $printer.Name) { $_.Enabled = $false; $_.Default = $false }
                $_
            })
        Save-PrinterList -Entries $entries
        Write-Host ('"{0}" is no longer shared. Lab PCs remove it at their next restart.' -f $printer.Name)
        Write-PrinterState
    }
    'Students' {
        $printer = Get-OnePrinter -PrinterName $Name
        if (-not $printer.Shared) { throw ('"{0}" is not shared yet.' -f $printer.Name) }
        Set-LabPrinterPermission -PrinterName $printer.Name -Students $Allow
        if ($Allow) { Write-Host ('Students can print on "{0}" again.' -f $printer.Name) }
        else { Write-Host ('Students cannot print on "{0}" until you allow it again.' -f $printer.Name) }
        Write-PrinterState
    }
    'Default' {
        $printer = Get-OnePrinter -PrinterName $Name
        $entries = @(Get-PrinterList)
        if ($Allow -and -not @($entries | Where-Object { $_.Name -eq $printer.Name -and $_.Enabled })) {
            throw ('Share "{0}" first.' -f $printer.Name)
        }
        foreach ($entry in $entries) {
            $entry.Default = [bool]($Allow -and $entry.Name -eq $printer.Name)
        }
        Save-PrinterList -Entries $entries
        if ($Allow) { Write-Host ('"{0}" is the default printer on the lab PCs from their next restart.' -f $printer.Name) }
        else { Write-Host 'No default printer is set on the lab PCs from their next restart.' }
        Write-PrinterState
    }
    'Pause' {
        $printer = Get-OnePrinter -PrinterName $Name
        Invoke-PrinterMethod -PrinterName $printer.Name -Method 'Pause'
        Write-Host ('Printing paused on "{0}". Documents wait in the queue.' -f $printer.Name)
        Write-PrinterState
    }
    'Resume' {
        $printer = Get-OnePrinter -PrinterName $Name
        Invoke-PrinterMethod -PrinterName $printer.Name -Method 'Resume'
        Write-Host ('Printing resumed on "{0}".' -f $printer.Name)
        Write-PrinterState
    }
    'TestPage' {
        $printer = Get-OnePrinter -PrinterName $Name
        Invoke-PrinterMethod -PrinterName $printer.Name -Method 'PrintTestPage'
        Write-Host ('Test page sent to "{0}".' -f $printer.Name)
        Write-PrinterState
    }
    'CancelAll' {
        $printer = Get-OnePrinter -PrinterName $Name
        $jobs = @(Get-PrintJob -PrinterName $printer.Name)
        foreach ($job in $jobs) {
            try { Remove-PrintJob -PrinterName $printer.Name -ID $job.Id }
            catch {
                # A document that finished printing meanwhile has left the queue: nothing to cancel.
                $still = @(Get-PrintJob -PrinterName $printer.Name | Where-Object Id -eq $job.Id)
                if ($still.Count -gt 0) { throw }
            }
        }
        Write-Host ('{0} document(s) cancelled on "{1}".' -f $jobs.Count, $printer.Name)
        Write-PrinterState
    }
    'CancelJob' {
        $printer = Get-OnePrinter -PrinterName $Name
        if ($JobId -le 0) { throw 'Name the document to cancel (-JobId).' }
        $job = @(Get-PrintJob -PrinterName $printer.Name | Where-Object Id -eq $JobId)
        if ($job.Count -eq 0) { Write-Host 'That document has already left the queue.' }
        else { Remove-PrintJob -PrinterName $printer.Name -ID $JobId; Write-Host ('Document cancelled: {0}' -f $job[0].DocumentName) }
        Write-PrinterState
    }
}
