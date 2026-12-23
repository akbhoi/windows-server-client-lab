<#
.SYNOPSIS
    Runs the startup script's printer step against a printer that is shared but not there.

.DESCRIPTION
    Adds and removes a printer, its driver and the PC's printer connections, so it runs only on a
    throwaway PC: GitHub's Windows machine, or with -ThrowawayPc on a test VM.
#>
param([switch]$ThrowawayPc)
$ErrorActionPreference = 'Stop'
if (-not $ThrowawayPc -and $env:GITHUB_ACTIONS -ne 'true') { throw 'This test changes the PC it runs on. Use a test VM and -ThrowawayPc.' }
. (Join-Path $PSScriptRoot 'TestLab.ps1')

$root = New-TestLab -Settings @{ ServerName = $env:COMPUTERNAME }
. (Join-Path (Join-Path $root 'Scripts') 'LabCommon.ps1')
$LabConfigDir = Join-Path $root 'Config'
. (Import-StartupFunction -Root $root)
$Lines = New-Object System.Collections.Generic.List[string]
function Write-Log { param([string]$Message) $Lines.Add($Message); Write-Host ('log     {0}' -f $Message) }
function Save-Printer {
    param([Parameter(Mandatory)][string]$ShareName, [Parameter(Mandatory)][string]$DriverName, [bool]$Enabled = $true)
    $list = @{ Printers = @(@{ Name = 'Test'; ShareName = $ShareName; Enabled = $Enabled; Default = $Enabled; DriverName = $DriverName; DriverInf = '' }) }
    [IO.File]::WriteAllText((Join-Path $LabConfigDir 'printers.json'), (ConvertTo-Json -InputObject $list -Depth 4))
    $Lines.Clear()
}
function Test-NoProblem { return @($Lines | Where-Object { $_ -match '^(ERROR|FATAL|WARNING)' }).Count -eq 0 }

$Lab = Get-LabConfig
$Share = Join-Path $root 'Share'
$null = New-Item -ItemType Directory -Path $Share -Force
if ((Get-Service -Name Spooler).Status -ne 'Running') { Set-Service -Name Spooler -StartupType Automatic; Start-Service -Name Spooler }
$driver = 'Generic / Text Only'
Write-Host ('Windows {0}; drivers: {1}' -f [Environment]::OSVersion.Version, (@(Get-PrinterDriver | ForEach-Object Name) -join ', '))
Add-PrinterDriver -Name $driver
# Nothing listens at this address, like a printer that is switched off.
Add-PrinterPort -Name 'LabTestPort' -PrinterHostAddress '127.0.0.9'
Add-Printer -Name 'Lab test printer' -DriverName $driver -PortName 'LabTestPort' -Shared -ShareName 'LabTest'

Save-Printer -ShareName 'LabTest' -DriverName $driver
Sync-LabPrinters
Test-That 'a printer that is switched off is no problem' (Test-NoProblem)
Test-That 'it is added all the same' (@($Lines | Where-Object { $_ -like 'PRINTER  added*' }).Count -eq 1)
$Lines.Clear()
Sync-LabPrinters
Test-That 'the next start finds it' (@($Lines | Where-Object { $_ -like 'OK*' }).Count -eq 1)

Save-Printer -ShareName 'NotThere' -DriverName $driver
Sync-LabPrinters
Test-That 'a share that is not there is no problem' (Test-NoProblem)

Save-Printer -ShareName 'LabTest' -DriverName 'No such driver'
Sync-LabPrinters
Test-That 'a driver that is not there is no problem, and the log tells it' ((Test-NoProblem) -and
    @($Lines | Where-Object { $_ -like 'PRINTER*not added now*' }).Count -eq 1)

Save-Printer -ShareName 'LabTest' -DriverName $driver -Enabled $false
Sync-LabPrinters
Test-That 'printers that are no longer shared are removed' ((Test-NoProblem) -and @(Get-PrinterConnection).Count -eq 0)
Complete-Test
