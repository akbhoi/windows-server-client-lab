# Lab Manager

A Windows app for setting up and running a school computer lab: one Windows Server 2025 domain
controller and up to 99 Windows 11 student PCs, managed **without the terminal or the Group
Policy Management console**. A setup wizard builds the lab step by step; after that, a teacher
uses one window for the daily work: switching PCs on and off, handing out and collecting
practicals and exams, the web filter, the allowed programs, software, printers and updates.

Lab Manager runs on the server. **Lab Client**, a small program next to the clock on every
student PC, lets students check in and hand in their work.

## What the lab looks like

| | |
|---|---|
| Server | Windows Server 2025 Standard (Desktop Experience), a domain controller. By default also a student seat; untick "Students can also use this server" for a dedicated server. |
| Student PCs | 1 to 99 PCs with Windows 11 Pro, Education, Enterprise or IoT Enterprise, in any mix (Keyboard Filter for full-screen exams needs one of the last three). |
| Students | Sign in automatically as one restricted account, which is reset at every restart. Files in `C:\StudentFiles` (their Documents) are kept. |
| Network | The router keeps its DHCP for other devices. Each student PC gets a fixed address when it joins, outside the router's DHCP range. |
| Built in | AppLocker allow-list of programs, a lab-wide web filter in the server's DNS (allow-list or block-list), optional AdGuard Home ad blocker, MySQL server for Workbench, Veyon classroom control, software installed and updated from the server share. |

## Features

| Page | What you do there |
|---|---|
| **Setup wizard** | Steps 1 to 11, one page each: server name and address, domain, DNS, accounts, shares, MySQL, Veyon, Group Policy, joining the PCs, Office, an optional RapidTyping classroom install. Each step can be run again; it only adds or corrects what is missing. |
| **PCs** | Which PCs are on, their address and last startup log line; power on (Wake-on-LAN), power off, restart, sign out, lock, delete student files; choose which PCs start in Lab Client, without the Windows desktop showing first; read a PC's startup log and its local Administrator password (LAPS). |
| **Class** | Choose what the lab PCs show: the school's name and logo, buttons for the allowed programs, websites and files, or the Windows desktop. Hand out a starting file, a blank file or a website to the PCs, see who sits where, collect the work when a student presses Submit and from every PC when it ends. Exams add a session, a seat plan, safety copies every 10 minutes, a SHA-256 list and **exam mode**, which locks the internet, the programs and the Student Work share. **End and shut down** collects the work and powers the PCs off. Past practicals and exams can be opened, exported as a zip or CSV, and practicals resumed. |
| **Software** | Add, update, pause or remove programs on all PCs: choose a downloaded installer and Lab Manager copies it to the share and sets its version. Also removes unwanted built-in Windows apps. |
| **Allowed programs** | The folders students may run programs from and the Windows tools they may not open; apply in Audit or Enforce mode. |
| **Websites** | Edit the allowed and blocked site lists and switch the web filter (allow-list, block-list, off). Optional ad and tracker blocker (AdGuard Home). |
| **Wallpaper** | One desktop picture for every PC, locked for students. |
| **Printers** | Share a printer plugged into the server with every PC, choose the students' default, stop students printing, manage the queue. |
| **Custom scripts** | Run a PowerShell or cmd command, or your own .ps1, .cmd or .bat with its files, on the PCs that are on, as administrator or as the signed-in user. |
| **Updates** | Windows updates now, or once a month by themselves, with the web filter left on and a restart time you choose. |
| **Maintenance** | MySQL database resets, Veyon PC list, the "Join this PC" kit for a new or replaced PC. |
| **Backup** | Every Lab Manager setting in one password-protected file; restore it on this server or a new one. |
| **Settings** | Names and addresses, number of PCs and their addresses, folders, the classes and sections students choose in Lab Client. |
| **Phone access** | Optional, off by default: run the lab from your phone through a Cloudflare Tunnel with Cloudflare Access sign-in. Needs your own Cloudflare account and domain, and a dedicated server. |
| **Help** | The setup guide (PDF and Word), release notes, the scripts folder and short "How do I…" answers. |

