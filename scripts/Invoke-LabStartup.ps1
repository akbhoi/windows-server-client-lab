<#
.SYNOPSIS
    Computer startup script for the lab PCs. Runs as SYSTEM at every start, before anyone signs in.

.DESCRIPTION
    1. Resets the student account: deletes the student's Windows profile (desktop, settings,
       browser history, app settings). Windows creates a fresh one at the next sign-in. If a
       student profile folder could not be deleted, its Desktop, Downloads and Documents are emptied, so
       only the student files folder keeps files across a restart.
    2. Makes sure the student files folder (C:\StudentFiles) exists and students may save
       there, and puts "Student Files" and "Student Work" shortcuts on the public desktop.
       Files in the student files folder are NOT deleted at restart. Adds a RapidTyping shortcut
       when RapidTyping is installed in \\<server>\RapidTyping.
    3. Removes every ticked app listed under "Remove" in Config\software.json, and turns off the
       Windows features an entry names (WSL: Microsoft-Windows-Subsystem-Linux and
       VirtualMachinePlatform; takes effect at the next restart). Then takes off the ticked
       Windows apps listed under "WindowsApps": Store apps are removed for every user and
       deprovisioned (new and reset profiles do not get them back), optional parts
       (capabilities) are removed and Windows features turned off. OneDrive is also
       uninstalled from Program Files, taken out of the Default profile and turned off by
       policy. The apps in
       $KeptWindowsApps (Windows Security, Store, Calculator, Notepad, Paint, ...) are never removed.
    4. Installs every enabled app listed under "Apps" that is missing or too old. An app given as
       a .zip (Apache NetBeans) is unpacked into the folder in its options and registered under
       Installed apps; NetBeans is pointed at JAVA_HOME.
    5. Turns on "Wake on Magic Packet" on the wired network card and allows it to wake the computer,
       so Lab Manager can switch the PC on.
    6. Saves this seat's MySQL Workbench connection (login labNN, no password) in the Default user
       profile, so the student finds it in Workbench after every reset. The Workbench desktop icon
       opens that connection directly, so Workbench only asks for the password.
    7. Adds the folder of mysql.exe (MySQL Server's bin, or MySQL Workbench) to the system PATH.
    8. Adds the printers shared on Lab Manager's Printers page (Config\printers.json): installs
       each driver from the share, adds the printer for every user of the PC (per-machine
       connection) and sets the students' default printer; removes printers no longer shared.
    9. Installs or updates Lab Client from \\<server>\Software\LabClient into
       C:\Program Files\Lab Client and starts it at every sign-in (HKLM Run).
       On a PC that starts in Lab Client instead of the desktop (Set-LabClientStart.ps1) it also
       keeps a spare copy, restores a missing Lab Client from it, and writes the list of programs
       for the home screen. Without any copy the PC stops at the Windows sign-in screen.
    10. Removes every desktop shortcut except Student Files, Student Work, LibreOffice, NetBeans,
       MySQL Workbench and RapidTyping (public desktop and the Default profile's desktop).
    Writes a log to \\<server>\Logs$\<PC name>.log and C:\Windows\Temp\LabStartup.log.

    Settings: Config\lab.json, Config\software.json and Config\printers.json (edit them with Lab Manager).
#>

$ErrorActionPreference = 'Stop'
$LocalLog = Join-Path $env:WINDIR 'Temp\LabStartup.log'
$ServerLog = $null

function Write-Log {
    param([Parameter(Mandatory)][string]$Message)
    $line = '{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $Message
    Add-Content -LiteralPath $LocalLog -Value $line
    if (-not $script:ServerLog) { return }
    try {
        Add-Content -LiteralPath $script:ServerLog -Value $line
    }
    catch {
        Add-Content -LiteralPath $LocalLog -Value ('    (server log not written: {0})' -f $_.Exception.Message)
    }
}

function Expand-LabText {
    # Replaces {SHARE}, {SERVER} and {JAVA_HOME} and expands %ENVIRONMENT% variables.
    param([AllowEmptyString()][string]$Text)
    if (-not $Text) { return '' }
    $result = $Text.Replace('{SHARE}', $script:Share).Replace('{SERVER}', $script:Lab.ServerName)
    if ($result.Contains('{JAVA_HOME}')) { $result = $result.Replace('{JAVA_HOME}', (Get-JavaHome)) }
    return [Environment]::ExpandEnvironmentVariables($result)
}

function Reset-StudentProfile {
    param([Parameter(Mandatory)][string]$User)
    $account = '{0}\{1}' -f $Lab.NetBios, $User
    $pattern = '^{0}(\..+)?$' -f [regex]::Escape($User)   # student, student.LAB, student.LAB.000 ...
    $sid = $null
    try {
        $sid = (New-Object System.Security.Principal.NTAccount($account)).Translate(
            [System.Security.Principal.SecurityIdentifier]).Value
    }
    catch {
        Write-Log ('WARNING  could not look up {0} ({1}); matching profile folders by name' -f $account, $_.Exception.Message)
    }

    $profiles = @(Get-CimInstance -ClassName Win32_UserProfile | Where-Object {
            ($sid -and $_.SID -eq $sid) -or ($_.LocalPath -and ((Split-Path -Leaf $_.LocalPath) -match $pattern))
        })
    foreach ($userProfile in $profiles) {
        if ($userProfile.Loaded) { Write-Log ('RESET    {0} is in use - not removed' -f $userProfile.LocalPath); continue }
        Remove-CimInstance -InputObject $userProfile
        Write-Log ('RESET    student profile removed ({0})' -f $userProfile.LocalPath)
    }

    # Folders left behind by an earlier failed delete (no longer registered as a profile).
    $registered = @(Get-CimInstance -ClassName Win32_UserProfile | ForEach-Object { $_.LocalPath })
    $usersRoot = Split-Path -Parent $env:PUBLIC
    $leftovers = @(Get-ChildItem -LiteralPath $usersRoot -Directory -Force |
            Where-Object { $_.Name -match $pattern -and $registered -notcontains $_.FullName })
    foreach ($dir in $leftovers) {
        # rd does not follow the junctions inside a profile, unlike Remove-Item in PowerShell 5.1
        $null = & cmd.exe /c ('rd /s /q "{0}"' -f $dir.FullName)
        if (Test-Path -LiteralPath $dir.FullName) {
            Write-Log ('WARNING  could not fully delete leftover folder {0}' -f $dir.FullName)
        }
        else {
            Write-Log ('RESET    leftover folder removed ({0})' -f $dir.FullName)
        }
    }
}

function Clear-StudentProfileFolders {
    # Runs after Reset-StudentProfile. A student profile it could not delete (still loaded, or a
    # delete that failed) would keep what the student saved on the desktop, in Downloads or in the
    # profile's own Documents folder (used if the Documents redirect did not apply), so those
    # folders are emptied in every student profile folder that is still there. Only the student
    # files folder keeps files across a restart: a folder that is a link, or is the student files
    # folder itself, is never emptied. Folders are deleted with rd,
    # which does not follow junctions (Remove-Item -Recurse in PowerShell 5.1 does); a junction or
    # link is removed itself, never what it points to. desktop.ini stays (folder look).
    param([Parameter(Mandatory)][string]$User)
    $pattern = '^{0}(\..+)?$' -f [regex]::Escape($User)
    $usersRoot = Split-Path -Parent $env:PUBLIC
    $studentFiles = ([string]$Lab.StudentFiles).TrimEnd('\')
    $problems = @()
    foreach ($userDir in @(Get-ChildItem -LiteralPath $usersRoot -Directory -Force | Where-Object { $_.Name -match $pattern })) {
        foreach ($sub in 'Desktop', 'Downloads', 'Documents') {
            $folder = Join-Path $userDir.FullName $sub
            if (-not (Test-Path -LiteralPath $folder)) { continue }
            $folderItem = Get-Item -LiteralPath $folder -Force
            if (($folderItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -or
                $folderItem.FullName.TrimEnd('\') -eq $studentFiles) {
                Write-Log ('RESET    {0} left alone (a link, or the student files folder)' -f $folder)
                continue
            }
            $removed = 0
            foreach ($item in @(Get-ChildItem -LiteralPath $folder -Force)) {
                if ($item.Name -eq 'desktop.ini') { continue }
                try {
                    if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
                        if ($item.PSIsContainer) { [System.IO.Directory]::Delete($item.FullName, $false) }
                        else { [System.IO.File]::Delete($item.FullName) }
                    }
                    elseif ($item.PSIsContainer) {
                        # The path goes in through an environment variable: put in the command line,
                        # cmd would expand a % name in it (a folder named %windir% would delete
                        # C:\Windows). A variable's value is not expanded a second time.
                        $env:LAB_DELETE_PATH = $item.FullName
                        try {
                            $ErrorActionPreference = 'Continue'   # read stderr as text; the check below decides
                            $output = & cmd.exe /c 'rd /s /q "%LAB_DELETE_PATH%"' 2>&1 | Out-String
                            $ErrorActionPreference = 'Stop'
                        }
                        finally {
                            Remove-Item -LiteralPath Env:LAB_DELETE_PATH
                        }
                        if (Test-Path -LiteralPath $item.FullName) { throw ('not fully deleted: {0}' -f $output.Trim()) }
                    }
                    else {
                        Remove-Item -LiteralPath $item.FullName -Force
                    }
                    $removed++
                }
                catch {
                    $problems += ('{0} ({1})' -f $item.FullName, $_.Exception.Message)
                }
            }
            if ($removed -gt 0) { Write-Log ('RESET    {0} item(s) deleted from {1}' -f $removed, $folder) }
        }
    }
    if ($problems.Count -gt 0) { throw ('{0} item(s) could not be deleted: {1}' -f $problems.Count, ($problems -join '; ')) }
}

function New-DesktopShortcut {
    param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][string]$Target, [string]$WorkingDirectory,
        [string]$Arguments = '')
    $path = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) ($Name + '.lnk')
    $exists = Test-Path -LiteralPath $path
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($path)   # loads the existing shortcut, if there is one
    # An existing shortcut is kept unless its target or arguments changed (e.g. a new version
    # folder after an update).
    if ($exists -and $shortcut.TargetPath -eq $Target -and [string]$shortcut.Arguments -eq $Arguments) { return }
    $shortcut.TargetPath = $Target
    $shortcut.Arguments = $Arguments
    if ($WorkingDirectory) { $shortcut.WorkingDirectory = $WorkingDirectory }
    $shortcut.Save()
    Write-Log ('FILES    desktop shortcut created: {0}' -f $Name)
}

function Initialize-StudentFiles {
    $folder = [string]$Lab.StudentFiles
    if (-not (Test-Path -LiteralPath $folder)) {
        $null = New-Item -ItemType Directory -Path $folder
        Write-Log ('FILES    created {0}' -f $folder)
    }
    $group = '{0}\{1}' -f $Lab.NetBios, $Lab.StudentGroup
    $ErrorActionPreference = 'Continue'   # read stderr as text; the exit code decides
    $output = & icacls.exe $folder /grant ('{0}:(OI)(CI)M' -f $group) 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('icacls failed on {0}: {1}' -f $folder, $output.Trim()) }
    New-DesktopShortcut -Name 'Student Files' -Target $folder
    New-DesktopShortcut -Name 'Student Work' -Target ('\\{0}\StudentWork' -f $Lab.ServerName)
}

