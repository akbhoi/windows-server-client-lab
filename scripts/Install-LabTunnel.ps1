<#
.SYNOPSIS
    Installs, stops, checks or removes the Cloudflare Tunnel for Lab Manager's phone access.

.DESCRIPTION
    The tunnel (cloudflared, a Cloudflare program) makes an outgoing connection from this
    server to Cloudflare; nothing on the server or the school router is opened to the internet.
    Cloudflare sends the phone's requests through it to the Lab Manager service on
    http://localhost:8470, after Cloudflare Access has signed the teacher in. The tunnel, its
    public hostname and the Access application are created in the Cloudflare dashboard.

    -Action Install (safe to run again; it also updates cloudflared):
      1. gets cloudflared-windows-amd64.exe (from <SoftwareRoot>\Cloudflared if it is there,
         otherwise the latest release from GitHub, checked against the SHA256 in its release
         notes) into C:\Program Files\cloudflared; version 2025.4.0 or later is needed;
      2. writes the tunnel token to C:\ProgramData\LabManager\Tunnel\token.txt, a folder only
         SYSTEM and Administrators can open (not on the service's command line);
      3. sets up the Windows service "Cloudflared" as cloudflared tunnel run --token-file and
         starts it; its log is in the same folder.
      Reads $env:LAB_TUNNEL_TOKEN, the token shown when the tunnel was created; without it the
      token saved last time is used again.
    -Action Stop    stops the service and sets it to Disabled (phone access off).
    -Action Status  shows the service and whether the tunnel connected.
    -Action Remove  removes the service, the program and the token.

    Every action ends with one LABTUNNEL: line (JSON: Installed, Running, Connected, Version).

.EXAMPLE
    .\Install-LabTunnel.ps1 -Action Status
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Install', 'Stop', 'Status', 'Remove')]
    [string]$Action
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$ServiceName = 'Cloudflared'
$ExeName = 'cloudflared-windows-amd64.exe'
$InstallDir = Join-Path $env:ProgramFiles 'cloudflared'
$Exe = Join-Path $InstallDir 'cloudflared.exe'
$TunnelDir = Join-Path $env:ProgramData 'LabManager\Tunnel'
$TokenFile = Join-Path $TunnelDir 'token.txt'
$LogFile = Join-Path $TunnelDir 'cloudflared.log'
$ReleaseApi = 'https://api.github.com/repos/cloudflare/cloudflared/releases/latest'
$MinimumVersion = [version]'2025.4.0'

function Invoke-Native {
    # Runs a program and throws with its output when the exit code is not 0.
    param([Parameter(Mandatory)][string]$FilePath, [string[]]$Arguments = @())
    $ErrorActionPreference = 'Continue'   # PS 5.1 turns stderr lines into errors under Stop
    $output = & $FilePath @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw ('{0} failed (exit code {1}): {2}' -f (Split-Path -Leaf $FilePath), $code, $output.Trim()) }
    return $output
}

function Get-TunnelService {
    # Get-Service -Name errors when there is none: list all and filter.
    return @(Get-Service | Where-Object { $_.Name -eq $ServiceName }) | Select-Object -First 1
}

function Get-CloudflaredVersion {
    param([Parameter(Mandatory)][string]$Path)
    # "cloudflared version 2026.10.7 (built ...)"
    $text = Invoke-Native -FilePath $Path -Arguments @('--version')
    $match = [regex]::Match($text, 'version (\d+\.\d+\.\d+)')
    if (-not $match.Success) { throw ('Could not read the version of {0}: {1}' -f $Path, $text.Trim()) }
    return [version]$match.Groups[1].Value
}

