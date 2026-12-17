<#
.SYNOPSIS
    Installs, checks or removes AdGuard Home (ad and tracker blocker) on the lab server.

.DESCRIPTION
    How look-ups flow once it is installed:
      lab PCs -> Windows DNS on the server (ServerIp; Active Directory and the lab web filter
      stay here) -> AdGuard Home on a second server address (AdGuardIp in lab.json) ->
      the internet DNS servers in DnsForwarders (family-safe by default).

    -Step Install (safe to run again; it also updates AdGuard Home):
      1. adds AdGuardIp to the server's lab network adapter (not registered in DNS);
      2. makes Windows DNS listen on ServerIp only, so AdGuard Home can use port 53 on AdGuardIp;
      3. gets AdGuardHome_windows_amd64.zip (from <SoftwareRoot>\AdGuard if it is there,
         otherwise the latest release from GitHub, checked against its checksums.txt);
      4. installs the AdGuardHome service; the first time, sets it up with the web page on
         http://127.0.0.1:3000 (on the server only) and the lab admin account as user;
      5. sets its upstream DNS servers and turns off its rate limit (every look-up reaches
         AdGuard Home from the server, so the per-client limit would block the whole lab);
      6. points Windows DNS at AdGuard Home, without root hints so nothing bypasses it.
      Needs $env:LAB_ADGUARD_PASSWORD: the password for the AdGuard web page (new the first
      time; the current one afterwards).
    -Step Status  shows the service, the addresses and the forwarders.
    -Step Remove  removes AdGuard Home and puts DNS back as it was.

.EXAMPLE
    .\Install-LabAdGuard.ps1 -Step Status
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Install', 'Status', 'Remove')]
    [string]$Step
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$InstallDir = Join-Path $env:ProgramFiles 'AdGuardHome'
$Exe = Join-Path $InstallDir 'AdGuardHome.exe'
$ConfigFile = Join-Path $InstallDir 'AdGuardHome.yaml'
$WebUrl = 'http://127.0.0.1:3000'
$ZipName = 'AdGuardHome_windows_amd64.zip'
$ReleaseUrl = 'https://github.com/AdguardTeam/AdGuardHome/releases/latest/download'
$ServiceName = 'AdGuardHome'

function Get-AdGuardIp {
    $ip = [string]$Lab.AdGuardIp
    if (-not $ip) { throw 'Set the AdGuard address in Lab Manager > Settings first.' }
    if ($ip -eq [string]$Lab.ServerIp -or $ip -eq [string]$Lab.Gateway) {
        throw ('The AdGuard address {0} must differ from the server and the router address.' -f $ip)
    }
    return $ip
}

function Get-LabAdapterIndex {
    $address = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq ([string]$Lab.ServerIp)) | Select-Object -First 1
    if (-not $address) { throw ('No network adapter has the server address {0}. Run setup step 1 first.' -f $Lab.ServerIp) }
    return $address.InterfaceIndex
}

function Get-AdGuardService {
    # Get-Service fails when the service does not exist; filter instead.
    return @(Get-Service | Where-Object Name -eq $ServiceName) | Select-Object -First 1
}

function Invoke-Native {
    # Runs a program and throws with its output when the exit code is not 0.
    param([Parameter(Mandatory)][string]$FilePath, [string[]]$Arguments = @())
    $ErrorActionPreference = 'Continue'   # read stderr as text; the exit code decides
    $output = & $FilePath @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('{0} {1} failed (exit code {2}): {3}' -f (Split-Path -Leaf $FilePath), ($Arguments -join ' '), $code, $output.Trim()) }
    return $output
}

function Get-BasicAuthHeader {
    $pair = '{0}:{1}' -f $Lab.AdminUser, $script:AdGuardPassword
    return @{ Authorization = ('Basic {0}' -f [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($pair))) }
}

