# Lab Manager

A Windows app for setting up and running the school computer lab (Windows Server 2025 domain,
39 student PCs, optionally with the server as the 40th seat) **without the terminal or the Group Policy
Management console**.

| Tab | What you do there |
|---|---|
| **Setup wizard** | Steps 1–11 from the setup guide, one page each: server name and IP, domain, DNS, accounts, shares, MySQL, Veyon, all Group Policy, joining PCs (with a fixed address each), Office later, optional RapidTyping classroom install. |
| **PCs** | See which PCs are on (refreshed every minute while the page is open), their IP and the last line of their startup log; power selected PCs on (Wake-on-LAN) or off, restart, sign out or lock them, or delete their student files; read a PC's startup log and its Administrator password (LAPS). |
| **Software** | Add, update, pause or remove programs on all PCs: choose a downloaded installer and Lab Manager copies it into the server share and sets its version. |
| **Allowed programs** | The folders students may run programs from and the Windows tools they may not open; apply in Audit or Enforce mode. |
| **Websites** | Add or remove sites with a check for duplicates; see and switch the lab-wide web filter (allow-list, block-list, off), then apply your changes with one button. |
| **Practical & exam** | One page with a Type dropdown (Practical or Exam). Hand out a practical (a starting file or a blank one) to the PCs, see live who sits where and how far each file is, and collect the work: when a student presses Submit, and from every PC when it ends. **End and shut down** collects the work and then powers off the PCs (a PC whose work is not in after 3 minutes stays on). Students check in with **Lab Client**, a small program next to the clock on every PC that cannot be closed. |
| **Past practicals and exams** | On the Practical & exam page, in one list: every closed practical and exam with its type, date, how many students checked in and were collected, Open folder, Export as zip, a student list for Excel (CSV) and, for practicals, Resume: a practical can run over several classes, and each student carries on from their last collected file on whichever PC they sit at. Kept in a database file on the server, which also lets a running practical carry on after a restart. |
| **Exam** | Choose Exam in the Type dropdown: the same as a practical, plus a session, a seat plan (shown in red when a student sits at the wrong PC), safety copies every 10 minutes, a SHA-256 list of collected files and one zip to export. **Exam mode** locks the internet, the programs and the Student Work share for the exam and puts them back afterwards. |
| **Updates** | Windows updates now, or by themselves once a month (run by the Lab Manager service), with the web filter left on and a restart time you choose. |
| **Maintenance** | MySQL database resets, Veyon PC list, the "Join this PC" kit for a new or replaced PC. |
| **Wallpaper** | One desktop picture for every PC, locked for students. |
| **Printers** | Share the printer that is plugged into the server with every lab PC: the PCs install its driver and add it at their next restart. Choose the students' default printer, stop students printing for a lesson, pause printing, cancel documents, print a test page. |
| **Custom scripts** | Type a PowerShell or cmd command, or add your own .ps1, .cmd or .bat script and the files it needs; run it once on the PCs that are on, as administrator or as the signed-in user. |
| **Backup** | Every Lab Manager setting in one file locked with a password (the lab policies, Veyon keys, AdGuard Home settings, lists, custom scripts, wallpaper); restore it on this server or a new one, and the wizard can fill in its settings from it. The newest 8 are kept in `Backups` on the drive of the software root (`D:\Backups` by default). |
| **Phone access** | Run the lab from your phone through Cloudflare (tunnel + sign-in with your email): PCs, practicals, exam mode, web filter, updates, backups, and a button to turn phone access off. Off until you turn it on here; needs a dedicated server. |
| **Settings** | Names and addresses (server, domain, network, PC count, folders), the classes students pick in Lab Client. |
| **Help** | The setup guide (PDF/Word), release notes, scripts folder, and quick "How do I…" answers. |

The app does the work through the PowerShell scripts in `scripts/`, which are built into the
exe and copied to `D:\Software\Scripts` on the server. Every action shows its result in a note
at the bottom right; the full output is in the Activity panel at the bottom of the window. Dangerous actions (deleting files, emptying databases, restarting,
turning the filter off, creating the domain) ask for confirmation first.

## Install

1. Download `LabManager-Setup-<version>.exe` from this repository's **Releases** page (or the
   `.msi`, the same package without the wizard; always use the same kind for later updates).
2. Copy it to the server and run it as an administrator. The files are not code-signed, so
   Windows SmartScreen may say "unknown publisher": click **More info**, then **Run anyway**.
3. Start **Lab Manager** from the desktop or the Start menu. The setup wizard opens on the first
   run; the setup guide is under **Help**.

To update, run the newer setup file: settings, lists and installers on the share are kept.
Uninstall from Settings > Apps > Installed apps (also keeps settings and the share).

## Build the exe (on your laptop)

You need Rust with the MSVC toolchain (`rustup` default on Windows) and the
"Desktop development with C++" workload of Visual Studio Build Tools.

