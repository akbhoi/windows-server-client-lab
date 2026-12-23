# Temporary: does explorer.exe bring the desktop back on a PC whose policy starts another shell?
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class S {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
}
'@
function Show-State([string]$When) {
    $bar = [S]::FindWindow('Shell_TrayWnd', [NullString]::Value); $desk = [S]::FindWindow('Progman', [NullString]::Value); $cab = [S]::FindWindow('CabinetWClass', [NullString]::Value)
    Write-Host ('{0}: taskbar {1} visible {2}; desktop {3}; folder window {4}; shell window {5}; explorer processes {6}' -f $When, $bar, [S]::IsWindowVisible($bar), $desk, $cab, [S]::GetShellWindow(), @(Get-Process explorer -ErrorAction SilentlyContinue).Count)
}
Show-State 'start'
$policy = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Policies\System'
if (-not (Test-Path $policy)) { $null = New-Item $policy -Force }
Set-ItemProperty $policy Shell '"C:\Program Files\Lab Client\lab-client.exe" --shell'
$winlogon = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
Write-Host ('HKLM Shell: {0}' -f (Get-ItemProperty $winlogon).Shell)
Set-ItemProperty $winlogon AutoRestartShell 0 -Type DWord
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' ProbeRun 'cmd.exe /c echo x> C:\probe-run.txt'
foreach ($round in 1, 2) {
    Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 3
    Show-State 'killed'
    Remove-Item C:\probe-run.txt -ErrorAction SilentlyContinue
    $info = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\$((Get-Process -Id $PID).SessionId)"
    Write-Host ('session marker: {0}' -f (@(Get-ChildItem $info -ErrorAction SilentlyContinue | ForEach-Object PSChildName) -join ','))
    if ($round -eq 2) { Remove-Item $info -Recurse -Force -ErrorAction SilentlyContinue }
    Start-Process "$env:WINDIR\explorer.exe"
    foreach ($i in 1..3) { Start-Sleep 4; Show-State ('round {0}, {1} s' -f $round, ($i * 4)) }
    Start-Sleep 10
    Write-Host ('Run commands started: {0}' -f (Test-Path C:\probe-run.txt))
}
