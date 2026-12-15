<#
.SYNOPSIS
    Builds the Lab Manager installer: dist\LabManager-<version>.msi and
    dist\LabManager-Setup-<version>.exe (the setup wizard with the .msi inside).

.DESCRIPTION
    1. cargo build --release --workspace (Lab Manager and Lab Client; skip with -SkipCargo)
    2. docs\Computer Lab Setup Guide.pdf is made again from the .docx when the .docx is newer
       and LibreOffice is installed
    3. dotnet build of installer\LabManager.Bundle.wixproj (WiX Toolset v7 from NuGet), which
       also builds the .msi; the version comes from Cargo.toml

    Needs the .NET SDK. WiX v7 builds only after its licence (OSMF EULA) has been accepted once
    on this PC: see README.md, "Building the installer".
#>
[CmdletBinding()]
param([switch]$SkipCargo)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$cargoToml = Get-Content -LiteralPath (Join-Path $repo 'Cargo.toml') -Raw
$match = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([^"]+)"')
if (-not $match.Success) { throw 'No version found in Cargo.toml.' }
$version = $match.Groups[1].Value

function Invoke-Checked {
    param([Parameter(Mandatory)][string]$File, [string[]]$Arguments = @())
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) { throw ('{0} {1} failed with exit code {2}' -f $File, ($Arguments -join ' '), $LASTEXITCODE) }
}

Push-Location $repo
try {
    if (-not $SkipCargo) { Invoke-Checked -File 'cargo' -Arguments @('build', '--release', '--workspace') }
    $exe = Join-Path $repo 'target\release\lab-manager.exe'
    $client = Join-Path $repo 'target\release\lab-client.exe'
    foreach ($built in $exe, $client) {
        if (-not (Test-Path -LiteralPath $built)) { throw ('{0} is missing: run cargo build --release --workspace.' -f $built) }
    }

    $docx = Join-Path $repo 'docs\Computer Lab Setup Guide.docx'
    $pdf = Join-Path $repo 'docs\Computer Lab Setup Guide.pdf'
    $soffice = Join-Path $env:ProgramFiles 'LibreOffice\program\soffice.exe'
    $stale = (-not (Test-Path -LiteralPath $pdf)) -or ((Get-Item -LiteralPath $docx).LastWriteTime -gt (Get-Item -LiteralPath $pdf).LastWriteTime)
    if ($stale -and (Test-Path -LiteralPath $soffice)) {
        Write-Host 'Making the guide PDF with LibreOffice ...'
        # A private LibreOffice profile, so an open LibreOffice window does not swallow the job.
        $profileDir = Join-Path ([IO.Path]::GetTempPath()) 'labmanager-build-soffice'
        $profileUrl = 'file:///' + ($profileDir -replace '\\', '/')
        $arguments = @('--headless', ('-env:UserInstallation=' + $profileUrl), '--convert-to', 'pdf',
            '--outdir', ('"' + (Join-Path $repo 'docs') + '"'), ('"' + $docx + '"'))
        $process = Start-Process -FilePath $soffice -ArgumentList $arguments -Wait -PassThru -NoNewWindow
        if ($process.ExitCode -ne 0) { throw ('LibreOffice could not make the PDF (exit code {0}).' -f $process.ExitCode) }
    }
    elseif ($stale) {
        Write-Warning 'The guide PDF is older than the .docx (or missing) and LibreOffice is not installed to remake it.'
    }
    if (-not (Test-Path -LiteralPath $pdf)) { throw ('{0} is missing.' -f $pdf) }

    Write-Host ('Building the installer for Lab Manager {0} ...' -f $version)
    Invoke-Checked -File 'dotnet' -Arguments @('build', (Join-Path $PSScriptRoot 'LabManager.Bundle.wixproj'),
        '-c', 'Release', '-nologo', ('-p:ProductVersion=' + $version), ('-p:ExeSource=' + $exe), ('-p:ClientSource=' + $client))

    $dist = Join-Path $repo 'dist'
    $null = New-Item -ItemType Directory -Path $dist -Force
    foreach ($name in @(('LabManager-{0}.msi' -f $version), ('LabManager-Setup-{0}.exe' -f $version))) {
        $built = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'bin') -Recurse -File |
            Where-Object { $_.Name -eq $name } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (-not $built) { throw ('The build did not produce {0}.' -f $name) }
        Copy-Item -LiteralPath $built.FullName -Destination (Join-Path $dist $name) -Force
        Write-Host ('{0}  ({1:N1} MB)' -f (Join-Path $dist $name), ($built.Length / 1MB))
    }
}
finally {
    Pop-Location
}