function Add-RapidTypingShortcut {
    # RapidTyping classroom install on the server (Invoke-LabSetup.ps1 -Step RapidTyping).
    $folder = '\\{0}\RapidTyping' -f $Lab.ServerName
    $exe = Join-Path $folder 'RapidTyping.exe'
    if (Test-Path -LiteralPath $exe) { New-DesktopShortcut -Name 'RapidTyping' -Target $exe -WorkingDirectory $folder }
}

function Test-OtherDesktopShortcut {
    # True when a shortcut on the public desktop other than <Name>.lnk already starts $Target (the
    # old NetBeans .exe installer made its own), so a second icon for the same program is not added.
    param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][string]$Target)
    $desktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
    $shell = New-Object -ComObject WScript.Shell
    foreach ($link in @(Get-ChildItem -LiteralPath $desktop -Filter '*.lnk' -File)) {
        if ($link.Name -eq ($Name + '.lnk')) { continue }
        try {
            if ($shell.CreateShortcut($link.FullName).TargetPath -eq $Target) { return $true }
        }
        catch {
            Write-Log ('WARNING  could not read the shortcut {0}: {1}' -f $link.FullName, $_.Exception.Message)
        }
    }
    return $false
}

function Add-AppShortcuts {
    # Desktop shortcuts for installed apps whose installers make none (LibreOffice is installed with
    # CREATEDESKTOPLINK=0, MySQL Workbench only adds a Start menu entry, NetBeans from the .zip has
    # no installer at all). Run after the installs.
    $office = Join-Path $env:ProgramFiles 'LibreOffice\program\soffice.exe'
    if (Test-Path -LiteralPath $office) {
        New-DesktopShortcut -Name 'LibreOffice' -Target $office -WorkingDirectory (Split-Path -Parent $office)
    }
    $mysql = Join-Path $env:ProgramFiles 'MySQL'
    if (Test-Path -LiteralPath $mysql) {
        # The folder name carries the version (MySQL Workbench 8.0 CE ...); the newest one wins.
        $workbench = @(Get-ChildItem -LiteralPath $mysql -Directory | Where-Object { $_.Name -like 'MySQL Workbench*' } |
            ForEach-Object { Join-Path $_.FullName 'MySQLWorkbench.exe' } |
            Where-Object { Test-Path -LiteralPath $_ } | Sort-Object) | Select-Object -Last 1
        if ($workbench) {
            # On a seat the icon opens the seat's saved connection straight away (--query <name>),
            # so Workbench only asks for the password. The Start menu entry opens the home screen.
            $seat = Get-LabSeatNumber -Lab $Lab -ComputerName $env:COMPUTERNAME
            $arguments = ''
            if ($seat -gt 0) { $arguments = '--query "{0}"' -f (Get-LabWorkbenchConnectionName -Seat $seat) }
            New-DesktopShortcut -Name 'MySQL Workbench' -Target $workbench -WorkingDirectory (Split-Path -Parent $workbench) `
                -Arguments $arguments
        }
    }
    # NetBeans in Program Files\NetBeans (the .zip) or NetBeans-<version> (the old installer). The
    # newest build wins: the .zip keeps the files' build dates, a folder name may have no version.
    $netbeans = @(Get-ChildItem -LiteralPath $env:ProgramFiles -Directory | Where-Object { $_.Name -like 'NetBeans*' } |
        ForEach-Object { Join-Path $_.FullName 'netbeans\bin\netbeans64.exe' } |
        Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { Get-Item -LiteralPath $_ } |
        Sort-Object LastWriteTimeUtc) | Select-Object -Last 1
    if ($netbeans -and -not (Test-OtherDesktopShortcut -Name 'NetBeans' -Target $netbeans.FullName)) {
        New-DesktopShortcut -Name 'NetBeans' -Target $netbeans.FullName -WorkingDirectory $netbeans.DirectoryName
    }
}

function Clear-DesktopShortcuts {
    # Removes every shortcut (.lnk, .url) from the public desktop and the Default profile's desktop
    # (copied into the new student profile at sign-in), except the ones the lab wants. Installers
    # and Edge updates add their own icons; this runs after the installs so those go too. Other
    # files are left alone, and the Recycle Bin is not a file, so it stays.
    $keep = 'Student Files', 'Student Work', 'LibreOffice*', '*NetBeans*', 'MySQL Workbench*', 'RapidTyping*'
    $desktops = @([Environment]::GetFolderPath('CommonDesktopDirectory'), (Join-Path (Get-LabDefaultProfilePath) 'Desktop'))
    $shell = New-Object -ComObject WScript.Shell
    foreach ($desktop in $desktops) {
        if (-not (Test-Path -LiteralPath $desktop)) { continue }
        foreach ($file in @(Get-ChildItem -LiteralPath $desktop -File -Force | Where-Object { $_.Extension -eq '.lnk' -or $_.Extension -eq '.url' })) {
            $name = $file.BaseName
            if (@($keep | Where-Object { $name -like $_ }).Count -gt 0) {
                # A kept icon whose program on this PC is gone (e.g. an old NetBeans that was
                # removed) goes too. Network targets are left alone: the server may be off now.
                $target = ''
                if ($file.Extension -eq '.lnk') {
                    try { $target = $shell.CreateShortcut($file.FullName).TargetPath }
                    catch {
                        # Unreadable: kept, as it is one of the lab's own names.
                        Write-Log ('WARNING  could not read the shortcut {0}: {1}' -f $file.FullName, $_.Exception.Message)
                        continue
                    }
                }
                if (-not ($target -match '^[A-Za-z]:\\' -and -not (Test-Path -LiteralPath $target))) { continue }
            }
            Remove-Item -LiteralPath $file.FullName -Force
            Write-Log ('FILES    desktop shortcut removed: {0}' -f $file.FullName)
        }
    }
}

function Add-MySqlPath {
    # The MySQL command-line client in the system PATH, so "mysql" works in a command prompt. Run
    # after the installs; the student signs in after this script, so the session sees the new PATH.
    $result = Add-LabMySqlPath
    if (-not $result) { Write-Log 'MYSQL    no mysql.exe under Program Files\MySQL; nothing added to PATH'; return }
    if ($result.Changed) { Write-Log ('MYSQL    added to the system PATH: {0}' -f $result.Folder) }
}

function Set-WorkbenchConnection {
    # Saved MySQL Workbench connection for this seat (login labNN on the lab MySQL server, no saved
    # password), put in the Default user profile. The student profile is deleted at every start and
    # made again from the Default profile at sign-in, so the connection is always there.
    # MySQL Workbench 26 (an Electron app in Program Files\MySQL\MySQL Workbench) starts
    # powershell.exe every time it opens, to lock down its settings folder. Students may not run
    # PowerShell (AppLocker), so for them it stops with "spawnSync powershell.exe UNKNOWN". It also
    # does not read the 8.0 connections file written below. The lab uses Workbench 8.0 CE.
    if (Test-Path -LiteralPath (Join-Path $env:ProgramFiles 'MySQL\MySQL Workbench\resources\app')) {
        Write-Log 'WARNING  MySQL Workbench 26 is installed: it needs PowerShell, which students cannot start, so it shows an error for them. Put the Workbench 8.0 CE installer on the Software page and keep "MySQL Workbench 26" in the Remove list.'
    }
    $seat = Get-LabSeatNumber -Lab $Lab -ComputerName $env:COMPUTERNAME
    if ($seat -eq 0) { Write-Log ('MYSQL    {0} is not a lab seat; no Workbench connection' -f $env:COMPUTERNAME); return }
    if (Set-LabWorkbenchConnection -Lab $Lab -Seat $seat -ProfilePath (Get-LabDefaultProfilePath)) {
        Write-Log ('MYSQL    Workbench connection set: lab{0:D2} on {1}' -f $seat, $Lab.ServerIp)
    }
}

function Start-AppLockerService {
    # AppLocker needs the Application Identity service. Its startup type is protected against
    # the normal tools, but SYSTEM can set it in the registry.
    $key = 'HKLM:\SYSTEM\CurrentControlSet\Services\AppIDSvc'
    if ((Get-ItemProperty -LiteralPath $key).Start -ne 2) {
        Set-ItemProperty -LiteralPath $key -Name Start -Value 2
        Write-Log 'APPLOCK  Application Identity service set to start automatically'
    }
    if ((Get-Service -Name AppIDSvc).Status -ne 'Running') { Start-Service -Name AppIDSvc }
}

function Invoke-Netsh {
    # Runs netsh with the arguments as one string (SSIDs may contain spaces); returns the exit code.
    param([Parameter(Mandatory)][string]$Arguments)
    $netsh = Join-Path $env:WINDIR 'System32\netsh.exe'
    $process = Start-Process -FilePath $netsh -ArgumentList $Arguments -Wait -PassThru -WindowStyle Hidden
    return $process.ExitCode
}

function Lock-WifiNetwork {
    # Wi-Fi stays on, but only the networks an administrator saved on this PC can be used.
    if (@(Get-Service | Where-Object Name -eq 'WlanSvc').Count -eq 0) { return }   # no Wi-Fi support on this PC
    $root = Join-Path $env:ProgramData 'Microsoft\Wlansvc\Profiles\Interfaces'
    $ssids = @()
    if (Test-Path -LiteralPath $root) {
        foreach ($file in @(Get-ChildItem -LiteralPath $root -Filter '*.xml' -Recurse)) {
            [xml]$xml = Get-Content -LiteralPath $file.FullName -Raw
            $name = [string]$xml.WLANProfile.SSIDConfig.SSID.name
            if ($name -and $name -notmatch '"') { $ssids += $name }
        }
    }
    $ssids = @($ssids | Sort-Object -Unique)
    $marker = Join-Path $env:ProgramData 'Lab\wifi-allowed.txt'
    $wanted = (@('denyall') + $ssids) -join "`r`n"
    if ((Test-Path -LiteralPath $marker) -and ((Get-Content -LiteralPath $marker -Raw).Trim() -eq $wanted)) { return }

    if (Test-Path -LiteralPath $marker) {
        foreach ($old in @(Get-Content -LiteralPath $marker | Select-Object -Skip 1 | Where-Object { $_ })) {
            # The filter may already be gone (removed by hand): a failure here is expected and harmless.
            $null = Invoke-Netsh ('wlan delete filter permission=allow ssid="{0}" networktype=infrastructure' -f $old)
        }
    }
    foreach ($ssid in $ssids) {
        $code = Invoke-Netsh ('wlan add filter permission=allow ssid="{0}" networktype=infrastructure' -f $ssid)
        if ($code -ne 0) { throw ('netsh could not allow the Wi-Fi network "{0}" (exit code {1})' -f $ssid, $code) }
    }
    foreach ($type in 'infrastructure', 'adhoc') {
        # Adding a deny-all filter that already exists fails; the filter is in place either way.
        $null = Invoke-Netsh ('wlan add filter permission=denyall networktype={0}' -f $type)
    }
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $marker) -Force
    Set-Content -LiteralPath $marker -Value $wanted -Encoding UTF8
    Write-Log ('WIFI     only saved networks allowed: {0}' -f $(if ($ssids.Count) { $ssids -join ', ' } else { 'none' }))
}

function Disable-Bluetooth {
    # Turns Bluetooth off for good: Group Policy cannot stop a standard user from pairing devices.
    # Get-PnpDevice -Class errors when nothing matches, so filter afterwards. The child devices
    # (BTH*, e.g. enumerators and paired devices) go first: once the radio is off they vanish, and
    # some of them refuse to be turned off on their own ("Generic failure"). A device that is still
    # on afterwards is a WARNING, not an error: with the Bluetooth service disabled below, nothing
    # new can be paired.
    $devices = @(Get-PnpDevice -PresentOnly | Where-Object { $_.Class -eq 'Bluetooth' -and $_.Status -eq 'OK' } |
        Sort-Object -Property @{ Expression = { [string]$_.InstanceId -notlike 'BTH*' } })
    foreach ($device in $devices) {
        try {
            Disable-PnpDevice -InstanceId $device.InstanceId -Confirm:$false
            Write-Log ('BLUETOOTH turned off: {0}' -f $device.FriendlyName)
        }
        catch {
            $message = $_.Exception.Message
            # Look up only this device. Get-PnpDevice -InstanceId errors when the device has gone,
            # a CIM filter returns nothing instead. WQL needs \ and ' escaped with a backslash.
            $wqlId = ([string]$device.InstanceId -replace '\\', '\\') -replace "'", "\'"
            $still = @(Get-CimInstance -ClassName Win32_PnPEntity -Filter ("PNPDeviceID='{0}'" -f $wqlId) |
                Where-Object { $_.Status -eq 'OK' })
            if ($still.Count -gt 0) {
                Write-Log ('WARNING  Bluetooth: could not turn off "{0}": {1}' -f $device.FriendlyName, $message)
            }
            # Otherwise the device went away or off together with its parent radio; nothing to report.
        }
    }
    $service = @(Get-Service | Where-Object Name -eq 'bthserv') | Select-Object -First 1
    if ($service) {
        if ($service.StartType -ne 'Disabled') { Set-Service -Name bthserv -StartupType Disabled }
        if ($service.Status -ne 'Stopped') { Stop-Service -Name bthserv -Force }
    }
}

function Enable-WakeOnLan {
    # Lets the wired network card switch the PC on when the server sends a magic packet
    # (Lab Manager: Power on), and nothing else. Changes a setting only when it differs, because
    # a change restarts the network card for a moment. Setting names differ between card makers: the common ones
    # are tried, and a wired card without any of them is a WARNING.
    # Every enabled wired card, also one without a cable right now or still starting up.
    $wired = @(Get-NetAdapter -Physical | Where-Object { $_.MediaType -eq '802.3' -and $_.Status -ne 'Disabled' })
    # Devices allowed to wake the PC (Device Manager: "Allow this device to wake the computer"),
    # listed by their device name, which is the card's InterfaceDescription.
    # A failed query must not stop the card settings below; every card is then armed again.
    $powercfg = Join-Path $env:WINDIR 'System32\powercfg.exe'
    $armed = @()
    try { $armed = @((Invoke-LabNative -Path $powercfg -Arguments @('/devicequery', 'wake_armed')) -split '\r?\n' | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
    catch { Write-Log ('WARNING  Wake-on-LAN: could not list the devices allowed to wake the PC: {0}' -f $_.Exception.Message) }
    foreach ($adapter in $wired) {
        $known = $false
        $properties = @(Get-NetAdapterAdvancedProperty -Name $adapter.Name -AllProperties)
        # *WakeOnMagicPacket is the Windows standard; S5WakeOnLan (Realtek) and EnablePME (Intel)
        # allow waking from a full shutdown.
        foreach ($keyword in '*WakeOnMagicPacket', 'S5WakeOnLan', 'EnablePME') {
            $property = @($properties | Where-Object RegistryKeyword -eq $keyword) | Select-Object -First 1
            if (-not $property) { continue }
            $known = $true
            if ([string]$property.RegistryValue -ne '1') {
                Set-NetAdapterAdvancedProperty -Name $adapter.Name -RegistryKeyword $keyword -RegistryValue 1 -NoRestart
                Write-Log ('WAKE     {0}: {1} turned on' -f $adapter.Name, $keyword)
            }
        }
        $power = @(Get-NetAdapterPowerManagement -Name $adapter.Name) | Select-Object -First 1
        if ($power -and [string]$power.WakeOnMagicPacket -eq 'Disabled') {
            Set-NetAdapterPowerManagement -Name $adapter.Name -WakeOnMagicPacket Enabled -NoRestart
            Write-Log ('WAKE     {0}: "Wake on magic packet" turned on' -f $adapter.Name)
            $known = $true
        }
        elseif ($power -and [string]$power.WakeOnMagicPacket -eq 'Enabled') {
            $known = $true
        }
        if (-not $known) {
            Write-Log ('WARNING  Wake-on-LAN: no wake setting found on {0} ({1}); check the BIOS and the card driver' -f $adapter.Name, $adapter.InterfaceDescription)
        }
        # Only a magic packet may wake the PC. "Wake on pattern match" is on by default and also
        # wakes it for ordinary traffic (e.g. the server looking for the PC at every status check),
        # so the PC would come back on by itself right after a hybrid shutdown.
        try {
            $pattern = @($properties | Where-Object RegistryKeyword -eq '*WakeOnPattern') | Select-Object -First 1
            if ($pattern -and [string]$pattern.RegistryValue -ne '0') {
                Set-NetAdapterAdvancedProperty -Name $adapter.Name -RegistryKeyword '*WakeOnPattern' -RegistryValue 0 -NoRestart
                Write-Log ('WAKE     {0}: *WakeOnPattern turned off' -f $adapter.Name)
            }
            if ($power -and [string]$power.WakeOnPattern -eq 'Enabled') {
                Set-NetAdapterPowerManagement -Name $adapter.Name -WakeOnPattern Disabled -NoRestart
                Write-Log ('WAKE     {0}: "Wake on pattern match" turned off' -f $adapter.Name)
            }
        }
        catch { Write-Log ('WARNING  Wake-on-LAN: "Wake on pattern match" not turned off on {0}, so the PC may switch itself on: {1}' -f $adapter.Name, $_.Exception.Message) }
        # Without this the card's wake settings above are not used: Windows only prepares a card
        # that may wake the PC before a hybrid shutdown (Fast Startup), hibernation or sleep.
        $device = [string]$adapter.InterfaceDescription
        if ($armed -notcontains $device) {
            try {
                [void](Invoke-LabNative -Path $powercfg -Arguments @('/deviceenablewake', $device))
                Write-Log ('WAKE     {0}: "Allow this device to wake the computer" turned on' -f $adapter.Name)
            }
            catch { Write-Log ('WARNING  Wake-on-LAN: {0} not allowed to wake the PC: {1}' -f $adapter.Name, $_.Exception.Message) }
        }
    }
}

function Update-Wallpaper {
    # The lab wallpaper chosen in Lab Manager (Wallpaper page) is used from a local copy,
    # so it shows even when the server is slow to answer at sign-in.
    $local = Join-Path $env:ProgramData 'Lab\wallpaper.jpg'
    if (-not (Test-Path -LiteralPath $Share)) { Write-Log 'WALLPAPER server share not reachable; kept as it was'; return }
    $source = Join-Path $Share 'Wallpaper\wallpaper.jpg'
    if (Test-Path -LiteralPath $source) {
        $same = (Test-Path -LiteralPath $local) -and
            ((Get-FileHash -LiteralPath $local).Hash -eq (Get-FileHash -LiteralPath $source).Hash)
        if (-not $same) {
            $null = New-Item -ItemType Directory -Path (Split-Path -Parent $local) -Force
            Copy-Item -LiteralPath $source -Destination $local -Force
            Write-Log 'WALLPAPER updated'
        }
    }
    elseif (Test-Path -LiteralPath $local) {
        Remove-Item -LiteralPath $local -Force
        Write-Log 'WALLPAPER removed (Windows default)'
    }
}

function Install-LabClient {
    # Lab Client (check-in and practical files) from \\<server>\Software\LabClient, copied into
    # Program Files (students may run it there, see New-LabAppLockerPolicy.ps1) and started for
    # everyone who signs in. Nobody is signed in yet, so the old copy is not in use.
    $source = Join-Path $Share 'LabClient\lab-client.exe'
    $dir = Join-Path $env:ProgramFiles 'Lab Client'
    $local = Join-Path $dir 'lab-client.exe'
    if (-not (Test-Path -LiteralPath $Share)) { Write-Log 'CLIENT   server share not reachable; Lab Client kept as it was'; return }
    if (-not (Test-Path -LiteralPath $source)) { Write-Log 'CLIENT   lab-client.exe is not on the share yet (save the settings in Lab Manager)'; return }
    $same = (Test-Path -LiteralPath $local) -and
        ((Get-FileHash -LiteralPath $local).Hash -eq (Get-FileHash -LiteralPath $source).Hash)
    if (-not $same) {
        $null = New-Item -ItemType Directory -Path $dir -Force
        Copy-Item -LiteralPath $source -Destination $local -Force
        Write-Log 'CLIENT   Lab Client installed or updated'
    }
    # A trailing backslash before the closing quote would escape it: leave it off.
    $files = ([string]$Lab.StudentFiles).TrimEnd('\')
    $command = '"{0}" --server {1} --files "{2}"' -f $local, $Lab.ServerName, $files
    $run = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run'
    $current = (Get-ItemProperty -LiteralPath $run).PSObject.Properties['LabClient']
    if (-not $current -or [string]$current.Value -ne $command) {
        Set-ItemProperty -LiteralPath $run -Name 'LabClient' -Value $command
        Write-Log 'CLIENT   starts at every sign-in'
    }
}

function Test-LabClientStart {
    # True when this PC starts in Lab Client instead of the Windows desktop.
    [OutputType([bool])]
    param()
    return (@(Get-LabClientStartPc) -contains $env:COMPUTERNAME)
}

function Confirm-LabClientStart {
    # Without the desktop, a PC without Lab Client would show an empty screen: a spare copy next to
    # it (students cannot write there) is put back when the real one is gone.
    if (-not (Test-LabClientStart)) { return }
    $dir = Join-Path $env:ProgramFiles 'Lab Client'
    $local = Join-Path $dir 'lab-client.exe'
    $spareDir = Join-Path $dir 'Spare'
    $spare = Join-Path $spareDir 'lab-client.exe'
    if (Test-Path -LiteralPath $local) {
        if (-not (Test-Path -LiteralPath $spare) -or
            (Get-FileHash -LiteralPath $spare).Hash -ne (Get-FileHash -LiteralPath $local).Hash) {
            $null = New-Item -ItemType Directory -Path $spareDir -Force
            Copy-Item -LiteralPath $local -Destination $spare -Force
        }
        return
    }
    if (Test-Path -LiteralPath $spare) {
        Copy-Item -LiteralPath $spare -Destination $local -Force
        Write-Log 'WARNING  Lab Client was missing and was put back from the spare copy'
        return
    }
    # The policy (Lab - Computer Settings) switches automatic sign-in on again at the next start.
    Set-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoAdminLogon' -Value '0'
    throw 'Lab Client is missing and there is no copy to restore, so this PC stops at the sign-in screen. Save the settings in Lab Manager, then restart this PC.'
}

function Test-LabHomeProgram {
    # True when students may start $Path and it belongs on the home screen: inside one of the
    # allowed program folders (AppLocker's %PROGRAMFILES% means both Program Files folders).
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Path, [AllowEmptyCollection()][string[]]$Folders)
    foreach ($folder in $Folders) {
        foreach ($root in @($env:ProgramFiles, ${env:ProgramFiles(x86)})) {
            if (-not $root) { continue }
            $pattern = $folder.Replace('%PROGRAMFILES%', $root)
            if ($Path -like $pattern) { return $true }
        }
    }
    return $false
}

function Save-ProgramIcon {
    # The program's icon as a small picture. False when it has none: Lab Client then draws a letter.
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Program, [Parameter(Mandatory)][string]$Path)
    try {
        $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($Program)
        try {
            $bitmap = $icon.ToBitmap()
            try { $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png) }
            finally { $bitmap.Dispose() }
        }
        finally { $icon.Dispose() }
        return $true
    }
    catch { return $false }   # expected for a program on a network share: the letter is enough
}

function Update-LabHome {
    # What Lab Client shows on its school screen and during a class: <Lab Client>\home.json with the
    # school's name, one entry per program (Name, Shortcut, Icon) and one per website (Name, Url),
    # and the school's logo, read by Lab Client (client/src/home.rs).
    # The programs are the shortcuts on the public desktop and in the Start menu whose program
    # is in an allowed folder (Allowed programs page). Run after the installs.
    $dir = Join-Path $env:ProgramFiles 'Lab Client'
    if (-not (Test-Path -LiteralPath (Join-Path $dir 'lab-client.exe'))) { return }
    Add-Type -AssemblyName System.Drawing
    $logo = Join-Path $dir 'logo.png'
    $sharedLogo = Join-Path $Share 'LabClient\logo.png'
    if (Test-Path -LiteralPath $sharedLogo) { Copy-Item -LiteralPath $sharedLogo -Destination $logo -Force }
    elseif ((Test-Path -LiteralPath $Share) -and (Test-Path -LiteralPath $logo)) { Remove-Item -LiteralPath $logo -Force }
    $icons = Join-Path $dir 'Icons'
    if (Test-Path -LiteralPath $icons) { Remove-Item -LiteralPath $icons -Recurse -Force }
    $null = New-Item -ItemType Directory -Path $icons -Force

    $folders = @((Get-LabConfig -Name 'allowed-programs.json').AllowedProgramFolders | Where-Object {
            $_ -and $_ -notlike '*\Veyon\*' -and $_ -notlike '*\Lab Client\*'
        })
    $rapidTyping = '\\{0}\RapidTyping\RapidTyping.exe' -f $Lab.ServerName
    # Help, settings and repair tools that installers put in the Start menu.
    $skip = 'uninstall|safe mode|read ?me|help|manual|documentation|release notes|web ?site|language pref|telemetry|upload center|compare|command (line|prompt)|installer|configur'
    $shell = New-Object -ComObject WScript.Shell
    $seen = @{}
    $programs = @()
    # The desktop first: its MySQL Workbench icon opens the seat's own connection.
    foreach ($root in 'CommonDesktopDirectory', 'CommonPrograms') {
        $links = @(Get-ChildItem -LiteralPath ([Environment]::GetFolderPath($root)) -Filter '*.lnk' -File -Recurse | Sort-Object Name)
        foreach ($link in $links) {
            if ($link.BaseName -match $skip) { continue }
            try { $target = [string]$shell.CreateShortcut($link.FullName).TargetPath }
            catch {
                Write-Log ('WARNING  could not read the shortcut {0}: {1}' -f $link.FullName, $_.Exception.Message)
                continue
            }
            # Lab Client opens the websites itself, in Edge without tabs.
            if ($target -like '*\msedge.exe') { continue }
            if ($target -notlike '*.exe' -or $seen.ContainsKey($target)) { continue }
            $isRapidTyping = $target -eq $rapidTyping
            if (-not $isRapidTyping) {
                if (-not (Test-LabHomeProgram -Path $target -Folders $folders)) { continue }
                if (-not (Test-Path -LiteralPath $target)) { continue }
            }
            $seen[$target] = $true
            $file = '{0:D2}.png' -f ($programs.Count + 1)
            $icon = ''
            if (Save-ProgramIcon -Program $target -Path (Join-Path $icons $file)) { $icon = $file }
            # Shortcuts on the public desktop may be cleaned up later: Lab Client gets its own copy.
            $copy = '{0:D2}.lnk' -f ($programs.Count + 1)
            Copy-Item -LiteralPath $link.FullName -Destination (Join-Path $icons $copy) -Force
            $programs += [pscustomobject]@{ Name = $link.BaseName; Shortcut = $copy; Icon = $icon }
        }
    }
    $school = ''
    if ($Lab.PSObject.Properties['SchoolName']) { $school = [string]$Lab.SchoolName }
    # Settings saved before Lab Manager 2.7 have no list: the home page then.
    $websites = @()
    if ($Lab.PSObject.Properties['HomeWebsites']) {
        $websites = @($Lab.HomeWebsites | Where-Object { $_ -and $_.Url } | ForEach-Object {
                [pscustomobject]@{ Name = [string]$_.Name; Url = [string]$_.Url }
            })
    }
    $homeUri = $null
    if ($websites.Count -eq 0 -and [uri]::TryCreate([string]$Lab.HomePage, [UriKind]::Absolute, [ref]$homeUri)) {
        $websites = @([pscustomobject]@{ Name = ($homeUri.Host -replace '^www\.', ''); Url = [string]$Lab.HomePage })
    }
    $json = ConvertTo-Json -InputObject ([pscustomobject]@{
            SchoolName = $school
            Programs = @($programs | Sort-Object Name)
            Websites = $websites
        }) -Depth 4
    Set-Content -LiteralPath (Join-Path $dir 'home.json') -Value $json -Encoding UTF8
    Write-Log ('CLIENT   home screen with {0} program(s) and {1} website(s)' -f $programs.Count, $websites.Count)
}

# Keyboard Filter: Ctrl+Alt+Del is blocked for students all the time (Microsoft's documentation has
# it under both spellings). The other keys were blocked by Lab Manager 2.3.0 during a locked practical
# and are given back; Lab Client blocks the Windows key and Alt+Tab itself during one.
$BlockedKeys = @('Ctrl+Alt+Del', 'Ctrl+Alt+Delete')
$FreedKeys = @('Shift+Ctrl+Esc', 'Win+L', 'Windows', 'Ctrl+Esc', 'Alt+Tab', 'Alt+Space', 'Ctrl+Win+F',
    'LShift+LAlt+PrintScrn', 'LShift+LAlt+NumLock', 'AltWin', 'CtrlWin', 'ShiftWin')
# Five presses of this key show the sign-in screen, for the teacher. Windows' own choice is the
# Windows key, which students press by chance. 70 is the scan code of Scroll Lock.
$BreakoutKey = 70

function Start-LabKeyboardFilter {
    # Returns $true when the Keyboard Filter service runs, $false when it cannot yet (or never will
    # on this PC); throws with Windows' reason when the service does not start.
    $marker = Join-Path $env:ProgramData 'LabManager\keyboard-filter-unavailable'
    if (Test-Path -LiteralPath $marker) { return $false }
    # Windows Pro lists the feature too, but its service does not start there (Microsoft supports
    # Keyboard Filter only on Enterprise, Education and IoT Enterprise, LTSC included).
    $edition = [string](Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').EditionID
    $feature = @()
    if ($edition -match '^(Enterprise|IoTEnterprise|Education)') {
        $feature = @(Get-WindowsOptionalFeature -Online | Where-Object FeatureName -eq 'Client-KeyboardFilter')
    }
    if ($feature.Count -eq 0) {
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $marker) -Force
        Set-Content -LiteralPath $marker -Value ('Windows {0} has no Keyboard Filter.' -f $edition) -Encoding UTF8
        Write-Log ('KEYS     Windows {0} has no Keyboard Filter: Ctrl+Alt+Del cannot be blocked' -f $edition)
        return $false
    }
    $state = [string]$feature[0].State
    if ($state -eq 'Disabled' -or $state -eq 'DisabledWithPayloadRemoved') {
        $null = Enable-WindowsOptionalFeature -Online -FeatureName 'Client-KeyboardFilter' -All -NoRestart
        Write-Log 'KEYS     Keyboard Filter switched on: Ctrl+Alt+Del is blocked after the next restart'
        return $false
    }
    if ($state -ne 'Enabled') {
        # EnablePending: the service is already listed but cannot start before Windows has really
        # restarted (a hybrid shutdown or a fast-startup boot does not finish the feature).
        Write-Log ('KEYS     Keyboard Filter waits for a restart of this PC ({0})' -f $state)
        return $false
    }
    $service = @(Get-Service | Where-Object Name -eq 'MsKeyboardFilter')
    if ($service.Count -eq 0) { throw 'the Keyboard Filter feature is on, but its service is missing' }
    if ($service[0].Status -ne 'Running') {
        if ([string]$service[0].StartType -ne 'Automatic') { Set-Service -Name 'MsKeyboardFilter' -StartupType Automatic }
        try { Start-Service -Name 'MsKeyboardFilter' }
        catch {
            # Start-Service hides Windows' own reason in the inner exception: log that one.
            $reason = $_.Exception.Message
            if ($_.Exception.InnerException) { $reason = $_.Exception.InnerException.Message }
            throw ('its service does not start: {0}' -f $reason)
        }
    }
    return $true
}

function Set-LabKeyboardFilter {
    # Keyboard Filter (Windows IoT Enterprise, Enterprise and Education; not Pro) is switched on once
    # and works after the next real restart. It never blocks keys for administrators.
    $service = @(Get-Service | Where-Object Name -eq 'MsKeyboardFilter')
    if ($service.Count -eq 0 -or $service[0].Status -ne 'Running') {
        if (-not (Start-LabKeyboardFilter)) { return }
    }
    $namespace = 'root\standardcimv2\embedded'
    $keys = @(Get-CimInstance -Namespace $namespace -ClassName 'WEKF_PredefinedKey')
    $changed = 0
    foreach ($key in $keys) {
        $block = $BlockedKeys -contains $key.Id
        if (-not $block -and $FreedKeys -notcontains $key.Id) { continue }
        if ([bool]$key.Enabled -ne $block) {
            Set-CimInstance -InputObject $key -Property @{ Enabled = $block }
            $changed++
        }
    }
    if (@($keys | Where-Object { $BlockedKeys -contains $_.Id }).Count -eq 0) {
        throw 'Keyboard Filter does not know Ctrl+Alt+Del on this PC, so it is not blocked'
    }
    $settings = @{ DisableKeyboardFilterForAdministrators = 'true'; BreakoutKeyScanCode = [string]$BreakoutKey }
    foreach ($setting in @(Get-CimInstance -Namespace $namespace -ClassName 'WEKF_Settings')) {
        if (-not $settings.ContainsKey($setting.Name)) { continue }
        if ([string]$setting.Value -ne $settings[$setting.Name]) {
            Set-CimInstance -InputObject $setting -Property @{ Value = $settings[$setting.Name] }
            $changed++
        }
    }
    Write-Log ('KEYS     Ctrl+Alt+Del is blocked for students ({0} setting(s) changed)' -f $changed)
}

function Get-PrinterConnection {
    # This PC's per-machine printer connections (printui /ga): registry keys named ,,server,share.
    $root = 'HKLM:\SYSTEM\CurrentControlSet\Control\Print\Connections'
    if (-not (Test-Path -LiteralPath $root)) { return @() }
    return @(Get-ChildItem -LiteralPath $root | ForEach-Object {
            $parts = $_.PSChildName.Split(',')
            if ($parts.Count -ge 4) { [pscustomobject]@{ Server = $parts[2]; Share = $parts[3] } }
        })
}

function Invoke-PrintUi {
    # /q: no message boxes. The script runs as SYSTEM before sign-in, where nobody could close one.
    param([Parameter(Mandatory)][string]$Arguments)
    $process = Start-Process -FilePath (Join-Path $env:WINDIR 'System32\rundll32.exe') `
        -ArgumentList ('printui.dll,PrintUIEntry /q {0}' -f $Arguments) -Wait -PassThru -WindowStyle Hidden
    if ($process.ExitCode -ne 0) { throw ('printui {0} ended with exit code {1}' -f $Arguments, $process.ExitCode) }
}

function Get-PrinterConnectionError {
    # Why Windows did not add a printer connection: printui always reports success, the reason is
    # only in the event log (event 513, with an error code). Empty when nothing is logged.
    [OutputType([string])]
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][datetime]$Since)
    $filter = @{ LogName = 'Microsoft-Windows-PrintService/Admin'; Id = 513; StartTime = $Since }
    # Windows writes the event a moment after printui has ended, so it is looked for up to 5 seconds.
    $deadline = (Get-Date).AddSeconds(5)
    while ($true) {
        # Get-WinEvent reports an error when there is no such event, which is an answer here.
        $events = @(Get-WinEvent -FilterHashtable $filter -ErrorAction SilentlyContinue | Where-Object { $_.Message -like ('*{0}*' -f $Path) })
        if ($events.Count -gt 0 -and $events[0].Message -match '0x[0-9A-Fa-f]+') { return ('Windows error {0}' -f $Matches[0]) }
        if ((Get-Date) -ge $deadline) { return '' }
        Start-Sleep -Milliseconds 250
    }
}

