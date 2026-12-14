<#
.SYNOPSIS
    Creates (or resets) one MySQL database and login per lab seat.

.DESCRIPTION
    Seat NN gets database labNN and login labNN with password "password" (the same for every
    seat; students type it when Workbench asks). Seats 1 ... PcCount are the lab PCs; seat
    PcCount+1 is the server seat (only when ServerIsStudentSeat is on).
    -Mode Create : creates the databases and logins, and sets every login's password back to
                   "password" (safe to run again). On the server, when it is a student seat, it
                   also saves the server seat's Workbench connection (the PCs get theirs from
                   the startup script), and adds mysql.exe's folder to the system PATH.
    -Mode Reset  : empties the databases (DROP + CREATE). Logins and permissions stay.
    -Seat N      : only that seat (default: all seats).
    -Apply       : also runs the SQL on the local MySQL server as root. The root password is
                   read from the environment variable LAB_MYSQL_ROOT_PASSWORD (Lab Manager
                   sets it); it is passed to mysql.exe in a temporary option file, never on
                   the command line. Without -Apply the .sql file is only written.

.EXAMPLE
    .\New-LabMySqlUsers.ps1 -Mode Create
.EXAMPLE
    .\New-LabMySqlUsers.ps1 -Mode Reset -Seat 7 -Apply