function Get-CloudflaredFile {
    $local = Join-Path (Join-Path ([string]$Lab.SoftwareRoot) 'Cloudflared') $ExeName
    if (Test-Path -LiteralPath $local) {
        Write-Host ('Using {0} (SHA256 {1}).' -f $local, (Get-FileHash -LiteralPath $local -Algorithm SHA256).Hash)
        return $local
    }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $ProgressPreference = 'SilentlyContinue'   # the progress bar makes downloads very slow in PowerShell 5.1
    $release = Invoke-RestMethod -Uri $ReleaseApi -UseBasicParsing -Headers @{ 'User-Agent' = 'LabManager' }
    $asset = @($release.assets | Where-Object { $_.name -eq $ExeName }) | Select-Object -First 1
    if (-not $asset) { throw ('The latest cloudflared release ({0}) has no {1}.' -f $release.tag_name, $ExeName) }
    # The release notes list "cloudflared-windows-amd64.exe: <sha256>".
    $pattern = '(?m)^\s*{0}:\s*([0-9a-fA-F]{{64}})\s*$' -f [regex]::Escape($ExeName)
    $match = [regex]::Match([string]$release.body, $pattern)
    if (-not $match.Success) { throw ('The release notes of cloudflared {0} list no checksum for {1}; download not trusted.' -f $release.tag_name, $ExeName) }
    $expected = $match.Groups[1].Value.ToLowerInvariant()
    $folder = Join-Path $env:TEMP 'LabTunnel'
    $null = New-Item -ItemType Directory -Path $folder -Force
    $file = Join-Path $folder $ExeName
    Write-Host ('Downloading cloudflared {0} from GitHub ...' -f $release.tag_name)
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $file -UseBasicParsing
    $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($expected -ne $actual) { throw 'The downloaded cloudflared does not match its checksum. Try again later.' }
    Write-Host 'Download checked (SHA256 matches the release notes).'
    return $file
}

function Protect-TunnelFolder {
    # Only SYSTEM (the service) and Administrators: the token lets anyone run the tunnel.
    $null = New-Item -ItemType Directory -Path $TunnelDir -Force
    $arguments = @($TunnelDir, '/inheritance:r', '/grant:r', '*S-1-5-18:(OI)(CI)F', '*S-1-5-32-544:(OI)(CI)F')
    $null = Invoke-Native -FilePath (Join-Path $env:SystemRoot 'System32\icacls.exe') -Arguments $arguments
}

function Write-TunnelState {
    $service = Get-TunnelService
    $running = [bool]($service -and $service.Status -eq 'Running')
    $connected = $false
    if ($running -and (Test-Path -LiteralPath $LogFile)) {
        # The last connection message in the log decides: registered, or lost since.
        $last = @(Get-Content -LiteralPath $LogFile -Tail 300 | Where-Object { $_ -match 'Registered tunnel connection|Unregistered tunnel connection|Connection terminated|failed to serve' }) | Select-Object -Last 1
        $connected = [bool]($last -and $last -match 'Registered tunnel connection')
    }
    $version = ''
    if (Test-Path -LiteralPath $Exe) { $version = [string](Get-CloudflaredVersion -Path $Exe) }
    $state = [ordered]@{ Installed = [bool]$service; Running = $running; Connected = $connected; Version = $version }
    Write-Output ('LABTUNNEL:' + ($state | ConvertTo-Json -Compress))
}

