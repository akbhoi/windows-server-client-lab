<#
.SYNOPSIS
    Starts Lab Client on this PC the way "Start in Lab Client" does and checks what is on the screen.

.DESCRIPTION
    Runs the startup script's own functions (install, spare copy, home screen), closes
    Explorer, starts the policy's command and follows the windows through the school screen, a class, a
    full-screen practical and the Windows desktop.
    It writes to Program Files, the Start menu and HKLM and closes the desktop, so it runs only
    on a throwaway PC: GitHub's Windows machine, or with -ThrowawayPc on a test VM.
#>
param(
    [Parameter(Mandatory)][string]$LabClient,
    [Parameter(Mandatory)][string]$Pictures,
    [switch]$ThrowawayPc
)
$ErrorActionPreference = 'Stop'
if (-not $ThrowawayPc -and $env:GITHUB_ACTIONS -ne 'true') { throw 'This test changes the PC it runs on. Use a test VM and -ThrowawayPc.' }
. (Join-Path $PSScriptRoot 'TestLab.ps1')
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    public delegate bool Each(IntPtr h, IntPtr p);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, IntPtr title);
    public static IntPtr Taskbar() { return FindWindow("Shell_TrayWnd", IntPtr.Zero); }
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
    public static IntPtr Find(string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, p) => {
            var s = new StringBuilder(256); GetWindowText(h, s, 256);
            if (s.ToString() == title && IsWindowVisible(h)) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    // A website's window: the visible Edge window with this in its title.
    public static IntPtr Edge(string part) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, p) => {
            var c = new StringBuilder(64); GetClassName(h, c, 64);
            var s = new StringBuilder(256); GetWindowText(h, s, 256);
            if (c.ToString() == "Chrome_WidgetWin_1" && IsWindowVisible(h) && s.ToString().Contains(part)) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static int Order(IntPtr window) {
        int i = 0, at = -1;
        EnumWindows((h, p) => { if (h == window) { at = i; return false; } i++; return true; }, IntPtr.Zero);
        return at;
    }
    // The PC's own open windows (GitHub's console) would have buttons in the bar too.
    public static void HideAll() {
        EnumWindows((h, p) => {
            var s = new StringBuilder(256); GetWindowText(h, s, 256);
            if (IsWindowVisible(h) && s.Length > 0) ShowWindow(h, 0);
            return true;
        }, IntPtr.Zero);
    }
    public static string All() {
        var all = new StringBuilder();
        EnumWindows((h, p) => {
            var s = new StringBuilder(256); GetWindowText(h, s, 256);
            if (IsWindowVisible(h) && s.Length > 0) { var r = Of(h); all.AppendFormat("  {0} | {1},{2},{3},{4} | minimised {5} | on top {6} | front {7} | process {8} | style {9:X8} {10:X8}\r\n", s, r.Left, r.Top, r.Right, r.Bottom, IsIconic(h), OnTop(h), GetForegroundWindow() == h, Pid(h), GetWindowLong(h, -16), GetWindowLong(h, -20)); }
            return true;
        }, IntPtr.Zero);
        return all.ToString();
    }
    public static int Pid(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return (int)p; }
    public static Rect Of(IntPtr h) { Rect r; GetWindowRect(h, out r); return r; }
    // Minimise and Maximise in the title bar (Close needs neither).
    public static bool HasBoxes(IntPtr h) { return (GetWindowLong(h, -16) & 0x30000) != 0; }
    public static bool OnTop(IntPtr h) { return (GetWindowLong(h, -20) & 8) != 0; }
    public static void Click(int x, int y) {
        // From next to it, as a hand does: a pointer that is there already sends no movement.
        SetCursorPos(x + 9, y - 9); System.Threading.Thread.Sleep(150);
        SetCursorPos(x, y); System.Threading.Thread.Sleep(300);
        mouse_event(2, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(80); mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }
}
'@

function Wait-For {
    param([Parameter(Mandatory)][scriptblock]$Until, [int]$Seconds = 15)
    $end = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $end) {
        if (& $Until) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}
function Save-Picture {
    param([Parameter(Mandatory)][string]$Name)
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size
    $bitmap = New-Object System.Drawing.Bitmap($size.Width, $size.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen(0, 0, 0, 0, $size)
        $bitmap.Save((Join-Path $Pictures ($Name + '.png')), [System.Drawing.Imaging.ImageFormat]::Png)
    }
    catch { Write-Host ('no picture {0}: {1}' -f $Name, $_.Exception.Message) }   # pictures are extra, not a check
    finally { $graphics.Dispose(); $bitmap.Dispose() }
}
function Test-Taskbar { return [Win]::IsWindowVisible([Win]::Taskbar()) }
function Get-Client { return [Win]::Find('Lab Client') }
function Test-CoversScreen {
    param([IntPtr]$Window = (Get-Client))
    $r = [Win]::Of($Window)
    return ($r.Left -le 0 -and $r.Top -le 0 -and $r.Right -ge $Screen.Width -and $r.Bottom -ge $Screen.Height)
}
function Get-Pixel {
    param([Parameter(Mandatory)][int]$X, [Parameter(Mandatory)][int]$Y)
    $bitmap = New-Object System.Drawing.Bitmap(1, 1)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($X, $Y, 0, 0, $bitmap.Size)
        $c = $bitmap.GetPixel(0, 0)
        return '{0:X2}{1:X2}{2:X2}' -f $c.R, $c.G, $c.B
    }
    finally { $graphics.Dispose(); $bitmap.Dispose() }
}
function Set-Reply {
    param([hashtable]$Activity, [string]$Show = 'Class')
    $reply = @{ Screen = $Show; Pc = 'LAB-01'; Server = 'SERVER01'; Sections = @('9 A', '9 B'); ClassSizes = @{ '9 A' = 40 } }
    if ($Activity) { $reply.Activity = $Activity }
    [IO.File]::WriteAllText($ReplyFile, (ConvertTo-Json -InputObject $reply -Depth 5))
}
function Start-FakeServer {
    return Start-Process -FilePath python -ArgumentList ('"{0}" "{1}"' -f (Join-Path $PSScriptRoot 'fake_server.py'), $ReplyFile) -PassThru -WindowStyle Hidden
}

