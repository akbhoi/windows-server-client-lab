<#
.SYNOPSIS
    Checks which first-time setup steps are already done on this server. Changes nothing.

.DESCRIPTION
    Lab Manager ticks a setup step when it ran the step itself. A step that was run by hand
    (in PowerShell or a Windows console) is found by this check instead. For each step it
    prints what it found, then one line starting with LABCHECK: with the same result as JSON
    (Lab Manager reads that line):
      Steps        - Step (1 to 11), Done (true/false), Detail (what was found)
      OutsideOu    - lab PCs in the domain that are not in the Lab-Computers OU; the lab
                     policies (automatic sign-in, startup script) do not apply to them
    Step 6 (MySQL databases) cannot be checked without the root password: only whether MySQL
    is installed is reported, and the step is never reported as done.

.EXAMPLE
    .\Get-LabSetupState.ps1
#>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$results = New-Object System.Collections.Generic.List[object]
$outsideOu = @()

function Add-StepResult {
    param([Parameter(Mandatory)][int]$Step, [Parameter(Mandatory)][bool]$Done, [Parameter(Mandatory)][string]$Detail)
    $results.Add([pscustomobject]@{ Step = $Step; Done = $Done; Detail = $Detail })
    $mark = 'not done'
    if ($Done) { $mark = 'done' }
    Write-Host ('Step {0}: {1} - {2}' -f $Step, $mark, $Detail)
}

function Test-Step {
    # Runs one check; an error in it means "not done" and is shown as the detail.
    param([Parameter(Mandatory)][int]$Step, [Parameter(Mandatory)][scriptblock]$Check)
    try {
        # Each check returns (done, detail) last; anything a command printed before is ignored.
        $answer = @(& $Check)
        if ($answer.Count -lt 2) { throw 'the check returned no result' }
        Add-StepResult -Step $Step -Done ([bool]$answer[-2]) -Detail ([string]$answer[-1])
    }
    catch {
        Add-StepResult -Step $Step -Done $false -Detail ('could not check: {0}' -f $_.Exception.Message)
    }
}

function Test-Feature {
    # True when the PowerShell module of a Windows feature is there (AD, DNS, Group Policy).
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Module)
    return (@(Get-Module -ListAvailable -Name $Module).Count -gt 0)
}

$isDc = (Get-CimInstance -ClassName Win32_ComputerSystem).DomainRole -ge 4
$domainDn = ''
if ($isDc -and (Test-Feature 'ActiveDirectory')) {
    Import-Module ActiveDirectory
    $domainDn = (Get-ADDomain).DistinguishedName
}
$labComputers = ''
if ($domainDn) { $labComputers = 'OU=Lab-Computers,OU=Lab,{0}' -f $domainDn }

Test-Step 1 {
    $ip = [string]$Lab.ServerIp
    $hasIp = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $ip).Count -gt 0
    $named = $env:COMPUTERNAME -eq [string]$Lab.ServerName
    $detail = 'name {0}, address {1}' -f $env:COMPUTERNAME, $(if ($hasIp) { $ip } else { 'not ' + $ip })
    return @(($hasIp -and $named), $detail)
}

Test-Step 2 {
    if (-not $isDc) { return @($false, 'this server is not a domain controller yet') }
    $domain = [string](Get-CimInstance -ClassName Win32_ComputerSystem).Domain
    return @(($domain -eq [string]$Lab.Domain), ('domain controller of {0}' -f $domain))
}

Test-Step 3 {
    if (-not (Test-Feature 'DnsServer')) { return @($false, 'the DNS server is not installed') }
    Import-Module DnsServer
    $have = @((Get-DnsServerForwarder).IPAddress | ForEach-Object { [string]$_ })
    $want = @($Lab.DnsForwarders | ForEach-Object { [string]$_ })
    if (@(Get-Service | Where-Object Name -eq 'AdGuardHome').Count -gt 0) { $want = @([string]$Lab.AdGuardIp) }
    $missing = @($want | Where-Object { $have -notcontains $_ })
    return @(($missing.Count -eq 0), ('DNS forwarders: {0}' -f $(if ($have.Count) { $have -join ', ' } else { 'none' })))
}

Test-Step 4 {
    if (-not $domainDn) { return @($false, 'no domain yet') }
    $found = @()
    $missing = @()
    if (@(Get-ADOrganizationalUnit -Filter 'Name -eq "Lab-Computers"').Count -gt 0) { $found += 'Lab-Computers' } else { $missing += 'OU Lab-Computers' }
    if (@(Get-ADGroup -Filter ('Name -eq "{0}"' -f $Lab.StudentGroup)).Count -gt 0) { $found += [string]$Lab.StudentGroup } else { $missing += ('group ' + $Lab.StudentGroup) }
    foreach ($user in [string]$Lab.AdminUser, [string]$Lab.StudentUser) {
        if (@(Get-ADUser -Filter ('SamAccountName -eq "{0}"' -f $user)).Count -gt 0) { $found += $user } else { $missing += ('account ' + $user) }
    }
    if ($missing.Count -gt 0) { return @($false, ('missing: {0}' -f ($missing -join ', '))) }
    return @($true, ('found {0}' -f ($found -join ', ')))
}

Test-Step 5 {
    $shares = @(Get-SmbShare | ForEach-Object { $_.Name })
    $missing = @('Software', 'StudentWork', 'Logs$' | Where-Object { $shares -notcontains $_ })
    if ($missing.Count -gt 0) { return @($false, ('missing share(s): {0}' -f ($missing -join ', '))) }
    return @($true, 'shares Software, StudentWork and Logs$ exist')
}

