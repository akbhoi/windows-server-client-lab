<#
.SYNOPSIS
    Starts Windows Update on the lab PCs (run it during the maintenance window, with the web filter OFF).

.DESCRIPTION
    On every PC it creates a scheduled task "Lab Windows Update" that runs as SYSTEM,
    searches for, downloads and installs all Windows updates, and restarts the PC if needed.
    Progress is written to \\<server>\Logs$\<PC name>-WindowsUpdate.log.
    Run it a second time after the PCs restart: some updates only appear after others.

.EXAMPLE
    .\Start-LabWindowsUpdate.ps1
.EXAMPLE
    .\Start-LabWindowsUpdate.ps1 -ComputerName LAB-01,LAB-02
#>
[CmdletBinding()]
param(
    [string[]]$ComputerName,
    [string]$LogDir
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
if (-not $LogDir) { $LogDir = '\\{0}\Logs$' -f $Lab.ServerName }

# This is the script each PC runs locally as SYSTEM.
$updateScript = @'
$ErrorActionPreference = 'Stop'
$log = Join-Path '__LOGDIR__' ($env:COMPUTERNAME + '-WindowsUpdate.log')
function Write-Log([string]$Message) {
    Add-Content -LiteralPath $log -Value ('{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $Message)
}
try {
    $session  = New-Object -ComObject 'Microsoft.Update.Session'
    $searcher = $session.CreateUpdateSearcher()
    Write-Log 'Searching for updates...'
    $found = $searcher.Search("IsInstalled=0 and IsHidden=0 and Type='Software'").Updates
    Write-Log ('Found {0} update(s)' -f $found.Count)
    if ($found.Count -eq 0) { Write-Log 'Nothing to install.'; exit 0 }

    $list = New-Object -ComObject 'Microsoft.Update.UpdateColl'
    foreach ($update in $found) {
        if (-not $update.EulaAccepted) { $update.AcceptEula() }
        [void]$list.Add($update)
        Write-Log ('  {0}' -f $update.Title)
    }

    $downloader = $session.CreateUpdateDownloader()
    $downloader.Updates = $list
    $null = $downloader.Download()

    $installer = $session.CreateUpdateInstaller()
    $installer.Updates = $list
    $result = $installer.Install()
    Write-Log ('Install result code {0}  (2 = OK, 3 = OK with some errors, 4 = failed)' -f $result.ResultCode)

    if ($result.RebootRequired) {
        Write-Log 'Restarting to finish the updates.'
        Restart-Computer -Force
    }
    else {
        Write-Log 'Finished, no restart needed.'
    }
}
catch {
    Write-Log ('ERROR: {0}' -f $_.Exception.Message)
    exit 1
}
'@
$updateScript = $updateScript.Replace('__LOGDIR__', $LogDir)

$remote = {
    param([string]$ScriptText)
    $ErrorActionPreference = 'Stop'
    $path = Join-Path $env:WINDIR 'Temp\LabWindowsUpdate.ps1'
    Set-Content -LiteralPath $path -Value $ScriptText -Encoding UTF8
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument ('-NoProfile -ExecutionPolicy Bypass -File "{0}"' -f $path)
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Hours 4) -AllowStartIfOnBatteries
    $null = Register-ScheduledTask -TaskName 'Lab Windows Update' -Action $action -Principal $principal `
        -Settings $settings -Force
    Start-ScheduledTask -TaskName 'Lab Windows Update'
    '{0}: Windows Update started' -f $env:COMPUTERNAME
}

$remoteErrors = @()
$started = @(Invoke-Command -ComputerName $ComputerName -ScriptBlock $remote -ArgumentList $updateScript `
        -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
$started | Sort-Object | Out-Host

Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('Started on {0} PC(s), {1} problem(s). Follow progress in {2}' -f $started.Count, $remoteErrors.Count, $LogDir)