$Pictures = (New-Item -ItemType Directory -Path $Pictures -Force).FullName
$Screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
Write-Host ('Screen {0} x {1}, session {2}' -f $Screen.Width, $Screen.Height, (Get-Process -Id $PID).SessionId)
$files = Join-Path $env:SystemDrive 'LabTestFiles'
$root = New-TestLab -Settings @{ ServerName = 'localhost'; SchoolName = 'Green Valley School'; StudentFiles = $files
    HomeWebsites = @(@{ Name = 'Test site'; Url = 'http://localhost:8471/one' }) }
$ReplyFile = Join-Path $root 'reply.json'
$null = New-Item -ItemType Directory -Path $files -Force
Set-Content -LiteralPath (Join-Path $files 'English essay.txt') -Value 'x'

# --- The startup script's part --------------------------------------------------------
# A small program in an allowed folder, with a shortcut that sorts first.
$programDir = Join-Path $env:ProgramFiles 'LibreOffice\program'
$null = New-Item -ItemType Directory -Path $programDir -Force
$program = Join-Path $programDir 'lab-test.exe'
Add-Type -OutputType WindowsApplication -OutputAssembly $program -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
public static class P { [System.STAThread] public static void Main(string[] a) {
    var f = new System.Windows.Forms.Form(); f.Text = a.Length > 0 ? a[0] : "Lab test program"; f.Width = 500; f.Height = 300;
    System.Windows.Forms.Application.Run(f); } }
'@
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'AAA Lab test.lnk'))
$link.TargetPath = $program
$link.Save()

