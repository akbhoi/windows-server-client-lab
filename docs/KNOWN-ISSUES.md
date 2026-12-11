# Known issues and unverified points

The PowerShell scripts were written and reviewed line by line (including by an independent
review pass), but **none of them has been executed** — they were developed where no Windows
PowerShell was available. Fixes from that review are already applied. What remains:

Done on 2026-12-05: every script parses under Windows PowerShell 5.1 and PSScriptAnalyzer
1.25.0 reports nothing with `PSScriptAnalyzerSettings.psd1`. That checks syntax and style only;
the scripts still have not been run against a server.

Confirmed on 2026-12-05: Lab Manager 1.1.1 opens on a fresh Windows Server 2025 (no Visual C++
Redistributable, no graphics driver).

## Must be checked on a real (test) setup

| Area | Point to check | Where |
|---|---|---|
| Group Policy step | GPOs, links, security filtering and the directly edited files (scripts.ini, GptTmpl.inf) appear correctly in GPMC; `gpresult /r` on a PC shows all lab GPOs | `Invoke-LabSetup.ps1` `Invoke-GroupPolicy` |
| Startup script | Runs before auto sign-in; profile reset works; software installs; log reaches `\\SERVER01\Logs$` | `Invoke-LabStartup.ps1` |
| Documents redirect | GPP registry `User Shell Folders` (`Personal`, `{F42EE2D3-…}`) takes effect at the first sign-in of a fresh profile | `Invoke-GroupPolicy` |
| AppLocker | Audit events show nothing the approved programs need; Store-app deny (publisher "CN=Microsoft Corporation…") does not break the shell | `New-LabAppLockerPolicy.ps1` |
| Web filter | `NE,<many names>` behaves as an allow-list; Khan Academy fully loads; Windows "No internet" icon does not appear | `Set-LabWebFilter.ps1` |
| NetBeans silent install | `--silent --javahome "<JDK>"` works with the current installer | `config/software.json` |
| Join this PC | `Join this PC.cmd` from a USB stick and from `\\<server IP>\Software\JoinPC`; the self-elevation (local temp copy) works; fixed IP, DNS, rename and `Add-Computer` in one go; the PC reaches the server after the restart. Only `-WhatIf` was run (on a Windows 11 PC that is not in a lab) | `Join-LabPC.ps1` |
| Veyon PC list | PCs switched on get their MAC address from the server's neighbour table (`Get-NetNeighbor` after a ping), so Veyon can wake them; switched-off PCs are added without one | `Invoke-LabSetup.ps1` `Invoke-VeyonComputers` |
| Setup wizard / install | Copy to Program Files and both shortcuts as an elevated admin; the wizard resumes after the step 1 and step 2 restarts; the desktop shortcut appears for the domain Administrator and the admin account; step 2 is ticked after signing in to the domain | `wizard.rs`, `install.rs` |
| AdGuard Home | Second server address with `SkipAsSource` is not registered in the lab zone and does not upset AD (`dcdiag /test:dns`); `dnscmd /ResetListenAddresses` + restart; the first-run API (`/control/install/configure`, `/control/dns_config` with `ratelimit` 0) on the current release; the release `checksums.txt` line format; Remove puts DNS back | `Install-LabAdGuard.ps1` |
| First-run screens | Edge opens straight to the home page; Office (LTSC 2024) shows no opt-in / privacy / sign-in dialog and Word/Excel/PowerPoint open a blank document — the privacy dialog is the least certain (`ControllerConnectedServicesEnabled` 2); LibreOffice shows no tip, what's-new dialog or update check, also on the server seat | `Invoke-GroupPolicy` |
| Wi-Fi and Bluetooth | `netsh wlan` allow filters for SSIDs read from the saved profile XML files, deny-all for others; Bluetooth devices disabled and `bthserv` disabled (Bluetooth mice/keyboards stop working). Known limit: a student can still switch the Wi-Fi radio off in Quick Settings until the next restart; PCs on a cable are not affected | `Invoke-LabStartup.ps1` |
| Installer | Built (WiX 7.0.1, 0 warnings) and its file layout checked with an administrative extract; not yet installed anywhere. To check: the .msi installs, upgrades (MajorUpgrade) and uninstalls cleanly; it replaces an exe copied there by the old "Install" button (the exe now has a version resource); Start menu and Public desktop shortcuts; the setup .exe wizard; settings in ProgramData survive an uninstall | `installer\` |
| Choosing installers | Ran on Windows 11 against a scratch share (.msi and .exe, update keeps the old file in `Previous`, `..` refused); not yet with a real LibreOffice/Office download, with `-WithFolder` on a large folder, or on the real `D:\Software` share | `Import-LabInstaller.ps1`, `installers.rs` |
| Wallpaper | Policy `WallpaperStyle` values (Center 0, Stretch 2, Fit 3, Fill 4) give the expected look; a PC shows the new picture after a restart; "Use the Windows default" shows the default again | `Set-LabWallpaper.ps1`, `Invoke-LabStartup.ps1` |
| Veyon | `authkeys list` output contains `teacher/private`; `networkobjects import … format '%name%;%host%;%mac%'` syntax; `/ApplyConfig=` with a UNC path | `Invoke-LabSetup.ps1` Veyon steps, `software.json` |
| Dedicated server | Untick "Students can also use this server", run step 8 on a server that was a seat: both DC OU links gone in GPMC, Lab Students no longer in "Allow log on locally" on the server (`secedit /export`), Administrators etc. still there, `gpupdate` on the server works; ticking it again restores the seat. Not executed (needs a domain controller); `New-LabMySqlUsers.ps1` and the helpers ran on Windows 11 for both settings | `Invoke-LabSetup.ps1` `Remove-LabServerSeat`, `Invoke-Shares` |
| Per-PC addresses | A PC with its own address in `PcAddresses` gets it from "Join this PC", shows as online on the PCs page and appears in Veyon with that address. `Join-LabPC.ps1 -WhatIf` printed the changed address on Windows 11; not yet joined for real | `Join-LabPC.ps1`, `Get-LabStatus.ps1`, Veyon step |
| Join web server | `Start-LabJoinServer.ps1` on SERVER01 (task as SYSTEM, port 80 free, firewall rule), then `irm 192.168.10.10/join \| iex` on a fresh PC: elevation prompt, join, restart; `-Stop` removes task and rule. Not executed on a server; the listener, the 404/405 answers and the bootstrap (with `Join-LabPC.ps1 -WhatIf`) ran on Windows 11 on a localhost port | `Start-LabJoinServer.ps1`, `Invoke-LabJoinServer.ps1` |
| Join this PC checks | Ran with `-WhatIf` on Windows 11 (answers scripted): confirm Y/N, typing a number again, address in use (router) stops or asks again, name found in DNS warns, no input stops. Not executed: an in-use PC that ignores ping (ARP check), the name check right before joining, and the switch back to the router's address when setting the fixed address fails (needs a spare PC) | `Join-LabPC.ps1` |
| RapidTyping classroom | `-Step RapidTyping` before and after installing RapidTyping into `D:\RapidTyping` with "Multi-user installation"; icacls (`/inheritance:r`, `/remove:g` when the group has no entry yet, `(OI)(IO)M` + `(CI)(IO)M`, `/deny (WD,AD,WEA,WA,DE)` on each .exe/.dll); students can sign in to RapidTyping from `\\SERVER01\RapidTyping` and their results are saved there; AppLocker allows the UNC path rule (short and full server name) in enforce mode; no "Open File - Security Warning" when starting it from the share; shortcut on the PCs after a restart and on the server seat. **Biggest unknown:** where RapidTyping writes in multi-user mode. If it must create new files next to `RapidTyping.exe` (not only change existing ones or write into subfolders), students get "access denied" and the root folder needs `(OI)(CI)M` for them, which would let a student place a DLL that RapidTyping loads. Not executed anywhere | `Invoke-LabSetup.ps1` `Invoke-RapidTyping`, `New-LabAppLockerPolicy.ps1`, `Invoke-LabStartup.ps1` |

## Unverified details noted in review (low risk, not changed)

- `Start-Process -Wait` in PS 5.1 can also wait for an installer's child processes; an installer
  that leaves a long-running child could delay the startup script.
- `New-NetIPAddress -DefaultGateway` can fail with "already exists" if a persistent default route
  survives `Remove-NetRoute` (only if the old gateway was set statically).
- The auto-logon `DefaultPassword` is stored readable in SYSVOL (Group Policy Preferences). By
  design for the low-privilege student account; never reuse that password.

## Not built yet / ideas

- The Word guide (version 2.3) describes Lab Manager and its wizard in section 1.8, the lab
  without DHCP (fixed PC addresses, Join this PC), AdGuard Home (13.4), the first-run policies and
  the wallpaper (8.1, 8.2) and the Wi-Fi/Bluetooth lock (8.4, 9.2, A.1); the phases themselves
  describe the manual method.
- Editing the Edge home page and Office settings from the app UI (currently lab.json / step).
- Progress per PC for Windows updates in the PCs tab (now: Maintenance → "Show update progress").