function Install-PrinterDriver {
    # Installs the shared printer's driver as SYSTEM before anyone signs in: students may not
    # install printer drivers (Point and Print needs an administrator since August 2021).
    param([Parameter(Mandatory)]$Printer)
    $name = [string]$Printer.DriverName
    if (@(Get-PrinterDriver | Where-Object Name -eq $name).Count -gt 0) { return }
    $inf = [string]$Printer.DriverInf
    if ($inf) {
        $path = Join-Path $Share $inf
        if (-not (Test-Path -LiteralPath $path)) { throw ('driver package not found: {0}' -f $path) }
        $process = Start-Process -FilePath (Join-Path $env:WINDIR 'System32\pnputil.exe') `
            -ArgumentList ('/add-driver "{0}" /install' -f $path) -Wait -PassThru -WindowStyle Hidden
        # 259: no device on this PC uses the driver (expected: the printer is on the server).
        if ($process.ExitCode -notin 0, 259, 1641, 3010) { throw ('pnputil ended with exit code {0} for {1}' -f $process.ExitCode, $path) }
    }
    Add-PrinterDriver -Name $name
    Write-Log ('PRINTER  driver installed: {0}' -f $name)
}

function Sync-LabPrinters {
    # Adds every printer shared on the Printers page (Config\printers.json) as a per-machine
    # connection, removes the server's printers that are no longer shared, and sets the
    # students' default printer at sign-in. The printer is switched on only when it is needed, so
    # one that cannot be added now is a PRINTER line in the log, not an error of this PC.
    if (-not (Test-Path -LiteralPath $Share)) { Write-Log 'PRINTER  server share not reachable; printers kept as they were'; return }
    $listPath = Join-Path $LabConfigDir 'printers.json'
    $entries = @()
    if (Test-Path -LiteralPath $listPath) { $entries = @((Get-LabConfig -Name 'printers.json').Printers | Where-Object { $_ }) }
    $wanted = @($entries | Where-Object { $_.Enabled -and $_.ShareName })
    $server = [string]$Lab.ServerName
    $serverNames = @($server, ('{0}.{1}' -f $server, $Lab.Domain), [string]$Lab.ServerIp)
    $changed = $false
    foreach ($connection in (Get-PrinterConnection)) {
        $ours = $serverNames -contains $connection.Server
        $keep = @($wanted | Where-Object { $_.ShareName -eq $connection.Share }).Count -gt 0
        if ($ours -and -not $keep) {
            Invoke-PrintUi -Arguments ('/gd /n\\{0}\{1}' -f $connection.Server, $connection.Share)
            Write-Log ('PRINTER  removed \\{0}\{1}' -f $connection.Server, $connection.Share)
            $changed = $true
        }
    }
    foreach ($printer in $wanted) {
        $path = '\\{0}\{1}' -f $server, $printer.ShareName
        try {
            Install-PrinterDriver -Printer $printer
            $present = @(Get-PrinterConnection | Where-Object { $_.Server -eq $server -and $_.Share -eq $printer.ShareName }).Count -gt 0
            if (-not $present) {
                $since = (Get-Date).AddSeconds(-1)
                Invoke-PrintUi -Arguments ('/ga /n{0}' -f $path)
                $present = @(Get-PrinterConnection | Where-Object { $_.Server -eq $server -and $_.Share -eq $printer.ShareName }).Count -gt 0
                if (-not $present) { throw ('the connection was not added. {0}' -f (Get-PrinterConnectionError -Path $path -Since $since)).TrimEnd() }
                Write-Log ('PRINTER  added {0}' -f $path)
                $changed = $true
            }
            else { Write-Log ('OK       printer {0}' -f $path) }
        }
        catch { Write-Log ('PRINTER  {0} not added now, tried again at the next start: {1}' -f $path, $_.Exception.Message) }
    }
    # The default printer is set at every sign-in: the student profile is new each time.
    $run = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run'
    $default = @($wanted | Where-Object { $_.Default }) | Select-Object -First 1
    $current = (Get-ItemProperty -LiteralPath $run).PSObject.Properties['LabDefaultPrinter']
    if ($default) {
        $command = 'rundll32.exe printui.dll,PrintUIEntry /y /q /n\\{0}\{1}' -f $server, $default.ShareName
        if (-not $current -or [string]$current.Value -ne $command) {
            Set-ItemProperty -LiteralPath $run -Name 'LabDefaultPrinter' -Value $command
            Write-Log ('PRINTER  default: \\{0}\{1}' -f $server, $default.ShareName)
        }
    }
    elseif ($current) {
        Remove-ItemProperty -LiteralPath $run -Name 'LabDefaultPrinter'
        Write-Log 'PRINTER  default printer setting removed'
    }
    # Per-machine connections are picked up when the spooler starts; it is still before sign-in.
    if ($changed) { Restart-Service -Name Spooler -Force }
}

function ConvertTo-Version {
    param([AllowEmptyString()][AllowNull()][string]$Text)
    $parts = @(([string]$Text -replace '[^0-9.]', '').Split('.') |
        Where-Object { $_ -ne '' } | Select-Object -First 4)
    # Always 4 parts: "25" and "25.0.0.0" must compare as equal ([version] treats missing parts as lower).
    while ($parts.Count -lt 4) { $parts += '0' }
    return [version]($parts -join '.')
}

function Get-RegistryValue {
    # One value of an open registry key, or $null when it is missing or its data cannot be read.
    param([Parameter(Mandatory)][Microsoft.Win32.RegistryKey]$Key, [Parameter(Mandatory)][string]$Name)
    try { return $Key.GetValue($Name) }
    catch {
        # Expected for values an installer wrote with broken data; the value is treated as missing.
        return $null
    }
}

function Get-InstalledApp {
    # Reads the uninstall keys with .NET, value by value, instead of Get-ItemProperty. The Apache
    # NetBeans installer writes "NoModify" as a REG_DWORD with invalid data (NetBeans bug 251538);
    # Get-ItemProperty then fails with "Specified cast is not valid", which stopped every software
    # check on a PC once NetBeans was installed. Only the values used here are read.
    param([Parameter(Mandatory)][string]$Match)
    $paths = @(
        'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
        'SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
    )
    $hklm = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
        [Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryView]::Registry64)
    try {
        foreach ($path in $paths) {
            $root = $hklm.OpenSubKey($path)
            if (-not $root) { continue }
            try {
                foreach ($name in $root.GetSubKeyNames()) {
                    $key = $null
                    try { $key = $root.OpenSubKey($name) }
                    catch {
                        # Expected for a key locked down by security software; it is skipped like a missing key.
                        continue
                    }
                    if (-not $key) { continue }
                    try {
                        $displayName = [string](Get-RegistryValue -Key $key -Name 'DisplayName')
                        if ($displayName -and $displayName -like $Match) {
                            [pscustomobject]@{
                                PSChildName          = $name
                                DisplayName          = $displayName
                                DisplayVersion       = [string](Get-RegistryValue -Key $key -Name 'DisplayVersion')
                                WindowsInstaller     = Get-RegistryValue -Key $key -Name 'WindowsInstaller'
                                QuietUninstallString = [string](Get-RegistryValue -Key $key -Name 'QuietUninstallString')
                                UninstallString      = [string](Get-RegistryValue -Key $key -Name 'UninstallString')
                            }
                        }
                    }
                    finally { $key.Close() }
                }
            }
            finally { $root.Close() }
        }
    }
    finally { $hklm.Close() }
}

function Invoke-Checked {
    param([Parameter(Mandatory)][string]$FilePath, [string]$Arguments = '')
    $params = @{ FilePath = $FilePath; Wait = $true; PassThru = $true; WindowStyle = 'Hidden' }
    if ($Arguments) { $params.ArgumentList = $Arguments }
    $process = Start-Process @params
    if ($process.ExitCode -notin 0, 1641, 3010) {
        throw ('"{0}" {1} ended with exit code {2}' -f $FilePath, $Arguments, $process.ExitCode)
    }
    return $process.ExitCode
}

function Format-Command {
    # Puts quotes around an unquoted program path such as C:\Program Files\X\uninstall.exe --silent
    param([Parameter(Mandatory)][string]$Command)
    $text = $Command.Trim()
    if ($text.StartsWith('"')) { return $text }
    $end = $text.IndexOf('.exe', [StringComparison]::OrdinalIgnoreCase)
    if ($end -lt 0) { return $text }
    return '"' + $text.Substring(0, $end + 4) + '"' + $text.Substring($end + 4)
}

function Get-JavaHome {
    $javaHome = [Environment]::GetEnvironmentVariable('JAVA_HOME', 'Machine')
    if ($javaHome) { $javaHome = $javaHome.TrimEnd('\') }
    if (-not $javaHome -or -not (Test-Path -LiteralPath (Join-Path $javaHome 'bin\java.exe'))) {
        throw 'JAVA_HOME is not set to a valid JDK. The JDK must be listed (and installed) before NetBeans.'
    }
    return $javaHome
}

function Get-BestVersion {
    param([Parameter(Mandatory)][string]$Match)
    $found = @(Get-InstalledApp -Match $Match)
    if ($found.Count -eq 0) { return $null }
    return $found | ForEach-Object { ConvertTo-Version $_.DisplayVersion } |
        Sort-Object -Descending | Select-Object -First 1
}

function Test-PerUserProduct {
    # True when Windows Installer product $Code is installed per-user (here: for the SYSTEM account
    # that runs this script) instead of per-machine. AssignmentType 0 = per-user, 1 = per-machine.
    param([Parameter(Mandatory)][string]$Code)
    $installer = New-Object -ComObject WindowsInstaller.Installer
    try {
        $type = $installer.GetType().InvokeMember('ProductInfo', [Reflection.BindingFlags]::GetProperty,
            $null, $installer, @($Code, 'AssignmentType'))
    }
    catch {
        # Expected when the uninstall key name is not a product code Windows Installer knows.
        return $false
    }
    return ([string]$type -eq '0')
}

function Remove-PerUserCopy {
    # An .msi installed without ALLUSERS=1 may install for the SYSTEM account only: registered, but
    # its files sit in SYSTEM's own profile and no one else sees it (seen with MySQL Workbench).
    # Such a copy is removed so the app is installed again for everyone.
    param([Parameter(Mandatory)]$App)
    foreach ($entry in @(Get-InstalledApp -Match $App.Match)) {
        if ($entry.WindowsInstaller -ne 1 -or $entry.PSChildName -notmatch '^\{[0-9A-Fa-f-]{36}\}$') { continue }
        if (-not (Test-PerUserProduct -Code $entry.PSChildName)) { continue }
        Write-Log ('REMOVE   {0}: installed for the SYSTEM account only; installing it again for all users' -f $entry.DisplayName)
        $null = Invoke-Checked -FilePath (Join-Path $env:WINDIR 'System32\msiexec.exe') `
            -Arguments ('/x {0} /qn /norestart' -f $entry.PSChildName)
    }
}

