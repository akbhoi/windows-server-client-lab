<#
.SYNOPSIS
    The join web server: lets a student PC join with one command, irm <server>/join | iex.

.DESCRIPTION
    Started by Start-LabJoinServer.ps1 as the scheduled task "Lab Join Server" (SYSTEM) and
    stops by itself after -Hours. It answers GET requests from the lab network for exactly
    these addresses and nothing else:
      /join                          a short script that downloads the three files below to
                                     the PC's temp folder and runs Join-LabPC.ps1
      /join/Scripts/Join-LabPC.ps1   from <SoftwareRoot>\JoinPC (the "Join this PC" kit)
      /join/Scripts/LabCommon.ps1
      /join/Config/lab.json          the lab settings (no passwords)
    Each request is written to <LogRoot>\JoinServer.log.

    Plain HTTP: run it only while PCs are being joined.

.EXAMPLE
    .\Invoke-LabJoinServer.ps1 -Prefix http://localhost:18080/join/ -Hours 1   # test on this PC
#>
[CmdletBinding()]
param(
    [ValidatePattern('^http://[^/]+/join/$')]
    [string]$Prefix = 'http://+:80/join/',
    [ValidateRange(1, 12)]
    [int]$Hours = 4
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

$kit = Join-Path ([string]$Lab.SoftwareRoot) 'JoinPC'
$logDir = [string]$Lab.LogRoot
$null = New-Item -ItemType Directory -Path $logDir -Force
$logFile = Join-Path $logDir 'JoinServer.log'

function Write-JoinLog {
    param([Parameter(Mandatory)][string]$Text)
    Add-Content -LiteralPath $logFile -Value ('{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $Text) -Encoding UTF8
}

# The only files served, by request path (case-insensitive).
$files = @{
    '/join/Scripts/Join-LabPC.ps1' = @{ Path = Join-Path $kit 'Scripts\Join-LabPC.ps1'; Type = 'text/plain; charset=utf-8' }
    '/join/Scripts/LabCommon.ps1'  = @{ Path = Join-Path $kit 'Scripts\LabCommon.ps1'; Type = 'text/plain; charset=utf-8' }
    '/join/Config/lab.json'        = @{ Path = Join-Path $kit 'Config\lab.json'; Type = 'application/json; charset=utf-8' }
}

# Runs in the PC's PowerShell through iex. Kept in a script block so the user's session keeps
# its own preferences; extra arguments (for a test: -Number 7 -WhatIf) go to Join-LabPC.ps1.
$bootstrap = @'
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $base = '__BASE__'
    $kit = Join-Path $env:TEMP ('LabJoin-' + [guid]::NewGuid().ToString('N'))
    Write-Host ('Downloading the Join this PC kit from {0} ...' -f $base)
    try {
        foreach ($file in 'Scripts/Join-LabPC.ps1', 'Scripts/LabCommon.ps1', 'Config/lab.json') {
            $target = Join-Path $kit $file.Replace('/', '\')
            $null = New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force
            Invoke-WebRequest -UseBasicParsing -Uri ('{0}/{1}' -f $base, $file) -OutFile $target
        }
        # A file run directly would be blocked by the PC's execution policy; a child process
        # with -ExecutionPolicy Bypass is what "Join this PC.cmd" does too. Its errors are shown
        # by itself; under 'Stop' PS 5.1 would turn redirected stderr into a terminating error.
        $ErrorActionPreference = 'Continue'
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $kit 'Scripts\Join-LabPC.ps1') @args
        $exitCode = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($exitCode -ne 0) { Write-Host 'Join this PC stopped with an error (see above).' -ForegroundColor Red }
    }
    finally {
        if (Test-Path -LiteralPath $kit) { Remove-Item -LiteralPath $kit -Recurse -Force }
    }
} @args
'@

function Test-LabClient {
    # Only PCs in the lab network (and the server itself, for the start check) are answered.
    param([Parameter(Mandatory)][Net.IPAddress]$Address)
    if ([Net.IPAddress]::IsLoopback($Address)) { return $true }
    # On a dual-stack listener an IPv4 client can appear as ::ffff:192.168.10.7.
    if ($Address.IsIPv4MappedToIPv6) { $Address = $Address.MapToIPv4() }
    if ($Address.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork) { return $false }
    return $Address.ToString().StartsWith([string]$Lab.NetworkPrefix)
}

function Send-JoinResponse {
    param(
        [Parameter(Mandatory)]$Context,
        [Parameter(Mandatory)][int]$Status,
        [Parameter(Mandatory)][string]$ContentType,
        [Parameter(Mandatory)][AllowEmptyCollection()][byte[]]$Body
    )
    $response = $Context.Response
    $response.StatusCode = $Status
    $response.ContentType = $ContentType
    $response.Headers['Cache-Control'] = 'no-store'
    $response.ContentLength64 = $Body.Length
    $response.OutputStream.Write($Body, 0, $Body.Length)
    $response.Close()
}

function Invoke-JoinRequest {
    param([Parameter(Mandatory)]$Context)
    $request = $Context.Request
    $client = $request.RemoteEndPoint.Address
    $path = $request.Url.AbsolutePath.TrimEnd('/')
    $utf8 = New-Object System.Text.UTF8Encoding $false
    $status = 200
    if (-not (Test-LabClient -Address $client)) {
        $status = 403
        Send-JoinResponse $Context $status 'text/plain' $utf8.GetBytes('Only PCs in the lab network may join.')
    }
    elseif ($request.HttpMethod -ne 'GET') {
        $status = 405
        Send-JoinResponse $Context $status 'text/plain' $utf8.GetBytes('Only GET is answered.')
    }
    elseif ($path -eq '/join') {
        # The address the PC used (from its request); doubled quotes keep it a plain string.
        $base = ('{0}://{1}/join' -f $request.Url.Scheme, $request.Url.Authority).Replace("'", "''")
        Send-JoinResponse $Context $status 'text/plain; charset=utf-8' $utf8.GetBytes($bootstrap.Replace('__BASE__', $base))
    }
    elseif ($files.ContainsKey($path)) {
        $file = $files[$path]
        Send-JoinResponse $Context $status $file.Type ([IO.File]::ReadAllBytes($file.Path))
    }
    else {
        $status = 404
        Send-JoinResponse $Context $status 'text/plain' $utf8.GetBytes('Not found.')
    }
    Write-JoinLog ('{0}  {1} {2}  {3}' -f $client, $request.HttpMethod, $request.Url.AbsolutePath, $status)
}

foreach ($file in $files.Values) {
    if (-not (Test-Path -LiteralPath $file.Path)) {
        Write-JoinLog ('Not started: {0} is missing. Save the settings in Lab Manager to write the JoinPC kit.' -f $file.Path)
        throw ('Missing {0}' -f $file.Path)
    }
}

$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add($Prefix)
try {
    $listener.Start()
}
catch {
    Write-JoinLog ('Not started on {0}: {1}' -f $Prefix, $_.Exception.Message)
    throw
}
$deadline = (Get-Date).AddHours($Hours)
Write-JoinLog ('Started on {0}, stops at {1:HH:mm}.' -f $Prefix, $deadline)
try {
    while ((Get-Date) -lt $deadline) {
        $pending = $listener.BeginGetContext($null, $null)
        while (-not $pending.AsyncWaitHandle.WaitOne(1000)) {
            if ((Get-Date) -ge $deadline) { break }
        }
        if (-not $pending.IsCompleted) { break }
        $context = $listener.EndGetContext($pending)
        try {
            Invoke-JoinRequest -Context $context
        }
        catch {
            # One failed request (PC disconnected, file being rewritten) must not stop the server.
            Write-JoinLog ('Request failed: {0}' -f $_.Exception.Message)
            try { $context.Response.Abort() }
            catch { Write-JoinLog ('Could not close the failed request: {0}' -f $_.Exception.Message) }
        }
    }
}
finally {
    $listener.Close()
    Write-JoinLog 'Stopped.'
}
