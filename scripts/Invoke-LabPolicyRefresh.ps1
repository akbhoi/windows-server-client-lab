<#
.SYNOPSIS
    Makes the lab PCs that are on pick up Group Policy changes now (gpupdate), without a restart.

.DESCRIPTION
    Windows refreshes policy by itself every 90 to 120 minutes; this makes it immediate.
    On every PC that answers:
      - computer settings: gpupdate /target:computer /force, as SYSTEM over WinRM
      - student settings: gpupdate /target:user /force inside the signed-in student's session,
        through a one-off scheduled task (the method custom scripts use for "Run as user"),
        because a program run from the server could not refresh the student's own settings
    Programs that are already open keep running, and some settings (folder redirection,
    software, printers, the profile reset) still wait for the next sign-in or restart.
    Prints one line per PC and ends with a summary. PCs that are off are listed as warnings.
    The server is never included.

.EXAMPLE
    .\Invoke-LabPolicyRefresh.ps1
.EXAMPLE
    .\Invoke-LabPolicyRefresh.ps1 -ComputerName LAB-01,LAB-02
#>
[CmdletBinding()]
param(
    [string[]]$ComputerName
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
$serverName = [string]$Lab.ServerName
$ComputerName = @($ComputerName | Where-Object { $_ -ne $serverName })
if ($ComputerName.Count -eq 0) { throw 'No lab PCs to refresh (the server is never included).' }

$remote = {
    $ErrorActionPreference = 'Stop'
    $gpupdate = Join-Path $env:WINDIR 'System32\gpupdate.exe'
    $result = [ordered]@{ Name = $env:COMPUTERNAME; Computer = ''; Student = '' }

    # Computer settings, as SYSTEM. gpupdate may ask "OK to restart? (Y/N)" when a setting applies
    # only at startup: the N on its input answers that, so the PC is never restarted here.
    $ErrorActionPreference = 'Continue'   # PS 5.1 turns stderr lines into errors under Stop
    $output = 'N' | & $gpupdate '/target:computer' '/force' '/wait:120' 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -eq 0) { $result.Computer = 'applied' }
    else { $result.Computer = ('failed (exit code {0}): {1}' -f $code, ($output.Trim() -replace '\s+', ' ')) }

    # Student settings, in the student's session. The signed-in user is the owner of an Explorer
    # process, or of Lab Client on a PC that starts in it (no text parsing of quser, whose output depends on the Windows language).
    $owners = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='explorer.exe' OR Name='lab-client.exe'" | ForEach-Object {
            $owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwner
            if ($owner.ReturnValue -eq 0 -and $owner.User -and $owner.Domain -ne 'NT AUTHORITY') { '{0}\{1}' -f $owner.Domain, $owner.User }
        } | Sort-Object -Unique)
    if ($owners.Count -eq 0) {
        $result.Student = 'nobody signed in'
        return [pscustomobject]$result
    }
    $taskPath = '\Lab\'
    $taskName = 'Lab Manager policy refresh'
    $action = New-ScheduledTaskAction -Execute $gpupdate -Argument '/target:user /force /wait:120'
    $principal = New-ScheduledTaskPrincipal -UserId $owners[0] -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit (New-TimeSpan -Minutes 3)
    $null = Register-ScheduledTask -TaskName $taskName -TaskPath $taskPath -Action $action -Principal $principal -Settings $settings -Force
    try {
        $startedAt = Get-Date
        Start-ScheduledTask -TaskName $taskName -TaskPath $taskPath
        # gpupdate /force can end by asking "OK to log off? (Y/N)" when a setting applies only at
        # sign-in; nobody answers it, so a task still running after the refresh time counts as
        # applied, with the rest at the next sign-in.
        $deadline = $startedAt.AddSeconds(150)
        while ($true) {
            Start-Sleep -Seconds 2
            $task = Get-ScheduledTask -TaskName $taskName -TaskPath $taskPath
            $info = Get-ScheduledTaskInfo -InputObject $task
            $ran = $info.LastRunTime -ge $startedAt.AddSeconds(-5)
            # 267009 (0x41301): still running.
            if ($task.State -ne 'Running' -and $ran -and $info.LastTaskResult -ne 267009) {
                if ($info.LastTaskResult -eq 0) { $result.Student = 'applied' }
                else { $result.Student = ('failed (result {0})' -f $info.LastTaskResult) }
                break
            }
            if (-not $ran -and $task.State -ne 'Running' -and ((Get-Date) - $startedAt).TotalSeconds -gt 30) {
                $result.Student = 'failed: the refresh did not start (signed out in the meantime?)'
                break
            }
            if ((Get-Date) -gt $deadline) {
                Stop-ScheduledTask -TaskName $taskName -TaskPath $taskPath
                $result.Student = 'applied; some settings follow at the next sign-in'
                break
            }
        }
    }
    finally {
        Unregister-ScheduledTask -TaskName $taskName -TaskPath $taskPath -Confirm:$false
    }
    return [pscustomobject]$result
}

$remoteErrors = @()
$results = @(Invoke-Command -ComputerName $ComputerName -ScriptBlock $remote `
        -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
$failed = 0
foreach ($r in ($results | Sort-Object Name)) {
    $line = '{0}: computer settings {1}; student settings {2}' -f $r.Name, $r.Computer, $r.Student
    if ($r.Computer -like 'failed*' -or $r.Student -like 'failed*') {
        $failed++
        Write-Warning $line
    }
    else {
        Write-Host $line
    }
}
Write-LabRemoteError -ErrorList $remoteErrors
Write-Host ('Policy refresh: {0} PC(s) up to date, {1} failed, {2} off or not reachable.' -f ($results.Count - $failed), $failed, @($remoteErrors).Count)
