<#
    Shared helpers for the lab scripts. Each script loads this file with:
        . (Join-Path $PSScriptRoot 'LabCommon.ps1')
    Settings come from ..\Config\lab.json next to the Scripts folder
    (on the server: D:\Software\Config\lab.json, written by Lab Manager).
#>

$LabConfigDir = Join-Path (Split-Path -Parent $PSScriptRoot) 'Config'

function Get-LabConfig {
    param([string]$Name = 'lab.json')
    $path = Join-Path $LabConfigDir $Name
    if (-not (Test-Path -LiteralPath $path)) { throw ('Configuration file not found: {0}' -f $path) }
    return (Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json)
}

function Get-LabPcNames {
    param([Parameter(Mandatory)]$Lab)
    if ([int]$Lab.PcCount -lt 1) { throw 'PcCount in lab.json must be at least 1.' }
    return @(1..[int]$Lab.PcCount | ForEach-Object { '{0}{1:D2}' -f $Lab.PcPrefix, $_ })
}

function Write-LabRemoteError {
    # Prints the errors collected by Invoke-Command -ErrorVariable, one line per PC.
    param($ErrorList)
    foreach ($err in @($ErrorList)) {
        if (-not $err) { continue }
        $pc = $err.OriginInfo.PSComputerName
        if (-not $pc) { $pc = $err.TargetObject }
        Write-Warning ('{0}: {1}' -f $pc, $err.Exception.Message)
    }
}
