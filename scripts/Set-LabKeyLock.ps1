<#
.SYNOPSIS
    Blocks or unblocks the keys that leave Lab Client's screen on lab PCs during a locked
    practical or exam, without a restart.

.DESCRIPTION
    Run by the Lab Manager service: -Block when a locked practical starts (and for a PC switched
    on meanwhile), -Unblock when it ends or is closed. Keyboard Filter (Windows IoT Enterprise,
    Enterprise and Education; not Pro) blocks the keys in $LabLockedKeys (LabCommon.ps1),
    Ctrl+Alt+Del included, for everyone but administrators, at once. The startup script switches
    the feature on (it works after the next restart) and sets the keys at every start.
    Prints one line per PC for Lab Manager:
      LABKEYS:{"Pc":"LAB-07","Ok":true,"Blocked":true,"Error":""}
    A PC that is off, does not answer or has no Keyboard Filter gets "Ok":false with the reason;
    the script itself still ends without an error, so the other PCs are reported.

.EXAMPLE
    .\Set-LabKeyLock.ps1 -Block 'LAB-01','LAB-02' -Unblock 'LAB-07'
#>
[CmdletBinding()]
param(
    [string[]]$Block = @(),
    [string[]]$Unblock = @()
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')

$remote = {
    param([bool]$Blocked, [string[]]$Keys)
    $ErrorActionPreference = 'Stop'
    $service = @(Get-Service | Where-Object Name -eq 'MsKeyboardFilter')
    if ($service.Count -eq 0) {
        throw 'Keyboard Filter is not on here (Windows 11 Pro has none; other editions get it at the next restart).'
    }
    if ($service[0].Status -ne 'Running') { Start-Service -Name 'MsKeyboardFilter' }
    $found = @(Get-CimInstance -Namespace 'root\standardcimv2\embedded' -ClassName 'WEKF_PredefinedKey' |
            Where-Object { $Keys -contains $_.Id })
    foreach ($key in $found) {
        if ([bool]$key.Enabled -ne $Blocked) { Set-CimInstance -InputObject $key -Property @{ Enabled = $Blocked } }
    }
    return $found.Count
}

function Write-KeyResult {
    param([string]$Pc, [bool]$Ok, [bool]$Blocked, [string]$Problem)
    $line = [ordered]@{ Pc = $Pc; Ok = $Ok; Blocked = $Blocked; Error = $Problem }
    Write-Output ('LABKEYS:' + ($line | ConvertTo-Json -Compress))
}

function Set-KeysOn {
    param([string[]]$Names, [bool]$Blocked)
    $Names = @($Names | Where-Object { $_ })
    if ($Names.Count -eq 0) { return }
    $remoteErrors = @()
    try {
        $done = @(Invoke-Command -ComputerName $Names -ScriptBlock $remote -ArgumentList $Blocked, $LabLockedKeys `
                -ErrorAction SilentlyContinue -ErrorVariable remoteErrors)
    }
    catch {
        # WinRM itself failed (not one PC): every PC of this call is reported as not set.
        foreach ($name in $Names) { Write-KeyResult -Pc $name -Ok $false -Blocked $Blocked -Problem $_.Exception.Message }
        return
    }
    foreach ($name in $Names) {
        $answer = @($done | Where-Object { $_.PSComputerName -eq $name })
        if ($answer.Count -gt 0) {
            Write-KeyResult -Pc $name -Ok $true -Blocked $Blocked -Problem ''
            continue
        }
        $problem = 'no answer'
        foreach ($err in @($remoteErrors)) {
            if (-not $err) { continue }
            $pc = $err.OriginInfo.PSComputerName
            if (-not $pc) { $pc = $err.TargetObject }
            if ([string]$pc -eq $name) { $problem = $err.Exception.Message; break }
        }
        Write-KeyResult -Pc $name -Ok $false -Blocked $Blocked -Problem $problem
    }
}

Set-KeysOn -Names $Block -Blocked $true
Set-KeysOn -Names $Unblock -Blocked $false
