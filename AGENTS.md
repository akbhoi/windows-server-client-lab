# AGENTS.md — Lab Manager

Instructions for any coding agent (Claude Code, Codex, Copilot, …) working in this repository.

## What this project is

**Lab Manager** is a Windows desktop app (Rust + egui/eframe) that sets up and runs a school
computer lab without the terminal or the Group Policy Management console. It is meant for any
school: every name, address and count below is a default in `config/lab.json` that the user
changes in the setup wizard or Settings, so never hard-code them.

- Windows Server 2025 domain controller **SERVER01** (domain `lab.internal`, NetBIOS `LAB`)
- 1 to 99 student PCs, default 39: **LAB-01 … LAB-39** (Windows 11 Pro, Education, Enterprise
  or IoT Enterprise, in any mix; Keyboard Filter needs one of the last three)
- the server doubles as the 40th student seat, unless `ServerIsStudentSeat` is false (dedicated server)
- students sign in automatically as one restricted account (`LAB\student`), which is reset at
  every restart; files in `C:\StudentFiles` (= Documents) are kept
- no DHCP server in the lab (the router keeps its DHCP): every student PC gets a fixed address
  (`NetworkPrefix + PcIpOffset + N`, or its entry in `PcAddresses`; `Get-LabPcIp`) from `Join-LabPC.ps1`, run by hand on the PC from the
  `<SoftwareRoot>\JoinPC` kit that `LabConfig::save` writes
- AppLocker allow-list of programs, DNS-based lab-wide web filter, MySQL server for Workbench,
  Veyon classroom control, software deployed by a startup script

The **Rust app is a front end**. All real work is done by the PowerShell scripts in `scripts/`,
which are embedded in the exe (`include_str!`), copied to `D:\Software\Scripts` on the server,
and run with `powershell.exe -EncodedCommand`. Read `docs/ARCHITECTURE.md` before changing how
the two halves talk to each other.

## Layout

```
Cargo.toml, build.rs        build.rs embeds a requireAdministrator manifest on Windows
src/main.rs                 thin executable: calls lab_manager::run() (bin has test = false)
src/lib.rs                  app state, layout (sidebar, pages, output console), confirm dialog, task results
src/theme.rs                palette, Windows fonts (Segoe UI / Cascadia Mono, egui fallback), card/button helpers
src/tabs/                   modular tab pages (pcs, software, programs, maintenance, settings)
                            and setup.rs (step_1 … step_11, shared with the wizard)
src/websites.rs             Websites tab: filter mode, site lists with add/remove checks, Apply bar
src/wallpaper.rs            Wallpaper tab: picture preview, conversion to JPEG, Set-LabWallpaper task
src/printers.rs             Printers tab: share a USB printer on the server, students' permission, default, print queue
src/custom_scripts.rs       Custom scripts tab: the teacher's own .ps1/.cmd/.bat + files, Invoke-LabCustomScript task
src/history.rs              practical records (practicals.db, SQLite): past list, resume after a restart
src/students.rs             Settings, Students: classes, sections and students per section
src/class_mode.rs, src/logo.rs  what the lab PCs show without a practical (class-mode.json); the school's logo
src/wizard.rs               first-run setup wizard (pages, step rail, checklists, Detect, progress file)
src/phone*.rs, src/phone_site/  phone access: settings, Cloudflare Access check, the phone website (in the service), the Phone access page
src/install.rs              copy the exe to Program Files, desktop + Start menu shortcuts
src/installers.rs           Software page "Installer on the share", step 5 checklist, Import-LabInstaller task
src/office.rs               the teacher's own Office configuration XML (check, copy to Config\OfficeConfiguration.xml)
src/help.rs                 Help tab (Docs/Scripts next to the exe, how-to list)
installer/                  WiX v7 .msi (Package.wxs) + setup .exe (Bundle.wxs), build.ps1 -> the dist folder
src/runner.rs               background PowerShell runner (prelude/epilogue, env secrets, output streaming)
src/config.rs               serde models of the JSON files, embedded defaults + scripts, deploy()
src/validate.rs             input validation (domains, AppLocker paths, passwords, PC names)
scripts/*.ps1               Windows PowerShell 5.1 scripts (the real work)
scripts/LabCommon.ps1       shared helpers, dot-sourced by every script
config/*                    default lab.json, software.json, allowed-programs.json, site lists
docs/                       architecture, known issues, the Word setup guide
```

## Commands

```bash
cargo build                    # debug build
cargo build --release          # the exe for the server: target/release/lab-manager.exe
cargo test                     # unit tests (validation, JSON contract, ASCII scripts, …)
cargo clippy --all-targets     # must be warning-free
cargo fmt --check
powershell -File installer\build.ps1   # release build + dist\LabManager-<v>.msi / -Setup-<v>.exe
```

