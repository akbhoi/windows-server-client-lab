<#
.SYNOPSIS
    Copies an installer (.msi or .exe, or a program's .zip) into the Software share and reads its version.

.DESCRIPTION
    Used by Lab Manager's Software page ("Choose installer file" / "Update"), so installers
    never have to be copied and renamed by hand.
      - Copies -Source to <SoftwareRoot>\<Destination> (a temporary file first, then renamed,
        so the PCs never see a half-copied installer).
      - -WithFolder also copies every other file and folder next to -Source into the
        destination folder (for installers that need files beside them). Nothing is deleted.
      - The installer that was there before is kept in <SoftwareRoot>\Previous\<folder>.
      - Reads the version: ProductVersion and ProductName of an .msi (Windows Installer), or
        the version information of an .exe. A .zip (e.g. Apache NetBeans, released only as a
        binary .zip) has no version inside: it is read from the chosen file's name
        (netbeans-29-bin.zip -> 29).
    The last output line is LABINSTALLER:{json} for Lab Manager.

.EXAMPLE
    .\Import-LabInstaller.ps1 -Source 'C:\Users\me\Downloads\LibreOffice_25.2.1_Win_x86-64.msi' -Destination 'LibreOffice\libreoffice.msi'
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][string]$Destination,
    [switch]$WithFolder
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LabCommon.ps1')
$Lab = Get-LabConfig

function Test-ShareRelativePath {
    param([string]$Path)
    if (-not $Path -or $Path.Contains(':') -or $Path.StartsWith('\') -or $Path.StartsWith('/')) { return $false }
    foreach ($part in $Path.Split('\/')) { if ($part -eq '..' -or $part -eq '.' -or $part -eq '') { return $false } }
    return $true
}

function Invoke-MsiMethod {
    # Windows Installer COM objects have no type information: call them through InvokeMember.
    param($Object, [string]$Name, [object[]]$Arguments = @(), [string]$Kind = 'InvokeMethod')
    return $Object.GetType().InvokeMember($Name, $Kind, $null, $Object, $Arguments)
}

function Get-MsiProperty {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string[]]$Names)
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = Invoke-MsiMethod $installer 'OpenDatabase' @($Path, 0)
    $result = @{}
    try {
        foreach ($name in $Names) {
            $view = Invoke-MsiMethod $database 'OpenView' @(("SELECT Value FROM Property WHERE Property = '{0}'" -f $name))
            $null = Invoke-MsiMethod $view 'Execute'
            $record = Invoke-MsiMethod $view 'Fetch'
            if ($record) { $result[$name] = [string](Invoke-MsiMethod $record 'StringData' @(1) 'GetProperty') }
            $null = Invoke-MsiMethod $view 'Close'
            $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($view)
        }
    }
    finally {
        # Release the database so the file is not kept locked.
        $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($database)
        $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
    }
    return $result
}

function Get-VersionNumber {
    # The first 1-4 dotted numbers in a version text ("25.0 (build 3)" -> "25.0").
    param([string]$Text)
    $match = [regex]::Match([string]$Text, '\d+(\.\d+){0,3}')
    if ($match.Success) { return $match.Value }
    return ''
}

function Get-InstallerInfo {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$SourceName)
    if ($Path -like '*.zip') {
        return @{ Kind = 'zip'; Version = (Get-VersionNumber $SourceName); ProductName = '' }
    }
    if ($Path -like '*.msi') {
        $properties = Get-MsiProperty -Path $Path -Names @('ProductVersion', 'ProductName')
        return @{ Kind = 'msi'; Version = (Get-VersionNumber $properties['ProductVersion']); ProductName = [string]$properties['ProductName'] }
    }
    $info = (Get-Item -LiteralPath $Path).VersionInfo
    $version = Get-VersionNumber $info.ProductVersion
    if (-not $version) { $version = Get-VersionNumber $info.FileVersion }
    return @{ Kind = 'exe'; Version = $version; ProductName = [string]$info.ProductName }
}