. (Join-Path (Join-Path $root 'Scripts') 'LabCommon.ps1')
$LabConfigDir = Join-Path $root 'Config'
# Only the test's own program, so the website's button has a known place.
[IO.File]::WriteAllText((Join-Path $LabConfigDir 'allowed-programs.json'), '{ "AllowedProgramFolders": ["%PROGRAMFILES%\\LibreOffice\\*"], "DisabledProgramFolders": [] }')
$WebsiteY = 445
. (Import-StartupFunction -Root $root)
function Write-Log { param([string]$Message) Write-Host ('log     {0}' -f $Message) }
$Lab = Get-LabConfig
$Share = Join-Path $root 'Share'
$null = New-Item -ItemType Directory -Path (Join-Path $Share 'LabClient') -Force
Copy-Item -LiteralPath $LabClient -Destination (Join-Path $Share 'LabClient\lab-client.exe')
# A logo of one colour, twice as wide as high.
$logo = New-Object System.Drawing.Bitmap(400, 200)
$graphics = [System.Drawing.Graphics]::FromImage($logo)
$graphics.Clear([System.Drawing.Color]::FromArgb(0x33, 0x66, 0xCC))
$graphics.Dispose()
$logo.Save((Join-Path $Share 'LabClient\logo.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$logo.Dispose()
Save-LabClientStartPc -Names @($env:COMPUTERNAME)

$installed = Join-Path $env:ProgramFiles 'Lab Client\lab-client.exe'
$spare = Join-Path $env:ProgramFiles 'Lab Client\Spare\lab-client.exe'
Install-LabClient
Confirm-LabClientStart
Test-That 'Lab Client and its spare copy are installed' ((Test-Path -LiteralPath $installed) -and (Test-Path -LiteralPath $spare))
Remove-Item -LiteralPath $installed
Confirm-LabClientStart
Test-That 'a missing Lab Client comes back from the spare copy' (Test-Path -LiteralPath $installed)
$winlogon = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
Rename-Item -LiteralPath (Split-Path -Parent $installed) -NewName 'Lab Client away'
$stopped = $false
try { Confirm-LabClientStart } catch { $stopped = $true }   # the error is what is tested
Test-That 'without any copy automatic sign-in is turned off' ($stopped -and (Get-ItemProperty -LiteralPath $winlogon).AutoAdminLogon -eq '0')
Rename-Item -LiteralPath (Join-Path $env:ProgramFiles 'Lab Client away') -NewName 'Lab Client'
Update-LabHome
$homeFile = Join-Path $env:ProgramFiles 'Lab Client\home.json'
$homeInfo = Get-Content -LiteralPath $homeFile -Raw -Encoding UTF8 | ConvertFrom-Json
Write-Host ('programs: {0}' -f (@($homeInfo.Programs | ForEach-Object { $_.Name }) -join ', '))
Test-That 'the home screen lists the program with its picture' ($homeInfo.Programs[0].Name -eq 'AAA Lab test' -and $homeInfo.Programs[0].Icon)
Test-That 'the home screen lists the website, and Edge is not a program' ($homeInfo.Websites[0].Url -eq 'http://localhost:8471/one' -and
    @($homeInfo.Programs | Where-Object { $_.Name -like '*Edge*' }).Count -eq 0)
Test-That 'the school name is there' ($homeInfo.SchoolName -eq 'Green Valley School')

# --- The policy's command ---------------------------------------------------------------
& (Join-Path (Join-Path $root 'Scripts') 'Set-LabClientStart.ps1') -Mode On -ComputerName 'LAB-01' 3>$null
$command = $FakeAd.Values['HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System\Shell']
Write-Host $command
Set-ItemProperty -LiteralPath $winlogon -Name 'AutoRestartShell' -Value 0 -Type DWord
Get-Process -Name explorer -ErrorAction SilentlyContinue | Stop-Process -Force
[Win]::HideAll()
if ($command -notmatch '^"([^"]+)" (.+)$') { throw 'The shell command is not a quoted path with options.' }
$server = $null
$helper = Start-Process -FilePath $Matches[1] -ArgumentList $Matches[2] -PassThru
try {
    Test-That 'Lab Client opens' (Wait-For { (Get-Client) -ne [IntPtr]::Zero } 40)
    Test-That 'it covers the screen while it waits for the server' (Wait-For { Test-CoversScreen })
    Test-That 'it is on top while it waits' (Wait-For { [Win]::OnTop((Get-Client)) })
    Test-That 'the school logo is in the middle' (Wait-For { (Get-Pixel -X ($Screen.Width / 2) -Y ($Screen.Height / 3)) -eq '3366CC' })
    Start-Sleep -Seconds 1; Save-Picture '1-connecting'

    Set-Reply -Show School
    $server = Start-FakeServer
    Start-Sleep -Seconds 8
    Test-That 'the school screen stays until a class starts' ([Win]::OnTop((Get-Client)) -and (Test-CoversScreen))
    $null = Start-Process -FilePath $program -ArgumentList '"Early program"'
    Test-That 'a program that opens behind the school screen is minimised' (Wait-For { $w = [Win]::Find('Early program'); $w -ne [IntPtr]::Zero -and [Win]::IsIconic($w) })
    Save-Picture '1-school'
    Get-Process -Name lab-test | Stop-Process -Force

    Set-Reply
    Test-That 'the home screen comes when the class starts' (Wait-For { -not [Win]::OnTop((Get-Client)) } 20)
    Start-Sleep -Seconds 1; Save-Picture '2-home'

    # The first tile: a program over the whole screen, with only Close.
    $side = [Math]::Max(24, ($Screen.Width - 1100) / 2)
    [Win]::Click($side + 74, 235)
    Test-That 'a click on the tile starts the program' (Wait-For { [Win]::Find('Lab test program') -ne [IntPtr]::Zero } 20)
    $window = [Win]::Find('Lab test program')
    Test-That 'the program covers the whole screen' (Wait-For { Test-CoversScreen -Window $window }) ([Win]::All())
    Test-That 'it has no Minimise and Maximise' (Wait-For { -not [Win]::HasBoxes($window) })
    Test-That 'it is in front of Lab Client' (Wait-For { [Win]::Order($window) -lt [Win]::Order((Get-Client)) })
    Start-Sleep -Seconds 1; Save-Picture '3-program'
    $null = [Win]::ShowWindow($window, 6)
    Test-That 'a minimised program comes back' (Wait-For { -not [Win]::IsIconic($window) -and (Test-CoversScreen -Window $window) })
    Start-Sleep -Seconds 1
    [Win]::Click($Screen.Width - 20, 10)
    Test-That 'its Close button shows the home screen' (Wait-For { [Win]::Find('Lab test program') -eq [IntPtr]::Zero })

    # The website: Edge without tabs over the whole screen. The page has one colour, so any
    # tab, address bar or title bar shows as another colour at the top.
    Start-Sleep -Seconds 1
    [Win]::Click($side + 74, $WebsiteY)
    Test-That 'a click on the website opens Edge' (Wait-For { [Win]::Edge('Test page one') -ne [IntPtr]::Zero } 40) ([Win]::All())
    $site = [Win]::Edge('Test page one')
    Test-That 'it covers the whole screen' (Wait-For { Test-CoversScreen -Window $site }) ([Win]::All())
    Write-Host ('Lab Client is process {0}; Edge:' -f [Win]::Pid((Get-Client)))
    Get-CimInstance -ClassName Win32_Process -Filter "Name = 'msedge.exe'" | Where-Object { $_.CommandLine -notlike '*--type=*' } |
        ForEach-Object { Write-Host ('  {0}, started by {1}: {2}' -f $_.ProcessId, $_.ParentProcessId, $_.CommandLine) }
    Test-That 'it has a Close button in the corner' (Wait-For { (Get-Pixel -X ($Screen.Width - 40) -Y 6) -eq '1E293B' }) (Get-Pixel -X ($Screen.Width - 40) -Y 6)
    Test-That 'it has no tabs and no address bar' (Wait-For { (Get-Pixel -X 30 -Y 6) -eq '3366CC' }) (Get-Pixel -X 30 -Y 6)
    Save-Picture '3-website'
    [Win]::Click($Screen.Width / 2, $Screen.Height / 2)
    Test-That 'a link to a new tab stays without tabs' (Wait-For { (Get-Pixel -X 30 -Y 6) -eq 'CC6633' }) ([Win]::All())
    [System.Windows.Forms.SendKeys]::SendWait('^n'); Start-Sleep -Seconds 2
    [System.Windows.Forms.SendKeys]::SendWait('^t'); Start-Sleep -Seconds 2
    Write-Host ('After Ctrl+N and Ctrl+T:{0}{1}' -f [Environment]::NewLine, [Win]::All())
    Save-Picture '3-website-keys'
    [Win]::Click($Screen.Width - 23, 16)
    Test-That 'the Close button in the corner closes the website' (Wait-For { [Win]::Edge('') -eq [IntPtr]::Zero } 20) ([Win]::All())
    Start-Sleep -Seconds 1; Save-Picture '3-home-after-website'
    [Win]::Click($side + 74, 235)
    Test-That 'then a program can be opened again' (Wait-For { [Win]::Find('Lab test program') -ne [IntPtr]::Zero } 20)
    $window = [Win]::Find('Lab test program')
    Test-That 'it covers the whole screen too' (Wait-For { Test-CoversScreen -Window $window })

    # A full-screen practical.
    Set-Reply -Activity @{ Id = '2026-12-22_104000_Sheet-3'; Title = 'Spreadsheet 3'; Extension = 'ods'; Locked = $true }
    Test-That 'the check-in comes on top' (Wait-For { [Win]::OnTop((Get-Client)) } 20)
    Test-That 'the open program is minimised' (Wait-For { [Win]::IsIconic($window) })
    $null = Start-Process -FilePath $program -ArgumentList '"Late program"'
    Test-That 'a program that opens late is minimised' (Wait-For { $w = [Win]::Find('Late program'); $w -ne [IntPtr]::Zero -and [Win]::IsIconic($w) })
    Test-That 'the check-in covers the whole screen' (Test-CoversScreen)
    Test-That 'the practical is kept on the PC' (Test-Path -LiteralPath (Join-Path $files '.lab-client.json'))
    Save-Picture '4-check-in'

    # Lab Client is ended while the server is off.
    Stop-Process -Id $server.Id -Force; $server = $null
    $old = [Win]::Pid((Get-Client))
    Stop-Process -Id $old -Force
    Test-That 'Lab Client starts again by itself' (Wait-For { $c = Get-Client; $c -ne [IntPtr]::Zero -and [Win]::Pid($c) -ne $old } 30)
    Test-That 'it covers the screen again' (Wait-For { (Test-CoversScreen) -and [Win]::OnTop((Get-Client)) } 20)
    Start-Sleep -Seconds 2; Save-Picture '5-after-restart-server-off'

    Set-Reply
    $server = Start-FakeServer
    Test-That 'the home screen comes back after the practical' (Wait-For { -not [Win]::OnTop((Get-Client)) } 25)
    Test-That 'the kept practical is forgotten' (Wait-For { -not (Test-Path -LiteralPath (Join-Path $files '.lab-client.json')) })
    Test-That 'no program was closed' (@(Get-Process -Name lab-test).Count -eq 2)
    $both = @('Lab test program', 'Late program')
    Test-That 'the programs from before the practical are back, over the whole screen' (Wait-For { @($both | Where-Object { [Win]::IsIconic([Win]::Find($_)) -or -not (Test-CoversScreen -Window ([Win]::Find($_))) }).Count -eq 0 })
    Start-Sleep -Seconds 1; Save-Picture '6-programs-again'
    [Win]::Click($Screen.Width - 20, 10); Start-Sleep -Seconds 2
    [Win]::Click($Screen.Width - 20, 10)
    Test-That 'closing them one after the other shows the home screen' (Wait-For { @($both | Where-Object { [Win]::Find($_) -ne [IntPtr]::Zero }).Count -eq 0 })
    Start-Sleep -Seconds 1; Save-Picture '7-home-again'

    # The Windows desktop, which this PC started without, and back.
    Test-That 'there is no desktop yet' ([Win]::Taskbar() -eq [IntPtr]::Zero)
    Set-Reply -Show Desktop
    Test-That 'the Windows desktop comes with its taskbar' (Wait-For { Test-Taskbar } 40)
    Test-That 'Lab Client is hidden' (Wait-For { (Get-Client) -eq [IntPtr]::Zero }) ([Win]::All())
    Start-Sleep -Seconds 10; Save-Picture '8-desktop'
    Test-That 'it stays hidden, and no second one runs' ((Get-Client) -eq [IntPtr]::Zero -and @(Get-Process -Name lab-client).Count -eq 2) ([Win]::All())
    $null = Start-Process -FilePath $program -ArgumentList '"Desktop program"'
    Test-That 'a program keeps its title bar buttons there' (Wait-For { $w = [Win]::Find('Desktop program'); $w -ne [IntPtr]::Zero -and [Win]::HasBoxes($w) })
    Set-Reply -Show School
    Test-That 'the school screen covers the desktop' (Wait-For { (Get-Client) -ne [IntPtr]::Zero -and [Win]::OnTop((Get-Client)) -and (Test-CoversScreen) } 20) ([Win]::All())
    Test-That 'the taskbar is hidden' (Wait-For { -not (Test-Taskbar) })
    Test-That 'the open program is minimised behind it' (Wait-For { [Win]::IsIconic([Win]::Find('Desktop program')) })
    Start-Sleep -Seconds 1; Save-Picture '9-school-again'
    Set-Reply
    Test-That 'the class shows the open program over the whole screen' (Wait-For { -not [Win]::IsIconic([Win]::Find('Desktop program')) -and (Test-CoversScreen -Window ([Win]::Find('Desktop program'))) } 20) ([Win]::All())
    Test-That 'still without the taskbar' (-not (Test-Taskbar))
    Start-Sleep -Seconds 1; Save-Picture '10-class-over-desktop'
    if ($TestFailures.Count -gt 0) { Write-Host ('Windows at the end, the front one first:{0}{1}' -f [Environment]::NewLine, [Win]::All()) }
}
finally {
    Stop-Process -Id $helper.Id -Force -ErrorAction SilentlyContinue
    Get-Process -Name lab-client, lab-test -ErrorAction SilentlyContinue | Stop-Process -Force
    if ($server) { Stop-Process -Id $server.Id -Force }
}
Complete-Test
