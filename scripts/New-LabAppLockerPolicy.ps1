<#
.SYNOPSIS
    Builds the AppLocker rules for the lab and writes them into the "Lab - AppLocker" GPO.

.DESCRIPTION
    Students (group Lab Students) may run ONLY:
      - the programs in the folders listed in $AllowedProgramFolders (Edge, Office,
        LibreOffice, NetBeans, Java, MySQL Workbench, Veyon), and
      - the parts of Windows itself that Windows needs to work (Explorer, Start menu ...),
        minus the Windows tools listed in $BlockedWindowsTools, and
      - RapidTyping from \\<server>\RapidTyping, once it is installed there
        (Invoke-LabSetup.ps1 -Step RapidTyping).
    Everything else is blocked for students: other programs in Program Files, Windows
    accessories (Notepad, Paint, Calculator ...), command prompt and PowerShell, programs on
    the Desktop, in Documents, in Downloads or on a pen drive, and Microsoft Store apps.
    Administrators (you) are never restricted.

    The lists come from Config\allowed-programs.json. Run the script again after changing
    them; it replaces the rules in the GPO each time.

.EXAMPLE
    .\New-LabAppLockerPolicy.ps1 -Mode Audit       # only log what would be blocked (test first!)
.EXAMPLE
    .\New-LabAppLockerPolicy.ps1 -Mode Enforce     # really block
.EXAMPLE
    # exam mode (Exam page): only these folders instead of the allowed-programs list
    .\New-LabAppLockerPolicy.ps1 -Mode Enforce -ExamFolders '%PROGRAMFILES%\Lab Client\*','%PROGRAMFILES%\LibreOffice\*'
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Audit', 'Enforce')][string]$Mode,
    [string]$GpoName = 'Lab - AppLocker',
    [string]$StudentGroup,
    [switch]$AllowStoreApps,
    # Exam mode: these program folders replace the allowed-programs list, RapidTyping is left out.
    [string[]]$ExamFolders,
    [string]$OutFile = (Join-Path $PSScriptRoot 'lab-applocker.xml')
)
$ErrorActionPreference = 'Stop'
Import-Module ActiveDirectory, GroupPolicy, AppLocker

# The allowed folders, blocked Windows tools and the Store-app switch come from
# Config\allowed-programs.json (edit them with Lab Manager, Programs tab).
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig
$Programs = Get-LabConfig -Name 'allowed-programs.json'
$AllowedProgramFolders = @($Programs.AllowedProgramFolders | Where-Object { $_ })
$BlockedWindowsTools = @($Programs.BlockedWindowsTools | Where-Object { $_ })
if ($AllowedProgramFolders.Count -eq 0) { throw 'allowed-programs.json lists no allowed program folders.' }
# Lab Client always runs for students (it is not in the editable list, so it cannot be removed by mistake).
$labClientFolder = '%PROGRAMFILES%\Lab Client\*'
if (-not ($AllowedProgramFolders -contains $labClientFolder)) { $AllowedProgramFolders += $labClientFolder }
if ($ExamFolders) {
    $AllowedProgramFolders = @($ExamFolders | Where-Object { $_ })
    if (-not ($AllowedProgramFolders -contains $labClientFolder)) { $AllowedProgramFolders += $labClientFolder }
    Write-Host ('Exam mode: students may start only the programs in {0}.' -f ($AllowedProgramFolders -join ', '))
}
if (-not $PSBoundParameters.ContainsKey('StudentGroup')) { $StudentGroup = [string]$Lab.StudentGroup }
if (-not $Programs.BlockStoreApps) { $AllowStoreApps = [switch]$true }

# Publisher of Microsoft Store apps (Calculator, Photos, Paint, Notepad, Terminal ...).
# Windows' own shell parts are signed "CN=Microsoft Windows" and are not affected.
$StorePublisher = 'CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US'

# ============================ nothing to edit below ===============================

$everyone = 'S-1-1-0'
$admins = 'S-1-5-32-544'
$students = (Get-ADGroup -Identity $StudentGroup).SID.Value
$enforcement = if ($Mode -eq 'Enforce') { 'Enabled' } else { 'AuditOnly' }

function ConvertTo-XmlText([string]$Text) { [System.Security.SecurityElement]::Escape($Text) }