Test-Step 6 {
    $service = @(Get-Service | Where-Object { $_.Name -like 'MySQL*' }) | Select-Object -First 1
    if (-not $service) { return @($false, 'MySQL Server is not installed') }
    return @($false, ('MySQL is installed ({0}, {1}); the student databases cannot be checked without the root password' -f $service.Name, $service.Status))
}

Test-Step 7 {
    $folder = Join-Path ([string]$Lab.SoftwareRoot) 'Veyon'
    $files = @('teacher_public_key.pem', 'veyon-config.json' | Where-Object { Test-Path -LiteralPath (Join-Path $folder $_) })
    return @(($files.Count -eq 2), ('{0} of 2 Veyon files in {1}' -f $files.Count, $folder))
}

Test-Step 8 {
    if (-not $labComputers -or -not (Test-Feature 'GroupPolicy')) { return @($false, 'no domain yet') }
    Import-Module GroupPolicy
    $linked = @((Get-GPInheritance -Target $labComputers).GpoLinks | ForEach-Object { $_.DisplayName })
    $wanted = @('Lab - Computer Settings', 'Lab - Student Restrictions', 'Lab - AppLocker', 'Lab - Startup')
    $missing = @($wanted | Where-Object { $linked -notcontains $_ })
    if ($missing.Count -gt 0) { return @($false, ('not linked to Lab-Computers: {0}' -f ($missing -join ', '))) }
    $startup = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - Startup') | Select-Object -First 1
    $ini = '\\{0}\SYSVOL\{0}\Policies\{{{1}}}\Machine\Scripts\scripts.ini' -f (Get-ADDomain).DNSRoot, $startup.Id
    if (-not (Test-Path -LiteralPath $ini)) { return @($false, 'the lab policies exist, but Lab - Startup has no startup script') }
    return @($true, 'the four lab policies exist and are linked to Lab-Computers')
}

Test-Step 9 {
    if (-not $labComputers) { return @($false, 'no domain yet') }
    $names = Get-LabPcNames -Lab $Lab
    $computers = @(Get-ADComputer -Filter ('Name -like "{0}*"' -f $Lab.PcPrefix) | Where-Object { $names -contains $_.Name })
    $inside = @($computers | Where-Object { $_.DistinguishedName.EndsWith(',' + $labComputers, [StringComparison]::OrdinalIgnoreCase) } |
            ForEach-Object { [string]$_.Name })
    $script:outsideOu = @($computers | ForEach-Object { [string]$_.Name } | Where-Object { $inside -notcontains $_ } | Sort-Object)
    $detail = '{0} of {1} PCs joined' -f $computers.Count, $names.Count
    if ($script:outsideOu.Count -gt 0) {
        $detail += ('; NOT in Lab-Computers (no lab policies, no automatic sign-in): {0}' -f ($script:outsideOu -join ', '))
    }
    return @(($inside.Count -eq $names.Count), $detail)
}

Test-Step 10 {
    $cli = Join-Path $env:ProgramFiles 'Veyon\veyon-cli.exe'
    if (-not (Test-Path -LiteralPath $cli)) { return @($false, 'Veyon is not installed') }
    $ErrorActionPreference = 'Continue'   # read veyon-cli messages on stderr as text; the exit code decides
    $output = & $cli networkobjects list 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { return @($false, ('veyon-cli failed (exit code {0})' -f $code)) }
    $names = Get-LabPcNames -Lab $Lab
    $missing = @($names | Where-Object { $output -notmatch ('\b{0}\b' -f [regex]::Escape($_)) })
    return @(($missing.Count -eq 0), ('{0} of {1} PCs in Veyon' -f ($names.Count - $missing.Count), $names.Count))
}

Test-Step 11 {
    if (-not $domainDn -or -not (Test-Feature 'DnsServer') -or -not (Test-Feature 'GroupPolicy')) { return @($false, 'no domain yet') }
    Import-Module DnsServer, GroupPolicy, AppLocker
    $filter = @(Get-DnsServerQueryResolutionPolicy -ErrorAction SilentlyContinue | Where-Object Name -eq 'Lab web filter').Count -gt 0
    $gpo = @(Get-GPO -All | Where-Object DisplayName -eq 'Lab - AppLocker') | Select-Object -First 1
    $enforced = $false
    if ($gpo) {
        $ldap = 'LDAP://{0}/CN={{{1}}},CN=Policies,CN=System,{2}' -f (Get-ADDomainController).HostName, $gpo.Id, $domainDn
        $policyXml = [string](Get-AppLockerPolicy -Domain -Ldap $ldap -Xml)
        if ($policyXml.Trim()) {
            $policy = [xml]$policyXml
            $exe = @($policy.AppLockerPolicy.RuleCollection | Where-Object { $_.Type -eq 'Exe' }) | Select-Object -First 1
            $enforced = ($null -ne $exe) -and ([string]$exe.EnforcementMode -eq 'Enabled')
        }
    }
    $detail = 'web filter {0}, allowed programs {1}' -f $(if ($filter) { 'on' } else { 'off' }), $(if ($enforced) { 'enforced' } else { 'not enforced (test mode or not set)' })
    return @(($filter -and $enforced), $detail)
}

$result = [pscustomobject]@{ Steps = $results.ToArray(); OutsideOu = [string[]]$outsideOu }
Write-Output ('LABCHECK:' + (ConvertTo-Json -InputObject $result -Compress -Depth 4))
