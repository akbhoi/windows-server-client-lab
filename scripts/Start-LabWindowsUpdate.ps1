<#
.SYNOPSIS
    Starts Windows Update on the lab PCs. The web filter can stay on: Set-LabWebFilter.ps1 always
    allows the Windows Update servers.

.DESCRIPTION
    On every PC it creates a scheduled task "Lab Windows Update" that runs as SYSTEM,
    searches for, downloads and installs all Windows updates. When an update needs a restart:
      -Restart At     (default) the PC restarts at -RestartAt (16:00 by default; tomorrow if that
                      time has passed), and only if the restart is still needed then
      -Restart Now    the PC restarts as soon as the updates are installed
      -Restart Never  the PC waits for a restart from the PCs page (or the next shutdown)
    Progress is written to \\<server>\Logs$\<PC name>-WindowsUpdate.log, which ends with one
    "LABUPDATE: <status>" line: up to date, installed, installed and restarting, failed.
    Run it a second time after the PCs restart: some updates only appear after others.

.EXAMPLE
    .\Start-LabWindowsUpdate.ps1
.EXAMPLE
    .\Start-LabWindowsUpdate.ps1 -ComputerName LAB-01,LAB-02 -Restart Never
.EXAMPLE
    .\Start-LabWindowsUpdate.ps1 -ComputerName SERVER01 -Restart At -RestartAt 22:00   # the server itself
#>
[CmdletBinding()]
param(
    [string[]]$ComputerName,
    [string]$LogDir,
    [ValidateSet('Now', 'At', 'Never')]
    [string]$Restart = 'At',
    [ValidatePattern('^([01][0-9]|2[0-3]):[0-5][0-9]$')]
    [string]$RestartAt = '16:00'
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
$restartMode = '__RESTART__'
$restartAt = '__RESTARTAT__'
function Write-Log([string]$Message) {
    Add-Content -LiteralPath $log -Value ('{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $Message)
}
# The last line of the log: Lab Manager shows it on the PCs page.
function Write-Status([string]$Status) {
    Write-Log ('LABUPDATE: {0}' -f $Status)
}
function Register-LabUpdateRestart([datetime]$When) {
    # At that time the PC restarts only if Windows still waits for it (it may have restarted since).
    $command = "if (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired') { shutdown.exe /r /t 60 /d p:2:17 /c 'Windows updates: this PC restarts in one minute.' }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument ('-NoProfile -ExecutionPolicy Bypass -EncodedCommand {0}' -f $encoded)
    $trigger = New-ScheduledTaskTrigger -Once -At $When
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $null = Register-ScheduledTask -TaskName 'Lab Windows Update Restart' -Action $action -Trigger $trigger `
        -Principal $principal -Force
}
try {
    $session  = New-Object -ComObject 'Microsoft.Update.Session'
    $searcher = $session.CreateUpdateSearcher()
    Write-Log 'Searching for updates...'
    $found = $searcher.Search("IsInstalled=0 and IsHidden=0 and Type='Software'").Updates
    Write-Log ('Found {0} update(s)' -f $found.Count)
    if ($found.Count -eq 0) {
        Write-Log 'Nothing to install.'
        Write-Status 'up to date'
        exit 0
    }

    $list = New-Object -ComObject 'Microsoft.Update.UpdateColl'
    foreach ($update in $found) {
        if (-not $update.EulaAccepted) { $update.AcceptEula() }
        [void]$list.Add($update)
        Write-Log ('  {0}' -f $update.Title)
    }

    Write-Status ('downloading {0} update(s)' -f $found.Count)
    $downloader = $session.CreateUpdateDownloader()
    $downloader.Updates = $list
    $null = $downloader.Download()

    $installer = $session.CreateUpdateInstaller()
    $installer.Updates = $list
    $result = $installer.Install()
    $code = [int]$result.ResultCode
    Write-Log ('Install result code {0}  (2 = OK, 3 = OK with some errors, 4 = failed)' -f $code)
    if ($code -ne 2 -and $code -ne 3) {
        Write-Status ('failed (result code {0})' -f $code)
        exit 1
    }
    $installed = 'installed'
    if ($code -eq 3) { $installed = 'installed with some errors' }

    if (-not $result.RebootRequired) {
        Write-Status $installed
    }
    elseif ($restartMode -eq 'Now') {
        Write-Status ('{0}, restarting now' -f $installed)
        Restart-Computer -Force
    }
    elseif ($restartMode -eq 'At') {
        $parts = $restartAt.Split(':')
        $when = (Get-Date).Date.AddHours([int]$parts[0]).AddMinutes([int]$parts[1])
        if ($when -le (Get-Date).AddMinutes(2)) { $when = $when.AddDays(1) }
        Register-LabUpdateRestart -When $when
        Write-Status ('{0}, restart at {1:yyyy-MM-dd HH:mm}' -f $installed, $when)
    }
    else {
        Write-Status ('{0}, waiting for a restart' -f $installed)
    }
}
catch {
    Write-Log ('ERROR: {0}' -f $_.Exception.Message)
    Write-Status ('failed: {0}' -f $_.Exception.Message)
    exit 1
}
'@
$updateScript = $updateScript.Replace('__LOGDIR__', $LogDir).Replace('__RESTART__', $Restart).Replace('__RESTARTAT__', $RestartAt)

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

# The server itself (the "also update the server" choice of the monthly schedule) is updated
# directly: no remoting to itself, which the Lab Manager service (SYSTEM) may not be allowed.
$here = @($ComputerName | Where-Object { $_ -eq $env:COMPUTERNAME })
$pcs = @($ComputerName | Where-Object { $_ -ne $env:COMPUTERNAME })
$remoteErrors = @()
$started = @()
if ($pcs.Count -gt 0) {
    $started += @(Invoke-Command -ComputerName $pcs -ScriptBlock $remote -ArgumentList $updateScript `
            -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
}
if ($here.Count -gt 0) { $started += @(& $remote $updateScript) }
$started | Sort-Object | Out-Host

Write-LabRemoteError -ErrorList $remoteErrors
$when = @{ Now = 'as soon as the updates are installed'; At = ('at {0} if an update needs it' -f $RestartAt); Never = 'only when you restart them' }
Write-Host ('Started on {0} PC(s), {1} problem(s). PCs restart {2}. Follow progress in {3}' -f $started.Count, $remoteErrors.Count, $when[$Restart], $LogDir)
