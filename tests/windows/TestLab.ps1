<#
    Shared by the Windows tests: a lab in a temporary folder (Scripts and Config side by side, as on
    the server) and stand-ins for the Active Directory and Group Policy cmdlets, which only
    write down what they were asked to do. No domain is needed and none is changed.
#>
$TestFailures = New-Object System.Collections.Generic.List[string]

function Test-That {
    param([Parameter(Mandatory)][string]$What, [Parameter(Mandatory)][AllowNull()]$Condition, [string]$Detail = '')
    if ($Condition) { Write-Host ('ok      {0}' -f $What); return }
    $TestFailures.Add($What)
    Write-Host ('FAILED  {0} {1}' -f $What, $Detail)
}

function Complete-Test {
    if ($TestFailures.Count -gt 0) { throw ('{0} check(s) failed: {1}' -f $TestFailures.Count, ($TestFailures -join '; ')) }
    Write-Host 'All checks passed.'
}

function New-TestLab {
    # Returns the folder. $Settings overwrites entries of the default lab.json.
    param([hashtable]$Settings = @{})
    $repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
    $root = Join-Path ([IO.Path]::GetTempPath()) ('lab-test-' + [guid]::NewGuid().ToString('N'))
    foreach ($name in 'scripts', 'config') {
        Copy-Item -LiteralPath (Join-Path $repo $name) -Destination (Join-Path $root ((Get-Culture).TextInfo.ToTitleCase($name))) -Recurse
    }
    $file = Join-Path (Join-Path $root 'Config') 'lab.json'
    $lab = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($key in $Settings.Keys) { $lab | Add-Member -NotePropertyName $key -NotePropertyValue $Settings[$key] -Force }
    Set-Content -LiteralPath $file -Value (ConvertTo-Json -InputObject $lab -Depth 8) -Encoding UTF8

    $fakes = @{
        ActiveDirectory = @'
function Get-ADDomain { [pscustomobject]@{ DistinguishedName = 'DC=lab,DC=internal' } }
function Get-ADOrganizationalUnit { param($Filter, $SearchBase, $SearchScope) if ($global:FakeAd.Ou) { [pscustomobject]@{ Name = 'Start in Lab Client' } } }
function New-ADOrganizationalUnit { param($Name, $Path, $Description) $global:FakeAd.Ou = 'OU={0},{1}' -f $Name, $Path }
function Get-ADComputer { param($Filter) foreach ($n in @($global:FakeAd.Computers.Keys)) { [pscustomobject]@{ Name = $n; DistinguishedName = 'CN={0},{1}' -f $n, $global:FakeAd.Computers[$n] } } }
function Move-ADObject { param($Identity, $TargetPath) $global:FakeAd.Computers[($Identity -replace '^CN=([^,]+),.*$', '$1')] = $TargetPath }
'@
        GroupPolicy = @'
function Get-GPO { param([switch]$All) $global:FakeAd.Gpos }
function New-GPO { param($Name) $g = [pscustomobject]@{ DisplayName = $Name; Id = [guid]::NewGuid() }; $global:FakeAd.Gpos += $g; $g }
function Set-GPRegistryValue { param($Guid, $Key, $ValueName, $Type, $Value) $global:FakeAd.Values[('{0}\{1}' -f $Key, $ValueName)] = $Value }
function Set-GPPermission { param($Guid, $TargetName, $TargetType, $PermissionLevel, [switch]$Replace) $global:FakeAd.Rights[$TargetName] = $PermissionLevel; $global:FakeAd.Log += 'rights' }
function Get-GPInheritance { param($Target) [pscustomobject]@{ GpoLinks = @($global:FakeAd.Links | Where-Object Target -eq $Target) } }
function New-GPLink { param($Guid, $Target, $LinkEnabled) $global:FakeAd.Links += [pscustomobject]@{ DisplayName = ($global:FakeAd.Gpos | Where-Object Id -eq $Guid).DisplayName; Target = $Target }; $global:FakeAd.Log += 'link' }
'@
    }
    foreach ($name in $fakes.Keys) {
        $dir = Join-Path (Join-Path $root 'Modules') $name
        $null = New-Item -ItemType Directory -Path $dir -Force
        Set-Content -LiteralPath (Join-Path $dir ($name + '.psm1')) -Value $fakes[$name] -Encoding Ascii
    }
    $env:PSModulePath = (Join-Path $root 'Modules') + [IO.Path]::PathSeparator + $env:PSModulePath
    $global:FakeAd = @{ Ou = ''; Computers = @{}; Gpos = @(); Values = @{}; Rights = @{}; Links = @(); Log = @() }
    return $root
}

function Import-StartupFunction {
    # The functions of Invoke-LabStartup.ps1 without running the startup itself.
    param([Parameter(Mandatory)][string]$Root)
    $path = Join-Path (Join-Path $Root 'Scripts') 'Invoke-LabStartup.ps1'
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$null, [ref]$null)
    $functions = $ast.FindAll({ param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $false)
    return [scriptblock]::Create((@($functions | ForEach-Object { $_.Extent.Text }) -join "`r`n"))
}