function Wait-AdGuardWeb {
    for ($try = 1; $try -le 30; $try++) {
        try {
            $null = Invoke-WebRequest -Uri $WebUrl -UseBasicParsing -TimeoutSec 2
            return
        }
        catch {
            if ($_.Exception.Response) { return }   # it answered (for example 401 or a redirect): it is up
            Write-Verbose ('AdGuard Home not answering yet: {0}' -f $_.Exception.Message)   # still starting: wait
            Start-Sleep -Seconds 1
        }
    }
    throw ('AdGuard Home does not answer on {0}. See the Windows event log (Application) for AdGuardHome.' -f $WebUrl)
}

function Add-AdGuardAddress {
    param([Parameter(Mandatory)][int]$Index, [Parameter(Mandatory)][string]$Ip)
    $existing = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $Ip)
    if ($existing.Count -gt 0) { Write-Host ('Server already has the AdGuard address {0}.' -f $Ip); return }
    if ((New-Object System.Net.NetworkInformation.Ping).Send($Ip, 1000).Status -eq 'Success') {
        throw ('Another device already uses {0}. Choose another AdGuard address in Settings.' -f $Ip)
    }
    # SkipAsSource: the address is not registered in DNS and not used for outgoing traffic.
    $null = New-NetIPAddress -InterfaceIndex $Index -IPAddress $Ip -PrefixLength 24 -SkipAsSource $true
    Write-Host ('Second server address {0} added for AdGuard Home.' -f $Ip)
}

function Set-WindowsDnsListen {
    # No address = listen on all addresses (the Windows default).
    param([string]$Address)
    $listen = @((Get-DnsServerSetting -All).ListeningIPAddress | ForEach-Object { $_.IPAddressToString })
    # Rerun: no restart needed when it already listens as asked (no addresses listed = all addresses).
    if ($Address -and $listen.Count -eq 1 -and $listen[0] -eq $Address) {
        Write-Host ('Windows DNS already listens on {0} only.' -f $Address)
        return
    }
    if (-not $Address -and $listen.Count -eq 0) {
        Write-Host 'Windows DNS already listens on all addresses.'
        return
    }
    $arguments = @('/ResetListenAddresses')
    if ($Address) { $arguments += $Address }
    $null = Invoke-Native -FilePath (Join-Path $env:SystemRoot 'System32\dnscmd.exe') -Arguments $arguments
    Restart-Service -Name DNS
    if ($Address) { Write-Host ('Windows DNS now listens on {0} only.' -f $Address) } else { Write-Host 'Windows DNS listens on all addresses again.' }
}

function Get-AdGuardZip {
    $local = Join-Path (Join-Path ([string]$Lab.SoftwareRoot) 'AdGuard') $ZipName
    if (Test-Path -LiteralPath $local) {
        Write-Host ('Using {0} (SHA256 {1}).' -f $local, (Get-FileHash -LiteralPath $local -Algorithm SHA256).Hash)
        return $local
    }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $ProgressPreference = 'SilentlyContinue'   # the progress bar makes downloads very slow in PowerShell 5.1
    $folder = Join-Path $env:TEMP 'LabAdGuard'
    $null = New-Item -ItemType Directory -Path $folder -Force
    $zip = Join-Path $folder $ZipName
    $sums = Join-Path $folder 'checksums.txt'
    Write-Host ('Downloading the latest AdGuard Home from {0} ...' -f $ReleaseUrl)
    Invoke-WebRequest -Uri ('{0}/{1}' -f $ReleaseUrl, $ZipName) -OutFile $zip -UseBasicParsing
    Invoke-WebRequest -Uri ('{0}/checksums.txt' -f $ReleaseUrl) -OutFile $sums -UseBasicParsing
    $pattern = '^([0-9a-fA-F]{{64}})\s+\*?(\./)?{0}\s*$' -f [regex]::Escape($ZipName)
    $line = @(Get-Content -LiteralPath $sums | Where-Object { $_ -match $pattern }) | Select-Object -First 1
    if (-not $line) { throw ('checksums.txt does not list {0}; download not trusted.' -f $ZipName) }
    $expected = ([regex]::Match($line, $pattern)).Groups[1].Value.ToLowerInvariant()
    $actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($expected -ne $actual) { throw 'The downloaded AdGuard Home does not match its checksum. Try again later.' }
    Write-Host 'Download checked (SHA256 matches checksums.txt).'
    return $zip
}

