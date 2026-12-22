<#
.SYNOPSIS
    Checks every script without running it: Windows PowerShell 5.1 can read it, and PSScriptAnalyzer
    finds no error. Its warnings are shown and do not fail the check.
#>
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'TestLab.ps1')
if ($PSVersionTable.PSVersion.Major -ne 5) { throw 'Run this with Windows PowerShell 5.1 (powershell.exe): the lab PCs use it.' }
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$scripts = @(Get-ChildItem -Path (Join-Path $repo 'scripts\*.ps1'), (Join-Path $repo 'installer\*.ps1'), (Join-Path $repo 'tests\windows\*.ps1'))
foreach ($script in $scripts) {
    $problems = $null
    [void][System.Management.Automation.Language.Parser]::ParseFile($script.FullName, [ref]$null, [ref]$problems)
    Test-That ('{0} can be read' -f $script.Name) (@($problems).Count -eq 0) (@($problems | ForEach-Object { 'line {0}: {1}' -f $_.Extent.StartLineNumber, $_.Message }) -join '; ')
}
Import-Module PSScriptAnalyzer
$found = @(Invoke-ScriptAnalyzer -Path (Join-Path $repo 'scripts') -Settings (Join-Path $repo 'PSScriptAnalyzerSettings.psd1') -Recurse)
$found | ForEach-Object { Write-Host ('{0,-8}{1}:{2} {3} {4}' -f $_.Severity, $_.ScriptName, $_.Line, $_.RuleName, $_.Message) }
Test-That 'PSScriptAnalyzer finds no error' (@($found | Where-Object Severity -ne 'Warning').Count -eq 0)
Complete-Test