`.github/workflows/ci.yml` runs these checks on every pull request, on Linux and Windows, with
the script checks and the Windows tests in `tests/windows/` (`Test-LabClientScreen.ps1` changes the PC it
runs on: only on GitHub's machine or a throwaway VM).

The installer needs the .NET SDK and a once-per-PC acceptance of the WiX v7 licence (README,
"Building the installer"); never accept it on the user's behalf.

On Linux, building needs `libwayland-dev libxkbcommon-dev pkg-config` (eframe/winit). The exe
for the lab must be built on Windows (MSVC toolchain).

PowerShell checks (Windows only — there is no PowerShell in Linux sandboxes):

```powershell
Install-Module PSScriptAnalyzer -Scope CurrentUser   # once
Invoke-ScriptAnalyzer -Path scripts -Settings PSScriptAnalyzerSettings.psd1 -Recurse
# parse check without running anything:
Get-ChildItem scripts\*.ps1 | ForEach-Object { $e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile($_.FullName, [ref]$null, [ref]$e); if ($e) { $_.Name; $e } }
```

## Rules that are easy to break

**The JSON contract.** The Rust structs in `src/config.rs` and the scripts read the same files.
Keys are PascalCase (`#[serde(rename_all = "PascalCase")]`; `Match` is renamed explicitly).
Renaming a field means changing both sides; `config::tests::json_keys_match_powershell_names`
guards the important ones.

**Scripts must target Windows PowerShell 5.1**, not PowerShell 7:
- no `??`, `?.`, ternary `? :`, `ForEach-Object -Parallel`, `&&`/`||` pipeline chains
- keep every `.ps1` plain **ASCII** (a test enforces it); the app writes them with a UTF-8 BOM
- every script starts with `$ErrorActionPreference = 'Stop'` and dot-sources `LabCommon.ps1`
- native commands with `2>&1`: set `$ErrorActionPreference = 'Continue'` around the call, save
  `$LASTEXITCODE`, restore `'Stop'`, then check the exit code (PS 5.1 turns stderr lines into
  terminating errors under Stop)
- avoid `"$var:"` in double-quoted strings; prefer `'...{0}...' -f $x`
- cmdlets that error when nothing matches (`Get-NetIPAddress -InterfaceIndex`, `Get-NetRoute
  -DestinationPrefix`, `Get-GPO -Name`, …): call unfiltered and filter with `Where-Object`
- no silent `catch {}`: a `catch` that ignores an error needs a comment saying why it is expected

**Adding a script**: put it in `scripts/`, add it to `config::SCRIPTS` in `src/config.rs`
(otherwise it is never deployed), dot-source `LabCommon.ps1`, read settings with `Get-LabConfig`.

**Deploy semantics** (`config::deploy`): scripts are always overwritten on the share; the files
in `D:\Software\Config` (the user's lists) are created only if missing and never overwritten.
The `D:\Software\JoinPC` kit (launcher, `Join-LabPC.ps1`, `LabCommon.ps1`, a copy of lab.json) is
rewritten on every settings save.

**Secrets** (passwords, keys) go to PowerShell only as environment variables of that one child
process (`PendingTask.env`), never on a command line, never written to disk or logs.

**Direct Group Policy file edits** in `Invoke-LabSetup.ps1` (scripts.ini of "Lab - Startup",
GptTmpl.inf of the Default Domain Controllers Policy) must raise the GPO version in AD **and**
GPT.INI and keep `gPCMachineExtensionNames` sorted (`Step-GpoVersion`). A Group Policy backup is
taken at the start of the GroupPolicy step — keep that first.

**Destructive actions in the UI** (delete files, empty databases, restart PCs, filter off,
create domain) must go through `LabApp::ask` (confirmation dialog); the worst ones require
typing `DELETE`.

**Web filter and Edge must agree**: every mode change runs `Set-LabWebFilter.ps1` and the
matching `Invoke-LabSetup.ps1 -Step EdgeAllowList|EdgeOpen` in one task (`filter_task` in tabs.rs).

## Testing reality

- Rust side: compiled, clippy-clean, unit and end-to-end tests (`cargo test --workspace`). The UI before the 2026 overhaul was clicked
  through on Windows 11; the overhauled UI so far only on Linux (Xvfb) with a fake powershell.
  All code and tests live in the library: the executable carries the requireAdministrator
  manifest, so a test program built from it could not start without elevation.
- PowerShell side: reviewed line by line but **never executed** — see `docs/KNOWN-ISSUES.md`.
  Never claim a script works without running it on Windows. Test on LAB-01/LAB-02 or a lab VM
  before the real lab.

## Never do without the user's explicit go-ahead

Run setup steps, GPO changes, `Clear-LabStudentFiles`, MySQL resets, restarts or filter changes
against a real server or PCs. These change a live school lab.

## Out of scope — do not add

Unofficial activation tools or licence workarounds (e.g. massgrave / MAS / KMS emulators).
Licensing is handled with legitimate keys (`Invoke-LabSetup.ps1 -Step Office`, MAK or KMS).

## Conventions

- Commits: `<type>(<scope>): <summary>` (e.g. `fix(scripts): …`, `feat(ui): …`); only commit when asked.
- Minimal correct changes; match the surrounding style; explicit errors, no placeholders or TODOs.
- User-facing text in the app is plain English for a teacher, not an IT specialist.
