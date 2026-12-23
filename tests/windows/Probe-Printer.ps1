$ErrorActionPreference = 'Continue'
Add-PrinterDriver -Name 'Generic / Text Only'
Add-PrinterPort -Name 'LabTestPort' -PrinterHostAddress '127.0.0.9'
Add-Printer -Name 'Lab test printer' -DriverName 'Generic / Text Only' -PortName 'LabTestPort' -Shared -ShareName 'LabTest'
$root = 'HKLM:\SYSTEM\CurrentControlSet\Control\Print\Connections'
function Show-Keys([string]$When) {
    Write-Host ('{0}: root {1}' -f $When, (Test-Path $root))
    Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Control\Print' -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'LabTest|Connections' } | ForEach-Object { Write-Host ('   {0} {1}' -f $_.Name, (@($_.GetValueNames() | ForEach-Object { '{0}={1}' -f $_, $args }) -join ';')) }
}
Write-Host ('PROBE user {0}, long name {1} ({2})' -f (whoami), $env:COMPUTERNAME, $env:COMPUTERNAME.Length)
Show-Keys 'before'
$long = [Net.Dns]::GetHostName()
$n = 0
foreach ($server in $env:COMPUTERNAME, $long, 'localhost', '127.0.0.1') {
    $n++
    $p = Start-Process rundll32.exe -ArgumentList ('printui.dll,PrintUIEntry /q /ga /n\\{0}\LabTest' -f $server) -Wait -PassThru -WindowStyle Hidden
    Write-Host ('/ga {0}: exit {1}' -f $server, $p.ExitCode)
    Show-Keys 'at once'; Start-Sleep 5; Show-Keys '5 s later'
}
$p = Start-Process rundll32.exe -ArgumentList 'printui.dll PrintUIEntry /ga /n\\127.0.0.1\LabTest /q' -Wait -PassThru -WindowStyle Hidden
Write-Host ('other order: exit {0}' -f $p.ExitCode); Start-Sleep 3; Show-Keys 'other order'
# As SYSTEM, as the startup script runs.
$cmd = '/c rundll32 printui.dll,PrintUIEntry /q /ga /n\\127.0.0.1\LabTest & whoami > C:\who.txt'
Register-ScheduledTask -TaskName P -Action (New-ScheduledTaskAction -Execute cmd.exe -Argument $cmd) -User SYSTEM -RunLevel Highest | Out-Null
Start-ScheduledTask P; Start-Sleep 10; Get-Content C:\who.txt; Show-Keys 'as SYSTEM'
Restart-Service Spooler -Force; Start-Sleep 3; Show-Keys 'spooler restarted'
Get-WinEvent -LogName 'Microsoft-Windows-PrintService/Admin' -MaxEvents 15 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host ('event {0}: {1}' -f $_.Id, ($_.Message -replace '\s+', ' ')) }
try { Add-Printer -ConnectionName '\\127.0.0.1\LabTest'; Write-Host 'Add-Printer connection ok' } catch { Write-Host $_ }
Get-Printer | ForEach-Object { Write-Host ('printer {0} {1} {2}' -f $_.Name, $_.Type, $_.PrinterStatus) }
Write-Host 'PROBE END'
