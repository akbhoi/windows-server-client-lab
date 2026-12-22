<#
.SYNOPSIS
    Runs Set-LabClientStart.ps1 with stand-ins for Active Directory and Group Policy. Changes
    nothing outside a temporary folder.
#>
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'TestLab.ps1')

$labOu = 'OU=Lab-Computers,OU=Lab,DC=lab,DC=internal'
$startOu = 'OU=Start in Lab Client,' + $labOu
$root = New-TestLab -Settings @{ PcCount = 5; StudentFiles = 'C:\StudentFiles\' }
$script = Join-Path (Join-Path $root 'Scripts') 'Set-LabClientStart.ps1'
$list = Join-Path (Join-Path $root 'Config') 'client-start.json'
function Get-Listed { return (@((Get-Content -LiteralPath $list -Raw -Encoding UTF8 | ConvertFrom-Json).Pcs) -join ',') }
foreach ($n in 1..4) { $FakeAd.Computers['LAB-0{0}' -f $n] = $labOu }

& $script -Mode On -ComputerName 'LAB-02', 'LAB-01'
Test-That 'the list is in seat order' ((Get-Listed) -eq 'LAB-01,LAB-02') (Get-Listed)
Test-That 'the chosen PCs move' ($FakeAd.Computers['LAB-01'] -eq $startOu -and $FakeAd.Computers['LAB-02'] -eq $startOu)
Test-That 'the others stay' ($FakeAd.Computers['LAB-03'] -eq $labOu)
$shell = $FakeAd.Values['HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System\Shell']
Test-That 'the shell command' ($shell -eq '"C:\Program Files\Lab Client\lab-client.exe" --shell --server SERVER01 --files "C:\StudentFiles"') $shell
Test-That 'only students get the policy' ($FakeAd.Rights['Lab Students'] -eq 'GpoApply' -and $FakeAd.Rights['Authenticated Users'] -eq 'GpoRead')
Test-That 'permissions come before the link' ($FakeAd.Log[-1] -eq 'link' -and @($FakeAd.Log | Where-Object { $_ -eq 'link' }).Count -eq 1)

& $script -Mode On -ComputerName 'LAB-05'
Test-That 'a PC that has not joined is listed' ((Get-Listed) -eq 'LAB-01,LAB-02,LAB-05') (Get-Listed)
Test-That 'one policy, one link' ($FakeAd.Gpos.Count -eq 1 -and $FakeAd.Links.Count -eq 1)
$FakeAd.Computers['LAB-05'] = $labOu
& $script -Mode Update
Test-That 'Update moves it once it has joined' ($FakeAd.Computers['LAB-05'] -eq $startOu)

& $script -Mode Off -ComputerName 'LAB-01', 'LAB-02', 'LAB-05'
Test-That 'switched off: the list is empty' ((Get-Listed) -eq '') (Get-Listed)
Test-That 'switched off: every PC is back' (@($FakeAd.Computers.Values | Where-Object { $_ -ne $labOu }).Count -eq 0)
& $script -Mode Update
foreach ($bad in @(@(), @('SERVER01'), @('LAB-06'))) {
    $refused = $false
    try { & $script -Mode On -ComputerName $bad } catch { $refused = $true }   # being refused is the test
    Test-That ('refuses "{0}"' -f ($bad -join ',')) $refused
}
Remove-Item -LiteralPath $root -Recurse -Force
Complete-Test
