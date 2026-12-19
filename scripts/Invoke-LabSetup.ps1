<#
.SYNOPSIS
    First-time setup of the lab server, one step at a time. Lab Manager's Setup tab runs these
    steps; you can also run them yourself in PowerShell (as administrator) on the server.

.DESCRIPTION
    Steps, in order:
      ListAdapters  - lists the network adapters (to find the name for ServerBasics).
      ServerBasics  - fixed IP address, DNS, time zone, computer name. Restart afterwards.
      Domain        - installs AD DS and DNS and creates the domain. RESTARTS the server.
                      Needs $env:LAB_DSRM_PASSWORD.
      Network       - DNS forwarders (internet look-ups). The lab has no DHCP server of its own:
                      every PC gets a fixed address from Join-LabPC.ps1.
      Accounts      - organisational units, groups (incl. Lab Teachers), the labadmin and student accounts,
                      and a relaxed password policy for the student group (e.g. "password" is allowed).
                      Needs $env:LAB_ADMIN_PASSWORD and $env:LAB_STUDENT_PASSWORD.
      Shares        - folders and shares on the data drive.
      GroupPolicy   - creates or updates all lab Group Policy objects (backs up all GPOs first).
                      Needs $env:LAB_STUDENT_PASSWORD (for automatic sign-in).
      EdgeAllowList - Edge: block every site except Config\AllowedSites.txt (matches the AllowList filter).
      EdgeOpen      - Edge: remove the block-all and allow lists (matches the BlockList and Off filter).
      EdgeExam      - Edge: block every site with no exceptions (matches the Exam filter).
      Veyon         - creates the Veyon key pair, lets the group Lab Teachers (with the admin
                      account) read the private key for Veyon Master, and exports the public
                      key and configuration to the share.
      VeyonComputers- adds every lab PC (name and fixed address from lab.json) to Veyon Master.
      Office        - writes Office\configuration.xml (from Config\OfficeConfiguration.xml if the
                      teacher chose their own file) and downloads Office to the share.
                      Uses $env:LAB_OFFICE_KEY for the built-in one (MAK key; empty = KMS activation).
      RapidTyping   - folder <data drive>\RapidTyping, shared as RapidTyping, for the RapidTyping
                      classroom install. Run it before installing RapidTyping there and again
                      afterwards: the second run gives students access and protects the program files.
      LabComputers  - moves lab PCs (LAB-01 ...) that joined outside the Lab-Computers OU into it,
                      so the lab policies (automatic sign-in, startup script ...) apply to them.
      Laps          - Windows LAPS: every lab PC's built-in Administrator gets its own random
                      password, stored in Active Directory and changed every 30 days and 24 hours
                      after it was used. Extends the AD schema once (cannot be undone; harmless).
    Every step can be run again; it only adds or corrects what is missing.

.EXAMPLE
    .\Invoke-LabSetup.ps1 -Step Network
#>
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSReviewUnusedParameter', 'AdapterName',
    Justification = 'Read by Invoke-ServerBasics through the script scope.')]
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('ListAdapters', 'ServerBasics', 'Domain', 'Network', 'Accounts', 'Shares', 'GroupPolicy',
        'EdgeAllowList', 'EdgeOpen', 'EdgeExam', 'Veyon', 'VeyonComputers', 'Office', 'RapidTyping', 'LabComputers', 'Laps')]
    [string]$Step,
    [string]$AdapterName
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

function Get-RequiredSecret {
    param([Parameter(Mandatory)][string]$Name)
    $value = [Environment]::GetEnvironmentVariable($Name)
    if (-not $value) { throw ('{0} is not set. Enter the password in Lab Manager.' -f $Name) }
    return $value
}

function Get-PrefixLength {
    # 192.168.10. -> 24 (the lab network is assumed to be a /24, as in the guide)
    if (([string]$Lab.NetworkPrefix).Split('.').Count -ne 4) { throw 'NetworkPrefix in lab.json must look like 192.168.10.' }
    return 24
}

# ------------------------------------------------------------------------- ListAdapters
function Invoke-ListAdapters {
    Get-NetAdapter | Sort-Object Name | Format-Table Name, InterfaceDescription, Status, MacAddress -AutoSize |
        Out-String -Width 200 | Write-Host
}

# ------------------------------------------------------------------------- ServerBasics
function Invoke-ServerBasics {
    if (-not $AdapterName) { throw 'Choose the network adapter name first (List adapters).' }
    $adapter = Get-NetAdapter -Name $AdapterName
    $ip = [string]$Lab.ServerIp
    $existing = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $adapter.ifIndex -and $_.IPAddress -eq $ip })
    if ($existing.Count -eq 0) {
        Set-NetIPInterface -InterfaceIndex $adapter.ifIndex -Dhcp Disabled
        # Old addresses and default routes go from the saved (persistent) settings too: a saved
        # default route left over from an earlier fixed address makes New-NetIPAddress
        # -DefaultGateway fail with "already exists" (same as Join-LabPC.ps1).
        # Filter with Where-Object: Get-NetIPAddress/Get-NetRoute with a filter that matches nothing is an error.
        @(Get-NetIPAddress -PolicyStore PersistentStore | Where-Object { $_.InterfaceIndex -eq $adapter.ifIndex -and $_.AddressFamily -eq 'IPv4' }) |
            Remove-NetIPAddress -Confirm:$false
        @(Get-NetRoute -PolicyStore PersistentStore | Where-Object { $_.InterfaceIndex -eq $adapter.ifIndex -and $_.DestinationPrefix -eq '0.0.0.0/0' }) |
            Remove-NetRoute -Confirm:$false
        @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object InterfaceIndex -eq $adapter.ifIndex) |
            Remove-NetIPAddress -Confirm:$false
        @(Get-NetRoute -AddressFamily IPv4 | Where-Object { $_.InterfaceIndex -eq $adapter.ifIndex -and $_.DestinationPrefix -eq '0.0.0.0/0' }) |
            Remove-NetRoute -Confirm:$false
        $null = New-NetIPAddress -InterfaceIndex $adapter.ifIndex -IPAddress $ip -PrefixLength (Get-PrefixLength) `
            -DefaultGateway ([string]$Lab.Gateway)
        Write-Host ('Fixed address {0} set on {1}.' -f $ip, $AdapterName)
    }
    else {
        Write-Host ('{0} already has {1}.' -f $AdapterName, $ip)
    }
    # The server's own address, not 127.0.0.1: with AdGuard Home installed, Windows DNS listens on ServerIp only.
    $dnsServer = if (Get-Service -Name DNS -ErrorAction SilentlyContinue) { $ip } else { [string]$Lab.Gateway }
    Set-DnsClientServerAddress -InterfaceIndex $adapter.ifIndex -ServerAddresses $dnsServer
    Set-TimeZone -Id ([string]$Lab.TimeZone)
    Write-Host ('Time zone: {0}' -f $Lab.TimeZone)
    if ($env:COMPUTERNAME -ne [string]$Lab.ServerName) {
        Rename-Computer -NewName ([string]$Lab.ServerName) -Force
        Write-Host ('Computer renamed to {0}. RESTART the server before the next step.' -f $Lab.ServerName)
    }
    else {
        Write-Host ('Computer name is already {0}.' -f $Lab.ServerName)
    }
}

# ------------------------------------------------------------------------------- Domain
function Invoke-Domain {
    if ($env:COMPUTERNAME -ne [string]$Lab.ServerName) { throw 'Run Server basics and restart first (the computer name is not yet set).' }
    $null = Install-WindowsFeature -Name AD-Domain-Services, DNS -IncludeManagementTools
    Write-Host 'Roles installed: Active Directory, DNS.'
    $isDc = (Get-CimInstance -ClassName Win32_ComputerSystem).DomainRole -ge 4
    if ($isDc) { Write-Host 'This server is already a domain controller - nothing more to do.'; return }
    $dsrm = ConvertTo-SecureString (Get-RequiredSecret 'LAB_DSRM_PASSWORD') -AsPlainText -Force
    Import-Module ADDSDeployment
    Write-Host ('Creating domain {0} - the server restarts by itself when this finishes.' -f $Lab.Domain)
    Install-ADDSForest -DomainName ([string]$Lab.Domain) -DomainNetbiosName ([string]$Lab.NetBios) -InstallDns `
        -SafeModeAdministratorPassword $dsrm -Force
}

# ------------------------------------------------------------------------------ Network
function Invoke-Network {
    Import-Module DnsServer
    $adapter = Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq ([string]$Lab.ServerIp) | Select-Object -First 1
    if (-not $adapter) { throw ('No adapter has the server address {0}. Run Server basics first.' -f $Lab.ServerIp) }
    Set-DnsClientServerAddress -InterfaceIndex $adapter.InterfaceIndex -ServerAddresses ([string]$Lab.ServerIp)
    if (@(Get-Service | Where-Object Name -eq 'AdGuardHome').Count -gt 0) {
        # AdGuard Home is installed: keep sending look-ups through it (Install-LabAdGuard.ps1).
        Set-DnsServerForwarder -IPAddress ([string]$Lab.AdGuardIp) -UseRootHint $false
        Write-Host ('DNS forwarder: AdGuard Home on {0} (it uses {1}).' -f $Lab.AdGuardIp, (@($Lab.DnsForwarders) -join ', '))
    }
    else {
        Set-DnsServerForwarder -IPAddress @($Lab.DnsForwarders)
        Write-Host ('DNS forwarders: {0}' -f (@($Lab.DnsForwarders) -join ', '))
    }
    $first = [string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + 1)
    $last = [string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + [int]$Lab.PcCount)
    Write-Host ('The lab PCs use fixed addresses {0} - {1}, set by Join-LabPC.ps1 on each PC.' -f $first, $last)
    $number = 0
    foreach ($name in Get-LabPcNames -Lab $Lab) {
        $number++
        $ip = Get-LabPcIp -Lab $Lab -Number $number
        if ($ip -ne ([string]$Lab.NetworkPrefix + ([int]$Lab.PcIpOffset + $number))) {
            Write-Host ('  except {0}: {1}' -f $name, $ip)
        }
    }
    Write-Host ('Check that the router hands out (DHCP) none of these addresses and not {0}.' -f $Lab.ServerIp)
}

