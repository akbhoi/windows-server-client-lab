<#
.SYNOPSIS
    Permanently deletes everything students saved in C:\StudentFiles on the lab PCs.

.DESCRIPTION
    Asks for confirmation first (answer Y). Files cannot be recovered afterwards, so copy
    anything worth keeping before you run it. Run it when no student is using the PCs:
    a file that is open on a PC cannot be deleted and is reported as a warning.

.EXAMPLE
    .\Clear-LabStudentFiles.ps1                           # all lab PCs
.EXAMPLE
    .\Clear-LabStudentFiles.ps1 -ComputerName LAB-07      # one PC
.EXAMPLE
    .\Clear-LabStudentFiles.ps1 -WhatIf                   # show what would happen, delete nothing
#>
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'High')]
param(
    [string[]]$ComputerName,
    [string]$Folder
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
if (-not $Folder) { $Folder = [string]$Lab.StudentFiles }

$target = 'everything in {0} on {1} PC(s): {2}' -f $Folder, $ComputerName.Count, ($ComputerName -join ', ')
if (-not $PSCmdlet.ShouldProcess($target, 'Permanently delete')) { return }

$remote = {
    param([string]$Folder)
    $ErrorActionPreference = 'Stop'
    if (-not (Test-Path -LiteralPath $Folder)) {
        return ('{0}: {1} does not exist - nothing to delete' -f $env:COMPUTERNAME, $Folder)
    }
    $items = @(Get-ChildItem -LiteralPath $Folder -Force)
    $failed = @()
    foreach ($item in $items) {
        try { Remove-Item -LiteralPath $item.FullName -Recurse -Force }
        catch { $failed += ('{0} ({1})' -f $item.Name, $_.Exception.Message) }
    }
    if ($failed.Count -gt 0) {
        throw ('{0} of {1} item(s) could not be deleted: {2}' -f $failed.Count, $items.Count, ($failed -join '; '))
    }
    return ('{0}: {1} item(s) deleted' -f $env:COMPUTERNAME, $items.Count)
}

$remoteErrors = @()
$done = @(Invoke-Command -ComputerName $ComputerName -ScriptBlock $remote -ArgumentList $Folder `
        -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
$done | Sort-Object | Out-Host

Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('Finished: {0} PC(s) done, {1} problem(s).' -f $done.Count, $remoteErrors.Count)