if (-not (Test-ShareRelativePath $Destination)) {
    throw ('"{0}" is not a path inside the Software share (for example LibreOffice\libreoffice.msi).' -f $Destination)
}
if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) { throw ('Not found: {0}' -f $Source) }
$kinds = '*.msi', '*.exe', '*.zip'
if (@($kinds | Where-Object { $Source -like $_ }).Count -eq 0) { throw 'Choose an .msi or .exe installer, or a .zip.' }
if (@($kinds | Where-Object { $Destination -like $_ }).Count -eq 0) { throw ('{0} must end in .msi, .exe or .zip.' -f $Destination) }

$root = [string]$Lab.SoftwareRoot
if (-not (Test-Path -LiteralPath $root)) { throw ('{0} does not exist. Run setup step 5 first.' -f $root) }
$target = Join-Path $root $Destination
$targetDir = Split-Path -Parent $target
$sourceFull = (Resolve-Path -LiteralPath $Source).ProviderPath
$null = New-Item -ItemType Directory -Path $targetDir -Force
$targetFull = [IO.Path]::GetFullPath($target)

if ($sourceFull -eq $targetFull) {
    Write-Host 'The chosen file is already the installer on the share; only reading its version.'
}
else {
    if ($WithFolder) {
        $sourceDir = Split-Path -Parent $sourceFull
        Write-Host ('Copying the folder {0} to {1} ...' -f $sourceDir, $targetDir)
        $robocopy = Join-Path $env:WINDIR 'System32\robocopy.exe'
        $ErrorActionPreference = 'Continue'   # robocopy reports through its exit code
        $output = & $robocopy $sourceDir $targetDir /E /R:2 /W:2 /NP /NFL /NDL /NJH 2>&1 | Out-String
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -ge 8) { throw ('Copying the folder failed (robocopy exit code {0}): {1}' -f $code, $output.Trim()) }
    }
    if (Test-Path -LiteralPath $target) {
        $previousDir = Join-Path (Join-Path $root 'Previous') (Split-Path -Parent $Destination)
        $null = New-Item -ItemType Directory -Path $previousDir -Force
        Copy-Item -LiteralPath $target -Destination (Join-Path $previousDir (Split-Path -Leaf $target)) -Force
        Write-Host ('Previous installer kept in {0}' -f $previousDir)
    }
    $temporary = $target + '.copying'
    Write-Host ('Copying {0} to {1} ...' -f $sourceFull, $target)
    Copy-Item -LiteralPath $sourceFull -Destination $temporary -Force
    Move-Item -LiteralPath $temporary -Destination $target -Force
    # Copy-Item keeps the download's date; Lab Manager shows when the file was put on the share.
    (Get-Item -LiteralPath $target).LastWriteTime = Get-Date
}

$info = Get-InstallerInfo -Path $target -SourceName (Split-Path -Leaf $sourceFull)
$item = Get-Item -LiteralPath $target
Write-Host ('{0}: version {1}, {2:N1} MB' -f $Destination, $(if ($info.Version) { $info.Version } else { 'unknown' }), ($item.Length / 1MB))
if ($info.ProductName -like 'MySQL Workbench*' -and $info.Version -and [int]($info.Version.Split('.')[0]) -ge 26) {
    # Workbench 26 runs powershell.exe at every start, which students may not run (AppLocker).
    Write-Warning ('This is MySQL Workbench {0}. Students cannot open it in the lab: it needs PowerShell, which the lab blocks for them. Use the MySQL Workbench 8.0 CE installer (mysql-workbench-community-8.0.47-winx64.msi) instead.' -f $info.Version)
}
$result = [ordered]@{
    File        = $Destination
    Version     = $info.Version
    ProductName = $info.ProductName.Trim()
    Kind        = $info.Kind
}
Write-Output ('LABINSTALLER:' + ($result | ConvertTo-Json -Compress))
