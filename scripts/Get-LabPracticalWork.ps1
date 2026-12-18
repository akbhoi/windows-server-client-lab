<#
.SYNOPSIS
    Collects the students' practical files from the lab PCs (run by the Lab Manager service).

.DESCRIPTION
    Lab Client keeps each student's practical file in <StudentFiles>\Practical\<Id> on the PC.
    For every -Seat ('LAB-07=9 A-23 ASHA VERMA', or 'LAB-07=' when nobody checked in) this
    script opens a remoting session to the PC and copies the files of that folder to
    <Folder>\<who> (<PC>)\ on the server. Office's owner files (~$...) and LibreOffice's lock
    files (.~lock...#) are left out. For the PCs named in -Final it also reports whether the
    file was still open in its program (so the copy may miss the last changes).
    For the PCs named in -Remove (after Submit, or at the end) the PC's copies are deleted once
    the server's copy has the same SHA-256, unless a file is still open; checkin.json stays, so
    Lab Client still knows the student checked in. All PCs sign in as the same student account,
    so this keeps the next student from opening the work.
    Files Lab Client moved to the Earlier subfolder (left from an earlier class that could not
    be collected) are copied to <Folder>\Earlier (<PC>)\ and then deleted from the PC.
    The collected folder is readable by administrators only.
    With -Kind Exam the PC folder is <StudentFiles>\Exam\<Id> and <Folder> must be under
    <drive>\Exams; -Manifest then writes <Folder>\collected.csv (size, time, SHA-256 per file).
    Prints one line per PC for Lab Manager:
      LABCOLLECT:{"Pc":"LAB-07","Ok":true,"Files":1,"Open":false,"Error":""}
    A PC that is off or does not answer gets "Ok":false with the reason; the script itself
    still ends without an error, so the other PCs are reported.

.EXAMPLE
    .\Get-LabPracticalWork.ps1 -Id 2026-12-15_104000_Spreadsheet-3 -Folder 'D:\LabWork\Practicals\2026-12-15 Spreadsheet 3' -Seat 'LAB-07=9 A-23 ASHA VERMA'
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_-]{1,64}$')][string]$Id,
    [Parameter(Mandatory)][string]$Folder,
    [Parameter(Mandatory)][string[]]$Seat,
    [string[]]$Final = @(),
    # Delete the PC's copies after a verified copy (Submit, or the end of the class).
    [string[]]$Remove = @(),
    # Exam: the PC folder is <StudentFiles>\Exam\<Id> and the work goes under <drive>\Exams.
    [ValidateSet('Practical', 'Exam')][string]$Kind = 'Practical',
    # Write <Folder>\collected.csv: every collected file with its size, time and SHA-256.
    [switch]$Manifest
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$drive = Split-Path -Qualifier ([string]$Lab.SoftwareRoot)
if ($Kind -eq 'Exam') { $workRoot = Join-Path $drive 'Exams' } else { $workRoot = Join-Path $drive 'LabWork' }
$null = Assert-LabInFolder -Path $Folder -Folder $workRoot
if (-not (Test-Path -LiteralPath $workRoot)) {
    $null = New-Item -ItemType Directory -Path $workRoot -Force
    Set-LabAdminOnlyAcl -Path $workRoot
}
$null = New-Item -ItemType Directory -Path $Folder -Force
$remoteFolder = Join-Path (Join-Path ([string]$Lab.StudentFiles) $Kind) $Id

# Runs on the PC: the files to copy, and whether one of them is still open in its program.
$inspect = {
    param([string]$Path)
    $ErrorActionPreference = 'Stop'
    if (-not (Test-Path -LiteralPath $Path)) { return @{ Exists = $false; Files = @(); Open = $false } }
    $all = @(Get-ChildItem -LiteralPath $Path -File)
    # Lock files: Office (~$...), LibreOffice (.~lock....#) and Access (....laccdb).
    $files = @($all | Where-Object { $_.Name -notlike '~$*' -and $_.Name -notlike '.~lock.*#' -and $_.Name -notlike '*.laccdb' -and $_.Name -ne 'checkin.json' })
    $open = @($all | Where-Object { $_.Name -like '~$*' -or $_.Name -like '.~lock.*#' -or $_.Name -like '*.laccdb' }).Count -gt 0
    foreach ($file in $files) {
        try {
            $stream = [System.IO.File]::Open($file.FullName, 'Open', 'Read', 'None')
            $stream.Dispose()
        }
        catch {
            # Expected when the program still holds the file: that is what this checks.
            $open = $true
        }
    }
    $earlierFolder = Join-Path $Path 'Earlier'
    $earlier = @()
    if (Test-Path -LiteralPath $earlierFolder) { $earlier = @(Get-ChildItem -LiteralPath $earlierFolder -File | ForEach-Object { $_.FullName }) }
    return @{ Exists = $true; Files = @($files | ForEach-Object { $_.FullName }); Open = $open; Earlier = $earlier }
}

# Runs on the PC: deletes the given files when their SHA-256 matches the server's copy.
# Returns the problems (empty when every file was deleted).
$removeCopies = {
    param([hashtable]$Hashes)
    $ErrorActionPreference = 'Stop'
    $problems = @()
    foreach ($path in @($Hashes.Keys)) {
        try {
            $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
            if ($hash -ne $Hashes[$path]) { $problems += ('{0} changed while it was copied; kept' -f (Split-Path -Leaf $path)); continue }
            Remove-Item -LiteralPath $path -Force
        }
        catch {
            $problems += ('{0} not deleted: {1}' -f (Split-Path -Leaf $path), $_.Exception.Message)
        }
    }
    return $problems
}

