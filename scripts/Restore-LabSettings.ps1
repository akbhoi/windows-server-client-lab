<#
.SYNOPSIS
    Puts the files of an opened Lab Manager backup back in place on this server.

.DESCRIPTION
    Lab Manager (Backup page) decrypts the .labbackup file with its password into a folder inside
    the backup folder (<drive of SoftwareRoot>\Backups, Administrators and SYSTEM only) and runs
    this script on it. Then it re-applies the settings with the usual setup steps, and deletes
    the folder. This script:
      - copies the settings and lists (Config\) to <SoftwareRoot>\Config, replacing the files there
      - copies the app's own lab.json (App\) to %ProgramData%\LabManager; with -WithProgress also
        the setup progress (only on a server where the setup steps were already run)
      - copies the custom scripts to <drive>\LabScripts and the wallpaper picture to the share
      - imports the Veyon "teacher" key pair and configuration, if Veyon is installed
      - puts AdGuard Home's configuration back and restarts it, if AdGuard Home is installed
      - keeps the Group Policy backup in <drive>\GPO-Backups\restored-<time> for reference; the
        policies themselves are rebuilt from the settings by the Group Policy step
    Files that are on the server but not in the backup are left alone.

.EXAMPLE
    .\Restore-LabSettings.ps1 -From 'D:\Backups\.restore-1765790000' -WithProgress
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$From,
    [switch]$WithProgress
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$From = Assert-LabInFolder -Path $From -Folder (Get-LabBackupFolder -Lab $Lab)
if (-not (Test-Path -LiteralPath (Join-Path $From 'manifest.json'))) {
    throw ('{0} is not an opened Lab Manager backup (manifest.json is missing).' -f $From)
}

function Copy-LabTree {
    # Copies every file under $Source to the same place under $Target, replacing files.
    param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Target)
    $count = 0
    foreach ($file in @(Get-ChildItem -LiteralPath $Source -Recurse -File)) {
        $relative = $file.FullName.Substring($Source.TrimEnd('\').Length + 1)
        $destination = Join-Path $Target $relative
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force
        Copy-Item -LiteralPath $file.FullName -Destination $destination -Force
        $count++
    }
    return $count
}

$drive = Split-Path -Qualifier ([string]$Lab.SoftwareRoot)

# --- Settings and lists ---------------------------------------------------------------
$configSource = Join-Path $From 'Config'
if (Test-Path -LiteralPath $configSource) {
    $count = Copy-LabTree -Source $configSource -Target $LabConfigDir
    Write-Host ('Settings and lists: {0} file(s) put back in {1}.' -f $count, $LabConfigDir)
}
$appFolder = Join-Path $env:ProgramData 'LabManager'
$appSettings = Join-Path (Join-Path $From 'App') 'lab.json'
if (Test-Path -LiteralPath $appSettings) {
    $null = New-Item -ItemType Directory -Path $appFolder -Force
    Copy-Item -LiteralPath $appSettings -Destination (Join-Path $appFolder 'lab.json') -Force
    Write-Host ('Lab Manager settings put back in {0}.' -f $appFolder)
}
$progress = Join-Path (Join-Path $From 'App') 'setup-progress.json'
if ($WithProgress -and (Test-Path -LiteralPath $progress)) {
    Copy-Item -LiteralPath $progress -Destination (Join-Path $appFolder 'setup-progress.json') -Force
    Write-Host 'Setup progress put back.'
}

# --- Custom scripts and wallpaper -------------------------------------------------------
$scriptsSource = Join-Path $From 'LabScripts'
if (Test-Path -LiteralPath $scriptsSource) {
    $scriptsTarget = Get-LabCustomScriptsFolder -Lab $Lab
    if (-not (Test-Path -LiteralPath $scriptsTarget)) {
        $null = New-Item -ItemType Directory -Path $scriptsTarget
        Set-LabAdminOnlyAcl -Path $scriptsTarget
    }
    $count = Copy-LabTree -Source $scriptsSource -Target $scriptsTarget
    Write-Host ('Custom scripts: {0} file(s) put back in {1}.' -f $count, $scriptsTarget)
}
$wallpaper = Join-Path (Join-Path $From 'Wallpaper') 'wallpaper.jpg'
if (Test-Path -LiteralPath $wallpaper) {
    $target = Join-Path ([string]$Lab.SoftwareRoot) 'Wallpaper'
    $null = New-Item -ItemType Directory -Path $target -Force
    Copy-Item -LiteralPath $wallpaper -Destination (Join-Path $target 'wallpaper.jpg') -Force
    Write-Host 'Wallpaper picture put back on the share.'
}
$logo = Join-Path (Join-Path $From 'LabClient') 'logo.png'
if (Test-Path -LiteralPath $logo) {
    $target = Join-Path ([string]$Lab.SoftwareRoot) 'LabClient'
    $null = New-Item -ItemType Directory -Path $target -Force
    Copy-Item -LiteralPath $logo -Destination (Join-Path $target 'logo.png') -Force
    Write-Host 'School logo put back on the share.'
}

# --- Veyon --------------------------------------------------------------------------------
$veyonSource = Join-Path (Join-Path $From 'Server') 'Veyon'
$veyonCli = Join-Path $env:ProgramFiles 'Veyon\veyon-cli.exe'
if (Test-Path -LiteralPath $veyonSource) {
    if (-not (Test-Path -LiteralPath $veyonCli)) {
        Write-Warning 'The backup has a Veyon key, but Veyon is not installed on this server. Install Veyon, then restore again.'
    }
    else {
        $private = Join-Path $veyonSource 'teacher_private_key.pem'
        $public = Join-Path $veyonSource 'teacher_public_key.pem'
        if ((Test-Path -LiteralPath $private) -and (Test-Path -LiteralPath $public)) {
            $keys = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'list')
            foreach ($key in 'teacher/private', 'teacher/public') {
                if ($keys -match [regex]::Escape($key)) { $null = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'delete', $key) }
            }
            $null = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'import', 'teacher/private', $private)
            $null = Invoke-LabNative -Path $veyonCli -Arguments @('authkeys', 'import', 'teacher/public', $public)
            Write-Host 'Veyon: key pair "teacher" put back. Lab PCs keep working with it.'
        }
        $config = Join-Path $veyonSource 'veyon-config.json'
        if (Test-Path -LiteralPath $config) {
            $null = Invoke-LabNative -Path $veyonCli -Arguments @('config', 'import', $config)
            Write-Host 'Veyon: configuration put back.'
        }
    }
}