function Install-AdGuardFile {
    param([Parameter(Mandatory)][string]$Zip)
    $unzip = Join-Path $env:TEMP 'LabAdGuard\unzip'
    if (Test-Path -LiteralPath $unzip) { Remove-Item -LiteralPath $unzip -Recurse -Force }
    Expand-Archive -LiteralPath $Zip -DestinationPath $unzip -Force
    $source = Join-Path $unzip 'AdGuardHome\AdGuardHome.exe'
    if (-not (Test-Path -LiteralPath $source)) { throw ('{0} does not contain AdGuardHome\AdGuardHome.exe.' -f $Zip) }
    $service = Get-AdGuardService
    if ($service -and $service.Status -ne 'Stopped') { Stop-Service -Name $ServiceName }
    $null = New-Item -ItemType Directory -Path $InstallDir -Force
    Copy-Item -LiteralPath $source -Destination $Exe -Force
    if (-not $service) {
        $null = Invoke-Native -FilePath $Exe -Arguments @('-s', 'install')
        Write-Host 'AdGuardHome service installed.'
    }
    else {
        Start-Service -Name $ServiceName
        Write-Host 'AdGuard Home updated.'
    }
}

function Initialize-AdGuard {
    param([Parameter(Mandatory)][string]$Ip)
    if (Test-Path -LiteralPath $ConfigFile) { Write-Host 'AdGuard Home is already set up.'; return }
    Wait-AdGuardWeb
    $body = @{
        web      = @{ ip = '127.0.0.1'; port = 3000 }
        dns      = @{ ip = $Ip; port = 53 }
        username = [string]$Lab.AdminUser
        password = $script:AdGuardPassword
    } | ConvertTo-Json -Compress
    $null = Invoke-RestMethod -Uri ('{0}/control/install/configure' -f $WebUrl) -Method Post -Body $body -ContentType 'application/json'
    Write-Host ('AdGuard Home set up: web page {0} (user {1}), DNS on {2}.' -f $WebUrl, $Lab.AdminUser, $Ip)
    Start-Sleep -Seconds 3   # it restarts its web server on the new address
}