```powershell
git clone https://github.com/akbhoi/windows-server-client-lab.git
cd windows-server-client-lab
cargo build --release
```

The program is `target\release\lab-manager.exe` (one file). The usual way onto the server is
the installer (next section): run `LabManager-Setup-<version>.exe` there. The exe alone also
works: copy it to the server and start it, and the setup wizard copies it to
`C:\Program Files\Lab Manager` with a desktop and Start menu shortcut (without the scripts,
help files and uninstaller).
Windows asks for administrator rights when it starts — that is intended (it changes Active
Directory, Group Policy and DNS).

It runs on a fresh Windows Server (Desktop Experience) without anything installed first: the
C runtime is built into the exe (`.cargo/config.toml`), and it draws with DirectX 12, using
Windows' software renderer when the server has no graphics driver. The Output panel shows which
one (`Graphics: …`). If it cannot start, it shows why in a message box and saves the message in
`C:\ProgramData\LabManager\startup-error.log`. To force the software renderer (for a faulty
graphics driver), set the environment variable `LAB_MANAGER_RENDERER=software`.

Optional checks: `cargo test` (100 unit + 4 end-to-end tests) and `cargo clippy --all-targets`.

## Building the installer

`installer\build.ps1` builds `cargo build --release`, remakes `docs\Computer Lab Setup Guide.pdf`
from the .docx when LibreOffice is installed, and then the installer with the WiX Toolset v7:

- `dist\LabManager-Setup-<version>.exe`: the setup wizard (use this one)
- `dist\LabManager-<version>.msi`: the same package without the wizard

Nothing has to be installed for WiX: the .NET SDK downloads it from NuGet on the first build.
WiX v7 builds only after its licence, the Open Source Maintenance Fee EULA, has been accepted
once on the PC (it asks organisations above a revenue threshold to sponsor the project; read
https://docs.firegiant.com/wix/osmf/ before accepting). Visual Studio Build Tools provide
MSBuild for that:

```powershell
& "${env:ProgramFiles(x86)}\Microsoft Visual Studio\18\BuildTools\MSBuild\Current\Bin\MSBuild.exe" installer\LabManager.wixproj -t:AcceptEula -p:EulaId=wix7
```

**On GitHub instead:** `.github/workflows/release.yml` runs the tests and `installer\build.ps1`
on GitHub's Windows machine for every pushed tag `v<version>` (and by hand from the Actions
tab), and attaches the installers and `LabClient-<version>.exe` to a draft release. It accepts
the WiX licence there only after you set the repository variable `WIX_OSMF_EULA_ACCEPTED` to
`true` (Settings > Secrets and variables > Actions > Variables), which you do once you have read
and accepted it.

Install and update Lab Manager with the same kind of file (the .exe is recommended): the setup
.exe and the bare .msi appear as different entries in Installed apps. The files are not
code-signed, so SmartScreen shows "unknown publisher" (More info, Run anyway).

## First run on the server

The **setup wizard** opens by itself and walks through everything with Back and Next:

1. **Welcome** — a checklist of what must be ready (all ticked before you can go on).
2. **This server** / **The lab** — name, IP address, router, time zone, network adapter
   (**Detect** reads them from this PC), domain, PC names and accounts. Less common
   settings are under **Advanced settings**.