# --- AdGuard Home -----------------------------------------------------------------------------
$adguardSource = Join-Path (Join-Path (Join-Path $From 'Server') 'AdGuard') 'AdGuardHome.yaml'
$adguardFolder = Join-Path $env:ProgramFiles 'AdGuardHome'
if (Test-Path -LiteralPath $adguardSource) {
    if (-not (Test-Path -LiteralPath (Join-Path $adguardFolder 'AdGuardHome.exe'))) {
        Write-Warning 'The backup has an AdGuard Home configuration, but AdGuard Home is not installed here. Install it (Websites page), then restore again.'
    }
    else {
        $service = @(Get-Service | Where-Object Name -eq 'AdGuardHome')
        if ($service.Count -gt 0) { Stop-Service -Name 'AdGuardHome' }
        Copy-Item -LiteralPath $adguardSource -Destination (Join-Path $adguardFolder 'AdGuardHome.yaml') -Force
        if ($service.Count -gt 0) { Start-Service -Name 'AdGuardHome' }
        Write-Host 'AdGuard Home: configuration put back.'
    }
}

# --- Group Policy backup, for reference -----------------------------------------------------
$gpoSource = Join-Path (Join-Path $From 'Server') 'GroupPolicy'
if (Test-Path -LiteralPath $gpoSource) {
    $gpoTarget = Join-Path $drive ('\GPO-Backups\restored-{0:yyyyMMdd-HHmmss}' -f (Get-Date))
    $null = Copy-LabTree -Source $gpoSource -Target $gpoTarget
    Write-Host ('Group Policy backup from the file kept in {0} (for reference; the Group Policy step rebuilds the policies).' -f $gpoTarget)
}
Write-Host 'Files restored.'
