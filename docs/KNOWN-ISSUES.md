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
| Workbench seat connection | After a restart, MySQL Workbench on LAB-07 shows "My database (lab07)" (server IP, port 3306, default schema lab07, no saved password); clicking it asks for the password and `password` connects. The file is `connections.xml` in the Default profile (`C:\Users\Default\AppData\Roaming\MySQL\Workbench`), copied into the new student profile at sign-in. Format taken from saved files of Workbench 8.0 and the Workbench manual (settings in `%AppData%\MySQL\Workbench`); helpers run under PowerShell 7 on Linux only. If MySQL's `validate_password` component is on, `password` is rejected and step 6 fails | `LabCommon.ps1` `Set-LabWorkbenchConnection`, `Invoke-LabStartup.ps1`, `New-LabMySqlUsers.ps1` |
| Documents redirect | GPP registry `User Shell Folders` (`Personal`, `{F42EE2D3-…}`) takes effect at the first sign-in of a fresh profile | `Invoke-GroupPolicy` |
| AppLocker | Audit events show nothing the approved programs need; Store-app deny (publisher "CN=Microsoft Corporation…") does not break the shell | `New-LabAppLockerPolicy.ps1` |
| Web filter | `NE,<many names>` behaves as an allow-list; Khan Academy fully loads; Windows "No internet" icon does not appear | `Set-LabWebFilter.ps1` |
| NetBeans silent install | `--silent --javahome "<JDK>"` works with the current installer | `config/software.json` |
| Join this PC | `Join this PC.cmd` from a USB stick and from `\\<server IP>\Software\JoinPC`; the self-elevation (local temp copy) works; fixed IP, DNS, rename and `Add-Computer` in one go; the PC reaches the server after the restart. Only `-WhatIf` was run (on a Windows 11 PC that is not in a lab) | `Join-LabPC.ps1` |
| Veyon PC list | PCs switched on get their MAC address from the server's neighbour table (`Get-NetNeighbor` after a ping), so Veyon can wake them; switched-off PCs are added without one | `Invoke-LabSetup.ps1` `Invoke-VeyonComputers` |
| Setup wizard / install | Copy to Program Files and both shortcuts as an elevated admin; the wizard resumes after the step 1 and step 2 restarts; the desktop shortcut appears for the domain Administrator and the admin account; step 2 is ticked after signing in to the domain | `wizard.rs`, `install.rs` |
| AdGuard Home | Second server address with `SkipAsSource` is not registered in the lab zone and does not upset AD (`dcdiag /test:dns`); `dnscmd /ResetListenAddresses` + restart; the first-run API (`/control/install/configure`, `/control/dns_config` with `ratelimit` 0) on the current release; the release `checksums.txt` line format; Remove puts DNS back | `Install-LabAdGuard.ps1` |
| First-run screens | Edge opens straight to the home page; Office (LTSC 2024) shows no opt-in / privacy / sign-in dialog and Word/Excel/PowerPoint open a blank document — the privacy dialog is the least certain (`ControllerConnectedServicesEnabled` 2); LibreOffice shows no tip, what's-new dialog or update check, also on the server seat | `Invoke-GroupPolicy` |
| Installed-apps check | The startup script reads the uninstall keys with .NET (`Get-InstalledApp`) instead of `Get-ItemProperty`, so the broken `NoModify` value the NetBeans installer writes no longer stops every software check with "Specified cast is not valid"; on a PC with NetBeans each app shows `OK` again and `Remove` still finds MSI and EXE entries. Bluetooth devices that refuse to turn off are now a WARNING when the device is still on, and nothing when it went off with its radio. Parsed under PowerShell 7.7 on Linux; not executed on Windows | `Invoke-LabStartup.ps1` |
| Wi-Fi and Bluetooth | `netsh wlan` allow filters for SSIDs read from the saved profile XML files, deny-all for others; Bluetooth devices disabled and `bthserv` disabled (Bluetooth mice/keyboards stop working). Known limit: a student can still switch the Wi-Fi radio off in Quick Settings until the next restart; PCs on a cable are not affected | `Invoke-LabStartup.ps1` |
| Installer | Built (WiX 7.0.1, 0 warnings) and its file layout checked with an administrative extract; not yet installed anywhere. To check: the .msi installs, upgrades (MajorUpgrade) and uninstalls cleanly; it replaces an exe copied there by the old "Install" button (the exe now has a version resource); Start menu and Public desktop shortcuts; the setup .exe wizard; settings in ProgramData survive an uninstall | `installer\` |
| Choosing installers | Ran on Windows 11 against a scratch share (.msi and .exe, update keeps the old file in `Previous`, `..` refused); not yet with a real LibreOffice/Office download, with `-WithFolder` on a large folder, or on the real `D:\Software` share | `Import-LabInstaller.ps1`, `installers.rs` |
| Wallpaper | Policy `WallpaperStyle` values (Center 0, Stretch 2, Fit 3, Fill 4) give the expected look; a PC shows the new picture after a restart; "Use the Windows default" shows the default again | `Set-LabWallpaper.ps1`, `Invoke-LabStartup.ps1` |
| Veyon | `authkeys list` output contains `teacher/private`; `authkeys setaccessgroup teacher/private "LAB\Lab Teachers"` lets a non-elevated Veyon Master read the key (after labadmin signs in again); `networkobjects import … format '%name%;%host%;%mac%'` syntax; `/ApplyConfig=` with a UNC path | `Invoke-LabSetup.ps1` Veyon steps, `software.json` |
| Dedicated server | Untick "Students can also use this server", run step 8 on a server that was a seat: both DC OU links gone in GPMC, Lab Students no longer in "Allow log on locally" on the server (`secedit /export`), Administrators etc. still there, `gpupdate` on the server works; ticking it again restores the seat. Not executed (needs a domain controller); `New-LabMySqlUsers.ps1` and the helpers ran on Windows 11 for both settings | `Invoke-LabSetup.ps1` `Remove-LabServerSeat`, `Invoke-Shares` |
| Per-PC addresses | A PC with its own address in `PcAddresses` gets it from "Join this PC", shows as online on the PCs page and appears in Veyon with that address. `Join-LabPC.ps1 -WhatIf` printed the changed address on Windows 11; not yet joined for real | `Join-LabPC.ps1`, `Get-LabStatus.ps1`, Veyon step |
| Join web server | `Start-LabJoinServer.ps1` on SERVER01 (task as SYSTEM, port 80 free, firewall rule), then `irm 192.168.10.10/join \| iex` on a fresh PC: elevation prompt, join, restart; `-Stop` removes task and rule. Not executed on a server; the listener, the 404/405 answers and the bootstrap (with `Join-LabPC.ps1 -WhatIf`) ran on Windows 11 on a localhost port | `Start-LabJoinServer.ps1`, `Invoke-LabJoinServer.ps1` |
| Join this PC checks | Ran with `-WhatIf` on Windows 11 (answers scripted): confirm Y/N, typing a number again, address in use (router) stops or asks again, name found in DNS warns, no input stops. Not executed: an in-use PC that ignores ping (ARP check), the name check right before joining, and the switch back to the router's address when setting the fixed address fails (needs a spare PC) | `Join-LabPC.ps1` |
| Check what is set up | `Get-LabSetupState.ps1` on a server at different stages (before the domain, after step 5, after step 8, with PCs joined): each step's result and detail are right, no step is reported done too early, the `LABCHECK:` line parses (one PC outside the OU = a plain string in PS 5.1 JSON, handled by the app). Only the result parsing ran (unit test); the script was parsed under PowerShell 7.7 on Linux, never run on Windows | `Get-LabSetupState.ps1`, `wizard.rs` |
| Web filter mode on the Websites page | `Set-LabWebFilter.ps1 -Mode Show` on a server with the allow-list on, the block-list on and the filter off: the `LABFILTER:` line names the right mode and domain count. Assumes the policy's `Criteria` items have `CriteriaType` and `Criteria` properties (DnsServerPolicyCriteria); if not, the mode is `Unknown` and the page falls back to the mode Lab Manager last set. Ran under PowerShell 7.7 on Linux against mock policy objects only; never against a real DNS server | `Set-LabWebFilter.ps1`, `websites.rs` |
| Move PCs to Lab-Computers | `-Step LabComputers` moves LAB-NN computer objects from another container (e.g. `CN=Computers` when a PC joined before step 4) into Lab-Computers; after two restarts `gpresult /r` shows the lab GPOs and the student signs in automatically. Not executed | `Invoke-LabSetup.ps1` `Invoke-LabComputers` |
| Edge after step 8 | Run step 8 again with the web filter in block-list mode or off: Edge stays open (no `URLBlocklist`); with the allow-list on, or on the first run, Edge is limited to the allowed sites as before. Not executed | `Invoke-LabSetup.ps1` `Invoke-GroupPolicy`, `Test-LabPolicyKey` |
| Startup problems on the PCs page | `Get-LabStatus.ps1` returns the ERROR/FATAL/WARNING lines of each PC's last start (`Problems`) and the last line of its Windows Update log (`UpdateLog`). Ran under PowerShell 7.7 on Linux against sample logs (the JSON is a unit test); not yet on Windows PowerShell 5.1 or against `\\SERVER01\Logs$` | `Get-LabStatus.ps1`, `tabs.rs` |
| RapidTyping classroom | `-Step RapidTyping` before and after installing RapidTyping into `D:\RapidTyping` with "Multi-user installation"; icacls (`/inheritance:r`, `/remove:g` when the group has no entry yet, `(OI)(IO)M` + `(CI)(IO)M`, `/deny (WD,AD,WEA,WA,DE)` on each .exe/.dll); students can sign in to RapidTyping from `\\SERVER01\RapidTyping` and their results are saved there; AppLocker allows the UNC path rule (short and full server name) in enforce mode; no "Open File - Security Warning" when starting it from the share; shortcut on the PCs after a restart and on the server seat. **Biggest unknown:** where RapidTyping writes in multi-user mode. If it must create new files next to `RapidTyping.exe` (not only change existing ones or write into subfolders), students get "access denied" and the root folder needs `(OI)(CI)M` for them, which would let a student place a DLL that RapidTyping loads. Not executed anywhere | `Invoke-LabSetup.ps1` `Invoke-RapidTyping`, `New-LabAppLockerPolicy.ps1`, `Invoke-LabStartup.ps1` |
| Power controls | `Invoke-LabPcAction.ps1`: Restart and Power off go down within 3 seconds and the task still reports each PC as done (if WinRM drops first, the PC shows as failed although it restarts); Sign out gives a fresh automatic sign-in (ForceAutoLogon); Lock (`tsdiscon`) shows the sign-in screen even with `DisableLockWorkstation`, and the student password opens it. Not executed | `Invoke-LabPcAction.ps1` |
| Wake-on-LAN | `Get-LabStatus.ps1` fills `Config\pc-mac.json`; `Start-LabPCs.ps1` switches a PC on from full shutdown (needs BIOS Wake-on-LAN on, ErP/deep sleep off, cable). The startup script's NIC keywords (`*WakeOnMagicPacket`, `S5WakeOnLan`, `EnablePME`) and `Set-NetAdapterPowerManagement -NoRestart` on the real cards. Only the broadcast address, the magic packet and the MAC table ran (PowerShell 7.5 on Linux, mocked cmdlets) | `Start-LabPCs.ps1`, `Invoke-LabStartup.ps1` `Enable-WakeOnLan` |
| Security policies | After step 8, on a PC: `gpresult /r`; firewall on for all profiles and "Lab - Veyon from server" present (`Get-NetFirewallRule -PolicyStore RSOP`); Veyon Master still reaches every PC; `HiberbootEnabled` 0; `Get-DeliveryOptimizationStatus` shows LAN peers after an update round; Defender `Get-MpPreference` (PUA on); no NetBIOS (`nbtstat -n` empty) and the PCs still find SERVER01. `EnableNetbios` needs Windows 11 22H2 or later. Not executed | `Invoke-LabSetup.ps1` `Set-LabComputerSecurity`, `Set-LabFirewall` |
| Windows LAPS | `-Step Laps` as the domain Administrator (Schema Admins); `Update-LapsADSchema -Confirm:$false` runs without a prompt; after a restart `Get-LapsADPassword LAB-01 -AsPlainText` returns a password; automatic account management (Windows 11 24H2+) enables the built-in Administrator. Not executed | `Invoke-LabSetup.ps1` `Invoke-Laps`, `Get-LabAdminPassword.ps1` |
| Remove local accounts | `-Mode List` then `-Mode Remove` on LAB-01: only the account made at Windows install goes; built-in Administrator, Guest, DefaultAccount and WDAGUtilityAccount stay; a PC without a LAPS entry is skipped (`Get-LapsADPassword` without `-AsPlainText` returns `PasswordUpdateTime`). Not executed | `Invoke-LabLocalAccounts.ps1` |
| Defender updates with the allow-list | Definitions update while the allow-list is on (`Update-MpSignature`, `Get-MpComputerStatus` AntivirusSignatureLastUpdated). Some fallbacks use www.microsoft.com, which is not allowed. Only the list merge ran (PowerShell 7.5 on Linux) | `Set-LabWebFilter.ps1` `$RequiredSites` |

## Unverified details noted in review (low risk, not changed)

- `Start-Process -Wait` in PS 5.1 can also wait for an installer's child processes; an installer
  that leaves a long-running child could delay the startup script.
- `New-NetIPAddress -DefaultGateway` failing with "already exists" when a persistent default
  route survives `Remove-NetRoute`: step 1 (`Invoke-ServerBasics`) now also clears the saved
  (persistent) addresses and default routes first, like `Join-LabPC.ps1`. Not executed.
- The auto-logon `DefaultPassword` is stored readable in SYSVOL (Group Policy Preferences). By
  design for the low-privilege student account; never reuse that password.

## Set by hand on every PC (cannot be done from the server)

- BIOS/UEFI: an administrator password, boot from USB and network off, Wake-on-LAN (or "Power on
  by PCI-E/LAN") on, ErP / deep sleep off. Without these, Power on cannot switch the PC on.
- Local administrator accounts made when Windows was installed: LAPS manages only the built-in
  Administrator: remove those accounts with "Remove local accounts" on the PCs page (after LAPS).

## Not built yet / ideas

- The Word guide (version 2.3) describes Lab Manager and its wizard in section 1.8, the lab
  without DHCP (fixed PC addresses, Join this PC), AdGuard Home (13.4), the first-run policies and
  the wallpaper (8.1, 8.2) and the Wi-Fi/Bluetooth lock (8.4, 9.2, A.1); the phases themselves
  describe the manual method.
- Editing the Edge home page and Office settings from the app UI (currently lab.json / step).
- Progress per PC for Windows updates: done in 1.7.0 (PCs page, "Last log lines of every PC" and
  each PC's tooltip, after "Refresh status").