3. **Install** — saves the settings, copies Lab Manager to Program Files, creates the shortcuts.
4. **Setup steps 1–11** — one page each, with the manual work before and after it (restart,
   the router's DHCP range, copying installers, Veyon Configurator, BIOS settings on the PCs …).
   Each step can be run again; it only adds or corrects what is missing.
5. **Finished** — what is done and what is still open.

### Dedicated server or student seat

By default the server is also a student seat: students may sign in on it and get the student
rules. Untick "Students can also use this server" (Settings, or the wizard's server page) for a
dedicated server, then run the Group Policy step (8) again: it unlinks the student policies from
the Domain Controllers OU and takes the students' "Allow log on locally" right on the server away
(a Group Policy backup is taken first). The server's `C:\StudentFiles` folder is kept, but no
longer created; MySQL then has one seat per PC.

### Student PC addresses (no DHCP server in the lab)

The server does not hand out addresses: the router keeps its DHCP for other devices. Every
student PC gets a fixed address, `NetworkPrefix + PcIpOffset + number` (LAB-01 =
192.168.10.101 … LAB-39 = 192.168.10.139), with the server as its DNS server. In Settings (and
on the wizard's lab page) you set the number of PCs (1–99) and the first PC's address; under
"Address of each PC" any single PC can get another address (`PcAddresses` in lab.json). A PC
that has already joined keeps its old address until "Join this PC" runs on it again. Keep these
addresses and the server's address outside the router's DHCP range. The AdGuard address
(default 192.168.10.11) is a second address of the server; keep it outside that range too.

### Joining a PC with one command

Instead of the JoinPC folder, step 9 can start a small **join web server** on the server
(Start the join web server; it stops by itself after 4 hours). Then on each student PC, in
PowerShell as the PC's local administrator:

```powershell
irm 192.168.10.10/join | iex
```

It downloads `Join-LabPC.ps1`, `LabCommon.ps1` and `lab.json` from the server to the PC's temp
folder and runs Join-LabPC exactly as `Join this PC.cmd` does. The server answers only PCs in the
lab network, serves only those three files (no passwords) and logs each request to
`<LogRoot>\JoinServer.log`. It is plain HTTP: stop it when all PCs have joined, because while it
runs another device on the network could pretend to be the server and capture the admin
password typed during a join.

### After setup: ad blocker, wallpaper, Wi-Fi

- **Websites → Ad and tracker blocker** installs AdGuard Home on the server (internet needed
  the first time, or put `AdGuardHome_windows_amd64.zip` in `D:\Software\AdGuard`). Its own page,
  **Open AdGuard**, is where you choose block lists and add rules; it opens on the server only.
- **Wallpaper** sets one picture on every PC (and on the server when it is a student seat); PCs show it after a restart.
- Students cannot change the wallpaper, see no network icon, can use only the Wi-Fi networks
  saved on the PC by an administrator, and have no Bluetooth (all from setup step 8 and the
  startup script).

Lab Manager writes a **"Join this PC" kit** to `D:\Software\JoinPC` (`Join this PC.cmd`,
`Scripts\Join-LabPC.ps1`, `Scripts\LabCommon.ps1`, `Config\lab.json`). On each PC, from a USB
stick or `\\<server IP>\Software\JoinPC`, double-click `Join this PC.cmd`, type the PC number
and the lab admin password: it sets the address, renames the PC, joins the domain and
restarts. `Join-LabPC.ps1 -Number 7 -WhatIf` shows what it would do without changing anything.

The wizard remembers where you are (`C:\ProgramData\LabManager\setup-progress.json`, no
passwords), so after a restart open Lab Manager from the desktop shortcut and it continues.
**Close wizard** leaves it; **Setup wizard** in the sidebar reopens it.

## Where things are stored

| What | Where |
|---|---|
| The program, the scripts and the help files (installer) | `C:\Program Files\Lab Manager\` |
| The app's own settings and a private copy of the scripts | `C:\ProgramData\LabManager\` |
| Scripts used by the PCs and the app | `D:\Software\Scripts\` (overwritten by each new app version) |
| Installers for the PCs (copied in with "Choose..." on the Software page; the one before each update in `Previous\`) | `D:\Software\<program>\` |
| Lists you edit in the app | `D:\Software\Config\` — `lab.json`, `software.json`, `allowed-programs.json`, `AllowedSites.txt`, `BlockedSites.txt` (never overwritten by the app) |
| PC startup and update logs | `D:\Logs\` |
| Lab Client for the PCs (copied at each start of Lab Manager; PCs install it at restart) | `D:\Software\LabClient\` |
| Practical starting files / collected work (administrators only) | `D:\Software\Practicals\` / `D:\LabWork\Practicals\` |
| Collected exam work (administrators only, not shared) | `D:\Exams\<session>\` |
| Exam mode while it is on (the modes to put back) | `C:\ProgramData\LabManager\exam-mode.json` |
| Lab Manager backups (administrators only, newest 8) | `D:\Backups\` (the drive of the software root) |
| Group Policy backups (made before every Group Policy step) | `D:\GPO-Backups\` |
| Phone access settings (team, address, AUD tag, emails; no secrets) | `C:\ProgramData\LabManager\phone-access.json` |
| Phone tunnel token and log (SYSTEM and Administrators only) / cloudflared | `C:\ProgramData\LabManager\Tunnel\` / `C:\Program Files\cloudflared\` |

Passwords you type are passed to PowerShell as environment variables of that one task — never
on a command line and never saved to disk. The student password is stored by Windows in the
automatic sign-in policy, as described in the guide. The phone tunnel token is the one exception
that is kept: in a file only SYSTEM and Administrators can open, never on a command line.

## For developers

Open this folder in Claude Code (or another coding agent): `CLAUDE.md` / `AGENTS.md` hold the
project rules, `docs/ARCHITECTURE.md` explains how the app and scripts fit together, and
`docs/KNOWN-ISSUES.md` lists what still has to be checked on Windows. `/verify` runs all checks once you copy `tools\claude-commands\verify.md` to `.claude\commands\verify.md`.
`docs/Computer Lab Setup Guide.docx` is the manual setup guide the app automates.

## Before relying on it

The PowerShell scripts were written and reviewed, but **they could not be run** where they were
written (no Windows/PowerShell available there). Try each step on a test setup or on LAB-01 and
LAB-02 first — the setup guide marks where. If a step fails, the red lines in the Output panel
say why; **Copy all** puts the whole output on the clipboard.

You can still run any script yourself in PowerShell (as administrator), e.g.
`D:\Software\Scripts\Invoke-LabSetup.ps1 -Step Network`. Each script explains itself at the
top of the file.
