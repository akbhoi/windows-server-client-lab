<#
.SYNOPSIS
    Chooses which lab PCs start in Lab Client instead of the Windows desktop.

.DESCRIPTION
    Works through Active Directory and Group Policy, so nothing on the PC itself is changed by hand:
      - Config\client-start.json lists the PCs. The startup script reads it to prepare the home
        screen (programs, school name) and to repair a missing Lab Client.
      - The listed PCs are moved to the OU "Start in Lab Client" inside Lab-Computers. They keep
        every policy of Lab-Computers.
      - The policy "Lab - Start in Lab Client", linked to that OU, sets the Custom User Interface
        for the student group: Windows starts Lab Client in place of Explorer, so no desktop,
        taskbar or Start menu is loaded. Administrators keep the normal desktop.
    A PC follows at its next restart, in both directions.

    -Mode Update changes no PC: it writes the policy again (after the server name or the student
    files folder changed) and puts the PCs in the OU that belongs to the list.

.EXAMPLE
    .\Set-LabClientStart.ps1 -Mode On -ComputerName LAB-01
.EXAMPLE
    .\Set-LabClientStart.ps1 -Mode Off -ComputerName LAB-01
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('On', 'Off', 'Update')][string]$Mode,
    [string[]]$ComputerName = @()
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$GpoName = 'Lab - Start in Lab Client'
$OuName = 'Start in Lab Client'

$allPcs = Get-LabPcNames -Lab $Lab
if ($Mode -ne 'Update' -and $ComputerName.Count -eq 0) { throw 'Name at least one lab PC (-ComputerName).' }
foreach ($name in $ComputerName) {
    if ($allPcs -notcontains $name) { throw ('{0} is not a lab PC.' -f $name) }
}
$before = @(Get-LabClientStartPc)
$listed = switch ($Mode) {
    'On' { @($before) + @($ComputerName) }
    'Off' { @($before | Where-Object { $ComputerName -notcontains $_ }) }
    'Update' { @($before) }
}
# In seat order, without repeats and without PCs that no longer exist.
$wanted = @($allPcs | Where-Object { $listed -contains $_ })

Import-Module GroupPolicy, ActiveDirectory
$dn = (Get-ADDomain).DistinguishedName
$labOu = 'OU=Lab-Computers,OU=Lab,{0}' -f $dn
$startOu = 'OU={0},{1}' -f $OuName, $labOu

function Get-StartOu {
    return @(Get-ADOrganizationalUnit -Filter ('Name -eq "{0}"' -f $OuName) -SearchBase $labOu -SearchScope OneLevel)
}

# --- The policy and its OU ------------------------------------------------------------
if ($wanted.Count -gt 0) {
    if (@(Get-StartOu).Count -eq 0) {
        New-ADOrganizationalUnit -Name $OuName -Path $labOu -Description 'Lab PCs that show Lab Client instead of the Windows desktop.'
        Write-Host ('Organisational unit "{0}" created.' -f $OuName)
    }
    # Get-GPO -Name fails when the GPO is missing; filter instead.
    $gpo = @(Get-GPO -All | Where-Object DisplayName -eq $GpoName) | Select-Object -First 1
    if (-not $gpo) { $gpo = New-GPO -Name $GpoName; Write-Host ('GPO created: {0}' -f $GpoName) }

    # A trailing backslash before the closing quote would escape it: leave it off.
    $files = ([string]$Lab.StudentFiles).TrimEnd('\')
    $shell = '"C:\Program Files\Lab Client\lab-client.exe" --shell --server {0} --files "{1}"' -f $Lab.ServerName, $files
    $null = Set-GPRegistryValue -Guid $gpo.Id -Key 'HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System' `
        -ValueName 'Shell' -Type String -Value $shell
    # Students only. Authenticated Users keep Read and lose only Apply (see Invoke-LabSetup.ps1).
    # Done before the link below, so the policy never applies to an administrator.
    $null = Set-GPPermission -Guid $gpo.Id -TargetName ([string]$Lab.StudentGroup) -TargetType Group -PermissionLevel GpoApply
    $null = Set-GPPermission -Guid $gpo.Id -TargetName 'Domain Computers' -TargetType Group -PermissionLevel GpoRead
    $null = Set-GPPermission -Guid $gpo.Id -TargetName 'Authenticated Users' -TargetType Group -PermissionLevel GpoRead -Replace
    $linked = @((Get-GPInheritance -Target $startOu).GpoLinks | Where-Object DisplayName -eq $GpoName)
    if ($linked.Count -eq 0) { $null = New-GPLink -Guid $gpo.Id -Target $startOu -LinkEnabled Yes }
    Write-Host ('{0}: done (applies to the student group only).' -f $GpoName)
}

# --- The list, before the PCs move: the startup script then prepares the home screen -----
Save-LabClientStartPc -Names $wanted

# --- The PCs --------------------------------------------------------------------------
$accounts = @(Get-ADComputer -Filter ('Name -like "{0}*"' -f $Lab.PcPrefix) | Where-Object { $allPcs -contains $_.Name })
foreach ($account in $accounts) {
    $inStartOu = $account.DistinguishedName.EndsWith(',' + $startOu, [StringComparison]::OrdinalIgnoreCase)
    if ($wanted -contains $account.Name) {
        if (-not $inStartOu) { Move-ADObject -Identity $account.DistinguishedName -TargetPath $startOu }
        if ($ComputerName -contains $account.Name) { Write-Host ('{0} starts in Lab Client after its next restart.' -f $account.Name) }
    }
    else {
        if ($inStartOu) { Move-ADObject -Identity $account.DistinguishedName -TargetPath $labOu }
        if ($ComputerName -contains $account.Name) { Write-Host ('{0} starts with the Windows desktop after its next restart.' -f $account.Name) }
    }
}
foreach ($name in $wanted) {
    if (@($accounts | Where-Object Name -eq $name).Count -eq 0) {
        Write-Warning ('{0} has not joined the lab yet. Switch this on again after it has.' -f $name)
    }
}
if ($Mode -eq 'Update') { Write-Host ('{0} lab PC(s) start in Lab Client.' -f $wanted.Count) }