# ----------------------------------------------------------------------------- Accounts
function Invoke-Accounts {
    Import-Module ActiveDirectory
    $dn = (Get-ADDomain).DistinguishedName
    $labOu = 'OU=Lab,{0}' -f $dn
    foreach ($ou in @(@{ Name = 'Lab'; Path = $dn }, @{ Name = 'Lab-Computers'; Path = $labOu }, @{ Name = 'Lab-Users'; Path = $labOu })) {
        $found = @(Get-ADOrganizationalUnit -Filter ('Name -eq "{0}"' -f $ou.Name) -SearchBase $ou.Path -SearchScope OneLevel)
        if ($found.Count -eq 0) { New-ADOrganizationalUnit -Name $ou.Name -Path $ou.Path; Write-Host ('OU {0} created.' -f $ou.Name) }
    }
    $usersOu = 'OU=Lab-Users,{0}' -f $labOu
    $computersOu = 'OU=Lab-Computers,{0}' -f $labOu
    $ErrorActionPreference = 'Continue'   # read stderr as text; the exit code decides
    $output = & redircmp.exe $computersOu 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('redircmp failed: {0}' -f $output.Trim()) }
    Write-Host 'New computers will be placed in Lab-Computers.'

    $group = [string]$Lab.StudentGroup
    if (@(Get-ADGroup -Filter ('Name -eq "{0}"' -f $group)).Count -eq 0) {
        New-ADGroup -Name $group -GroupScope Global -Path $usersOu
        Write-Host ('Group {0} created.' -f $group)
    }
    Set-LabStudentPasswordPolicy -Group $group

    $upnSuffix = [string]$Lab.Domain
    $netbiosName = [string]$Lab.NetBios
    $admin = [string]$Lab.AdminUser
    $adminPw = ConvertTo-SecureString (Get-RequiredSecret 'LAB_ADMIN_PASSWORD') -AsPlainText -Force
    if (@(Get-ADUser -Filter ('SamAccountName -eq "{0}"' -f $admin)).Count -eq 0) {
        New-ADUser -Name $admin -SamAccountName $admin -UserPrincipalName ('{0}@{1}' -f $admin, $upnSuffix) -Path $usersOu `
            -AccountPassword $adminPw -Enabled $true
        Write-Host ('Account {0} created.' -f $admin)
    }
    else {
        Set-ADAccountPassword -Identity $admin -NewPassword $adminPw -Reset
        Write-Host ('Account {0} exists - password updated.' -f $admin)
    }
    Add-ADGroupMember -Identity 'Domain Admins' -Members $admin
    Set-LabTeacherGroup -UsersOu $usersOu

    $studentPw = ConvertTo-SecureString (Get-RequiredSecret 'LAB_STUDENT_PASSWORD') -AsPlainText -Force
    # The student account and the locked-mode account (ExamUser, whose desktop is only Lab
    # Client) share the student password, so automatic sign-in works with either.
    foreach ($student in @([string]$Lab.StudentUser, (Get-LabExamUser -Lab $Lab))) {
        # The account joins the group before the password is set, so the group's relaxed password
        # policy (Set-LabStudentPasswordPolicy) already applies to it: a new account is made
        # disabled and without a password, then gets both.
        $isNew = (@(Get-ADUser -Filter ('SamAccountName -eq "{0}"' -f $student)).Count -eq 0)
        if ($isNew) {
            New-ADUser -Name $student -SamAccountName $student -UserPrincipalName ('{0}@{1}' -f $student, $upnSuffix) -Path $usersOu `
                -Enabled $false -PasswordNeverExpires $true -CannotChangePassword $true
        }
        Add-ADGroupMember -Identity $group -Members $student
        Set-ADAccountPassword -Identity $student -NewPassword $studentPw -Reset
        if ($isNew) {
            Enable-ADAccount -Identity $student
            Write-Host ('Account {0} created.' -f $student)
        }
        else {
            Write-Host ('Account {0} exists - password updated (run the Group Policy step again so automatic sign-in uses it).' -f $student)
        }
    }
    Write-Host ('Accounts ready. From now on sign in to the server as {0}\{1}.' -f $netbiosName, $admin)
}

function Set-LabStudentPasswordPolicy {
    # Fine-grained password policy for the student group only: no complexity, at least 4 characters
    # (validate::STUDENT_PASSWORD_MIN in the app), no history and no lockout (the account itself
    # never expires its password: PasswordNeverExpires),
    # so a simple password such as "password" can be used and typed by young students after a
    # sign-out. Every other account keeps the domain's password rules.
    param([Parameter(Mandatory)][string]$Group)
    $name = 'Lab Students Password'
    $settings = @{
        Precedence                  = 10
        ComplexityEnabled           = $false
        MinPasswordLength           = 4
        PasswordHistoryCount        = 0
        MinPasswordAge              = [TimeSpan]::Zero
        LockoutThreshold            = 0
        ReversibleEncryptionEnabled = $false
    }
    $existing = @(Get-ADFineGrainedPasswordPolicy -Filter ('Name -eq "{0}"' -f $name))
    if ($existing.Count -eq 0) {
        New-ADFineGrainedPasswordPolicy -Name $name @settings
        Write-Host ('Password policy "{0}" created (no complexity, at least 4 characters).' -f $name)
    }
    else {
        Set-ADFineGrainedPasswordPolicy -Identity $existing[0] @settings
    }
    # AppliesTo holds the distinguished names of the groups and users the policy applies to.
    $appliesTo = @((Get-ADFineGrainedPasswordPolicy -Identity $name -Properties AppliesTo).AppliesTo)
    if ($appliesTo -notcontains (Get-ADGroup -Identity $Group).DistinguishedName) {
        Add-ADFineGrainedPasswordPolicySubject -Identity $name -Subjects $Group
        Write-Host ('Password policy "{0}" applies to {1}.' -f $name, $Group)
    }
}

# ------------------------------------------------------------------------------- Shares
function Invoke-Shares {
    $netbios = [string]$Lab.NetBios
    $software = [string]$Lab.SoftwareRoot
    $work = [string]$Lab.StudentWorkRoot
    $logs = [string]$Lab.LogRoot
    $folders = @($software) + @('Scripts', 'Config', 'Office', 'VCRedist', 'Java', 'NetBeans', 'MySQL', 'LibreOffice', 'Veyon' |
            ForEach-Object { Join-Path $software $_ }) + @($work, $logs)
    foreach ($class in @($Lab.ClassFolders)) { if ($class) { $folders += (Join-Path $work $class) } }
    foreach ($folder in $folders) {
        if (-not (Test-Path -LiteralPath $folder)) { $null = New-Item -ItemType Directory -Path $folder; Write-Host ('Created {0}' -f $folder) }
    }

    $shares = @(
        @{ Name = 'Software'; Path = $software; Read = @("$netbios\Domain Computers", "$netbios\Domain Users"); Change = @() }
        @{ Name = 'StudentWork'; Path = $work; Read = @(); Change = @(('{0}\{1}' -f $netbios, $Lab.StudentGroup)) }
        @{ Name = 'Logs$'; Path = $logs; Read = @(); Change = @("$netbios\Domain Computers") }
    )
    foreach ($share in $shares) {
        if (@(Get-SmbShare | Where-Object Name -eq $share.Name).Count -eq 0) {
            $params = @{ Name = $share.Name; Path = $share.Path; FullAccess = "$netbios\Domain Admins" }
            if ($share.Read.Count -gt 0) { $params.ReadAccess = $share.Read }
            if ($share.Change.Count -gt 0) { $params.ChangeAccess = $share.Change }
            $null = New-SmbShare @params
            Write-Host ('Share {0} created.' -f $share.Name)
        }
    }

    $grants = @(
        @{ Path = $software; Grant = "$netbios\Domain Computers:(OI)(CI)RX" }
        @{ Path = $work; Grant = ('{0}\{1}:(OI)(CI)M' -f $netbios, $Lab.StudentGroup) }
        @{ Path = $logs; Grant = "$netbios\Domain Computers:(OI)(CI)M" }
    )
    if (Test-LabServerSeat -Lab $Lab) {
        # Documents of the student on the server seat (the PCs create this folder themselves).
        $seatFiles = [string]$Lab.StudentFiles
        if (-not (Test-Path -LiteralPath $seatFiles)) { $null = New-Item -ItemType Directory -Path $seatFiles; Write-Host ('Created {0}' -f $seatFiles) }
        $grants += @{ Path = $seatFiles; Grant = ('{0}\{1}:(OI)(CI)M' -f $netbios, $Lab.StudentGroup) }
    }
    else {
        Write-Host 'Dedicated server: no student files folder on the server.'
    }
    foreach ($item in $grants) {
        $ErrorActionPreference = 'Continue'   # read stderr as text; the exit code decides
        $output = & icacls.exe $item.Path /grant $item.Grant 2>&1 | Out-String
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -ne 0) { throw ('icacls failed on {0}: {1}' -f $item.Path, $output.Trim()) }
    }
    Write-Host 'Folders, shares and permissions are ready.'
}

# -------------------------------------------------------------------------- GroupPolicy
function Get-LabGpo {
    param([Parameter(Mandatory)][string]$Name, [string[]]$LinkTargets = @())
    $gpo = @(Get-GPO -All | Where-Object DisplayName -eq $Name) | Select-Object -First 1
    $isNew = $false
    if (-not $gpo) { $gpo = New-GPO -Name $Name; $isNew = $true; Write-Host ('GPO created: {0}' -f $Name) }
    foreach ($target in $LinkTargets) {
        $linked = @((Get-GPInheritance -Target $target).GpoLinks | Where-Object DisplayName -eq $Name)
        if ($linked.Count -eq 0) { $null = New-GPLink -Guid $gpo.Id -Target $target -LinkEnabled Yes; Write-Host ('  linked to {0}' -f $target) }
    }
    $gpo | Add-Member -NotePropertyName IsNew -NotePropertyValue $isNew -Force
    return $gpo
}

function Invoke-GpoWrite {
    # Runs one write to a GPO's files in SYSVOL, retrying when it is refused. Each write rewrites
    # Registry.pol (or Registry.xml) and GPT.INI; another process (SYSVOL replication, antivirus,
    # Group Policy refreshing on this server) can hold the file for a moment, and the GroupPolicy
    # cmdlets then fail with "Access is denied" (E_ACCESSDENIED) on a random setting.
    param([Parameter(Mandatory)][scriptblock]$Write)
    $delays = @(1, 2, 4, 8, 15)
    for ($attempt = 0; ; $attempt++) {
        try { return (& $Write) }
        catch {
            # 0x80070005 access denied, 0x80070020 sharing violation; the cmdlet may wrap the
            # original exception, so the whole InnerException chain is checked.
            $refused = $false
            for ($e = $_.Exception; $null -ne $e; $e = $e.InnerException) {
                if (($e -is [System.UnauthorizedAccessException]) -or ($e -is [System.IO.IOException]) -or
                    ($e.HResult -eq -2147024891) -or ($e.HResult -eq -2147024864)) { $refused = $true; break }
            }
            if (-not $refused -or $attempt -ge $delays.Count) { throw }
            Write-Host ('  Group Policy file busy ({0}); trying again in {1} s.' -f $_.Exception.Message, $delays[$attempt])
            Start-Sleep -Seconds $delays[$attempt]
        }
    }
}

function Set-LabPolicy {
    # A registry-based policy (the same as an Administrative Templates setting).
    param($Gpo, [string]$Key, [string]$Name, [ValidateSet('DWord', 'String', 'ExpandString')][string]$Type, $Value)
    $null = Invoke-GpoWrite { Set-GPRegistryValue -Guid $Gpo.Id -Key $Key -ValueName $Name -Type $Type -Value $Value }
}

function Test-LabPolicyKey {
    # True when the GPO sets at least one value under the key.
    [OutputType([bool])]
    param($Gpo, [string]$Key)
    try { $null = Get-GPRegistryValue -Guid $Gpo.Id -Key $Key }
    catch { return $false }   # Get-GPRegistryValue throws when nothing is set under the key
    return $true
}