function New-PathRule {
    param([string]$Name, [string]$Sid, [string]$Action, [string]$Path, [string[]]$Exceptions)
    $rule = '<FilePathRule Id="{0}" Name="{1}" Description="" UserOrGroupSid="{2}" Action="{3}"><Conditions><FilePathCondition Path="{4}" /></Conditions>' -f `
        [guid]::NewGuid(), (ConvertTo-XmlText $Name), $Sid, $Action, (ConvertTo-XmlText $Path)
    if ($Exceptions) {
        $rule += '<Exceptions>' + (($Exceptions | ForEach-Object { '<FilePathCondition Path="{0}" />' -f (ConvertTo-XmlText $_) }) -join '') + '</Exceptions>'
    }
    return $rule + '</FilePathRule>'
}

function New-PublisherRule {
    param([string]$Name, [string]$Sid, [string]$Action, [string]$Publisher)
    return ('<FilePublisherRule Id="{0}" Name="{1}" Description="" UserOrGroupSid="{2}" Action="{3}"><Conditions>' +
        '<FilePublisherCondition PublisherName="{4}" ProductName="*" BinaryName="*"><BinaryVersionRange LowSection="0.0.0.0" HighSection="*" /></FilePublisherCondition>' +
        '</Conditions></FilePublisherRule>') -f [guid]::NewGuid(), (ConvertTo-XmlText $Name), $Sid, $Action, (ConvertTo-XmlText $Publisher)
}

$exeRules = @(
    New-PathRule -Name '(Default) Administrators: all programs' -Sid $admins -Action Allow -Path '*'
    New-PathRule -Name '(Default) Everyone: Windows folder' -Sid $everyone -Action Allow -Path '%WINDIR%\*'
    New-PathRule -Name '(Default) Everyone: Program Files' -Sid $everyone -Action Allow -Path '%PROGRAMFILES%\*'
    New-PathRule -Name 'Lab Students: only the lab programs in Program Files' -Sid $students -Action Deny `
        -Path '%PROGRAMFILES%\*' -Exceptions $AllowedProgramFolders
)
foreach ($tool in $BlockedWindowsTools) {
    $exeRules += New-PathRule -Name ('Lab Students: block {0}' -f $tool) -Sid $students -Action Deny -Path $tool
}

# RapidTyping classroom install on the server: students may start RapidTyping.exe from the share
# (by the server's short and full name). Only once it is installed: Invoke-LabSetup.ps1
# -Step RapidTyping lets students write there only after that, and never to the program files.
$rapidTyping = Join-Path (Get-LabRapidTypingFolder -Lab $Lab) 'RapidTyping.exe'
if ((-not $ExamFolders) -and (Test-Path -LiteralPath $rapidTyping)) {
    $serverNames = @([string]$Lab.ServerName, ('{0}.{1}' -f $Lab.ServerName, (Get-ADDomain).DNSRoot))
    foreach ($server in $serverNames) {
        $exeRules += New-PathRule -Name ('Lab Students: RapidTyping on \\{0}' -f $server) -Sid $students -Action Allow `
            -Path ('\\{0}\RapidTyping\RapidTyping.exe' -f $server)
    }
    Write-Host ('RapidTyping found in {0}: students may start it from the share.' -f (Split-Path -Parent $rapidTyping))
}

$scriptRules = @(
    New-PathRule -Name '(Default) Administrators: all scripts' -Sid $admins -Action Allow -Path '*'
    New-PathRule -Name '(Default) Everyone: Windows folder' -Sid $everyone -Action Allow -Path '%WINDIR%\*'
    New-PathRule -Name '(Default) Everyone: Program Files' -Sid $everyone -Action Allow -Path '%PROGRAMFILES%\*'
)

$msiRules = @(
    New-PublisherRule -Name '(Default) Everyone: signed Windows Installer files' -Sid $everyone -Action Allow -Publisher '*'
    New-PathRule -Name '(Default) Everyone: Windows Installer folder' -Sid $everyone -Action Allow -Path '%WINDIR%\Installer\*'
    New-PathRule -Name '(Default) Administrators: all Windows Installer files' -Sid $admins -Action Allow -Path '*.*'
)

$appxRules = @(
    New-PublisherRule -Name '(Default) Everyone: signed packaged apps' -Sid $everyone -Action Allow -Publisher '*'
)
if (-not $AllowStoreApps) {
    $appxRules += New-PublisherRule -Name 'Lab Students: block Microsoft Store apps' -Sid $students -Action Deny -Publisher $StorePublisher
}

$policy = @"
<AppLockerPolicy Version="1">
  <RuleCollection Type="Exe" EnforcementMode="$enforcement">$($exeRules -join '')</RuleCollection>
  <RuleCollection Type="Script" EnforcementMode="$enforcement">$($scriptRules -join '')</RuleCollection>
  <RuleCollection Type="Msi" EnforcementMode="$enforcement">$($msiRules -join '')</RuleCollection>
  <RuleCollection Type="Appx" EnforcementMode="$enforcement">$($appxRules -join '')</RuleCollection>
</AppLockerPolicy>
"@

$null = [xml]$policy    # stops here if the XML is malformed
Set-Content -LiteralPath $OutFile -Value $policy -Encoding UTF8

# Get-GPO -Name reports an error when the GPO is missing: filter instead and explain the fix.
$gpo = @(Get-GPO -All | Where-Object DisplayName -eq $GpoName) | Select-Object -First 1
if (-not $gpo) { throw ('Group Policy "{0}" not found. Run setup step 8 (Group Policy) first.' -f $GpoName) }
$domainDn = (Get-ADDomain).DistinguishedName
$dc = (Get-ADDomainController).HostName
$ldap = 'LDAP://{0}/CN={{{1}}},CN=Policies,CN=System,{2}' -f $dc, $gpo.Id, $domainDn
Set-AppLockerPolicy -XmlPolicy $OutFile -Ldap $ldap

Write-Host ('AppLocker rules written to GPO "{0}" in {1} mode ({2} program rules).' -f $GpoName, $Mode, $exeRules.Count)
Write-Host 'PCs pick them up at their next restart (or run gpupdate /force on a PC).'
if ($Mode -eq 'Audit') {
    Write-Host 'Audit mode: nothing is blocked yet. Check Event Viewer > Applications and Services Logs > Microsoft > Windows > AppLocker on a test PC.'
}