function Install-ZipApp {
    # A program shipped as a .zip instead of an installer (Apache NetBeans: only the binary .zip is
    # an Apache release). Unpacked into $Folder (the entry's install options, a folder directly in
    # Program Files, which AppLocker allows), then registered under Installed apps with the entry's
    # name and version, its folder and an uninstall command, so it is checked, updated and removed
    # like any other app. An update unpacks next to the old copy first, then replaces it.
    param([Parameter(Mandatory)]$App, [Parameter(Mandatory)][string]$Zip, [string]$Folder)
    $Folder = ([string]$Folder).Trim().Trim('"').TrimEnd('\')
    $programFiles = $env:ProgramFiles.TrimEnd('\')
    $full = if ([IO.Path]::IsPathRooted($Folder)) { [IO.Path]::GetFullPath($Folder) } else { '' }
    # Only a folder directly in Program Files: it is deleted and replaced on every update.
    if (-not $full -or (Split-Path -Parent $full) -ne $programFiles) {
        throw ('{0}: for a .zip, the install options must be the folder to unpack into, directly in Program Files (e.g. %ProgramFiles%\NetBeans), not "{1}".' -f $App.Name, $Folder)
    }
    $staging = $full + '.lab-new'
    if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Write-Log ('UNZIP    {0} -> {1}' -f $Zip, $full)
    [IO.Compression.ZipFile]::ExtractToDirectory($Zip, $staging)
    if (Test-Path -LiteralPath $full) { Remove-Item -LiteralPath $full -Recurse -Force }
    Move-Item -LiteralPath $staging -Destination $full

    # The name must fit the entry's Match pattern, or the check after the install fails.
    $displayName = if ($App.Name -like $App.Match) { [string]$App.Name } else { ([string]$App.Match -replace '[*?]', '').Trim() }
    $keyPath = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\LabZip-' + ([string]$App.Name -replace '[^A-Za-z0-9]', '')
    # '&', not '&&': the key goes even when the folder is already gone or partly locked.
    $uninstall = '"{0}" /c rd /s /q "{1}" & "{2}" delete "HKLM\{3}" /f /reg:64' -f `
        (Join-Path $env:WINDIR 'System32\cmd.exe'), $full, (Join-Path $env:WINDIR 'System32\reg.exe'), $keyPath
    $hklm = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
        [Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryView]::Registry64)
    try {
        $key = $hklm.CreateSubKey($keyPath)
        if (-not $key) { throw ('Could not create HKLM\{0}.' -f $keyPath) }
        try {
            $key.SetValue('DisplayName', $displayName)
            $key.SetValue('DisplayVersion', [string]$App.Version)
            $key.SetValue('Publisher', 'Lab Manager (unpacked from a .zip)')
            $key.SetValue('InstallLocation', $full)
            $key.SetValue('UninstallString', $uninstall)
            $key.SetValue('QuietUninstallString', $uninstall)
            $key.SetValue('NoModify', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
            $key.SetValue('NoRepair', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
        }
        finally { $key.Close() }
    }
    finally { $hklm.Close() }
}

function Set-NetBeansJdk {
    # NetBeans unpacked from the .zip does not know where Java is. Points netbeans_jdkhome in each
    # Program Files\NetBeans*\netbeans\etc\netbeans.conf at JAVA_HOME when it is unset or names a
    # JDK that is gone (e.g. after a Java update). A working setting is left alone.
    $files = @(Get-ChildItem -LiteralPath $env:ProgramFiles -Directory | Where-Object { $_.Name -like 'NetBeans*' } |
        ForEach-Object { Join-Path $_.FullName 'netbeans\etc\netbeans.conf' } | Where-Object { Test-Path -LiteralPath $_ })
    foreach ($conf in $files) {
        $lines = [IO.File]::ReadAllLines($conf)
        $current = $null
        foreach ($line in $lines) {
            if ($line -match '^\s*netbeans_jdkhome\s*=\s*"?([^"]*)"?\s*$') { $current = $Matches[1] }
        }
        if ($current -and (Test-Path -LiteralPath (Join-Path $current 'bin\java.exe'))) { continue }
        # Forward slashes: netbeans.conf is read like a shell file, where a backslash can escape.
        # Windows and Java accept / in paths, so this is safe either way.
        $setting = 'netbeans_jdkhome="{0}"' -f ((Get-JavaHome) -replace '\\', '/')
        $done = $false
        $out = New-Object System.Collections.Generic.List[string]
        foreach ($line in $lines) {
            if ($line -match '^\s*#?\s*netbeans_jdkhome\s*=') {
                if (-not $done) { $out.Add($setting); $done = $true }
            }
            else { $out.Add($line) }
        }
        if (-not $done) { $out.Add($setting) }
        [IO.File]::WriteAllLines($conf, $out.ToArray())
        Write-Log ('FILES    {0}: {1}' -f $conf, $setting)
    }
}

function Install-App {
    param([Parameter(Mandatory)]$App)
    if (-not $App.Enabled) { Write-Log ('SKIP     {0} (switched off in the software list)' -f $App.Name); return }
    if ($App.File -like '*.msi') { Remove-PerUserCopy -App $App }
    $wanted = ConvertTo-Version $App.Version
    $have = Get-BestVersion -Match $App.Match
    if ($have) {
        if ($have -ge $wanted) { Write-Log ('OK       {0} {1}' -f $App.Name, $have); return }
        Write-Log ('UPDATE   {0}: {1} installed, {2} wanted' -f $App.Name, $have, $wanted)
    }
    else {
        Write-Log ('INSTALL  {0}' -f $App.Name)
    }

    $installer = Join-Path $Share $App.File
    if (-not (Test-Path -LiteralPath $installer)) { throw ('Installer not found: {0}' -f $installer) }
    $arguments = Expand-LabText $App.Args

    if ($installer -like '*.msi') {
        # Windows Installer rule: once REMOVE= (or another feature list) is given, no other feature is
        # chosen by default, so a first install with only REMOVE=... installs nothing and still reports
        # success (seen with LibreOffice). Ask for all features unless the list already says what to add.
        if ($arguments -match '(^|\s)REMOVE=' -and $arguments -notmatch '(^|\s)(ADDLOCAL|ADDDEFAULT|ADDSOURCE|ADVERTISE)=') {
            $arguments = 'ADDLOCAL=ALL ' + $arguments
        }
        # Lab software is for every user: without ALLUSERS=1 a dual-mode .msi installs for the
        # SYSTEM account only (into its own profile), which no student can see.
        if ($arguments -notmatch '(^|\s)ALLUSERS=') {
            $arguments = 'ALLUSERS=1 ' + $arguments
        }
        $code = Invoke-Checked -FilePath (Join-Path $env:WINDIR 'System32\msiexec.exe') `
            -Arguments ('/i "{0}" {1}' -f $installer, $arguments)
    }
    elseif ($installer -like '*.zip') {
        Install-ZipApp -App $App -Zip $installer -Folder $arguments
        $code = 0
    }
    else {
        $code = Invoke-Checked -FilePath $installer -Arguments $arguments
    }
    if ($App.AfterFile) {
        $null = Invoke-Checked -FilePath (Expand-LabText $App.AfterFile) -Arguments (Expand-LabText $App.AfterArgs)
    }

    $now = Get-BestVersion -Match $App.Match
    if (-not $now) {
        throw ('Installer finished but "{0}" is not in Installed apps. Check the Match pattern, and that the installer arguments do not leave everything out.' -f $App.Match)
    }
    if ($now -lt $wanted) {
        Write-Log ('WARNING  {0}: installed {1} but the wanted version is {2}. Correct the version, or it reinstalls at every start.' -f $App.Name, $now, $wanted)
    }
    $note = if ($code -in 1641, 3010) { ' (restart needed)' } else { '' }
    Write-Log ('DONE     {0} {1}{2}' -f $App.Name, $now, $note)
}

function Remove-App {
    param([Parameter(Mandatory)]$App)
    $msiexec = Join-Path $env:WINDIR 'System32\msiexec.exe'
    $cmd = Join-Path $env:WINDIR 'System32\cmd.exe'
    foreach ($entry in @(Get-InstalledApp -Match $App.Match)) {
        Write-Log ('REMOVE   {0}' -f $entry.DisplayName)
        if ($entry.WindowsInstaller -eq 1) {
            $null = Invoke-Checked -FilePath $msiexec -Arguments ('/x {0} /qn /norestart' -f $entry.PSChildName)
        }
        elseif ($entry.QuietUninstallString) {
            $null = Invoke-Checked -FilePath $cmd -Arguments ('/s /c "{0}"' -f (Format-Command $entry.QuietUninstallString))
        }
        elseif ($entry.UninstallString -and $App.UninstallArgs) {
            $null = Invoke-Checked -FilePath $cmd `
                -Arguments ('/s /c "{0} {1}"' -f (Format-Command $entry.UninstallString), $App.UninstallArgs)
        }
        else {
            throw ('No silent uninstall known for "{0}". Add uninstall arguments to its entry in the Remove list.' -f $entry.DisplayName)
        }
        Write-Log ('REMOVED  {0}' -f $entry.DisplayName)
    }
}

function Disable-WindowsFeature {
    # Turns off the Windows optional features a Remove entry names (Features), e.g. the two
    # that WSL needs.
    param([Parameter(Mandatory)]$App)
    if (-not $App.PSObject.Properties['Features']) { return }
    Disable-LabFeatures -Names @($App.Features)
}

function Disable-LabFeatures {
    # Turns off the named Windows optional features. Only a feature that is on is changed, so
    # once it is off later starts only read the list. The change takes effect at the next
    # restart. A name this Windows does not have is left out. Throws after trying them all
    # when one could not be turned off.
    param([AllowEmptyCollection()][string[]]$Names)
    $wanted = @($Names | Where-Object { $_ })
    if ($wanted.Count -eq 0) { return }
    # Unfiltered, then Where-Object: -FeatureName throws for a name this Windows lacks.
    $on = @(Get-WindowsOptionalFeature -Online | Where-Object {
            ($wanted -contains $_.FeatureName) -and ('Enabled', 'EnablePending' -contains [string]$_.State)
        })
    $failed = 0
    foreach ($feature in $on) {
        Write-Log ('FEATURE  {0}: turning it off' -f $feature.FeatureName)
        try {
            $result = Disable-WindowsOptionalFeature -Online -FeatureName $feature.FeatureName -NoRestart
            $note = if ($result.RestartNeeded) { ' (restart needed to finish)' } else { '' }
            Write-Log ('OFF      {0}{1}' -f $feature.FeatureName, $note)
        }
        catch {
            $failed++
            Write-Log ('ERROR    feature {0}: {1}' -f $feature.FeatureName, $_.Exception.Message)
        }
    }
    if ($failed -gt 0) { throw ('{0} Windows feature(s) could not be turned off' -f $failed) }
}

# Windows apps the lab needs. They are never removed, whatever the WindowsApps list says.
# Lab Manager shows the same patterns (config::KEPT_WINDOWS_APPS; a test checks they agree).
$KeptWindowsApps = @(
    'Microsoft.SecHealthUI',
    'Microsoft.WindowsStore',
    'Microsoft.StorePurchaseApp',
    'Microsoft.DesktopAppInstaller',
    'Microsoft.Winget.Source',
    'Microsoft.MicrosoftEdge*',
    'Microsoft.WindowsCalculator',
    'Microsoft.WindowsNotepad',
    'Microsoft.Paint',
    'Microsoft.ScreenSketch',
    'Microsoft.Windows.Photos',
    'Microsoft.WindowsTerminal',
    'Microsoft.*Extension*',
    'Microsoft.ApplicationCompatibilityEnhancements',
    'Microsoft.VCLibs*',
    'Microsoft.UI.Xaml*',
    'Microsoft.NET.Native*',
    'Microsoft.WindowsAppRuntime*',
    'Microsoft.LanguageExperiencePack*'
)

function Test-KeptWindowsApp {
    param([Parameter(Mandatory)][string]$Name)
    foreach ($kept in $KeptWindowsApps) {
        if ($Name -like $kept) { return $true }
    }
    return $false
}

function Get-LabNameList {
    # The names in one array property of a WindowsApps entry (Packages, Capabilities,
    # Features); none when the entry does not have it.
    param([Parameter(Mandatory)]$Entry, [Parameter(Mandatory)][string]$Property)
    if (-not $Entry.PSObject.Properties[$Property]) { return @() }
    return @($Entry.$Property | Where-Object { $_ } | ForEach-Object { ([string]$_).Trim() })
}

function Remove-LabStoreApps {
    # Deprovisions (new profiles do not get it) and removes for every user each Store app
    # whose package name matches a pattern. Frameworks, apps Windows marks as not removable
    # and the kept apps are left alone. Throws after trying them all when one failed.
    param([Parameter(Mandatory)][string[]]$Patterns)
    $provisioned = @(Get-AppxProvisionedPackage -Online)
    $installed = @(Get-AppxPackage -AllUsers)
    $failed = 0
    foreach ($pattern in $Patterns) {
        foreach ($package in @($provisioned | Where-Object { $_.DisplayName -like $pattern })) {
            if (Test-KeptWindowsApp -Name $package.DisplayName) {
                Write-Log ('SKIP     {0}: the lab keeps this app' -f $package.DisplayName)
                continue
            }
            try {
                $null = Remove-AppxProvisionedPackage -Online -PackageName $package.PackageName
                Write-Log ('DEPROV   {0} (new profiles no longer get it)' -f $package.DisplayName)
            }
            catch {
                $failed++
                Write-Log ('ERROR    {0} (deprovision): {1}' -f $package.DisplayName, $_.Exception.Message)
            }
        }
        $removable = @($installed | Where-Object {
                ($_.Name -like $pattern) -and -not $_.IsFramework -and -not $_.NonRemovable
            })
        foreach ($package in $removable) {
            if (Test-KeptWindowsApp -Name $package.Name) {
                Write-Log ('SKIP     {0}: the lab keeps this app' -f $package.Name)
                continue
            }
            try {
                Remove-AppxPackage -Package $package.PackageFullName -AllUsers
                Write-Log ('REMOVED  {0} {1} (all users)' -f $package.Name, $package.Version)
            }
            catch {
                $failed++
                Write-Log ('ERROR    {0}: {1}' -f $package.Name, $_.Exception.Message)
            }
        }
    }
    if ($failed -gt 0) { throw ('{0} Store app(s) could not be removed' -f $failed) }
}

function Remove-LabCapabilities {
    # Removes the installed optional parts (Settings > System > Optional features) whose name,
    # without the ~~~~version part, matches a pattern. Throws after trying them all when one failed.
    param([Parameter(Mandatory)][string[]]$Patterns)
    $installed = @(Get-WindowsCapability -Online | Where-Object { [string]$_.State -eq 'Installed' })
    $failed = 0
    foreach ($capability in $installed) {
        $short = ([string]$capability.Name -split '~')[0]
        if (-not @($Patterns | Where-Object { $short -like $_ }).Count) { continue }
        try {
            $result = Remove-WindowsCapability -Online -Name $capability.Name
            $note = if ($result.RestartNeeded) { ' (restart needed to finish)' } else { '' }
            Write-Log ('REMOVED  optional part {0}{1}' -f $capability.Name, $note)
        }
        catch {
            $failed++
            Write-Log ('ERROR    optional part {0}: {1}' -f $capability.Name, $_.Exception.Message)
        }
    }
    if ($failed -gt 0) { throw ('{0} optional part(s) could not be removed' -f $failed) }
}

function Remove-LabOneDrive {
    # OneDrive is installed by Windows outside the Store: per user at the first sign-in
    # (OneDriveSetup in the Default profile's Run key) or once for the PC in Program Files.
    # 1. Turns it off by policy ("Prevent the usage of OneDrive for file storage"), so a copy an
    #    administrator already has in their own profile stops syncing and leaves File Explorer.
    # 2. Takes OneDriveSetup out of the Default profile, so new profiles (the reset student
    #    profile) do not install it at sign-in.
    # 3. Uninstalls the per-machine copy (its entry in Installed apps).
    $policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OneDrive'
    if (-not (Test-Path -LiteralPath $policy)) { $null = New-Item -Path $policy -Force }
    $current = (Get-ItemProperty -LiteralPath $policy).PSObject.Properties['DisableFileSyncNGSC']
    if (-not $current -or $current.Value -ne 1) {
        $null = New-ItemProperty -LiteralPath $policy -Name 'DisableFileSyncNGSC' -PropertyType DWord -Value 1 -Force
        Write-Log 'ONEDRIVE turned off by policy (DisableFileSyncNGSC)'
    }

    $hive = Join-Path $env:SystemDrive 'Users\Default\NTUSER.DAT'
    if (Test-Path -LiteralPath $hive) { Remove-DefaultProfileOneDrive -Hive $hive }

    $cmd = Join-Path $env:WINDIR 'System32\cmd.exe'
    foreach ($entry in @(Get-InstalledApp -Match 'Microsoft OneDrive')) {
        if (-not $entry.UninstallString) { continue }
        Write-Log ('REMOVE   {0}' -f $entry.DisplayName)
        $null = Invoke-Checked -FilePath $cmd -Arguments ('/s /c "{0}"' -f (Format-Command $entry.UninstallString))
        Write-Log ('REMOVED  {0}' -f $entry.DisplayName)
    }
}

function Remove-DefaultProfileOneDrive {
    param([Parameter(Mandatory)][string]$Hive)
    $reg = Join-Path $env:WINDIR 'System32\reg.exe'
    $mount = 'LabDefaultProfile'
    $null = Invoke-Checked -FilePath $reg -Arguments ('load HKLM\{0} "{1}"' -f $mount, $Hive)
    try {
        $run = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(
            ('{0}\Software\Microsoft\Windows\CurrentVersion\Run' -f $mount), $true)
        if ($run) {
            try {
                foreach ($name in @($run.GetValueNames() | Where-Object { $_ -like 'OneDrive*' })) {
                    $run.DeleteValue($name)
                    Write-Log ('ONEDRIVE new profiles no longer install it (Default profile: {0} removed)' -f $name)
                }
            }
            finally { $run.Close() }
        }
    }
    finally {
        # Open handles to the hive stop it unloading: ours (released by the garbage collector)
        # or, for a moment, a scanner's. Tried up to five times before giving up.
        $attempt = 0
        while ($true) {
            $attempt++
            [GC]::Collect()
            [GC]::WaitForPendingFinalizers()
            try {
                $null = Invoke-Checked -FilePath $reg -Arguments ('unload HKLM\{0}' -f $mount)
                break
            }
            catch {
                if ($attempt -ge 5) {
                    throw ('the Default profile stayed loaded as HKLM\{0}: {1}' -f $mount, $_.Exception.Message)
                }
                Start-Sleep -Milliseconds 500
            }
        }
    }
}

function Remove-LabWindowsApps {
    # The ticked entries of WindowsApps in software.json. Store apps are checked at every
    # start (a Windows update can bring one back). Optional parts and features are slow to
    # list, so they are checked again only when the list or the Windows build changed since
    # the last check that had no error (marker C:\ProgramData\Lab\windows-parts-removed.txt).
    if (-not $Software.PSObject.Properties['WindowsApps']) { return }
    $packages = @()
    $capabilities = @()
    $features = @()
    $oneDrive = $false
    foreach ($entry in @($Software.WindowsApps)) {
        if (-not $entry) { continue }
        if ($entry.PSObject.Properties['Enabled'] -and -not $entry.Enabled) {
            Write-Log ('SKIP     {0} (switched off in the Windows apps list)' -f $entry.Name)
            continue
        }
        $packages += Get-LabNameList -Entry $entry -Property 'Packages'
        $capabilities += Get-LabNameList -Entry $entry -Property 'Capabilities'
        $features += Get-LabNameList -Entry $entry -Property 'Features'
        if ($entry.PSObject.Properties['OneDrive'] -and $entry.OneDrive) { $oneDrive = $true }
    }
    $problems = @()
    if ($oneDrive) {
        try { Remove-LabOneDrive }
        catch { $problems += ('OneDrive: {0}' -f $_.Exception.Message) }
    }
    if ($packages.Count -gt 0) {
        try { Remove-LabStoreApps -Patterns $packages }
        catch { $problems += $_.Exception.Message }
    }

    $os = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $stamp = 'build {0}.{1}; parts {2}; features {3}' -f $os.CurrentBuild, $os.UBR,
        ((@($capabilities | Sort-Object -Unique)) -join ','), ((@($features | Sort-Object -Unique)) -join ',')
    $marker = Join-Path $env:ProgramData 'Lab\windows-parts-removed.txt'
    $done = $false
    if (Test-Path -LiteralPath $marker) {
        # Get-Content -Raw gives nothing for an empty file, and even [string] of that stays $null.
        $text = Get-Content -LiteralPath $marker -Raw
        $done = ($null -ne $text) -and ($text.Trim() -eq $stamp.Trim())
    }
    if (-not $done -and ($capabilities.Count -gt 0 -or $features.Count -gt 0)) {
        $partsFailed = $false
        if ($capabilities.Count -gt 0) {
            try { Remove-LabCapabilities -Patterns $capabilities }
            catch { $partsFailed = $true; $problems += $_.Exception.Message }
        }
        try { Disable-LabFeatures -Names $features }
        catch { $partsFailed = $true; $problems += $_.Exception.Message }
        if (-not $partsFailed) {
            $null = New-Item -ItemType Directory -Path (Split-Path -Parent $marker) -Force
            Set-Content -LiteralPath $marker -Value $stamp -Encoding UTF8
        }
    }
    if ($problems.Count -gt 0) { throw ($problems -join '; ') }
}

try {
    # Dot-sourced inside try so a share failure at boot is still recorded in $LocalLog.
    . (Join-Path $PSScriptRoot 'LabCommon.ps1')
    $Lab = Get-LabConfig
    $Software = Get-LabConfig -Name 'software.json'
    $Share = '\\{0}\Software' -f $Lab.ServerName
    $ServerLog = Join-Path ('\\{0}\Logs$' -f $Lab.ServerName) ($env:COMPUTERNAME + '.log')

    Write-Log '--- Startup check started ---'
    $failed = 0

    # This is a real start, so the marker of Lab Manager's Power off (hybrid shutdown, after
    # which this script does not run) is done with: Start-LabPCs.ps1 must not restart this PC.
    $wakeMarker = Join-Path $env:ProgramData 'Lab\restart-after-wake.txt'
    try { if (Test-Path -LiteralPath $wakeMarker) { Remove-Item -LiteralPath $wakeMarker -Force } }
    catch { $failed++; Write-Log ('ERROR    Power off marker not removed: {0}' -f $_.Exception.Message) }

    if ($Lab.ResetStudentProfile) {
        $user = [string]$Lab.StudentUser
        try { Reset-StudentProfile -User $user }
        catch { $failed++; Write-Log ('ERROR    profile reset: {0}' -f $_.Exception.Message) }
        try { Clear-StudentProfileFolders -User $user }
        catch { $failed++; Write-Log ('ERROR    desktop clean-up: {0}' -f $_.Exception.Message) }
    }
    try { Start-AppLockerService }
    catch { $failed++; Write-Log ('ERROR    Application Identity service: {0}' -f $_.Exception.Message) }
    try { Initialize-StudentFiles }
    catch { $failed++; Write-Log ('ERROR    student files folder: {0}' -f $_.Exception.Message) }
    try { Add-RapidTypingShortcut }
    catch { $failed++; Write-Log ('ERROR    RapidTyping shortcut: {0}' -f $_.Exception.Message) }
    try { Set-WorkbenchConnection }
    catch { $failed++; Write-Log ('ERROR    Workbench connection: {0}' -f $_.Exception.Message) }
    try { Update-Wallpaper }
    catch { $failed++; Write-Log ('ERROR    wallpaper: {0}' -f $_.Exception.Message) }
    try { Install-LabClient }
    catch { $failed++; Write-Log ('ERROR    Lab Client: {0}' -f $_.Exception.Message) }
    try { Confirm-LabClientStart }
    catch { $failed++; Write-Log ('ERROR    start in Lab Client: {0}' -f $_.Exception.Message) }
    try { Set-LabKeyboardFilter }
    catch { $failed++; Write-Log ('ERROR    Keyboard Filter: {0}' -f $_.Exception.Message) }
    try { Lock-WifiNetwork }
    catch { $failed++; Write-Log ('ERROR    Wi-Fi lock: {0}' -f $_.Exception.Message) }
    try { Disable-Bluetooth }
    catch { $failed++; Write-Log ('ERROR    Bluetooth: {0}' -f $_.Exception.Message) }

    foreach ($app in @($Software.Remove)) {
        if (-not $app) { continue }
        # An unticked entry stays in the list but is not removed. Lists saved before
        # Lab Manager 1.10 have no Enabled: their entries are all on.
        if ($app.PSObject.Properties['Enabled'] -and -not $app.Enabled) {
            Write-Log ('SKIP     {0} (removal switched off in the software list)' -f $app.Name)
            continue
        }
        try { Remove-App -App $app }
        catch { $failed++; Write-Log ('ERROR    {0}: {1}' -f $app.Name, $_.Exception.Message) }
        try { Disable-WindowsFeature -App $app }
        catch { $failed++; Write-Log ('ERROR    {0} (Windows features): {1}' -f $app.Name, $_.Exception.Message) }
    }
    try { Remove-LabWindowsApps }
    catch { $failed++; Write-Log ('ERROR    Windows apps: {0}' -f $_.Exception.Message) }
    foreach ($app in @($Software.Apps)) {
        if (-not $app) { continue }
        try { Install-App -App $app }
        catch { $failed++; Write-Log ('ERROR    {0}: {1}' -f $app.Name, $_.Exception.Message) }
    }
    try { Set-NetBeansJdk }
    catch { $failed++; Write-Log ('ERROR    NetBeans Java setting: {0}' -f $_.Exception.Message) }
    try { Add-AppShortcuts }
    catch { $failed++; Write-Log ('ERROR    app shortcuts: {0}' -f $_.Exception.Message) }
    try { Add-MySqlPath }
    catch { $failed++; Write-Log ('ERROR    MySQL in PATH: {0}' -f $_.Exception.Message) }
    try { Sync-LabPrinters }
    catch { Write-Log ('PRINTER  not set up now, tried again at the next start: {0}' -f $_.Exception.Message) }
    try { Clear-DesktopShortcuts }
    catch { $failed++; Write-Log ('ERROR    desktop clean-up: {0}' -f $_.Exception.Message) }
    try { Update-LabHome }
    catch { $failed++; Write-Log ('ERROR    Lab Client home screen: {0}' -f $_.Exception.Message) }
    # Last, as a changed setting takes effect when the network card next restarts.
    try { Enable-WakeOnLan }
    catch { $failed++; Write-Log ('ERROR    Wake-on-LAN: {0}' -f $_.Exception.Message) }
    Write-Log ('--- Finished with {0} error(s) ---' -f $failed)
    if ($failed -gt 0) { exit 1 }
    exit 0
}
catch {
    Write-Log ('FATAL    {0}' -f $_.Exception.Message)
    exit 1
}