Every action shows its result in a note at the bottom right and its full output in the Activity
panel. Destructive actions (deleting files, emptying databases, restarting, turning the filter
off, creating the domain) ask for confirmation first.

## Before you start

- **Try it on a test setup first.** Lab Manager changes Active Directory, Group Policy, DNS and
  every student PC. Run each step on a test server or on two PCs (LAB-01 and LAB-02) before the
  whole lab. [`docs/KNOWN-ISSUES.md`](docs/KNOWN-ISSUES.md) lists what has not been confirmed on
  a real lab yet.
- A server PC you can reinstall with Windows Server 2025, and Windows Server and Windows 11
  licences for your lab.
- Access to your router's admin page, to keep its DHCP range away from the lab's fixed addresses.
  If someone else manages the school network, agree the addresses with them first.
- A second drive on the server is assumed (`D:\Software`, `D:\StudentWork`, `D:\Logs`); you can
  choose other folders in the wizard.

## Defaults you will want to change

The defaults are a worked example, not your lab. The wizard and Settings change all of them;
they are stored in `lab.json` (see [Where things are stored](#where-things-are-stored)).

| Setting | Default | Notes |
|---|---|---|
| Server name and address | `SERVER01`, `192.168.10.10` | **Detect** on the wizard's server page reads the network adapters of the server. |
| Router, lab network | `192.168.10.1`, `192.168.10.x` | Changing the server address moves the other addresses to the same network. |
| Domain | `lab.internal` (NetBIOS `LAB`) | Use a name you do not use on the internet. |
| Time zone | `UTC` | **Detect** takes the server's own time zone; or pick one from the list. |
| PCs | `LAB-01` … `LAB-39` at `192.168.10.101` … `.139` | Number of PCs 1 to 99, first address, and a different address for any single PC. |
| Accounts | `labadmin`, `student`, group `Lab Students` | Passwords are typed in the wizard and never saved by the app. |
| Classes | Class 6 to 10, section A | The classes and sections students choose in Lab Client (Settings, Students). |
| Websites | Allow-list mode with Khan Academy | Edit the lists on the Websites page. |
| Software | Visual C++ runtime, Java (Temurin), NetBeans, MySQL Workbench, LibreOffice, Veyon; Office off | Edit the list on the Software page; you supply the installers. |
| DNS forwarders | Cloudflare for Families (`1.1.1.3`, `1.0.0.3`) | Blocks malware and adult content on top of the lab's own filter. |

## Install

1. Download `LabManager-Setup-<version>.exe` from the **Releases** page of this repository (or
   the `.msi`, the same package without the setup wizard; use the same kind for later updates).
2. Copy it to the server and run it as an administrator. The files are not code-signed, so
   Windows SmartScreen may show "unknown publisher": click **More info**, then **Run anyway**.
3. Start **Lab Manager** from the desktop or the Start menu. The setup wizard opens on the first
   run.

To update, run the newer setup file: settings, lists and installers on the share are kept.
Uninstall from Settings > Apps > Installed apps (this also keeps the settings and the share).

## First run on the server

The **setup wizard** walks through everything with Back and Next:

1. **Welcome**: a checklist of what must be ready.
2. **This server** and **The lab**: name, address, router, time zone and network adapter
   (**Detect** reads them from the server), domain, PC names and accounts. Less common settings
   are under **Advanced settings**.
3. **Install**: saves the settings, copies Lab Manager to Program Files, creates the shortcuts.
4. **Setup steps 1 to 11**: one page each, with the manual work before and after (restarts,
   the router's DHCP range, copying installers, Veyon Configurator, BIOS settings on the PCs).
5. **Finished**: what is done and what is still open.

The wizard remembers where you are (`C:\ProgramData\LabManager\setup-progress.json`, no
passwords), so after a restart open Lab Manager again and it continues. **Close wizard** leaves
it; **Setup wizard** in the sidebar reopens it. **Check what is already set up** ticks the steps
that were done another way.

### Joining the student PCs

Lab Manager writes a **"Join this PC" kit** to `D:\Software\JoinPC`. On each PC, from a USB
stick or `\\<server address>\Software\JoinPC`, double-click `Join this PC.cmd`, type the PC
number and the lab admin password: it sets the fixed address, renames the PC, joins the domain
and restarts. `Join-LabPC.ps1 -Number 7 -WhatIf` shows what it would do without changing
anything.

Or start the **join web server** in setup step 9 (it stops by itself after 4 hours) and run this
on each PC in PowerShell as the local administrator, with your server's address:

```powershell
irm 192.168.10.10/join | iex
```

It is plain HTTP and answers only PCs in the lab network. Stop it when all PCs have joined.

### Student PC addresses

Each PC gets `NetworkPrefix + PcIpOffset + number` (LAB-01 = 192.168.10.101 with the defaults),
with the server as its DNS server; any single PC can get another address in Settings. Keep these
addresses, the server's address and the AdGuard address (a second address of the server,
default `.11`) outside the router's DHCP range: the web filter works by address.

## Where things are stored

| What | Where |
|---|---|
| The program, the scripts and the help files | `C:\Program Files\Lab Manager\` |
| The app's own settings and a private copy of the scripts | `C:\ProgramData\LabManager\` |
| Scripts used by the PCs and the app (overwritten by each new version) | `D:\Software\Scripts\` |
| Your lists: `lab.json`, `software.json`, `allowed-programs.json`, `AllowedSites.txt`, `BlockedSites.txt` (never overwritten by the app) | `D:\Software\Config\` |
| Installers for the PCs (the previous one in `Previous\`) | `D:\Software\<program>\` |
| Lab Client for the PCs (installed at their next restart) | `D:\Software\LabClient\` |
| The "Join this PC" kit (rewritten on every settings save) | `D:\Software\JoinPC\` |
| PC startup and update logs | `D:\Logs\` |
| Practical starting files / collected work | `D:\Software\Practicals\` / `D:\LabWork\Practicals\` |
| Collected exam work (administrators only) | `D:\Exams\<session>\` |
| Lab Manager backups (newest 8) | `D:\Backups\` |
| Group Policy backups (made before every Group Policy step) | `D:\GPO-Backups\` |
| Phone access settings (no secrets) / tunnel token (SYSTEM and Administrators only) | `C:\ProgramData\LabManager\phone-access.json` / `C:\ProgramData\LabManager\Tunnel\` |

Passwords you type are passed to PowerShell as environment variables of that one task, never on
a command line and never saved to disk. The student password is stored by Windows in the
automatic sign-in policy. The phone tunnel token is the one secret that is kept, in a file only
SYSTEM and Administrators can open.

## Build from source

You need Rust with the MSVC toolchain (the `rustup` default on Windows) and the "Desktop
development with C++" workload of Visual Studio Build Tools.

```powershell
git clone https://github.com/akbhoi/windows-server-client-lab.git
cd windows-server-client-lab
cargo build --release
```

This builds `target\release\lab-manager.exe` (the server app) and `target\release\lab-client.exe`
(Lab Client). Without the installer, copy both to the same folder on the server and start
`lab-manager.exe`: the wizard copies it to `C:\Program Files\Lab Manager` with shortcuts, and
Lab Manager puts Lab Client on the share each time it starts, for the PCs to install.
Windows asks for administrator rights when it starts; that is intended.

It runs on a fresh Windows Server (Desktop Experience) with nothing installed first: the C
runtime is built in (`.cargo/config.toml`), and it draws with DirectX 12, falling back to
Windows' software renderer without a graphics driver. Set `LAB_MANAGER_RENDERER=software` to
force the software renderer. If it cannot start, the reason is shown in a message box and saved
in `C:\ProgramData\LabManager\startup-error.log`.

Checks:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets   # must be warning-free
cargo test --workspace                   # unit tests and end-to-end tests of the app logic
```

On Linux, building needs `libwayland-dev libxkbcommon-dev pkg-config`; the exe for the lab must
be built on Windows. The PowerShell scripts are checked on Windows with PSScriptAnalyzer
(commands in [`AGENTS.md`](AGENTS.md)).

### The installer

`installer\build.ps1` runs the release build, remakes `docs\Computer Lab Setup Guide.pdf` from the
.docx when LibreOffice is installed, and builds the installer with the WiX Toolset v7:

- `dist\LabManager-Setup-<version>.exe`: the setup wizard (recommended)
- `dist\LabManager-<version>.msi`: the same package without the wizard

The .NET SDK downloads WiX from NuGet on the first build. WiX v7 builds only after its licence,
the Open Source Maintenance Fee EULA, has been accepted once on the PC; read
https://docs.firegiant.com/wix/osmf/ before accepting:

```powershell
& "${env:ProgramFiles(x86)}\Microsoft Visual Studio\18\BuildTools\MSBuild\Current\Bin\MSBuild.exe" installer\LabManager.wixproj -t:AcceptEula -p:EulaId=wix7
```

**On GitHub:** `.github/workflows/release.yml` runs the tests and `installer\build.ps1` on a
Windows runner. To release the version in `Cargo.toml`, open the Actions tab, choose **Release
build**, then **Run workflow** on `main`. It makes a draft release with the installers,
`LabClient-<version>.exe` and that version's part of `CHANGELOG.md`; publishing the draft creates
the tag `v<version>`. Pushing the tag from a PC makes the same draft. In a fork, it runs only after you
set the repository variable `WIX_OSMF_EULA_ACCEPTED` to `true` (Settings > Secrets and variables
> Actions > Variables), once you have read and accepted the WiX licence.

## How it works

The Rust app is a front end. The real work is done by Windows PowerShell 5.1 scripts in
[`scripts/`](scripts), which are built into the exe, copied to `D:\Software\Scripts` on the
server and run from the app. A background Windows service (the same exe) runs scheduled updates,
talks to Lab Client on the PCs and serves the phone page. You can run any script yourself in
PowerShell as administrator, for example `D:\Software\Scripts\Invoke-LabSetup.ps1 -Step Network`;
each one explains itself at the top of the file.

| Folder | Contents |
|---|---|
| `src/` | Lab Manager (Rust, egui): pages, setup wizard, PowerShell runner, service, phone site |
| `client/` | Lab Client for the student PCs |
| `scripts/` | The PowerShell scripts that do the work |
| `config/` | The default `lab.json`, software list, allowed programs and site lists |
| `installer/` | WiX installer sources and `build.ps1` |
| `docs/` | Architecture, known issues, Windows apps, design system, the setup guide |

[`docs/Computer Lab Setup Guide.docx`](docs/Computer%20Lab%20Setup%20Guide.docx) (also as PDF)
describes the manual method that the app automates, with the default names and addresses as a
worked example. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) explains how the app and the
scripts fit together, and [`CHANGELOG.md`](CHANGELOG.md) lists the changes in each version.

## Contributing

Bug reports and pull requests are welcome. Please describe your lab (Windows editions, number of
PCs, dedicated server or not) and attach the red lines from the Activity panel (**Copy all**) or
the PC's startup log. [`AGENTS.md`](AGENTS.md) holds the project rules (the JSON contract
between the app and the scripts, PowerShell 5.1 compatibility, how secrets are handled); it is
written for coding agents but applies to everyone.

## Licence

This repository does not have an open-source licence yet, so no rights to copy, change or
distribute the code are granted beyond GitHub's terms of service.
