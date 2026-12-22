<#
.SYNOPSIS
    Runs one of the teacher's own scripts (Custom scripts page) once on the lab PCs that are on.

.DESCRIPTION
    Each custom script has its own folder on the server, <drive of SoftwareRoot>\LabScripts\<Name>,
    holding the script itself (<Name>.ps1, <Name>.cmd or <Name>.bat) and any files it needs.
    Lab Manager fills these folders; this script:
      1. connects to every PC named (default: all lab PCs; never the server). PCs that are
         switched off or do not answer are listed and skipped: nothing is queued for later;
      2. copies the whole folder to C:\ProgramData\Lab\Run\<run id>\<Name> on each PC;
      3. runs the script there, from its own folder, so it finds its files by relative path:
           -As Admin  as the administrator running Lab Manager (full rights, no window and no
                      access to network shares: everything it needs must be in its folder);
           -As User   as the user signed in on the PC (normally the student), without admin
                      rights, through a one-off scheduled task. PCs where nobody is signed in
                      are skipped. When the allowed-programs rules are enforced, students may
                      not run PowerShell, or batch files from outside Windows and Program
                      Files (this script's folder), so the script is blocked;
      4. waits at most -TimeoutMinutes, prints the script's output and exit code per PC, and
         deletes the copied folder again.
    Input is closed (a "pause" does not wait). A script that is still running after the time
    limit is stopped. The script runs once, now; it is not repeated at the next start.

    -Shell PowerShell|Cmd runs a typed command instead of a saved script: the command text comes
    from the environment variable LAB_CUSTOM_COMMAND (so it never shows on a command line or in
    a log), is saved as Command.ps1 or Command.cmd in a temporary folder on the server, and runs
    the same way. The temporary folder is deleted afterwards.

.EXAMPLE
    .\Invoke-LabCustomScript.ps1 -Name 'Install fonts' -As Admin
.EXAMPLE
    .\Invoke-LabCustomScript.ps1 -Name 'Map drive' -As User -ComputerName LAB-01, LAB-02
.EXAMPLE
    $env:LAB_CUSTOM_COMMAND = 'Get-Volume C | Select-Object SizeRemaining'
    .\Invoke-LabCustomScript.ps1 -Shell PowerShell -As Admin
#>
[CmdletBinding(DefaultParameterSetName = 'Script')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Script')][string]$Name,
    [Parameter(Mandatory, ParameterSetName = 'Command')][ValidateSet('PowerShell', 'Cmd')][string]$Shell,
    [ValidateSet('Admin', 'User')][string]$As = 'Admin',
    [string[]]$ComputerName,
    [ValidateRange(1, 120)][int]$TimeoutMinutes = 10
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$tempRoot = $null
$commandText = $null
if ($PSCmdlet.ParameterSetName -eq 'Command') {
    $commandText = [string]$env:LAB_CUSTOM_COMMAND
    if (-not $commandText.Trim()) { throw 'No command to run: LAB_CUSTOM_COMMAND is empty.' }
    $Name = 'Command'
    $file = if ($Shell -eq 'PowerShell') { 'Command.ps1' } else { 'Command.cmd' }
    # Filled in at the start of the run below, so a failure before it leaves nothing behind.
    $tempRoot = Join-Path ([IO.Path]::GetTempPath()) ('LabCommand-{0}' -f [guid]::NewGuid().ToString('N'))
    $folder = Join-Path $tempRoot $Name
}
else {
    # Same rule as custom_scripts::check_name in Lab Manager: also a safe folder and file name.
    if ($Name -notmatch '^[A-Za-z0-9][A-Za-z0-9 ._-]{0,59}$' -or $Name.EndsWith('.') -or $Name.EndsWith(' ')) {
        throw ('"{0}" is not a valid script name.' -f $Name)
    }
    $folder = Join-Path (Get-LabCustomScriptsFolder -Lab $Lab) $Name
    if (-not (Test-Path -LiteralPath $folder -PathType Container)) {
        throw ('{0} does not exist. Add the script on the Custom scripts page first.' -f $folder)
    }
    $main = @('.ps1', '.cmd', '.bat' | ForEach-Object { Join-Path $folder ($Name + $_) } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf })
    if ($main.Count -eq 0) { throw ('{0} has no {1}.ps1, {1}.cmd or {1}.bat.' -f $folder, $Name) }
    if ($main.Count -gt 1) { throw ('{0} has more than one script called {1}: keep only one of .ps1, .cmd and .bat.' -f $folder, $Name) }
    $file = Split-Path -Leaf $main[0]
}

if (-not $ComputerName) { $ComputerName = Get-LabPcNames -Lab $Lab }
$serverName = [string]$Lab.ServerName
$ComputerName = @($ComputerName | Where-Object { $_ -and $_ -ne $serverName } | Sort-Object -Unique)
if ($ComputerName.Count -eq 0) { throw 'No lab PCs to run the script on (the server is never included).' }

$runId = 'Lab-{0:yyyyMMdd-HHmmss}-{1}' -f (Get-Date), ([guid]::NewGuid().ToString('N').Substring(0, 6))
$runDir = 'C:\ProgramData\Lab\Run\{0}' -f $runId
$who = if ($As -eq 'Admin') { 'as administrator' } else { 'as the signed-in user' }
Write-Host ('Running {0} {1} on {2} PC(s): {3}' -f $file, $who, $ComputerName.Count, ($ComputerName -join ', '))

$connectErrors = @()
$sessions = @(New-PSSession -ComputerName $ComputerName -ErrorAction SilentlyContinue -ErrorVariable connectErrors)
$reached = @($sessions | ForEach-Object { $_.ComputerName })
$notReached = @($ComputerName | Where-Object { $reached -notcontains $_ })
if ($notReached.Count -gt 0) {
    Write-Host ('Not reached (switched off or not answering), skipped: {0}' -f ($notReached -join ', '))
    $first = @($connectErrors | Where-Object { $_ }) | Select-Object -First 1
    if ($first) { Write-Host ('  First connection error: {0}' -f $first.Exception.Message) }
}
if ($sessions.Count -eq 0) { throw 'None of the PCs answered. Switch them on (PCs page) and try again.' }

$problems = 0
try {
    if ($tempRoot) {
        $null = New-Item -ItemType Directory -Path $folder -Force
        $path = Join-Path $folder $file
        if ($Shell -eq 'PowerShell') {
            # UTF-8 with BOM: Windows PowerShell 5.1 reads a file without one as ANSI.
            [IO.File]::WriteAllText($path, $commandText, (New-Object System.Text.UTF8Encoding($true)))
        }
        else {
            # cmd.exe reads a batch file in the OEM code page; a "@echo off" first keeps the output readable.
            $oem = [System.Text.Encoding]::GetEncoding([Globalization.CultureInfo]::CurrentCulture.TextInfo.OEMCodePage)
            [IO.File]::WriteAllText($path, ('@echo off' + "`r`n" + ($commandText -replace "`r?`n", "`r`n")), $oem)
        }
    }
    # 1. An empty run folder on each PC; Copy-Item then creates <run folder>\<Name> as a copy of the script folder.
    $prepareErrors = @()
    $null = Invoke-Command -Session $sessions -ArgumentList $runDir -ErrorAction SilentlyContinue -ErrorVariable prepareErrors -ScriptBlock {
        param([string]$RunDir)
        $null = New-Item -ItemType Directory -Path $RunDir -Force
        # Only Administrators and SYSTEM (by SID) may read the copy: ProgramData lets every user
        # read by default, and the files may hold settings students should not see.
        $acl = Get-Acl -LiteralPath $RunDir
        $acl.SetAccessRuleProtection($true, $false)
        foreach ($rule in @($acl.Access)) { $null = $acl.RemoveAccessRule($rule) }
        foreach ($sid in 'S-1-5-32-544', 'S-1-5-18') {
            $identity = New-Object System.Security.Principal.SecurityIdentifier($sid)
            $acl.AddAccessRule((New-Object System.Security.AccessControl.FileSystemAccessRule($identity, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
        }
        Set-Acl -LiteralPath $RunDir -AclObject $acl
    }
    Write-LabRemoteError -ErrorList $prepareErrors
    $failedPrepare = @($prepareErrors | Where-Object { $_ } | ForEach-Object { $_.OriginInfo.PSComputerName })
    $problems += $failedPrepare.Count

    # 2. Copy the folder (one PC after the other; a PC that fails is left out).
    $ready = @()
    foreach ($session in $sessions) {
        if ($failedPrepare -contains $session.ComputerName) { continue }
        try {
            Copy-Item -LiteralPath $folder -Destination (Join-Path $runDir $Name) -ToSession $session -Recurse -Force
            $ready += $session
        }
        catch {
            $problems++
            Write-Warning ('{0}: copying the files failed: {1}' -f $session.ComputerName, $_.Exception.Message)
        }
    }
    if ($ready.Count -eq 0) { throw 'The script could not be copied to any PC.' }

    # 3. Run it on all PCs at the same time.
    $remote = {
        param([string]$RunDir, [string]$Name, [string]$File, [string]$As, [int]$TimeoutSeconds)
        $ErrorActionPreference = 'Stop'
        $result = [ordered]@{ Computer = $env:COMPUTERNAME; Result = 'Failed'; ExitCode = $null; User = ''; Output = '' }
        $work = Join-Path $RunDir $Name
        $outFile = Join-Path $RunDir 'output.txt'
        $wrapper = Join-Path $RunDir 'run.cmd'
        $cmd = Join-Path $env:WINDIR 'System32\cmd.exe'

        function Stop-ProcessTree {
            param([int]$ProcessId)
            $ErrorActionPreference = 'Continue'   # PS 5.1 turns stderr lines into errors under Stop
            $output = & (Join-Path $env:WINDIR 'System32\taskkill.exe') /PID $ProcessId /T /F 2>&1 | Out-String
            $code = $LASTEXITCODE
            $ErrorActionPreference = 'Stop'
            # 128: the process ended by itself in the meantime.
            if ($code -ne 0 -and $code -ne 128) { Write-Warning ('{0}: could not stop the script: {1}' -f $env:COMPUTERNAME, $output.Trim()) }
        }

        try {
            $scriptPath = Join-Path $work $File
            if (-not (Test-Path -LiteralPath $scriptPath -PathType Leaf)) { throw ('{0} is missing after the copy.' -f $scriptPath) }
            if ($File -like '*.ps1') {
                $command = '"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{0}"' -f $scriptPath
            }
            else {
                $command = 'call "{0}"' -f $scriptPath
            }
            # Runs the script from its own folder, with all output in one file and no input.
            $lines = @(
                '@echo off',
                ('cd /d "{0}"' -f $work),
                ('{0} > "{1}" 2>&1 < nul' -f $command, $outFile),
                'exit /b %ERRORLEVEL%'
            )
            Set-Content -LiteralPath $wrapper -Value $lines -Encoding ASCII
            $arguments = '/d /c "{0}"' -f $wrapper

            if ($As -eq 'Admin') {
                $result.User = '{0}\{1}' -f $env:USERDOMAIN, $env:USERNAME
                $process = Start-Process -FilePath $cmd -ArgumentList $arguments -WorkingDirectory $work -WindowStyle Hidden -PassThru
                $null = $process.Handle   # without it, ExitCode stays empty after the process ends
                if ($process.WaitForExit($TimeoutSeconds * 1000)) {
                    $result.ExitCode = $process.ExitCode
                    $result.Result = if ($process.ExitCode -eq 0) { 'OK' } else { 'Failed' }
                }
                else {
                    Stop-ProcessTree -ProcessId $process.Id
                    $result.Result = 'Timeout'
                }
            }
            else {
                # The signed-in user: the owner of an Explorer process, or of Lab Client on
                # a PC that starts in it (no text parsing of quser, whose output depends on the Windows language).
                $owners = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='explorer.exe' OR Name='lab-client.exe'" | ForEach-Object {
                        $owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwner
                        if ($owner.ReturnValue -eq 0 -and $owner.User -and $owner.Domain -ne 'NT AUTHORITY') { '{0}\{1}' -f $owner.Domain, $owner.User }
                    } | Sort-Object -Unique)
                if ($owners.Count -eq 0) {
                    $result.Result = 'NoUser'
                    return [pscustomobject]$result
                }
                $user = $owners[0]
                $result.User = $user
                # The user needs to read the files and write the output next to them.
                $acl = Get-Acl -LiteralPath $RunDir
                $rule = New-Object System.Security.AccessControl.FileSystemAccessRule($user, 'Modify', 'ContainerInherit, ObjectInherit', 'None', 'Allow')
                $acl.AddAccessRule($rule)
                Set-Acl -LiteralPath $RunDir -AclObject $acl

                $taskPath = '\Lab\'
                $taskName = 'Lab Manager custom script {0}' -f (Split-Path -Leaf $RunDir)
                $action = New-ScheduledTaskAction -Execute $cmd -Argument $arguments -WorkingDirectory $work
                $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
                $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
                    -ExecutionTimeLimit (New-TimeSpan -Seconds $TimeoutSeconds)
                $null = Register-ScheduledTask -TaskName $taskName -TaskPath $taskPath -Action $action -Principal $principal -Settings $settings -Force
                try {
                    $startedAt = Get-Date
                    Start-ScheduledTask -TaskName $taskName -TaskPath $taskPath
                    $deadline = $startedAt.AddSeconds($TimeoutSeconds + 60)
                    while ($true) {
                        Start-Sleep -Seconds 2
                        $task = Get-ScheduledTask -TaskName $taskName -TaskPath $taskPath
                        $info = Get-ScheduledTaskInfo -InputObject $task
                        $ran = $info.LastRunTime -ge $startedAt.AddSeconds(-5)
                        # 267009 (0x41301): still running.
                        if ($task.State -ne 'Running' -and $ran -and $info.LastTaskResult -ne 267009) { break }
                        if (-not $ran -and $task.State -ne 'Running' -and ((Get-Date) - $startedAt).TotalSeconds -gt 30) {
                            throw ('the scheduled task for {0} did not start (signed out in the meantime?)' -f $user)
                        }
                        if ((Get-Date) -gt $deadline) {
                            Stop-ScheduledTask -TaskName $taskName -TaskPath $taskPath
                            $result.Result = 'Timeout'
                            break
                        }
                    }
                    if ($result.Result -ne 'Timeout') {
                        $code = [int64]$info.LastTaskResult
                        # Read as unsigned, so 0x800704EC compares equal whether it comes back signed or not.
                        if ($code -lt 0) { $code += 4294967296 }
                        $result.ExitCode = $code
                        if ($code -eq 0) { $result.Result = 'OK' }
                        elseif ($code -eq 267014) { $result.Result = 'Timeout' }   # 0x41306: stopped at the time limit
                        elseif ($code -eq 2147943660) {
                            # 0x800704EC ERROR_ACCESS_DISABLED_BY_POLICY
                            $result.Output = 'Blocked by the allowed-programs rules (students may not run PowerShell, or batch files from outside Windows and Program Files).'
                        }
                    }
                }
                finally {
                    Unregister-ScheduledTask -TaskName $taskName -TaskPath $taskPath -Confirm:$false
                }
            }
            if (Test-Path -LiteralPath $outFile) {
                # cmd.exe and powershell.exe write redirected output in the OEM code page.
                $oem = [System.Text.Encoding]::GetEncoding([Globalization.CultureInfo]::CurrentCulture.TextInfo.OEMCodePage)
                $text = [System.IO.File]::ReadAllText($outFile, $oem).TrimEnd()
                if ($text) { $result.Output = (@($result.Output, $text) | Where-Object { $_ }) -join "`n" }
            }
        }
        catch {
            $result.Result = 'Failed'
            $result.Output = (@($result.Output, $_.Exception.Message) | Where-Object { $_ }) -join "`n"
        }
        finally {
            # The copy may hold files the teacher does not want left on the PC.
            try { Remove-Item -LiteralPath $RunDir -Recurse -Force }
            catch { $result.Output = (@($result.Output, ('(could not delete {0}: {1})' -f $RunDir, $_.Exception.Message)) | Where-Object { $_ }) -join "`n" }
        }
        return [pscustomobject]$result
    }

    $runErrors = @()
    $results = @(Invoke-Command -Session $ready -ScriptBlock $remote `
            -ArgumentList $runDir, $Name, $file, $As, ($TimeoutMinutes * 60) `
            -ErrorAction SilentlyContinue -ErrorVariable runErrors)
    Write-LabRemoteError -ErrorList $runErrors
    $problems += @($runErrors | Where-Object { $_ }).Count

    $maxLines = 40
    $ran = 0
    $noUser = @()
    foreach ($r in @($results | Sort-Object Computer)) {
        switch ($r.Result) {
            'OK' { $ran++; Write-Host ('{0}: done (exit code 0, as {1})' -f $r.Computer, $r.User) }
            'NoUser' { $noUser += $r.Computer; Write-Host ('{0}: nobody signed in - not run' -f $r.Computer) }
            'Timeout' { $problems++; Write-Warning ('{0}: stopped after {1} minute(s) without finishing' -f $r.Computer, $TimeoutMinutes) }
            default {
                $problems++
                if ($null -ne $r.ExitCode) { Write-Warning ('{0}: failed (exit code {1}, as {2})' -f $r.Computer, $r.ExitCode, $r.User) }
                else { Write-Warning ('{0}: failed' -f $r.Computer) }
            }
        }
        if ($r.Output) {
            $lines = @(([string]$r.Output) -split "`r?`n")
            if ($lines.Count -gt $maxLines) {
                Write-Host ('    ({0} earlier line(s) not shown)' -f ($lines.Count - $maxLines))
                $lines = $lines[($lines.Count - $maxLines)..($lines.Count - 1)]
            }
            foreach ($line in $lines) { Write-Host ('    {0}' -f $line) }
        }
    }
}
finally {
    Remove-PSSession -Session $sessions
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot)) { Remove-Item -LiteralPath $tempRoot -Recurse -Force }
}

Write-Host ('{0}: done on {1} PC(s), {2} problem(s), {3} not reached, {4} with nobody signed in.' -f $file, $ran, $problems, $notReached.Count, $noUser.Count)
if ($problems -gt 0) { throw ('{0} PC(s) reported a problem with {1}; see the lines above.' -f $problems, $file) }