switch ($Action) {
    'Install' {
        $token = [string]$env:LAB_TUNNEL_TOKEN
        if (-not $token) {
            # Turning phone access on again: the token saved last time is still there.
            if (-not (Test-Path -LiteralPath $TokenFile)) { throw 'No tunnel token was given. Paste the token from the Cloudflare dashboard.' }
            Write-Host 'No new token given: using the tunnel token saved last time.'
        }
        elseif ($token -notmatch '^[A-Za-z0-9+/=_\-\.]{40,4096}$') {
            # A tunnel token is base64 text; anything else is a paste mistake.
            throw 'That does not look like a tunnel token. Copy it again from the Cloudflare dashboard.'
        }

        $source = Get-CloudflaredFile
        $version = Get-CloudflaredVersion -Path $source
        if ($version -lt $MinimumVersion) { throw ('cloudflared {0} is too old: {1} or later is needed (for --token-file).' -f $version, $MinimumVersion) }

        $service = Get-TunnelService
        if ($service -and $service.Status -ne 'Stopped') { Stop-Service -Name $ServiceName -Force }
        $null = New-Item -ItemType Directory -Path $InstallDir -Force
        if ($source -ne $Exe) { Copy-Item -LiteralPath $source -Destination $Exe -Force }
        Write-Host ('cloudflared {0} is in {1}.' -f $version, $InstallDir)

        Protect-TunnelFolder
        if ($token) {
            # No newline after the token; ASCII, as cloudflared reads it as plain text.
            [IO.File]::WriteAllText($TokenFile, $token, [Text.Encoding]::ASCII)
            Write-Host ('Tunnel token saved in {0} (SYSTEM and Administrators only).' -f $TunnelDir)
        }

        $command = '"{0}" tunnel --no-autoupdate --logfile "{1}" run --token-file "{2}"' -f $Exe, $LogFile, $TokenFile
        if ($service) {
            # Also takes over a service made by "cloudflared service install", which keeps the token on its command line.
            Set-ItemProperty -Path ('HKLM:\SYSTEM\CurrentControlSet\Services\{0}' -f $ServiceName) -Name ImagePath -Value $command
            Set-Service -Name $ServiceName -StartupType Automatic
        }
        else {
            $null = New-Service -Name $ServiceName -BinaryPathName $command -DisplayName 'Cloudflare Tunnel (Lab Manager phone access)' -StartupType Automatic
        }
        # Start again after a crash: after 10 s, 30 s, then every minute.
        $null = Invoke-Native -FilePath (Join-Path $env:SystemRoot 'System32\sc.exe') -Arguments @('failure', $ServiceName, 'reset=', '86400', 'actions=', 'restart/10000/restart/30000/restart/60000')
        Start-Service -Name $ServiceName
        Write-Host 'Waiting for the tunnel to connect ...'
        $deadline = (Get-Date).AddSeconds(30)
        do {
            Start-Sleep -Seconds 2
            $connected = (Test-Path -LiteralPath $LogFile) -and [bool](Select-String -LiteralPath $LogFile -Pattern 'Registered tunnel connection' -SimpleMatch -Quiet)
        } while (-not $connected -and (Get-Date) -lt $deadline)
        if ($connected) { Write-Host 'The tunnel is connected to Cloudflare.' }
        else { Write-Warning ('The tunnel has not connected yet. Check the token and the school internet; the log is {0}.' -f $LogFile) }
    }
    'Stop' {
        $service = Get-TunnelService
        if ($service) {
            if ($service.Status -ne 'Stopped') { Stop-Service -Name $ServiceName -Force }
            Set-Service -Name $ServiceName -StartupType Disabled
            Write-Host 'The tunnel is stopped and will not start again by itself.'
        }
        else {
            Write-Host 'There is no tunnel service on this server.'
        }
    }
    'Status' {
        $service = Get-TunnelService
        if ($service) { Write-Host ('Service {0}: {1}, start type {2}.' -f $ServiceName, $service.Status, $service.StartType) }
        else { Write-Host 'There is no tunnel service on this server.' }
    }
    'Remove' {
        $service = Get-TunnelService
        if ($service) {
            if ($service.Status -ne 'Stopped') { Stop-Service -Name $ServiceName -Force }
            $null = Invoke-Native -FilePath (Join-Path $env:SystemRoot 'System32\sc.exe') -Arguments @('delete', $ServiceName)
            Write-Host 'Tunnel service removed.'
        }
        if (Test-Path -LiteralPath $TokenFile) { Remove-Item -LiteralPath $TokenFile -Force; Write-Host 'Tunnel token deleted.' }
        if (Test-Path -LiteralPath $InstallDir) { Remove-Item -LiteralPath $InstallDir -Recurse -Force; Write-Host 'cloudflared removed.' }
    }
}
Write-TunnelState
