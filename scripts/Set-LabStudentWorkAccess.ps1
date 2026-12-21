<#
.SYNOPSIS
    Closes or opens the StudentWork share for students (exam mode on the Practical & exam page).

.DESCRIPTION
    -Access Block denies the student group (StudentGroup in lab.json) access to the share
    \\<server>\StudentWork, so no student can copy another seat's work during an exam.
    -Access Allow removes that block again. The folder, its files and its NTFS rights are not
    touched; administrators keep their access. Sessions students already have open to the
    share are closed, so the block applies at once.

.EXAMPLE
    .\Set-LabStudentWorkAccess.ps1 -Access Block
.EXAMPLE
    .\Set-LabStudentWorkAccess.ps1 -Access Allow
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Block', 'Allow')][string]$Access,
    [string]$ShareName = 'StudentWork'
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
$account = '{0}\{1}' -f $Lab.NetBios, $Lab.StudentGroup

# Get-SmbShare -Name errors when the share is missing: list all and filter.
$share = @(Get-SmbShare | Where-Object Name -eq $ShareName) | Select-Object -First 1
if (-not $share) { throw ('The share {0} does not exist. Run the setup step "Folders and shares" first.' -f $ShareName) }

if ($Access -eq 'Block') {
    $null = Block-SmbShareAccess -Name $ShareName -AccountName $account -Force
    # Open connections keep their access until they are closed.
    $open = @(Get-SmbOpenFile | Where-Object { $_.ShareRelativePath -ne $null -and ($_.Path -eq $share.Path -or $_.Path -like (Join-Path $share.Path '*')) })
    foreach ($file in $open) { Close-SmbOpenFile -FileId $file.FileId -Force }
    Write-Host ('{0}: students ({1}) cannot open it until exam mode ends; {2} open file(s) closed.' -f $ShareName, $account, $open.Count)
}
else {
    $denied = @(Get-SmbShareAccess -Name $ShareName | Where-Object { $_.AccountName -eq $account -and [string]$_.AccessControlType -eq 'Deny' })
    if ($denied.Count -gt 0) {
        $null = Unblock-SmbShareAccess -Name $ShareName -AccountName $account -Force
        Write-Host ('{0}: students ({1}) can open it again.' -f $ShareName, $account)
    }
    else {
        Write-Host ('{0}: students were not blocked; nothing to change.' -f $ShareName)
    }
}
