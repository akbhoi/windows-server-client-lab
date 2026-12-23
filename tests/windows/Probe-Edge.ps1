# Temporary: how a full-screen Edge can be kept below a strip.
param([string]$Pictures = 'probe')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Threading; using System.Runtime.InteropServices;
public static class P {
    public delegate bool Each(IntPtr h, IntPtr p);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SetWindowLongPtr(IntPtr h, int i, IntPtr v);
    [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SetParent(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
    public static string Text(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); return s.ToString(); }
    public static string Of(IntPtr h) { Rect r; GetWindowRect(h, out r); return r.L + "," + r.T + "," + r.R + "," + r.B; }
    public static IntPtr Find(string part, string cls) {
        IntPtr f = IntPtr.Zero;
        EnumWindows((h, p) => { var c = new StringBuilder(64); GetClassName(h, c, 64);
            if (IsWindowVisible(h) && Text(h).Contains(part) && (cls == "" || c.ToString() == cls)) { f = h; return false; } return true; }, IntPtr.Zero);
        return f;
    }
    public static void HideAll() { EnumWindows((h, p) => { if (IsWindowVisible(h) && Text(h).Length > 0) ShowWindow(h, 0); return true; }, IntPtr.Zero); }
    public static string All() { var a = new StringBuilder(); EnumWindows((h, p) => { if (IsWindowVisible(h) && Text(h).Length > 0) a.AppendFormat("      {0} | {1} | {2:X8}\r\n", Text(h), Of(h), GetWindowLong(h, -16)); return true; }, IntPtr.Zero); return a.ToString(); }
    static volatile bool on; static Thread t; static StringBuilder log;
    // Notes each change of place and title; with chase it puts the window back every 300 ms.
    public static void Watch(IntPtr h, bool chase, int strip, int w, int b) {
        on = true; log = new StringBuilder(); var clock = System.Diagnostics.Stopwatch.StartNew();
        t = new Thread(() => { string was = ""; long next = 0;
            while (on) {
                string now = Of(h) + " | " + Text(h).Split('[')[0];
                if (now != was) { log.AppendFormat("      {0,6} ms {1}\r\n", clock.ElapsedMilliseconds, now); was = now; }
                if (chase && clock.ElapsedMilliseconds > next) { next += 300; Rect r; GetWindowRect(h, out r); if (r.T != strip) SetWindowPos(h, IntPtr.Zero, 0, strip, w, b - strip, 0x4000 | 4 | 0x10 | 0x400); }
                Thread.Sleep(5);
            } });
        t.Start();
    }
    public static void Mark(string s) { lock (log) log.AppendFormat("      -- {0}\r\n", s); }
    public static string Stop() { on = false; t.Join(); return log.ToString(); }
    public static void Click(int x, int y) {
        SetCursorPos(x + 9, y - 9); Thread.Sleep(150); SetCursorPos(x, y); Thread.Sleep(300);
        mouse_event(2, 0, 0, 0, IntPtr.Zero); Thread.Sleep(80); mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }
}
'@
$Pictures = (New-Item -ItemType Directory -Path $Pictures -Force).FullName
$S = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$hostExe = Join-Path $Pictures 'host.exe'
Add-Type -OutputType WindowsApplication -OutputAssembly $hostExe -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
public static class H { [System.STAThread] public static void Main() {
    var f = new System.Windows.Forms.Form(); f.Text = "Strip host"; f.FormBorderStyle = 0; f.StartPosition = 0; f.BackColor = System.Drawing.Color.White;
    f.Bounds = System.Windows.Forms.Screen.PrimaryScreen.Bounds; System.Windows.Forms.Application.Run(f); } }
'@
[P]::HideAll()
$server = Start-Process -FilePath python -ArgumentList ('"{0}" none' -f (Join-Path $PSScriptRoot 'fake_server.py')) -PassThru -WindowStyle Hidden
$edge = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application\msedge.exe'
$strip = 39
$placed = { param($h, $flags) $null = [P]::SetWindowPos($h, [IntPtr]::Zero, 0, $strip, $S.Width, $S.Height - $strip, $flags) }
$ways = [ordered]@{
    'untouched' = { param($h, $o) }
    'placed once' = { param($h, $o) & $placed $h 0x414 }
    'chased' = { param($h, $o) & $placed $h 0x414 }
    'owned popup' = { param($h, $o)
        $null = [P]::SetWindowLongPtr($h, -16, [IntPtr]([int64][P]::GetWindowLong($h, -16) -bor 0x80000000L))
        $null = [P]::SetWindowLongPtr($h, -8, $o)
        & $placed $h 0x14 }
    'child' = { param($h, $o)
        $null = [P]::SetWindowLongPtr($h, -16, [IntPtr]([int64][P]::GetWindowLong($h, -16) -bor 0x40000000L))
        $null = [P]::SetParent($h, $o)
        & $placed $h 0x14 }
}
$n = 0
foreach ($way in $ways.Keys) {
    $n++
    Write-Host ('=== {0}' -f $way)
    $hostProcess = Start-Process -FilePath $hostExe -PassThru
    Start-Sleep -Seconds 2
    $o = [P]::Find('Strip host', '')
    $p = Start-Process -FilePath $edge -PassThru -ArgumentList @('--kiosk', 'http://localhost:8471/one', '--edge-kiosk-type=fullscreen', '--no-first-run', ('"--user-data-dir={0}"' -f (Join-Path $env:TEMP "probe$n")))
    $h = [IntPtr]::Zero
    for ($i = 0; $i -lt 80 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 250; $h = [P]::Find('Test page one', 'Chrome_WidgetWin_1') }
    if ($h -eq [IntPtr]::Zero) { Write-Host 'no Edge'; continue }
    Start-Sleep -Seconds 3
    & $ways[$way] $h $o
    [P]::Watch($h, ($way -eq 'chased'), $strip, $S.Width, $S.Height)
    Start-Sleep -Seconds 1
    foreach ($c in 1..2) { [P]::Mark("click $c"); [P]::Click($S.Width / 2, $S.Height / 2); Start-Sleep -Seconds 3 }
    [P]::Mark('host in front, then Edge'); $null = [P]::SetForegroundWindow($o); Start-Sleep -Seconds 1; $null = [P]::SetForegroundWindow($h); Start-Sleep -Seconds 1
    [P]::Mark('Ctrl+T, Ctrl+N, letter a'); foreach ($k in '^t', '^n', 'a') { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Seconds 1 }
    Write-Host ([P]::Stop())
    Write-Host ([P]::All())
    Stop-Process -Id $p.Id, $hostProcess.Id -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
}
Stop-Process -Id $server.Id -Force