function Write-Collected {
    param([string]$Pc, [bool]$Ok, [int]$Files, [bool]$Open, [string]$Problem)
    $line = [ordered]@{ Pc = $Pc; Ok = $Ok; Files = $Files; Open = $Open; Error = $Problem }
    Write-Output ('LABCOLLECT:' + ($line | ConvertTo-Json -Compress))
}

foreach ($entry in $Seat) {
    $parts = @($entry.Split('=', 2))
    $pc = $parts[0].Trim()
    $who = ''
    if ($parts.Count -gt 1) { $who = $parts[1].Trim() }
    if ($pc -notmatch '^[A-Za-z0-9-]{1,15}$') { Write-Warning ('Skipped "{0}": not a PC name.' -f $pc); continue }
    if ($who -notmatch '^[\p{L}\p{M}0-9 .-]{0,90}$') { Write-Warning ('{0}: the student label has characters that are not allowed.' -f $pc); $who = '' }
    if (-not $who) { $who = 'Not checked in' }
    $destination = Join-Path $Folder ('{0} ({1})' -f $who, $pc)
    $null = Assert-LabInFolder -Path $destination -Folder $Folder
    $session = $null
    try {
        $session = New-PSSession -ComputerName $pc
        $found = Invoke-Command -Session $session -ScriptBlock $inspect -ArgumentList $remoteFolder
        if (-not $found.Exists) {
            Write-Collected -Pc $pc -Ok $false -Files 0 -Open $false -Problem ('no {0} folder on this PC (nobody checked in there)' -f $Kind.ToLower())
            continue
        }
        $null = New-Item -ItemType Directory -Path $destination -Force
        # PC path -> SHA-256 of the server's copy, for the files that may be deleted afterwards.
        $copied = @{}
        foreach ($file in @($found.Files)) {
            Copy-Item -FromSession $session -LiteralPath $file -Destination $destination -Force
            $local = Join-Path $destination (Split-Path -Leaf $file)
            $copied[$file] = (Get-FileHash -LiteralPath $local -Algorithm SHA256).Hash
        }
        $earlierCopied = @{}
        if (@($found.Earlier).Count -gt 0) {
            $earlierDestination = Join-Path $Folder ('Earlier ({0})' -f $pc)
            $null = Assert-LabInFolder -Path $earlierDestination -Folder $Folder
            $null = New-Item -ItemType Directory -Path $earlierDestination -Force
            foreach ($file in @($found.Earlier)) {
                Copy-Item -FromSession $session -LiteralPath $file -Destination $earlierDestination -Force
                $local = Join-Path $earlierDestination (Split-Path -Leaf $file)
                $earlierCopied[$file] = (Get-FileHash -LiteralPath $local -Algorithm SHA256).Hash
            }
            Write-Host ('{0}: {1} file(s) from an earlier class collected into {2}' -f $pc, $earlierCopied.Count, $earlierDestination)
        }
        $open = ($Final -contains $pc) -and [bool]$found.Open
        $toDelete = @{}
        foreach ($key in $earlierCopied.Keys) { $toDelete[$key] = $earlierCopied[$key] }
        if (($Remove -contains $pc) -and -not [bool]$found.Open) {
            foreach ($key in $copied.Keys) { $toDelete[$key] = $copied[$key] }
        }
        elseif ($Remove -contains $pc) {
            Write-Host ('{0}: the file is still open, so the copy on the PC was kept.' -f $pc)
        }
        if ($toDelete.Count -gt 0) {
            $problems = @(Invoke-Command -Session $session -ScriptBlock $removeCopies -ArgumentList $toDelete)
            foreach ($problem in $problems) { Write-Warning ('{0}: {1}' -f $pc, $problem) }
        }
        Write-Collected -Pc $pc -Ok $true -Files @($found.Files).Count -Open $open -Problem ''
        Write-Host ('{0}: {1} file(s) collected into {2}' -f $pc, @($found.Files).Count, $destination)
    }
    catch {
        Write-Collected -Pc $pc -Ok $false -Files 0 -Open $false -Problem $_.Exception.Message
    }
    finally {
        if ($session) { Remove-PSSession -Session $session }
    }
}

if ($Manifest) {
    # Proof of what was collected: a file changed later no longer matches its hash.
    $csv = Join-Path $Folder 'collected.csv'
    $rows = @(Get-ChildItem -LiteralPath $Folder -Recurse -File | Where-Object { $_.FullName -ne $csv } |
            Sort-Object FullName | ForEach-Object {
                [pscustomobject]@{
                    Seat     = Split-Path -Leaf (Split-Path -Parent $_.FullName)
                    File     = $_.Name
                    Bytes    = $_.Length
                    Modified = $_.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss', [cultureinfo]::InvariantCulture)
                    SHA256   = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
                }
            })
    $rows | Export-Csv -LiteralPath $csv -NoTypeInformation -Encoding UTF8
    Write-Host ('{0}: {1} file(s) listed with their SHA-256.' -f $csv, $rows.Count)
}
