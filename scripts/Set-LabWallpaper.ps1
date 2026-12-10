<#
.SYNOPSIS
    Sets or removes the lab wallpaper for students on every lab PC and the server seat.

.DESCRIPTION
    Lab Manager saves the chosen picture as <SoftwareRoot>\Wallpaper\wallpaper.jpg (shared as
    \\<server>\Software\Wallpaper). This script:
      - sets the Desktop Wallpaper policy in "Lab - Student Restrictions" to
        C:\ProgramData\Lab\wallpaper.jpg with the chosen style;
      - copies the picture there on this server (the 40th student seat).
    The startup script copies the picture to C:\ProgramData\Lab on each lab PC before sign-in,
    so the new wallpaper shows after the PC's next restart. Students cannot change the
    wallpaper either way (NoChangingWallPaper, set in the Group Policy step).
    -Remove takes the policy and the picture away again: the PCs show the Windows default.

.EXAMPLE
    .\Set-LabWallpaper.ps1 -Style Fill
#>
[CmdletBinding()]
param(
    [ValidateSet('Fill', 'Fit', 'Stretch', 'Center')]
    [string]$Style = 'Fill',
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
Import-Module GroupPolicy

$PolicyKey = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System'
$LocalFile = Join-Path $env:ProgramData 'Lab\wallpaper.jpg'
$SharedFile = Join-Path ([string]$Lab.SoftwareRoot) 'Wallpaper\wallpaper.jpg'
# Values of the Desktop Wallpaper policy (WallpaperStyle).
$StyleCodes = @{ Center = '0'; Stretch = '2'; Fit = '3'; Fill = '4' }

# Get-GPO -Name fails when the GPO is missing; filter instead.
$gpo = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - Student Restrictions') | Select-Object -First 1
if (-not $gpo) { throw 'The GPO "Lab - Student Restrictions" does not exist yet. Run setup step 8 (Group Policy) first.' }

function Remove-WallpaperValue {
    param([Parameter(Mandatory)][string]$Name)
    $present = $true
    try { $null = Get-GPRegistryValue -Guid $gpo.Id -Key $PolicyKey -ValueName $Name }
    catch { $present = $false }   # Get-GPRegistryValue throws when the value is not set: nothing to remove
    if ($present) { $null = Remove-GPRegistryValue -Guid $gpo.Id -Key $PolicyKey -ValueName $Name }
}

if ($Remove) {
    Remove-WallpaperValue -Name 'Wallpaper'
    Remove-WallpaperValue -Name 'WallpaperStyle'
    foreach ($file in $SharedFile, $LocalFile) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force; Write-Host ('Deleted {0}' -f $file) }
    }
    Write-Host 'Lab wallpaper removed. The PCs show the Windows default after their next restart.'
    return
}

if (-not (Test-Path -LiteralPath $SharedFile)) {
    throw ('{0} does not exist. Choose a picture on the Wallpaper page first.' -f $SharedFile)
}
if (Test-LabServerSeat -Lab $Lab) {
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $LocalFile) -Force
    Copy-Item -LiteralPath $SharedFile -Destination $LocalFile -Force
    Write-Host ('Copied the picture to {0} for the student seat on this server.' -f $LocalFile)
}

$null = Set-GPRegistryValue -Guid $gpo.Id -Key $PolicyKey -ValueName 'Wallpaper' -Type String -Value 'C:\ProgramData\Lab\wallpaper.jpg'
$null = Set-GPRegistryValue -Guid $gpo.Id -Key $PolicyKey -ValueName 'WallpaperStyle' -Type String -Value $StyleCodes[$Style]
Write-Host ('Wallpaper policy set ({0}). Each PC shows the new picture after its next restart.' -f $Style)