function Clear-LabPolicyKey {
    param($Gpo, [string]$Key)
    if (Test-LabPolicyKey -Gpo $Gpo -Key $Key) { $null = Invoke-GpoWrite { Remove-GPRegistryValue -Guid $Gpo.Id -Key $Key } }
}

function Set-LabPreference {
    # A Group Policy Preferences registry item (replaces any earlier item for the same value).
    param($Gpo, [ValidateSet('Computer', 'User')][string]$Context, [string]$Key, [string]$Name,
        [ValidateSet('DWord', 'String', 'ExpandString')][string]$Type, $Value)
    $present = $true
    try { $null = Get-GPPrefRegistryValue -Guid $Gpo.Id -Context $Context -Key $Key -ValueName $Name }
    catch { $present = $false }   # Get-GPPrefRegistryValue throws when the item does not exist yet
    if ($present) { $null = Invoke-GpoWrite { Remove-GPPrefRegistryValue -Guid $Gpo.Id -Context $Context -Key $Key -ValueName $Name } }
    $null = Invoke-GpoWrite { Set-GPPrefRegistryValue -Guid $Gpo.Id -Context $Context -Key $Key -ValueName $Name -Type $Type -Value $Value -Action Update }
}

function Read-SiteFile {
    $path = Join-Path $LabConfigDir 'AllowedSites.txt'
    if (-not (Test-Path -LiteralPath $path)) { throw ('Not found: {0}' -f $path) }
    return @(Get-Content -LiteralPath $path | ForEach-Object { ($_ -replace '#.*$', '').Trim().ToLower() } |
            Where-Object { $_ -ne '' } | Sort-Object -Unique)
}

function Set-EdgeAllowList {
    param($Gpo)
    $edge = 'HKCU\Software\Policies\Microsoft\Edge'
    Clear-LabPolicyKey -Gpo $Gpo -Key "$edge\URLAllowlist"
    $i = 1
    foreach ($site in Read-SiteFile) {
        Set-LabPolicy -Gpo $Gpo -Key "$edge\URLAllowlist" -Name ([string]$i) -Type String -Value $site
        $i++
    }
    Write-Host ('Edge allow-list: {0} site(s).' -f ($i - 1))
}

function Step-GpoVersion {
    # Raises the computer-side version of a GPO after its files were edited directly,
    # so that PCs notice the change.
    param([Parameter(Mandatory)][guid]$Id, [string]$AddMachineExtension)
    $domain = Get-ADDomain
    $adPath = 'CN={{{0}}},CN=Policies,CN=System,{1}' -f $Id, $domain.DistinguishedName
    $object = Get-ADObject -Identity $adPath -Properties versionNumber, gPCMachineExtensionNames
    $replace = @{ versionNumber = ([int]$object.versionNumber + 1) }
    if ($AddMachineExtension) {
        $current = [string]$object.gPCMachineExtensionNames
        if (-not $current.Contains($AddMachineExtension)) {
            $pairs = @([regex]::Matches($current, '\[[^\]]+\]') | ForEach-Object { $_.Value }) + $AddMachineExtension
            $replace.gPCMachineExtensionNames = (($pairs | Sort-Object -Unique) -join '')
        }
    }
    Set-ADObject -Identity $adPath -Replace $replace
    $gptIni = '\\{0}\SYSVOL\{0}\Policies\{{{1}}}\GPT.INI' -f $domain.DNSRoot, $Id
    $text = Get-Content -LiteralPath $gptIni -Raw
    $text = [regex]::Replace($text, '(?m)^Version=\d+', ('Version={0}' -f $replace.versionNumber))
    Set-Content -LiteralPath $gptIni -Value $text -Encoding ASCII -NoNewline
}

function Set-LibreOfficePolicy {
    # LibreOffice reads HKLM\Software\Policies\LibreOffice\<node path>\<property>: Value (text)
    # and Final = 1, which stops users changing the setting.
    param($Gpo, [string]$Path, [string]$Value)
    $key = 'HKLM\Software\Policies\LibreOffice\{0}' -f $Path
    Set-LabPolicy $Gpo $key 'Value' String $Value
    Set-LabPolicy $Gpo $key 'Final' DWord 1
}

function Set-LabMachineAppPolicy {
    # Machine-wide program settings, for the lab PCs and for the server seat.
    param($Gpo)
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Edge' 'HideFirstRunExperience' DWord 1
    Set-LibreOfficePolicy $Gpo 'org.openoffice.Office.Common\Misc\ShowTipOfTheDay' 'false'
    Set-LibreOfficePolicy $Gpo 'org.openoffice.Setup\Product\WhatsNew' 'false'
    Set-LibreOfficePolicy $Gpo 'org.openoffice.Setup\Product\WhatsNewDialog' 'false'
    Set-LibreOfficePolicy $Gpo 'org.openoffice.Office.Common\Save\Document\WarnAlienFormat' 'false'
    Set-LibreOfficePolicy $Gpo "org.openoffice.Office.Jobs\Jobs\org.openoffice.Office.Jobs:Job['UpdateCheck']\Arguments\AutoCheckEnabled" 'false'
}