function Set-AdGuardDns {
    Wait-AdGuardWeb
    $body = @{ upstream_dns = @($Lab.DnsForwarders | ForEach-Object { [string]$_ }); ratelimit = 0 } | ConvertTo-Json -Compress
    try {
        $null = Invoke-RestMethod -Uri ('{0}/control/dns_config' -f $WebUrl) -Method Post -Body $body -ContentType 'application/json' `
            -Headers (Get-BasicAuthHeader)
    }
    catch {
        if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 401) {
            throw ('AdGuard Home did not accept the password for {0}. Enter the password you use for the AdGuard page.' -f $Lab.AdminUser)
        }
        throw
    }
    Write-Host ('AdGuard Home upstream DNS: {0}; rate limit off.' -f (@($Lab.DnsForwarders) -join ', '))
}

function Test-AdGuard {
    $server = [string]$Lab.ServerIp
    try {
        $ok = @(Resolve-DnsName -Name 'www.khanacademy.org' -Server $server -Type A -DnsOnly -QuickTimeout |
                Where-Object { $_.Type -eq 'A' })
        Write-Host ('Test: www.khanacademy.org -> {0}' -f (($ok | ForEach-Object { $_.IPAddress }) -join ', '))
    }
    catch { Write-Warning ('Test: www.khanacademy.org did not resolve: {0}' -f $_.Exception.Message) }
    try {
        $ad = @(Resolve-DnsName -Name 'doubleclick.net' -Server $server -Type A -DnsOnly -QuickTimeout |
                Where-Object { $_.Type -eq 'A' })
        $answer = ($ad | ForEach-Object { $_.IPAddress }) -join ', '
        if ($answer -eq '0.0.0.0' -or -not $answer) { Write-Host 'Test: doubleclick.net is blocked (ads are filtered).' }
        else { Write-Warning ('Test: doubleclick.net -> {0}: not blocked. Check the filter lists in AdGuard Home.' -f $answer) }
    }
    catch { Write-Host ('Test: doubleclick.net is blocked ({0}).' -f $_.Exception.Message) }
}

function Invoke-Install {
    # The password stays in this process only (environment variable of this one task).
    $script:AdGuardPassword = [Environment]::GetEnvironmentVariable('LAB_ADGUARD_PASSWORD')
    if (-not $script:AdGuardPassword) { throw 'LAB_ADGUARD_PASSWORD is not set. Enter the AdGuard password in Lab Manager.' }
    Import-Module DnsServer
    $ip = Get-AdGuardIp
    $index = Get-LabAdapterIndex
    Add-AdGuardAddress -Index $index -Ip $ip
    Set-WindowsDnsListen -Address ([string]$Lab.ServerIp)
    Set-DnsClientServerAddress -InterfaceIndex $index -ServerAddresses ([string]$Lab.ServerIp)
    Install-AdGuardFile -Zip (Get-AdGuardZip)
    Initialize-AdGuard -Ip $ip
    Set-AdGuardDns
    Set-LabDnsForwarder -IPAddress @($ip) -UseRootHint $false
    Clear-DnsServerCache -Force
    Write-Host ('Windows DNS now sends internet look-ups to AdGuard Home ({0}).' -f $ip)
    Test-AdGuard
    Write-Host ('Done. Open {0} on the server (Lab Manager: Websites > Open AdGuard) to choose block lists and rules.' -f $WebUrl)
}

function Invoke-Status {
    Import-Module DnsServer
    $service = Get-AdGuardService
    if ($service) { Write-Host ('AdGuard Home service: {0}' -f $service.Status) } else { Write-Host 'AdGuard Home is not installed.' }
    $ip = [string]$Lab.AdGuardIp
    $hasIp = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $ip).Count -gt 0
    Write-Host ('AdGuard address {0} on this server: {1}' -f $ip, $hasIp)
    $forwarders = (Get-DnsServerForwarder).IPAddress | ForEach-Object { $_.IPAddressToString }
    Write-Host ('Windows DNS forwards to: {0}' -f (@($forwarders) -join ', '))
    $listen = @((Get-DnsServerSetting -All).ListeningIPAddress | ForEach-Object { $_.IPAddressToString })
    if ($listen.Count -eq 0) { $listen = @('all addresses') }
    Write-Host ('Windows DNS listens on: {0}' -f ($listen -join ', '))
    if ($service -and $service.Status -eq 'Running') { Test-AdGuard }
}

function Invoke-Remove {
    Import-Module DnsServer
    Set-LabDnsForwarder -IPAddress @($Lab.DnsForwarders | ForEach-Object { [string]$_ }) -UseRootHint $true
    Write-Host ('Windows DNS forwards to {0} again.' -f (@($Lab.DnsForwarders) -join ', '))
    $service = Get-AdGuardService
    if ($service) {
        if ($service.Status -ne 'Stopped') { Stop-Service -Name $ServiceName }
        $null = Invoke-Native -FilePath $Exe -Arguments @('-s', 'uninstall')
        Write-Host 'AdGuardHome service removed.'
    }
    if (Test-Path -LiteralPath $InstallDir) { Remove-Item -LiteralPath $InstallDir -Recurse -Force; Write-Host ('{0} deleted.' -f $InstallDir) }
    Set-WindowsDnsListen -Address ''
    $ip = [string]$Lab.AdGuardIp
    if ($ip) {
        @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object IPAddress -eq $ip) | Remove-NetIPAddress -Confirm:$false
        Write-Host ('Second server address {0} removed.' -f $ip)
    }
    Clear-DnsServerCache -Force
    Write-Host 'AdGuard Home removed; DNS works as before.'
}

switch ($Step) {
    'Install' { Invoke-Install }
    'Status' { Invoke-Status }
    'Remove' { Invoke-Remove }
}
