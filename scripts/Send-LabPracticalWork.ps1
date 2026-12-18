<#
.SYNOPSIS
    Copies a student's earlier practical work back to a lab PC (run by the Lab Manager service).

.DESCRIPTION
    A practical can run over several classes (Resume in Lab Manager). When a student checks in
    for a later class, on any PC, the service finds their last collected file on the server
    (under <drive>\LabWork) and runs this script to copy it, over WinRM, to
    <StudentFiles>\Practical\<Id>\<Name> on that PC, where Lab Client opens it.
    A file that is already there is left as it is: the student's work on the PC is never
    overwritten.
    Prints one line for Lab Manager:
      LABRETURN:{"Pc":"LAB-07","Ok":true,"Error":""}
    A PC that is off or does not answer gets "Ok":false with the reason; the script itself
    still ends without an error.

.EXAMPLE
    .\Send-LabPracticalWork.ps1 -Id 2026-12-15_104000_Spreadsheet-3 -Pc LAB-07 -Source 'D:\LabWork\Practicals\2026-12-15 Spreadsheet 3\9 A-23 ASHA VERMA (LAB-03)\Spreadsheet 3_9 A_23_ASHA VERMA.ods' -Name 'Spreadsheet 3_9 A_23_ASHA VERMA.ods'
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_-]{1,64}$')][string]$Id,
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9-]{1,15}$')][string]$Pc,
    [Parameter(Mandatory)][string]$Source,
    # The file name Lab Client expects for today's check-in: no folders.
    [Parameter(Mandatory)][ValidatePattern('^[\p{L}\p{M}0-9 ._-]{1,200}$')][string]$Name
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

function Write-Returned {
    param([bool]$Ok, [string]$Problem)
    $line = [ordered]@{ Pc = $Pc; Ok = $Ok; Error = $Problem }
    Write-Output ('LABRETURN:' + ($line | ConvertTo-Json -Compress))
}

$drive = Split-Path -Qualifier ([string]$Lab.SoftwareRoot)
$workRoot = Join-Path $drive 'LabWork'
$session = $null
try {
    if ($Name -match '^\.+$') { throw ('"{0}" is not a file name.' -f $Name) }
    $sourceFull = [System.IO.Path]::GetFullPath($Source)
    $null = Assert-LabInFolder -Path (Split-Path -Parent $sourceFull) -Folder $workRoot
    if (-not (Test-Path -LiteralPath $sourceFull -PathType Leaf)) { throw ('The collected file is missing: {0}' -f $sourceFull) }
    $remoteFolder = Join-Path (Join-Path ([string]$Lab.StudentFiles) 'Practical') $Id
    $remoteFile = Join-Path $remoteFolder $Name
    $session = New-PSSession -ComputerName $Pc
    $exists = Invoke-Command -Session $session -ArgumentList $remoteFolder, $remoteFile -ScriptBlock {
        param([string]$Folder, [string]$File)
        $ErrorActionPreference = 'Stop'
        if (-not (Test-Path -LiteralPath $Folder)) { $null = New-Item -ItemType Directory -Path $Folder -Force }
        return (Test-Path -LiteralPath $File)
    }
    if ($exists) {
        Write-Host ('{0}: {1} is already on the PC; left as it is.' -f $Pc, $Name)
    }
    else {
        Copy-Item -ToSession $session -LiteralPath $sourceFull -Destination $remoteFile
        Write-Host ('{0}: copied {1} back for the next class.' -f $Pc, $Name)
    }
    Write-Returned -Ok $true -Problem ''
}
catch {
    Write-Returned -Ok $false -Problem $_.Exception.Message
}
finally {
    if ($session) { Remove-PSSession -Session $session }
}