function Remove-LabServerSeat {
    # Dedicated server: undoes what an earlier GroupPolicy run did for the server seat. Removes
    # the two GPO links on the Domain Controllers OU (the GPOs themselves stay) and the student
    # group's entry in "Allow log on locally" of the Default Domain Controllers Policy.
    param(
        [Parameter(Mandatory)][string]$DcOu,
        [Parameter(Mandatory)][string]$InfPath,
        [Parameter(Mandatory)][AllowEmptyCollection()][string[]]$Lines,
        [Parameter(Mandatory)][int]$Index,
        [Parameter(Mandatory)][string]$Sid,
        [Parameter(Mandatory)][guid]$DefaultDcPolicy
    )
    foreach ($name in 'Server - Student Seat', 'Lab - Student Restrictions') {
        $link = @((Get-GPInheritance -Target $DcOu).GpoLinks | Where-Object DisplayName -eq $name)
        if ($link.Count -gt 0) {
            $null = Remove-GPLink -Guid $link[0].GpoId -Target $DcOu
            Write-Host ('Dedicated server: {0} is no longer linked to the server.' -f $name)
        }
    }
    if ($Index -lt 0) { Write-Host 'Dedicated server: students cannot sign in on the server.'; return }
    $parts = $Lines[$Index].Split('=', 2)
    $entries = @($parts[1].Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    $kept = @($entries | Where-Object { $_ -ne ('*' + $Sid) })
    if ($kept.Count -eq $entries.Count) { Write-Host 'Dedicated server: students cannot sign in on the server.'; return }
    if ($kept.Count -eq 0) { throw 'Removing the student group would leave nobody allowed to sign in on the server. Check "Allow log on locally" by hand (guide section 8.5).' }
    $Lines[$Index] = $parts[0].TrimEnd() + ' = ' + ($kept -join ',')
    # Raise the version first: an extra raise is harmless, a missed one would hide the change.
    Step-GpoVersion -Id $DefaultDcPolicy
    Set-Content -LiteralPath $InfPath -Value $Lines -Encoding Unicode
    Write-Host 'Dedicated server: the student group may no longer sign in on the server.'
}

function Set-LabDefenderPolicy {
    # Windows Security, "Virus & threat protection" (Lab - Computer Settings). Values are the
    # Microsoft Defender Antivirus Administrative Templates. Definitions and cloud look-ups pass
    # the web filter ($RequiredSites in Set-LabWebFilter.ps1). With tamper protection on (set in
    # the Windows Security app, not by Group Policy), Windows keeps these on by itself as well.
    param($Gpo)
    $defender = 'HKLM\Software\Policies\Microsoft\Windows Defender'
    $realTime = "$defender\Real-Time Protection"
    # Real-time protection always on: files, downloads and attachments, programs' behaviour,
    # scripts (AMSI); a scan as soon as it is switched back on.
    Set-LabPolicy $Gpo $realTime 'DisableRealtimeMonitoring' DWord 0
    Set-LabPolicy $Gpo $realTime 'DisableBehaviorMonitoring' DWord 0
    Set-LabPolicy $Gpo $realTime 'DisableOnAccessProtection' DWord 0
    Set-LabPolicy $Gpo $realTime 'DisableIOAVProtection' DWord 0
    Set-LabPolicy $Gpo $realTime 'DisableScriptScanning' DWord 0
    Set-LabPolicy $Gpo $realTime 'DisableScanOnRealtimeEnable' DWord 0
    # Potentially unwanted apps blocked; USB drives and archives scanned.
    Set-LabPolicy $Gpo $defender 'PUAProtection' DWord 1
    Set-LabPolicy $Gpo "$defender\Scan" 'DisableRemovableDriveScanning' DWord 0
    Set-LabPolicy $Gpo "$defender\Scan" 'DisableArchiveScanning' DWord 0
    # Cloud-delivered protection (advanced MAPS), safe samples sent automatically, block at first
    # sight, cloud block level High.
    Set-LabPolicy $Gpo "$defender\Spynet" 'SpynetReporting' DWord 2
    Set-LabPolicy $Gpo "$defender\Spynet" 'SubmitSamplesConsent' DWord 1
    Set-LabPolicy $Gpo "$defender\Spynet" 'DisableBlockAtFirstSeen' DWord 0
    Set-LabPolicy $Gpo "$defender\MpEngine" 'MpCloudBlockLevel' DWord 2
    # Network protection (block): no connections to known malicious or phishing sites from any
    # program, not only from Edge.
    $exploitGuard = "$defender\Windows Defender Exploit Guard"
    Set-LabPolicy $Gpo "$exploitGuard\Network Protection" 'EnableNetworkProtection' DWord 1
    # Attack surface reduction rules, all in block mode (1). Left out on purpose: "PSExec and WMI
    # process creations" (remote management), "executable files unless they meet a prevalence,
    # age or trusted list criterion" and "advanced protection against ransomware" (both block
    # rarely seen school programs), "copied or impersonated system tools" (new rule). Controlled
    # folder access stays off: it stops unknown programs (Workbench, NetBeans, RapidTyping, ...)
    # saving into Documents = C:\StudentFiles.
    $asrRules = @(
        '56a863a9-875e-4185-98a7-b882c64b5ce5'   # abuse of exploited vulnerable signed drivers
        '9e6c4e1f-7d60-472f-ba1a-a39ef669e4b2'   # credential stealing from LSASS
        'e6db77e5-3df2-4cf1-b95a-636979351e5b'   # persistence through WMI event subscription
        'd4f940ab-401b-4efc-aadc-ad5f3c50688a'   # Office applications creating child processes
        '3b576869-a4ec-4529-8536-b80a7769e899'   # Office applications creating executable content
        '75668c1f-73b5-4cf0-bb93-3ecf5cb7cc84'   # Office applications injecting code into other processes
        '26190899-1602-49e8-8b27-eb1d0a1ce869'   # Office communication application creating child processes
        '92e97fa1-2edf-4476-bdd6-9dd0b4dddc7b'   # Win32 API calls from Office macros
        '7674ba52-37eb-4a4f-a9a1-f0f9a1619a2c'   # Adobe Reader creating child processes
        'be9ba2d9-53ea-4cdc-84e5-9b1eeee46550'   # executable content from email client and webmail
        'd3e037e1-3eb8-44c8-a917-57927947596d'   # JavaScript or VBScript launching downloaded executable content
        '5beb7efe-fd9a-4556-801d-275e5ffc04cc'   # potentially obfuscated scripts
        'b2b3f03d-6a65-4f7b-a9c7-1c7ef74a9ba4'   # untrusted and unsigned processes that run from USB
        '33ddedf1-c6e0-47cb-833e-de6133960387'   # rebooting the machine in Safe Mode
    )
    Set-LabPolicy $Gpo "$exploitGuard\ASR" 'ExploitGuard_ASR_Rules' DWord 1
    foreach ($rule in $asrRules) { Set-LabPolicy $Gpo "$exploitGuard\ASR\Rules" $rule String '1' }
}

function Set-LabSmartScreenPolicy {
    # Windows Security, "App & browser control" (Lab - Computer Settings): SmartScreen for files
    # and programs from the internet, in Edge (sites, downloads, unwanted apps) and phishing
    # protection, all without a "Run anyway" or "Continue" for students. Exploit protection keeps
    # Windows' own system settings; nobody can change them in the Windows Security app.
    param($Gpo)
    $system = 'HKLM\Software\Policies\Microsoft\Windows\System'
    Set-LabPolicy $Gpo $system 'EnableSmartScreen' DWord 1
    Set-LabPolicy $Gpo $system 'ShellSmartScreenLevel' String 'Block'
    $edge = 'HKLM\Software\Policies\Microsoft\Edge'
    Set-LabPolicy $Gpo $edge 'SmartScreenEnabled' DWord 1
    Set-LabPolicy $Gpo $edge 'SmartScreenPuaEnabled' DWord 1
    Set-LabPolicy $Gpo $edge 'PreventSmartScreenPromptOverride' DWord 1
    Set-LabPolicy $Gpo $edge 'PreventSmartScreenPromptOverrideForFiles' DWord 1
    # Enhanced phishing protection (Windows 11 22H2 and later): warns when the Windows password
    # is typed into a phishing site or reused on a site.
    $phishing = 'HKLM\Software\Policies\Microsoft\Windows\WTDS\Components'
    Set-LabPolicy $Gpo $phishing 'ServiceEnabled' DWord 1
    Set-LabPolicy $Gpo $phishing 'NotifyMalicious' DWord 1
    Set-LabPolicy $Gpo $phishing 'NotifyPasswordReuse' DWord 1
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Windows Defender Security Center\App and Browser protection' 'DisallowExploitProtectionOverride' DWord 1
}

function Set-LabDeviceSecurityPolicy {
    # Windows Security, "Device security" (Lab - Computer Settings): core isolation. Memory
    # integrity (virtualization-based security, needs Secure Boot) and LSA protection, both
    # "without UEFI lock" so a later policy change can switch them off again. PCs whose
    # hardware cannot run them simply stay without. Credential Guard is left to Windows (on by
    # default on Enterprise/IoT Enterprise where the hardware allows; Pro has none).
    param($Gpo)
    $deviceGuard = 'HKLM\Software\Policies\Microsoft\Windows\DeviceGuard'
    Set-LabPolicy $Gpo $deviceGuard 'EnableVirtualizationBasedSecurity' DWord 1
    Set-LabPolicy $Gpo $deviceGuard 'RequirePlatformSecurityFeatures' DWord 1
    Set-LabPolicy $Gpo $deviceGuard 'HypervisorEnforcedCodeIntegrity' DWord 2
    # LSA protection: the policy "Configures LSASS to run as a protected process", read from this
    # key by Windows 11 24H2 and later. Older builds already turn it on by themselves on clean
    # installs of domain-joined PCs that can run memory integrity.
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Windows\System' 'RunAsPPL' DWord 2
    # Microsoft's vulnerable driver block list has no policy of its own: it is on by default since
    # Windows 11 22H2 and always enforced while memory integrity runs (above).
}

function Set-LabComputerSecurity {
    # Security settings for the lab PCs (Lab - Computer Settings).
    param($Gpo)
    # No AutoRun or AutoPlay from any drive: a USB stick cannot start anything by itself.
    Set-LabPolicy $Gpo 'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer' 'NoDriveTypeAutoRun' DWord 255
    Set-LabPolicy $Gpo 'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer' 'NoAutorun' DWord 1
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Windows\Explorer' 'NoAutoplayfornonVolume' DWord 1
    Set-LabDefenderPolicy -Gpo $Gpo
    Set-LabSmartScreenPolicy -Gpo $Gpo
    Set-LabDeviceSecurityPolicy -Gpo $Gpo
    # No LLMNR or NetBIOS name look-ups (a laptop on the lab network could answer them and catch
    # sign-in hashes). The lab finds everything through the server's DNS.
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Windows NT\DNSClient' 'EnableMulticast' DWord 0
    Set-LabPolicy $Gpo 'HKLM\Software\Policies\Microsoft\Windows NT\DNSClient' 'EnableNetbios' DWord 0
    # Microsoft accounts cannot be added or used to sign in.
    Set-LabPolicy $Gpo 'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\System' 'NoConnectedUser' DWord 3
}

function Get-LabVeyonPort {
    # The Veyon Server port from the configuration exported in the Veyon step (default 11100).
    $path = Join-Path (Join-Path ([string]$Lab.SoftwareRoot) 'Veyon') 'veyon-config.json'
    if (Test-Path -LiteralPath $path) {
        $config = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
        # An empty file gives $null; a missing key reads as $null too.
        if ($config -and $config.Network -and $config.Network.VeyonServerPort -and [int]$config.Network.VeyonServerPort -gt 0) {
            return [int]$config.Network.VeyonServerPort
        }
    }
    return 11100
}

function Set-LabFirewallRule {
    # Creates the inbound allow rule, or replaces it so a changed port or address is picked up.
    param([string]$Store, [string]$Name, [hashtable]$Rule, [string[]]$Existing)
    if ($Existing -contains $Name) { Remove-NetFirewallRule -PolicyStore $Store -DisplayName $Name }
    $null = New-NetFirewallRule -PolicyStore $Store -DisplayName $Name -Direction Inbound -Profile Domain -Action Allow @Rule
}

function Set-LabFirewall {
    # Windows Firewall on for every network type and enforced by policy: incoming connections are
    # blocked unless a rule allows them, outgoing ones are allowed. Windows' own rules on the PC
    # stay in use (AllowLocalFirewallRules), so sign-in, policies and the shares keep working.
    param([string]$Store)
    Set-NetFirewallProfile -PolicyStore $Store -Profile Domain, Private, Public -Enabled True `
        -DefaultInboundAction Block -DefaultOutboundAction Allow -AllowLocalFirewallRules True `
        -AllowLocalIPsecRules True -NotifyOnListen False
    $server = [string]$Lab.ServerIp
    $veyonPort = Get-LabVeyonPort
    # A new GPO has no firewall rules yet; Get-NetFirewallRule reports that as an error, which is expected here.
    $existing = @(Get-NetFirewallRule -PolicyStore $Store -ErrorAction SilentlyContinue | ForEach-Object { $_.DisplayName })
    Set-LabFirewallRule $Store 'Lab - WinRM from server' @{ Protocol = 'TCP'; LocalPort = '5985'; RemoteAddress = $server } $existing
    Set-LabFirewallRule $Store 'Lab - Ping from server' @{ Protocol = 'ICMPv4'; IcmpType = '8'; RemoteAddress = $server } $existing
    Set-LabFirewallRule $Store 'Lab - Veyon from server' @{ Protocol = 'TCP'; LocalPort = [string]$veyonPort; RemoteAddress = $server } $existing
    Set-LabFirewallRule $Store 'Lab - Delivery Optimization from lab PCs' @{ Protocol = 'TCP'; LocalPort = '7680'; RemoteAddress = 'LocalSubnet' } $existing
    Write-Host ('Firewall: on and enforced; allowed in from the server: WinRM, ping, Veyon (port {0}); between lab PCs: update sharing (7680).' -f $veyonPort)
}

# The Lab Manager service runs on the server as SYSTEM and so reaches the PCs as the server's
# computer account. This group holds only that account and is added to every lab PC's local
# Administrators, so the service can start the scheduled updates without anybody signed in.
$ServerGroup = 'Lab Manager Servers'

function Set-LabServerGroup {
    param(
        [Parameter(Mandatory)][string]$UsersOu,
        [Parameter(Mandatory)]$Gpo,
        [Parameter(Mandatory)][string]$Fqdn
    )
    if (@(Get-ADGroup -Filter ('Name -eq "{0}"' -f $ServerGroup)).Count -eq 0) {
        New-ADGroup -Name $ServerGroup -GroupScope Global -Path $UsersOu `
            -Description 'The lab server, so the Lab Manager service may manage the lab PCs.'
        Write-Host ('Group {0} created.' -f $ServerGroup)
    }
    $server = Get-ADComputer -Identity $env:COMPUTERNAME
    $members = @(Get-ADGroupMember -Identity $ServerGroup | ForEach-Object { $_.SID.Value })
    if ($members -notcontains $server.SID.Value) {
        Add-ADGroupMember -Identity $ServerGroup -Members $server
        # The service's Kerberos tickets still lack the new group: drop the ones of SYSTEM
        # (logon session 0x3e7) so the next connection to a PC gets a fresh one.
        $null = Invoke-LabNative -Path 'klist.exe' -Arguments @('-li', '0x3e7', 'purge')
        Write-Host ('{0} added to {1}.' -f $env:COMPUTERNAME, $ServerGroup)
    }

    # Restricted Groups, "This group is a member of": Administrators. It only adds the group and
    # never removes other members of Administrators on the PC.
    $sid = (Get-ADGroup -Identity $ServerGroup).SID.Value
    $line = '*{0}__Memberof = *S-1-5-32-544' -f $sid
    $folder = '\\{0}\SYSVOL\{0}\Policies\{{{1}}}\Machine\Microsoft\Windows NT\SecEdit' -f $Fqdn, $Gpo.Id.ToString().ToUpper()
    $inf = Join-Path $folder 'GptTmpl.inf'
    $lines = @()
    if (Test-Path -LiteralPath $inf) {
        # No $null entries, so .Trim() below never fails (reviewer's guard; an empty file gives none).
        $lines = @(Get-Content -LiteralPath $inf -Encoding Unicode | Where-Object { $null -ne $_ })
    }
    $securityCse = '[{827D319E-6EAC-11D2-A4EA-00C04F79F83A}{803E14A0-B4FB-11D0-A0D0-00A0C90F574B}]'
    $gpoAd = Get-ADObject -Identity ('CN={{{0}}},CN=Policies,CN=System,{1}' -f $Gpo.Id, (Get-ADDomain).DistinguishedName) -Properties gPCMachineExtensionNames
    $cseMissing = -not ([string]$gpoAd.gPCMachineExtensionNames).Contains($securityCse)
    $present = @($lines | Where-Object { $_.Trim() -eq $line }).Count -gt 0
    if ($present -and -not $cseMissing) {
        Write-Host ('Lab PCs: {0} is already in Administrators.' -f $ServerGroup)
        return
    }
    if (-not $present) {
        if ($lines.Count -eq 0) {
            $lines = @('[Unicode]', 'Unicode=yes', '[Version]', 'signature="$CHICAGO$"', 'Revision=1')
        }
        $section = -1
        for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].Trim() -eq '[Group Membership]') { $section = $i; break } }
        if ($section -lt 0) {
            $lines += '[Group Membership]'
            $lines += $line
        }
        else {
            $before = @($lines[0..$section])
            $after = @()
            if ($section + 1 -lt $lines.Count) { $after = @($lines[($section + 1)..($lines.Count - 1)]) }
            $lines = $before + $line + $after
        }
    }
    $null = New-Item -ItemType Directory -Path $folder -Force
    # Raise the version first: an extra raise is harmless, a missed one would hide the change.
    Step-GpoVersion -Id $Gpo.Id -AddMachineExtension $securityCse
    Set-Content -LiteralPath $inf -Value $lines -Encoding Unicode
    Write-Host ('Lab PCs: {0} added to Administrators (from the next policy refresh).' -f $ServerGroup)
}

function Invoke-GroupPolicy {
    Import-Module GroupPolicy, ActiveDirectory
    $domain = Get-ADDomain
    $dn = $domain.DistinguishedName
    $fqdn = $domain.DNSRoot
    $netbios = [string]$Lab.NetBios
    $labOu = 'OU=Lab-Computers,OU=Lab,{0}' -f $dn
    $dcOu = $domain.DomainControllersContainer
    $studentPassword = Get-RequiredSecret 'LAB_STUDENT_PASSWORD'

    $backupRoot = Join-Path (Split-Path -Qualifier ([string]$Lab.SoftwareRoot)) ('\GPO-Backups\{0:yyyyMMdd-HHmmss}' -f (Get-Date))
    $null = New-Item -ItemType Directory -Path $backupRoot -Force
    $null = Backup-GPO -All -Path $backupRoot
    Write-Host ('All existing GPOs backed up to {0}' -f $backupRoot)

    # --- Lab - Computer Settings -------------------------------------------------------
    $c = Get-LabGpo -Name 'Lab - Computer Settings' -LinkTargets @($labOu)
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\System' 'UserPolicyMode' DWord 1           # loopback: Merge
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows NT\CurrentVersion\Winlogon' 'SyncForegroundPolicy' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\System' 'EnableFirstLogonAnimation' DWord 0
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\System' 'MaxGPOScriptWait' DWord 0
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WinRM\Service' 'AllowAutoConfig' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WinRM\Service' 'IPv4Filter' String '*'   # listen on the PC's own addresses; the firewall rule below limits who may connect
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate\AU' 'NoAutoUpdate' DWord 0
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate\AU' 'AUOptions' DWord 2
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'SetUpdateNotificationLevel' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'UpdateNotificationLevel' DWord 2
    # Updates are started from Lab Manager (Updates page, by hand or by the monthly schedule). Windows
    # never restarts on its own while the student is signed in, keeps 7:00-18:00 free, and gets a
    # new Windows version only when it is a year old. Delivery Optimization in LAN mode: a PC that
    # has downloaded an update passes it on to the other lab PCs (firewall rule below).
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate\AU' 'NoAutoRebootWithLoggedOnUsers' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'SetActiveHours' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'ActiveHoursStart' DWord 7
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'ActiveHoursEnd' DWord 18
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'DeferFeatureUpdates' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\WindowsUpdate' 'DeferFeatureUpdatesPeriodInDays' DWord 365
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\DeliveryOptimization' 'DODownloadMode' DWord 1
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Power\PowerSettings\29F6C1DB-86DA-48C5-9FDB-F2B67B1F44DA' 'ACSettingIndex' DWord 0
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\WindowsStore' 'RemoveWindowsStore' DWord 1
    Set-LabMachineAppPolicy -Gpo $c
    # Radios: no app may switch Wi-Fi or Bluetooth; no connection sharing, hotspot or network bridge.
    # The startup script limits Wi-Fi to the saved networks and turns Bluetooth off.
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\AppPrivacy' 'LetAppsAccessRadios' DWord 2
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\Network Connections' 'NC_ShowSharedAccessUI' DWord 0
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\Network Connections' 'NC_AllowNetBridge_NLA' DWord 0
    # Pen drives, phones in file transfer mode, CD/DVD and every other removable storage class are
    # always blocked ("All Removable Storage classes: Deny all access" wins over the single-class
    # settings). BlockUsbStorage is kept in lab.json for old files, but false no longer turns it off.
    if (-not $Lab.BlockUsbStorage) {
        Write-Warning 'lab.json has BlockUsbStorage false: pen drives are now always blocked on lab PCs.'
    }
    Set-LabPolicy $c 'HKLM\Software\Policies\Microsoft\Windows\RemovableStorageDevices' 'Deny_All' DWord 1
    # Printers (Printers page): the startup script installs the driver as SYSTEM, so students never
    # install drivers themselves. Point and Print stays locked: drivers only by an administrator,
    # printer connections only to the lab server, with Windows' warning and elevation prompts.
    $pointAndPrint = 'HKLM\Software\Policies\Microsoft\Windows NT\Printers\PointAndPrint'
    Set-LabPolicy $c $pointAndPrint 'RestrictDriverInstallationToAdministrators' DWord 1
    Set-LabPolicy $c $pointAndPrint 'Restricted' DWord 1
    Set-LabPolicy $c $pointAndPrint 'TrustedServers' DWord 1
    Set-LabPolicy $c $pointAndPrint 'ServerList' String ('{0};{0}.{1}' -f $Lab.ServerName, $fqdn)
    Set-LabPolicy $c $pointAndPrint 'InForest' DWord 0
    Set-LabPolicy $c $pointAndPrint 'NoWarningNoElevationOnInstall' DWord 0
    Set-LabPolicy $c $pointAndPrint 'UpdatePromptSettings' DWord 0

    $winlogon = 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
    Set-LabPreference $c Computer $winlogon 'AutoAdminLogon' String '1'
    Set-LabPreference $c Computer $winlogon 'DefaultUserName' String ([string]$Lab.StudentUser)
    Set-LabPreference $c Computer $winlogon 'DefaultDomainName' String $netbios
    Set-LabPreference $c Computer $winlogon 'DefaultPassword' String $studentPassword
    Set-LabPreference $c Computer $winlogon 'ForceAutoLogon' String '1'
    Set-LabPreference $c Computer 'HKLM\SYSTEM\CurrentControlSet\Services\WinRM' 'Start' DWord 2
    # Fast Startup off: "Shut down" must be a real shutdown, or the startup script (profile reset,
    # software) does not run at the next start and Wake-on-LAN fails on many network cards. The
    # policy "Require use of fast startup" cannot switch it off, so set the value itself.
    Set-LabPreference $c Computer 'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power' 'HiberbootEnabled' DWord 0

    Set-LabComputerSecurity -Gpo $c
    Set-LabFirewall -Store ('{0}\Lab - Computer Settings' -f $fqdn)
    Set-LabServerGroup -UsersOu ('OU=Lab-Users,OU=Lab,{0}' -f $dn) -Gpo $c -Fqdn $fqdn
    Write-Host 'Lab - Computer Settings: done.'

    # --- Lab - Student Restrictions -----------------------------------------------------
    # Linked to the Domain Controllers OU only when students also sign in on the server.
    $serverSeat = Test-LabServerSeat -Lab $Lab
    $restrictionTargets = @($labOu)
    if ($serverSeat) { $restrictionTargets += $dcOu }
    $r = Get-LabGpo -Name 'Lab - Student Restrictions' -LinkTargets $restrictionTargets
    $explorer = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer'
    $system = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System'
    Set-LabPolicy $r $explorer 'NoControlPanel' DWord 1
    Set-LabPolicy $r $explorer 'NoRun' DWord 1
    # 2 = no interactive command prompt, but batch files still run: NetBeans builds and runs
    # Maven projects through "cmd /c mvn.cmd", which value 1 refuses. Which batch files a student
    # may run is up to the AppLocker script rules (Windows and Program Files only).
    Set-LabPolicy $r 'HKCU\Software\Policies\Microsoft\Windows\System' 'DisableCMD' DWord 2
    Set-LabPolicy $r $system 'DisableRegistryTools' DWord 1
    Set-LabPolicy $r $system 'DisableLockWorkstation' DWord 1
    Set-LabPolicy $r $system 'DisableChangePassword' DWord 1
    # No Task Manager: students cannot end Lab Client (or the exam tools) that way.
    Set-LabPolicy $r $system 'DisableTaskMgr' DWord 1
    Set-LabPolicy $r 'HKCU\Software\Policies\Microsoft\Windows\Control Panel\Desktop' 'ScreenSaverIsSecure' String '0'
    Set-LabPolicy $r $explorer 'HideSCANetwork' DWord 1   # no network icon: students cannot pick a Wi-Fi network
    Set-LabPolicy $r 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\ActiveDesktop' 'NoChangingWallPaper' DWord 1
    # The same removable storage block for the student account: it covers the server seat, where
    # the machine setting above does not apply, while an administrator there can still use a pen drive.
    Set-LabPolicy $r 'HKCU\Software\Policies\Microsoft\Windows\RemovableStorageDevices' 'Deny_All' DWord 1
    # No system icons on the desktop (This PC, Network, the user's files, Control Panel, Libraries,
    # "Learn about this picture"); the Recycle Bin stays. These are Explorer's own "Desktop icon
    # settings" values, so they go in as a Preferences item; students cannot open Settings to change them.
    $hideIcons = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel'
    foreach ($clsid in '{20D04FE0-3AEA-1069-A2D8-08002B30309D}', '{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}',
        '{59031a47-3f72-44a7-89c5-5595fe6b30ee}', '{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}',
        '{031E4825-7B94-4dc3-B131-E946B44C8DD5}', '{2cc5ca98-6485-489a-920e-b3e88a6ccce3}') {
        Set-LabPreference $r User $hideIcons $clsid DWord 1
    }
    Set-LabPreference $r User $hideIcons '{645FF040-5081-101B-9F08-00AA002F954E}' DWord 0   # Recycle Bin
    # Windows must not move the default printer to the last one used: the startup script sets
    # the students' default printer (Printers page) at every sign-in.
    Set-LabPreference $r User 'HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows' 'LegacyDefaultPrinterMode' DWord 1

    $edge = 'HKCU\Software\Policies\Microsoft\Edge'
    # Edge's site restrictions must match the web filter (Websites page): a new GPO starts
    # locked to the allowed sites; later runs keep Edge open when the filter was switched to
    # block-list mode or off (EdgeOpen removed the block-all entry).
    if ($r.IsNew -or (Test-LabPolicyKey -Gpo $r -Key "$edge\URLBlocklist")) {
        Clear-LabPolicyKey -Gpo $r -Key "$edge\URLBlocklist"
        Set-LabPolicy $r "$edge\URLBlocklist" '1' String '*'
        Set-EdgeAllowList -Gpo $r
    }
    else {
        Write-Host 'Edge: left open, as the web filter is in block-list mode or off (Websites page).'
    }
    Clear-LabPolicyKey -Gpo $r -Key "$edge\RestoreOnStartupURLs"
    Set-LabPolicy $r "$edge\RestoreOnStartupURLs" '1' String ([string]$Lab.HomePage)
    Set-LabPolicy $r $edge 'RestoreOnStartup' DWord 4
    Set-LabPolicy $r $edge 'HomepageLocation' String ([string]$Lab.HomePage)
    Set-LabPolicy $r $edge 'InPrivateModeAvailability' DWord 1
    Set-LabPolicy $r $edge 'DeveloperToolsAvailability' DWord 2
    Set-LabPolicy $r $edge 'BrowserSignin' DWord 0
    Set-LabPolicy $r $edge 'SyncDisabled' DWord 1
    Set-LabPolicy $r $edge 'HideFirstRunExperience' DWord 1
    Set-LabPolicy $r $edge 'DownloadRestrictions' DWord 3
    Set-LabPolicy $r $edge 'DnsOverHttpsMode' String 'off'
    # No first-run pages, offers or side panels: Edge opens straight to the home page.
    Set-LabPolicy $r $edge 'AutoImportAtFirstRun' DWord 4
    foreach ($name in 'DefaultBrowserSettingEnabled', 'ShowRecommendationsEnabled', 'PromotionalTabsEnabled',
        'PersonalizationReportingEnabled', 'ShowMicrosoftRewards', 'HubsSidebarEnabled', 'EdgeShoppingAssistantEnabled',
        'NewTabPageContentEnabled', 'UserFeedbackAllowed') {
        Set-LabPolicy $r $edge $name DWord 0
    }

    # Office: no first-run wizard, privacy notice or sign-in prompt; Word, Excel and PowerPoint
    # open a blank document instead of the Start screen.
    $office = 'HKCU\Software\Policies\Microsoft\Office\16.0'
    Set-LabPolicy $r "$office\Common\General" 'ShownFirstRunOptin' DWord 1
    Set-LabPolicy $r "$office\FirstRun" 'BootedRTM' DWord 1
    Set-LabPolicy $r "$office\FirstRun" 'DisableMovie' DWord 1
    Set-LabPolicy $r "$office\Common\SignIn" 'SignInOptions' DWord 3
    Set-LabPolicy $r "$office\Common\Privacy" 'ControllerConnectedServicesEnabled' DWord 2   # optional connected experiences off, so no notice about them
    foreach ($app in 'Word', 'Excel', 'PowerPoint') {
        Set-LabPolicy $r ('{0}\{1}\Options' -f $office, $app) 'DisableBootToOfficeStart' DWord 1
    }

    $shellFolders = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
    Set-LabPreference $r User $shellFolders 'Personal' ExpandString ([string]$Lab.StudentFiles)
    Set-LabPreference $r User $shellFolders '{F42EE2D3-909F-4907-8871-4C22FC0BF756}' ExpandString ([string]$Lab.StudentFiles)
    # Office saves to the student files folder by default, not to OneDrive. These are the user
    # settings behind File > Options > Save (not policies), so Office reads them like the user's own.
    $officeUser = 'HKCU\Software\Microsoft\Office\16.0'
    Set-LabPreference $r User "$officeUser\Common\General" 'PreferCloudSaveLocations' DWord 0
    Set-LabPreference $r User "$officeUser\Word\Options" 'DOC-PATH' ExpandString ([string]$Lab.StudentFiles)
    Set-LabPreference $r User "$officeUser\Excel\Options" 'DefaultPath' ExpandString ([string]$Lab.StudentFiles)
    Set-LabPreference $r User "$officeUser\PowerPoint\RecentFolderList" 'Default' ExpandString ([string]$Lab.StudentFiles)

    $null = Set-GPPermission -Guid $r.Id -TargetName ([string]$Lab.StudentGroup) -TargetType Group -PermissionLevel GpoApply
    $null = Set-GPPermission -Guid $r.Id -TargetName 'Domain Computers' -TargetType Group -PermissionLevel GpoRead
    $null = Set-GPPermission -Guid $r.Id -TargetName 'Domain Controllers' -TargetType Group -PermissionLevel GpoRead
    # Authenticated Users keep Read and lose only Apply. Removing them completely (None) makes
    # Set-GPPermission ask "Do you want to continue?" itself (not through -Confirm), which fails
    # in Lab Manager's non-interactive PowerShell.
    $null = Set-GPPermission -Guid $r.Id -TargetName 'Authenticated Users' -TargetType Group -PermissionLevel GpoRead -Replace
    Write-Host 'Lab - Student Restrictions: done (applies to the student group only).'

    # --- Lab - Locked Mode ------------------------------------------------------------
    # Applies only to the locked-mode account (ExamUser). The startup script signs a PC in with
    # it while a locked practical or exam runs (it asks the Lab Manager service). Its desktop is
    # Lab Client alone (Custom User Interface), and as a member of the student group it also gets
    # Lab - Student Restrictions and AppLocker. Keyboard Filter (startup script) blocks the keys.
    $examUser = Get-LabExamUser -Lab $Lab
    $k = Get-LabGpo -Name 'Lab - Locked Mode' -LinkTargets @($labOu)
    $files = ([string]$Lab.StudentFiles).TrimEnd('\')
    $shell = '"C:\Program Files\Lab Client\lab-client.exe" --kiosk --server {0} --files "{1}"' -f $Lab.ServerName, $files
    Set-LabPolicy $k $system 'Shell' String $shell
    Set-LabPolicy $k $explorer 'NoLogoff' DWord 1
    Set-LabPolicy $k $explorer 'NoClose' DWord 1
    # Shift five times, Num Lock held, Shift held: no accessibility pop-ups that
    # could open Settings. These are the user's own settings, so they go in as Preferences.
    $access = 'HKCU\Control Panel\Accessibility'
    Set-LabPreference $k User "$access\StickyKeys" 'Flags' String '506'
    Set-LabPreference $k User "$access\ToggleKeys" 'Flags' String '58'
    Set-LabPreference $k User "$access\Keyboard Response" 'Flags' String '122'
    Set-LabPreference $k User "$access\HighContrast" 'Flags' String '4218'
    $null = Set-GPPermission -Guid $k.Id -TargetName $examUser -TargetType User -PermissionLevel GpoApply
    $null = Set-GPPermission -Guid $k.Id -TargetName 'Domain Computers' -TargetType Group -PermissionLevel GpoRead
    $null = Set-GPPermission -Guid $k.Id -TargetName 'Authenticated Users' -TargetType Group -PermissionLevel GpoRead -Replace
    Write-Host ('Lab - Locked Mode: done (applies to {0} only).' -f $examUser)

    # --- Lab - AppLocker -------------------------------------------------------------
    $a = Get-LabGpo -Name 'Lab - AppLocker' -LinkTargets @($labOu)
    Set-LabPreference $a Computer 'HKLM\SYSTEM\CurrentControlSet\Services\AppIDSvc' 'Start' DWord 2
    $appLockerLdap = 'LDAP://{0}/CN={{{1}}},CN=Policies,CN=System,{2}' -f (Get-ADDomainController).HostName, $a.Id, $dn
    $appLockerXml = [string](Get-AppLockerPolicy -Domain -Ldap $appLockerLdap -Xml)
    if ($appLockerXml -notmatch '<File(Path|Publisher|Hash)Rule') {
        & (Join-Path $PSScriptRoot 'New-LabAppLockerPolicy.ps1') -Mode Audit
    }
    else {
        Write-Host 'Lab - AppLocker exists - its rules were left as they are (change them in the Programs tab).'
    }

    # --- Lab - Startup ---------------------------------------------------------------
    $s = Get-LabGpo -Name 'Lab - Startup' -LinkTargets @($labOu)
    $gpoFolder = '\\{0}\SYSVOL\{0}\Policies\{{{1}}}' -f $fqdn, $s.Id
    $null = New-Item -ItemType Directory -Path (Join-Path $gpoFolder 'Machine\Scripts\Startup') -Force
    $scriptsIni = Join-Path $gpoFolder 'Machine\Scripts\scripts.ini'
    $wanted = "`r`n[Startup]`r`n0CmdLine=powershell.exe`r`n0Parameters=-NoProfile -ExecutionPolicy Bypass -File \\{0}\Software\Scripts\Invoke-LabStartup.ps1`r`n" -f $Lab.ServerName
    $current = if (Test-Path -LiteralPath $scriptsIni) { Get-Content -LiteralPath $scriptsIni -Raw -Encoding Unicode } else { '' }
    $scriptsCse = '[{42B5FAAE-6536-11D2-AE5A-0000F87571E3}{40B6664F-4972-11D1-A7CA-0000F87571E3}]'
    $startupAd = Get-ADObject -Identity ('CN={{{0}}},CN=Policies,CN=System,{1}' -f $s.Id, $dn) -Properties gPCMachineExtensionNames
    $cseMissing = -not ([string]$startupAd.gPCMachineExtensionNames).Contains($scriptsCse)
    if ($current -ne $wanted -or $cseMissing) {
        if ($current -ne $wanted) { Set-Content -LiteralPath $scriptsIni -Value $wanted -Encoding Unicode -NoNewline }
        Step-GpoVersion -Id $s.Id -AddMachineExtension $scriptsCse
        Write-Host 'Lab - Startup: startup script set.'
    }
    else {
        Write-Host 'Lab - Startup: already set.'
    }

    # --- Server - Student Seat + logon right on the server ----------------------------
    $defaultDcPolicy = [guid]'6AC1786C-016F-11D2-945F-00C04FB984F9'
    $inf = '\\{0}\SYSVOL\{0}\Policies\{{{1}}}\MACHINE\Microsoft\Windows NT\SecEdit\GptTmpl.inf' -f $fqdn, $defaultDcPolicy.ToString().ToUpper()
    $sid = (Get-ADGroup -Identity ([string]$Lab.StudentGroup)).SID.Value
    $lines = @(Get-Content -LiteralPath $inf -Encoding Unicode)
    $index = -1
    for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i] -match '^\s*SeInteractiveLogonRight\s*=') { $index = $i; break } }
    if ($serverSeat) {
        $seat = Get-LabGpo -Name 'Server - Student Seat' -LinkTargets @($dcOu)
        Set-LabPolicy $seat 'HKLM\Software\Policies\Microsoft\Windows\System' 'UserPolicyMode' DWord 1
        Set-LabMachineAppPolicy -Gpo $seat
        if ($index -lt 0) {
            throw 'The Default Domain Controllers Policy has no "Allow log on locally" entry. Add the student group by hand (guide section 8.5) - adding it here could lock out administrators.'
        }
        if ($lines[$index] -notmatch ([regex]::Escape('*' + $sid) + '(,|\s*$)')) {
            $lines[$index] = $lines[$index].TrimEnd() + ',*' + $sid
            # Raise the version first: an extra raise is harmless, a missed one would hide the change.
            Step-GpoVersion -Id $defaultDcPolicy
            Set-Content -LiteralPath $inf -Value $lines -Encoding Unicode
            Write-Host 'Student group may now sign in on the server (student seat).'
        }
        else {
            Write-Host 'Student group already allowed to sign in on the server.'
        }
    }
    else {
        Remove-LabServerSeat -DcOu $dcOu -InfPath $inf -Lines $lines -Index $index -Sid $sid -DefaultDcPolicy $defaultDcPolicy
    }

    $ErrorActionPreference = 'Continue'   # gpupdate may print notes on stderr; its exit code decides
    $output = & gpupdate.exe /force 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Write-Host $output.Trim()
    if ($code -ne 0) { throw ('gpupdate failed (exit code {0}).' -f $code) }
    Write-Host 'Group Policy is ready.'
}

# ---------------------------------------------------------------------------- Veyon
# Members may read the Veyon private key. A plain group on purpose: UAC removes Administrators and
# Domain Admins from the token of a program started without "Run as administrator" (Veyon Master),
# but keeps this one. LAB\student, who signs in on the server when it is a student seat, is not in it.
$TeacherGroup = 'Lab Teachers'

function Set-LabTeacherGroup {
    param([Parameter(Mandatory)][string]$UsersOu)
    Import-Module ActiveDirectory
    if (@(Get-ADGroup -Filter ('Name -eq "{0}"' -f $TeacherGroup)).Count -eq 0) {
        New-ADGroup -Name $TeacherGroup -GroupScope Global -Path $UsersOu
        Write-Host ('Group {0} created.' -f $TeacherGroup)
    }
    Add-ADGroupMember -Identity $TeacherGroup -Members ([string]$Lab.AdminUser)
}

function Get-VeyonCli {
    $cli = Join-Path $env:ProgramFiles 'Veyon\veyon-cli.exe'
    if (-not (Test-Path -LiteralPath $cli)) { throw 'Veyon is not installed on this server. Run the Veyon installer first (full install, with Master).' }
    return $cli
}

function Invoke-VeyonCli {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $ErrorActionPreference = 'Continue'   # read veyon-cli messages on stderr as text; the exit code decides
    $output = & (Get-VeyonCli) @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('veyon-cli {0} failed (exit code {1}): {2}' -f ($Arguments -join ' '), $code, $output.Trim()) }
    return $output
}

function Invoke-Veyon {
    $folder = Join-Path ([string]$Lab.SoftwareRoot) 'Veyon'
    $keys = Invoke-VeyonCli -Arguments @('authkeys', 'list')
    if ($keys -notmatch 'teacher/private') {
        $null = Invoke-VeyonCli -Arguments @('authkeys', 'create', 'teacher')
        Write-Host 'Veyon key pair "teacher" created.'
    }
    # Veyon lets only Administrators read a new private key, so Veyon Master (not elevated) found
    # no key. Hand it to the teacher group; Set-LabTeacherGroup here too for servers set up before it.
    Import-Module ActiveDirectory
    Set-LabTeacherGroup -UsersOu ('OU=Lab-Users,OU=Lab,{0}' -f (Get-ADDomain).DistinguishedName)
    $access = '{0}\{1}' -f [string]$Lab.NetBios, $TeacherGroup
    $null = Invoke-VeyonCli -Arguments @('authkeys', 'setaccessgroup', 'teacher/private', $access)
    Write-Host ('Members of {0} can use Veyon Master without "Run as administrator".' -f $access)
    Write-Host ('If {0} was just added to the group, sign out and in again before opening Veyon Master.' -f [string]$Lab.AdminUser)
    $pem = Join-Path $folder 'teacher_public_key.pem'
    if (Test-Path -LiteralPath $pem) { Remove-Item -LiteralPath $pem -Force }
    $null = Invoke-VeyonCli -Arguments @('authkeys', 'export', 'teacher/public', $pem)
    $null = Invoke-VeyonCli -Arguments @('config', 'export', (Join-Path $folder 'veyon-config.json'))
    Write-Host ('Public key and configuration exported to {0}. Lab PCs install Veyon with them at their next start.' -f $folder)
}

function Invoke-VeyonComputers {
    # Every PC has a fixed address (Get-LabPcIp). Its MAC address
    # (needed to switch it on from Veyon) is read from the server's neighbour table after a
    # ping, so only PCs that are switched on get one.
    $known = Invoke-VeyonCli -Arguments @('networkobjects', 'list')
    $pcs = @()
    $number = 0
    foreach ($name in Get-LabPcNames -Lab $Lab) {
        $number++
        if ($known -match ('\b{0}\b' -f [regex]::Escape($name))) { continue }
        $pcs += [pscustomobject]@{ Name = $name; Ip = (Get-LabPcIp -Lab $Lab -Number $number) }
    }
    if ($pcs.Count -eq 0) { Write-Host 'All PCs are already in Veyon.'; return }
    # Ping all PCs at the same time (1 second timeout) so the server learns their MAC addresses.
    $pings = foreach ($pc in $pcs) { (New-Object System.Net.NetworkInformation.Ping).SendPingAsync($pc.Ip, 1000) }
    foreach ($ping in $pings) {
        try { $null = $ping.GetAwaiter().GetResult() }
        catch { Write-Verbose ('Ping failed: {0}' -f $_.Exception.Message) }   # switched off: no MAC, reported below
    }
    $neighbours = @(Get-NetNeighbor -AddressFamily IPv4 | Where-Object { $_.State -ne 'Unreachable' -and $_.LinkLayerAddress })
    $withoutMac = @()
    $lines = foreach ($pc in $pcs) {
        $entry = @($neighbours | Where-Object IPAddress -eq $pc.Ip) | Select-Object -First 1
        $mac = ''
        if ($null -ne $entry) { $mac = ([string]$entry.LinkLayerAddress) -replace '-', ':' }
        if (-not $mac) { $withoutMac += $pc.Name }
        '{0};{1};{2}' -f $pc.Name, $pc.Ip, $mac
    }
    $csv = Join-Path $env:TEMP 'veyon-computers.csv'
    $lines | Set-Content -LiteralPath $csv -Encoding ASCII
    $null = Invoke-VeyonCli -Arguments @('networkobjects', 'import', $csv, 'location', 'Computer Lab', 'format', '%name%;%host%;%mac%')
    Write-Host ('{0} PC(s) added to Veyon (location "Computer Lab"). Check Veyon Configurator > Locations & computers.' -f $pcs.Count)
    if ($withoutMac.Count -gt 0) {
        Write-Warning ('Switched off, so added without a MAC address (Veyon cannot switch them on): {0}. Switch them on and run this again after removing them in Veyon Configurator.' -f ($withoutMac -join ', '))
    }
}

# ----------------------------------------------------------------------------- Office
function Write-LabOfficeConfig {
    # Writes the teacher's own Office Deployment Tool configuration as the one the PCs install
    # from, after the same checks as the app (office::check): XML without a DTD, a <Configuration>
    # root, an <Add> with a <Product ID="...">. SourcePath is set to the share on every <Add>, so
    # /download fills the share and the PCs install from it; the rest of the file is kept as is.
    param(
        [Parameter(Mandatory)][string]$Source,
        [Parameter(Mandatory)][string]$Target,
        [Parameter(Mandatory)][string]$Share
    )
    $settings = New-Object System.Xml.XmlReaderSettings
    $settings.DtdProcessing = [System.Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $doc = New-Object System.Xml.XmlDocument
    $doc.XmlResolver = $null
    # Read as text first (UTF-8, or the encoding its BOM names, as the app saves it): a reader
    # on the file itself refuses a file whose XML declaration names another encoding.
    $text = [System.IO.File]::ReadAllText($Source)
    $reader = [System.Xml.XmlReader]::Create((New-Object System.IO.StringReader($text)), $settings)
    try {
        $doc.Load($reader)
    } catch {
        throw ('{0} is not valid XML: {1} Choose the file again in Lab Manager.' -f $Source, $_.Exception.Message)
    } finally {
        $reader.Close()
    }
    $root = $doc.DocumentElement
    if ($root.LocalName -ne 'Configuration' -or $root.NamespaceURI) {
        throw ('{0}: the main element must be <Configuration>, not <{1}>.' -f $Source, $root.Name)
    }
    $adds = @($root.SelectNodes('Add'))
    if ($adds.Count -eq 0) { throw ('{0} has no <Add> element, so it would install nothing.' -f $Source) }
    $products = @()
    foreach ($add in $adds) {
        foreach ($product in @($add.SelectNodes('Product'))) {
            $id = ([string]$product.GetAttribute('ID')).Trim()
            if (-not $id) { throw ('{0}: a <Product> element has no ID.' -f $Source) }
            $products += $id
        }
        $add.SetAttribute('SourcePath', $Share)
    }
    if ($products.Count -eq 0) { throw ('{0}: the <Add> element has no <Product ID="...">, so it would install nothing.' -f $Source) }
    $display = $root.SelectSingleNode('Display')
    if ($null -eq $display -or $display.GetAttribute('Level') -ne 'None' -or $display.GetAttribute('AcceptEULA') -ne 'TRUE') {
        Write-Warning 'The file does not set <Display Level="None" AcceptEULA="TRUE" />: Office setup may wait for someone to click on each PC.'
    }
    $doc.Save($Target)
    Write-Host ('configuration.xml written from your own file {0} (products: {1}; SourcePath {2}).' -f $Source, ($products -join ', '), $Share)
}

function Invoke-Office {
    $folder = Join-Path ([string]$Lab.SoftwareRoot) 'Office'
    $setup = Join-Path $folder 'setup.exe'
    if (-not (Test-Path -LiteralPath $setup)) { throw ('Put the Office Deployment Tool setup.exe in {0} first.' -f $folder) }
    $share = '\\{0}\Software\Office' -f $Lab.ServerName
    $config = Join-Path $folder 'configuration.xml'
    # The teacher's own configuration file, chosen in Lab Manager (Office card): same name as
    # office::FILE_NAME in the app. Without it, the built-in configuration below is written.
    $custom = Join-Path $LabConfigDir 'OfficeConfiguration.xml'
    if (Test-Path -LiteralPath $custom) {
        Write-LabOfficeConfig -Source $custom -Target $config -Share $share
    } else {
        $key = [Environment]::GetEnvironmentVariable('LAB_OFFICE_KEY')
        if ($key -and $key -notmatch '^[A-Z0-9]{5}(-[A-Z0-9]{5}){4}$') { throw 'The Office key must look like XXXXX-XXXXX-XXXXX-XXXXX-XXXXX.' }
        $pidKey = if ($key) { (' PIDKEY="{0}"' -f $key) } else { '' }
        $xml = @"
<Configuration>
  <Add OfficeClientEdition="64" Channel="PerpetualVL2024" SourcePath="$share" AllowCdnFallback="FALSE">
    <Product ID="ProPlus2024Volume"$pidKey>
      <Language ID="en-us" />
      <ExcludeApp ID="Outlook" />
      <ExcludeApp ID="Lync" />
      <ExcludeApp ID="OneDrive" />
      <ExcludeApp ID="Groove" />
    </Product>
  </Add>
  <Updates Enabled="TRUE" UpdatePath="$share" />
  <RemoveMSI />
  <Property Name="AUTOACTIVATE" Value="1" />
  <Property Name="FORCEAPPSHUTDOWN" Value="TRUE" />
  <Display Level="None" AcceptEULA="TRUE" />
</Configuration>
"@
        Set-Content -LiteralPath $config -Value $xml -Encoding UTF8
        Write-Host ('configuration.xml written ({0}).' -f $(if ($key) { 'MAK key' } else { 'KMS activation' }))
    }
    Write-Host 'Downloading Office to the share - this can take a long time...'
    $process = Start-Process -FilePath $setup -ArgumentList ('/download "{0}"' -f $config) -WorkingDirectory $folder -Wait -PassThru -WindowStyle Hidden
    if ($process.ExitCode -ne 0) { throw ('Office download failed (exit code {0}). Check the server has internet access.' -f $process.ExitCode) }
    Write-Host 'Office downloaded. Now switch it on in the Software tab (Enabled) and restart the PCs with the web filter off.'
}

# ---------------------------------------------------------------------- RapidTyping
function Invoke-Icacls {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $ErrorActionPreference = 'Continue'   # read stderr as text; the exit code decides
    $output = & icacls.exe @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('icacls failed on {0}: {1}' -f $Arguments[0], $output.Trim()) }
}

function Invoke-RapidTyping {
    # RapidTyping classroom install: one copy on the server, shared as \\<server>\RapidTyping.
    # Students start it from the share and their results are kept in that folder, so the teacher
    # sees every student's progress. The first account RapidTyping creates is its administrator.
    $netbios = [string]$Lab.NetBios
    $students = '{0}\{1}' -f $netbios, $Lab.StudentGroup
    $folder = Get-LabRapidTypingFolder -Lab $Lab
    $exe = Join-Path $folder 'RapidTyping.exe'
    if (-not (Test-Path -LiteralPath $folder)) { $null = New-Item -ItemType Directory -Path $folder; Write-Host ('Created {0}' -f $folder) }
    $installed = Test-Path -LiteralPath $exe

    # Own permissions instead of the drive's: the root of a data drive lets every user add files,
    # and nobody but an administrator may put a program into this folder.
    Invoke-Icacls -Arguments @($folder, '/inheritance:r', '/grant:r', '*S-1-5-32-544:(OI)(CI)F', '*S-1-5-18:(OI)(CI)F',
        ('{0}\Domain Admins:(OI)(CI)F' -f $netbios), ('{0}\Domain Computers:(OI)(CI)RX' -f $netbios))
    Invoke-Icacls -Arguments @($folder, '/remove:g', $students)
    if ($installed) {
        # Students may open the folder, change the files in it and work in its subfolders, but may
        # not add a file next to RapidTyping.exe (a program file put there would be loaded by it).
        Invoke-Icacls -Arguments @($folder, '/grant', ('{0}:RX' -f $students))
        Invoke-Icacls -Arguments @($folder, '/grant', ('{0}:(OI)(IO)M' -f $students))
        Invoke-Icacls -Arguments @($folder, '/grant', ('{0}:(CI)(IO)M' -f $students))
        $programFiles = @(Get-ChildItem -LiteralPath $folder -Recurse -File |
                Where-Object { @('.exe', '.dll') -contains $_.Extension.ToLowerInvariant() })
        foreach ($file in $programFiles) {
            Invoke-Icacls -Arguments @($file.FullName, '/deny', ('{0}:(WD,AD,WEA,WA,DE)' -f $students))
        }
        Write-Host ('Students may use the folder; {0} program file(s) are protected against changes.' -f $programFiles.Count)
    }

    $share = @(Get-SmbShare | Where-Object Name -eq 'RapidTyping') | Select-Object -First 1
    if (-not $share) {
        $null = New-SmbShare -Name 'RapidTyping' -Path $folder -FullAccess "$netbios\Domain Admins" `
            -ChangeAccess $students -ReadAccess "$netbios\Domain Computers"
        Write-Host ('Share RapidTyping created ({0}).' -f $folder)
    }
    elseif ($share.Path.TrimEnd('\') -ne $folder.TrimEnd('\')) {
        throw ('A share named RapidTyping already exists for {0}. Remove it or point it to {1}, then run this step again.' -f $share.Path, $folder)
    }

    if (-not $installed) {
        Write-Host ('Next: install RapidTyping on this server into {0} and tick "Multi-user installation".' -f $folder)
        Write-Host 'Open RapidTyping once, signed in as the admin account: the first account it creates is the'
        Write-Host 'teacher''s administrator account - give it a password. Then run this step again.'
        return
    }
    if (Test-LabServerSeat -Lab $Lab) {
        $link = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'RapidTyping.lnk'
        if (-not (Test-Path -LiteralPath $link)) {
            $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
            $shortcut.TargetPath = $exe
            $shortcut.WorkingDirectory = $folder
            $shortcut.Save()
            Write-Host 'RapidTyping shortcut put on the server desktop (student seat).'
        }
    }
    Write-Host 'Next: on the Programs page, apply the rules again (audit or enforce) so students may start RapidTyping.'
    Write-Host 'The PCs get a RapidTyping shortcut on the desktop at their next restart.'
    Write-Host 'After updating RapidTyping, run this step again so the new program files are protected too.'
}

# ----------------------------------------------------------------------- LabComputers
function Invoke-LabComputers {
    Import-Module ActiveDirectory
    $dn = (Get-ADDomain).DistinguishedName
    $target = 'OU=Lab-Computers,OU=Lab,{0}' -f $dn
    if (@(Get-ADOrganizationalUnit -Filter 'Name -eq "Lab-Computers"' -SearchBase ('OU=Lab,{0}' -f $dn) -SearchScope OneLevel).Count -eq 0) {
        throw 'The Lab-Computers OU does not exist yet. Run setup step 4 (Accounts) first.'
    }
    $names = Get-LabPcNames -Lab $Lab
    $outside = @(Get-ADComputer -Filter ('Name -like "{0}*"' -f $Lab.PcPrefix) | Where-Object {
            $names -contains $_.Name -and -not $_.DistinguishedName.EndsWith(',' + $target, [StringComparison]::OrdinalIgnoreCase)
        })
    if ($outside.Count -eq 0) { Write-Host 'Every lab PC in the domain is already in Lab-Computers.'; return }
    foreach ($pc in $outside) {
        Move-ADObject -Identity $pc.DistinguishedName -TargetPath $target
        Write-Host ('{0} moved to Lab-Computers.' -f $pc.Name)
    }
    Write-Host 'Restart these PCs (twice) so they pick up the lab policies.'
}

# ------------------------------------------------------------------------------ Laps
function Invoke-Laps {
    Import-Module GroupPolicy, ActiveDirectory, LAPS
    $dn = (Get-ADDomain).DistinguishedName
    $labOu = 'OU=Lab-Computers,OU=Lab,{0}' -f $dn
    if (@(Get-ADOrganizationalUnit -Filter 'Name -eq "Lab-Computers"' -SearchBase ('OU=Lab,{0}' -f $dn) -SearchScope OneLevel).Count -eq 0) {
        throw 'The Lab-Computers OU does not exist yet. Run setup step 4 (Accounts) first.'
    }
    # Adds the LAPS attributes to the AD schema. Running it again when they exist changes nothing.
    Update-LapsADSchema -Confirm:$false
    Write-Host 'Active Directory schema: LAPS attributes present.'
    # Lets each lab PC write its own password to its computer object.
    $null = Set-LapsADComputerSelfPermission -Identity $labOu
    Write-Host 'Lab PCs may store their Administrator password in Active Directory.'

    $c = Get-LabGpo -Name 'Lab - Computer Settings' -LinkTargets @($labOu)
    $laps = 'HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\LAPS'
    Set-LabPolicy $c $laps 'BackupDirectory' DWord 2                    # Active Directory
    Set-LabPolicy $c $laps 'ADPasswordEncryptionEnabled' DWord 1        # readable by Domain Admins only
    Set-LabPolicy $c $laps 'PasswordAgeDays' DWord 30
    Set-LabPolicy $c $laps 'PasswordLength' DWord 14
    Set-LabPolicy $c $laps 'PasswordComplexity' DWord 4                 # upper, lower, digits, symbols
    Set-LabPolicy $c $laps 'PostAuthenticationResetDelay' DWord 24      # hours after the password was used ...
    Set-LabPolicy $c $laps 'PostAuthenticationActions' DWord 3          # ... new password and sign that session out
    # Windows 11 24H2 and later: LAPS also switches the built-in Administrator on, so the password
    # can actually be used. Older Windows versions ignore this and keep the account as it is.
    Set-LabPolicy $c $laps 'AutomaticAccountManagementEnabled' DWord 1
    Set-LabPolicy $c $laps 'AutomaticAccountManagementTarget' DWord 0   # the built-in Administrator
    Set-LabPolicy $c $laps 'AutomaticAccountManagementEnableAccount' DWord 1
    Set-LabPolicy $c $laps 'AutomaticAccountManagementRandomizeName' DWord 0
    Write-Host 'Lab - Computer Settings: LAPS policy set (new password every 30 days, and 24 hours after use).'
    Write-Host 'PCs store their first password at the next policy refresh (restart them). Read it on the PCs page.'
    Write-Host 'Other local administrator accounts made when Windows was installed keep their old password: remove them or give each PC its own.'
}

switch ($Step) {
    'ListAdapters' { Invoke-ListAdapters }
    'ServerBasics' { Invoke-ServerBasics }
    'Domain' { Invoke-Domain }
    'Network' { Invoke-Network }
    'Accounts' { Invoke-Accounts }
    'Shares' { Invoke-Shares }
    'GroupPolicy' { Invoke-GroupPolicy }
    'EdgeAllowList' {
        Import-Module GroupPolicy
        $gpo = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - Student Restrictions') | Select-Object -First 1
        if (-not $gpo) { throw 'Run the Group Policy setup step first.' }
        Clear-LabPolicyKey -Gpo $gpo -Key 'HKCU\Software\Policies\Microsoft\Edge\URLBlocklist'
        Set-LabPolicy $gpo 'HKCU\Software\Policies\Microsoft\Edge\URLBlocklist' '1' String '*'
        Set-EdgeAllowList -Gpo $gpo
    }
    'EdgeOpen' {
        Import-Module GroupPolicy
        $gpo = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - Student Restrictions') | Select-Object -First 1
        if (-not $gpo) { throw 'Run the Group Policy setup step first.' }
        Clear-LabPolicyKey -Gpo $gpo -Key 'HKCU\Software\Policies\Microsoft\Edge\URLBlocklist'
        Clear-LabPolicyKey -Gpo $gpo -Key 'HKCU\Software\Policies\Microsoft\Edge\URLAllowlist'
        Write-Host 'Edge: site restrictions removed (the DNS web filter decides what is reachable).'
    }
    'EdgeExam' {
        Import-Module GroupPolicy
        $gpo = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - Student Restrictions') | Select-Object -First 1
        if (-not $gpo) { throw 'Run the Group Policy setup step first.' }
        Clear-LabPolicyKey -Gpo $gpo -Key 'HKCU\Software\Policies\Microsoft\Edge\URLAllowlist'
        Clear-LabPolicyKey -Gpo $gpo -Key 'HKCU\Software\Policies\Microsoft\Edge\URLBlocklist'
        Set-LabPolicy $gpo 'HKCU\Software\Policies\Microsoft\Edge\URLBlocklist' '1' String '*'
        Write-Host 'Edge: every site blocked (exam mode).'
    }
    'Veyon' { Invoke-Veyon }
    'VeyonComputers' { Invoke-VeyonComputers }
    'Office' { Invoke-Office }
    'RapidTyping' { Invoke-RapidTyping }
    'LabComputers' { Invoke-LabComputers }
    'Laps' { Invoke-Laps }
}
