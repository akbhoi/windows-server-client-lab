<#
.SYNOPSIS
    Gathers the parts of a Lab Manager backup that only the server can read into one folder.

.DESCRIPTION
    Lab Manager (Backup page) runs this into a new folder inside the backup folder
    (<drive of SoftwareRoot>\Backups, Administrators and SYSTEM only), then adds the settings,
    lists, custom scripts and wallpaper itself, packs everything into one .labbackup file
    encrypted with the backup password, and deletes the folder. The password never reaches
    this script.
    The folder gets:
      GroupPolicy\     Backup-GPO of every "Lab - ..." policy and "Server - Student Seat"
      Veyon\           the "teacher" key pair and the Veyon configuration (if Veyon is installed)
      AdGuard\         AdGuardHome.yaml (if AdGuard Home is installed)
      installers.csv   names, sizes and dates of the files on the software share (not the files)
      server-info.json server name, time, Windows version, which parts are there, wallpaper style
    Installers, exam results, passwords and student files are not part of a backup.

.EXAMPLE
    .\Backup-LabSettings.ps1 -Destination 'D:\Backups\.staging-1765790000'
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$backupRoot = Get-LabBackupFolder -Lab $Lab
if (-not (Test-Path -LiteralPath $backupRoot)) {
    $null = New-Item -ItemType Directory -Path $backupRoot -Force
}
Set-LabAdminOnlyAcl -Path $backupRoot
$Destination = Assert-LabInFolder -Path $Destination -Folder $backupRoot
if (Test-Path -LiteralPath $Destination) { throw ('{0} already exists.' -f $Destination) }
$null = New-Item -ItemType Directory -Path $Destination
$parts = @()

# --- Group Policy ---------------------------------------------------------------------
Import-Module GroupPolicy
$gpoFolder = Join-Path $Destination 'GroupPolicy'
$null = New-Item -ItemType Directory -Path $gpoFolder
$gpos = @(Get-GPO -All | Where-Object { $_.DisplayName -like 'Lab - *' -or $_.DisplayName -eq 'Server - Student Seat' })
foreach ($gpo in $gpos) { $null = Backup-GPO -Guid $gpo.Id -Path $gpoFolder }
if ($gpos.Count -gt 0) { $parts += 'GroupPolicy' }
Write-Host ('Group Policy: {0} lab policies backed up.' -f $gpos.Count)

# The wallpaper style is kept only in the policy; a restore sets it again with the same style.
$wallpaperStyle = ''
$restrictions = @($gpos | Where-Object DisplayName -eq 'Lab - Student Restrictions') | Select-Object -First 1
if ($restrictions) {
    $styleNames = @{ '0' = 'Center'; '2' = 'Stretch'; '3' = 'Fit'; '4' = 'Fill' }
    $value = $null
    try {
        $value = Get-GPRegistryValue -Guid $restrictions.Id -Key 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System' -ValueName 'WallpaperStyle'
    }
    catch {
        $value = $null   # Get-GPRegistryValue throws when the value is not set: no lab wallpaper
    }
    if ($value -and $styleNames.ContainsKey([string]$value.Value)) { $wallpaperStyle = $styleNames[[string]$value.Value] }
}

# --- Veyon ----------------------------------------------------------------------------
$veyonCli = Join-Path $env:ProgramFiles 'Veyon\veyon-cli.exe'
if (Test-Path -LiteralPath $veyonCli) {
    $veyonFolder = Join-Path $Destination 'Veyon'
    $null = New-Item -ItemType Directory -Path $veyonFolder
    $keys = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'list')
    if ($keys -match 'teacher/private') {
        $null = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'export', 'teacher/private', (Join-Path $veyonFolder 'teacher_private_key.pem'))
        $null = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'export', 'teacher/public', (Join-Path $veyonFolder 'teacher_public_key.pem'))
        $parts += 'VeyonKey'
        Write-Host 'Veyon: key pair "teacher" backed up.'
    }
    else {
        Write-Warning 'Veyon: no "teacher" key pair yet (setup step Veyon not run), so none in the backup.'
    }
    $null = Invoke-LabNative -Path $veyonCli -Arguments @('config', 'export', (Join-Path $veyonFolder 'veyon-config.json'))
    $parts += 'VeyonConfig'
    Write-Host 'Veyon: configuration backed up.'
}
else {
    Write-Host 'Veyon is not installed on this server: not in the backup.'
}

# --- AdGuard Home ---------------------------------------------------------------------
$adguardConfig = Join-Path $env:ProgramFiles 'AdGuardHome\AdGuardHome.yaml'
if (Test-Path -LiteralPath $adguardConfig) {
    $adguardFolder = Join-Path $Destination 'AdGuard'
    $null = New-Item -ItemType Directory -Path $adguardFolder
    Copy-Item -LiteralPath $adguardConfig -Destination $adguardFolder
    $parts += 'AdGuard'
    Write-Host 'AdGuard Home: configuration backed up.'
}

# --- List of installers (not the files: they are gigabytes) ------------------------------
$softwareRoot = [System.IO.Path]::GetFullPath([string]$Lab.SoftwareRoot).TrimEnd('\')
$skip = @('Scripts', 'Config', 'JoinPC', 'Wallpaper')
$files = @(Get-ChildItem -LiteralPath $softwareRoot -Recurse -File -ErrorAction SilentlyContinue -ErrorVariable listErrors |
        ForEach-Object {
            $relative = $_.FullName.Substring($softwareRoot.Length + 1)
            $top = $relative.Split('\')[0]
            if ($skip -notcontains $top) {
                [pscustomobject]@{
                    Path     = $relative
                    Bytes    = $_.Length
                    Modified = $_.LastWriteTime.ToString('yyyy-MM-dd HH:mm')
                }
            }
        })
foreach ($err in @($listErrors)) { if ($err) { Write-Warning ('Installers list: {0}' -f $err.Exception.Message) } }
$files | Export-Csv -LiteralPath (Join-Path $Destination 'installers.csv') -NoTypeInformation -Encoding UTF8
Write-Host ('Installers: {0} file names listed (the files themselves are not in the backup).' -f $files.Count)

$now = Get-Date
$info = [ordered]@{
    ServerName     = $env:COMPUTERNAME
    Created        = $now.ToString('yyyy-MM-dd HH:mm')
    FileStamp      = $now.ToString('yyyy-MM-dd HHmm')
    Windows        = [string](Get-CimInstance -ClassName Win32_OperatingSystem).Caption
    Parts          = [string[]]$parts
    WallpaperStyle = $wallpaperStyle
}
$info | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $Destination 'server-info.json') -Encoding UTF8
Write-Host ('Server parts gathered in {0}.' -f $Destination)