#>
[CmdletBinding()]
param(
    [ValidateSet('Create', 'Reset')][string]$Mode = 'Create',
    [ValidateRange(0, 99)][int]$Seat = 0,
    [switch]$Apply,
    [string]$OutFile
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$serverSeat = Test-LabServerSeat -Lab $Lab
$count = [int]$Lab.PcCount
if ($serverSeat) { $count++ }
$clientHosts = [string]$Lab.NetworkPrefix + '%'
if ($clientHosts -notmatch '^[0-9.%]+$') { throw ('NetworkPrefix in lab.json looks wrong: {0}' -f $Lab.NetworkPrefix) }
if ($Seat -gt $count) { throw ('Seat {0} does not exist (1 ... {1}).' -f $Seat, $count) }
if (-not $OutFile) { $OutFile = Join-Path $PSScriptRoot ('lab-mysql-{0}.sql' -f $Mode.ToLower()) }
$seats = if ($Seat -gt 0) { @($Seat) } else { 1..$count }

$lines = New-Object System.Collections.Generic.List[string]
$lines.Add(('-- Generated {0:yyyy-MM-dd HH:mm} by New-LabMySqlUsers.ps1, mode {1}' -f (Get-Date), $Mode))
foreach ($i in $seats) {
    $name = 'lab{0:D2}' -f $i
    if ($Mode -eq 'Create') {
        $lines.Add(('CREATE DATABASE IF NOT EXISTS {0};' -f $name))
        $hostList = @($clientHosts)
        if ($serverSeat -and $i -eq $count) { $hostList += 'localhost', '127.0.0.1' }   # the server seat may connect locally
        foreach ($h in $hostList) {
            $lines.Add(("CREATE USER IF NOT EXISTS '{0}'@'{1}' IDENTIFIED BY '{2}';" -f $name, $h, $LabMySqlSeatPassword))
            # Logins made before (password labNN), or changed by a student, get the lab password again.
            $lines.Add(("ALTER USER '{0}'@'{1}' IDENTIFIED BY '{2}';" -f $name, $h, $LabMySqlSeatPassword))
            $lines.Add(("GRANT ALL PRIVILEGES ON {0}.* TO '{0}'@'{1}';" -f $name, $h))
        }
    }
    else {
        $lines.Add(('DROP DATABASE IF EXISTS {0};' -f $name))
        $lines.Add(('CREATE DATABASE {0};' -f $name))
    }
}
$lines.Add('FLUSH PRIVILEGES;')
Set-Content -LiteralPath $OutFile -Value $lines -Encoding ASCII
Write-Host ('Written {0} ({1} seat(s)).' -f $OutFile, @($seats).Count)

if ($Mode -eq 'Create' -and $serverSeat -and ($Seat -eq 0 -or $Seat -eq $count) -and
    $env:COMPUTERNAME -eq [string]$Lab.ServerName) {
    # The startup script does not run on the server, and the server's student profile is not reset:
    # the connection goes into the Default profile (for a new student profile) and into a student
    # profile that has no Workbench connections yet. Saved connections are never overwritten there.
    # A failure here is reported but does not stop the logins from being created below.
    try {
        $profiles = @(Get-LabDefaultProfilePath)
        $pattern = '^{0}(\..+)?$' -f [regex]::Escape([string]$Lab.StudentUser)
        # Registered profiles only (same lookup as the startup script's profile reset).
        $profiles += @(Get-CimInstance -ClassName Win32_UserProfile |
                Where-Object { $_.LocalPath -and ((Split-Path -Leaf $_.LocalPath) -match $pattern) } |
                ForEach-Object { $_.LocalPath })
        foreach ($path in $profiles) {
            $isDefault = ($path -eq $profiles[0])
            if (Set-LabWorkbenchConnection -Lab $Lab -Seat $count -ProfilePath $path -OnlyIfMissing:(-not $isDefault)) {
                Write-Host ('Workbench connection lab{0:D2} saved in {1}.' -f $count, $path)
            }
        }
    }
    catch {
        Write-Warning ('The server seat''s Workbench connection was not saved: {0}' -f $_.Exception.Message)
    }
}

if ($Mode -eq 'Create' -and $env:COMPUTERNAME -eq [string]$Lab.ServerName) {
    # The PCs' startup script does the same at every start. Reported, but never stops the logins.
    try {
        $pathResult = Add-LabMySqlPath
        if (-not $pathResult) { Write-Warning 'No mysql.exe under Program Files\MySQL on this computer; nothing added to PATH.' }
        elseif ($pathResult.Changed) { Write-Host ('{0} added to the system PATH (new sign-ins and command prompts see it).' -f $pathResult.Folder) }
    }
    catch {
        Write-Warning ('MySQL was not added to the system PATH: {0}' -f $_.Exception.Message)
    }
}

if (-not $Apply) {
    Write-Host 'Open it in MySQL Workbench on the server (connected as root) and run it, or run again with -Apply.'
    return
}

$password = $env:LAB_MYSQL_ROOT_PASSWORD
if (-not $password) { throw 'LAB_MYSQL_ROOT_PASSWORD is not set.' }
$mysql = @(Get-ChildItem -Path (Join-Path $env:ProgramFiles 'MySQL\MySQL Server*\bin\mysql.exe') |
        Sort-Object FullName -Descending | Select-Object -First 1)
if ($mysql.Count -eq 0) { throw 'mysql.exe not found under Program Files\MySQL. Install MySQL Server on this PC first.' }

$optionFile = Join-Path $env:TEMP ('lab-mysql-{0}.cnf' -f [guid]::NewGuid())
try {
    if ($password -match "[\r\n]" -or ($password.Contains('"') -and $password.Contains("'"))) {
        throw 'This root password cannot be passed safely (it contains a line break, or both kinds of quote). Use the .sql file in MySQL Workbench instead.'
    }
    $quoted = if ($password.Contains('"')) { "'" + $password.Replace('\', '\\') + "'" } else { '"' + $password.Replace('\', '\\') + '"' }
    Set-Content -LiteralPath $optionFile -Value @('[client]', 'user=root', ('password={0}' -f $quoted)) -Encoding ASCII
    # 'Continue' so that mysql.exe warnings on stderr are read as text instead of stopping the script;
    # success or failure is decided by the exit code below.
    $ErrorActionPreference = 'Continue'
    $output = Get-Content -LiteralPath $OutFile -Raw |
        & $mysql[0].FullName ('--defaults-extra-file={0}' -f $optionFile) 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('mysql.exe failed (exit code {0}): {1}' -f $code, $output.Trim()) }
    if ($output.Trim()) { Write-Host $output.Trim() }
    Write-Host ('MySQL: {0} done for {1} seat(s).' -f $Mode, @($seats).Count)
}
finally {
    if (Test-Path -LiteralPath $optionFile) { Remove-Item -LiteralPath $optionFile -Force }
}
