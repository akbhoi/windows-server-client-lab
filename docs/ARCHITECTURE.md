# Architecture

## Big picture

```
            ┌──────────────────────── SERVER01 (Windows Server 2025, DC) ────────────────────────┐
            │                                                                                    │
 teacher ──►│ lab-manager.exe (Rust/egui, runs elevated)                                         │
            │   │ edits JSON/TXT lists ───────────────► D:\Software\Config\*  (share: \\SERVER01\Software)
            │   │ runs PowerShell (-EncodedCommand) ──► D:\Software\Scripts\*.ps1                │
            │   │                                          │                                     │
            │   │                                          ├─► AD DS, DNS (web filter policy),   │
            │   │                                          │   Group Policy, MySQL, Veyon        │
            │   │                                          │                                     │
            │   │                                          └─► Invoke-Command (WinRM) ──────┐    │
            └───┼────────────────────────────────────────────────────────────────────────┼────┘
                │                                                                         ▼
                │                               LAB-01 … LAB-39 (Windows 11, domain members)
                │                                 • GPO startup script: \\SERVER01\Software\Scripts\Invoke-LabStartup.ps1
                │                                   (as SYSTEM, before sign-in): reset student profile,
                │                                   ensure C:\StudentFiles, install/update/remove software,
                │                                   log to \\SERVER01\Logs$\<PC>.log
                │                                 • auto sign-in as LAB\student, AppLocker, Edge policy
                └── reads D:\Logs\*.log directly for the PCs tab
```

## Rust app (`src/`)

| File | Responsibility |
|---|---|
| `main.rs` | Thin executable: `lab_manager::run()`, or `service::run_service()` with `--service` (started by Windows) and `service::run_console()` with `--service-console` (the same loop in the foreground, for testing). Only it gets the admin manifest; `test = false` in Cargo.toml |
| `lib.rs` | `LabApp` state, sidebar navigation / central page / output console, confirmation modal, task completion (`handle_finished`), local script copy in `%ProgramData%\LabManager`. `run()` uses the wgpu renderer on DirectX 12 with its own adapter choice (GPU first, then WARP "Microsoft Basic Render Driver"): a fresh server has only OpenGL 1.1, which egui_glow cannot use. Start-up failures and panics go to a message box and `%ProgramData%\LabManager\startup-error.log`, since the release exe has no console. The C runtime is linked statically (`.cargo/config.toml`, `+crt-static`) so no Visual C++ Redistributable is needed |
| `theme.rs` | Colours, fonts (Segoe UI, Cascadia Mono or Consolas from `%WINDIR%\Fonts`, egui's fonts as fallback), cards, primary/danger buttons, callouts |
| `tabs/` | Modular tab submodules (`mod.rs`, `setup.rs`, `pcs.rs`, `software.rs`, `programs.rs`, `maintenance.rs`, `settings.rs`). Builds `PendingTask`s; validation before saving lists. Setup steps are `step_1` … `step_11` (via `tabs::step`), used by the wizard (opened from the sidebar); a step's main task carries `setup_step`. The PCs page refreshes itself every 60 s while it is open (`auto_refresh_pcs`, quiet read-only task), supports live filtering/search, and holds power, session and student-file actions for the selected PCs |
| `websites.rs` | Websites page: filter mode strip (allow-list / block-list / off) read from the server once per session (`Set-LabWebFilter.ps1 -Mode Show` → `LABFILTER:{"Mode","Count"}`, `TaskKind::Filter`), add box with duplicate / covered-by-parent checks, per-site remove, Apply bar that saves and re-applies only when the list in use changed |
| `wizard.rs` | First-run setup wizard: full window, step rail, Back / Next. Opens when `lab.json` did not exist or `setup-progress.json` says it is unfinished (an existing `lab.json` without a progress file counts as finished). The progress file `%ProgramData%\LabManager\setup-progress.json` holds the page, ticked checklist items, the adapter and the steps that succeeded, plus what the app last did that later pages depend on: the allowed-programs mode and whether those rules included RapidTyping, the web filter mode (restored after updates that ran with the filter off) and a size/time stamp of RapidTyping.exe when it was last protected (an update shows as "click again") — no secrets. A step can also be ticked by hand ("I did this another way") or by **Check what is already set up** (`Get-LabSetupState.ps1`). The page after step 11 holds the Office and RapidTyping cards. A task with `setup_step` marks its step done in `handle_finished`; steps 9 and 11 are done when their checklist is ticked; step 2 is also marked done when `USERDNSDOMAIN` equals the lab domain (the domain step reboots before it can report). **Detect** is an inline read-only PowerShell body that prints a `LABDETECT:{json}` line (`TaskKind::Detect`, hidden from the console like `LABSTATUS:`) |
| `install.rs` | Copies `current_exe()` to `%ProgramFiles%\Lab Manager\lab-manager.exe` (temp file + rename; skipped when already running from there). Shortcuts via a `WScript.Shell` task: current user's Desktop and the all-users Start menu (`CommonPrograms`). At every start, if installed and `%USERPROFILE%\Desktop` has no shortcut, the desktop one is created for that admin |
| `runner.rs` | One background task at a time (and none while the service holds `task.lock`). Wraps the body in a prelude (`$ErrorActionPreference='Stop'`, UTF-8 output, try/catch → `ERROR:` + exit 1), Base64 UTF-16LE for `-EncodedCommand`, streams stdout lines and decoded stderr through an mpsc channel. Windows PowerShell 5.1 writes warnings, errors and progress to a redirected stderr as CLIXML (`#< CLIXML` + `<Objs>`); `StderrDecoder` turns that back into `WARNING:` / error lines and drops progress records `CREATE_NO_WINDOW` on Windows |
| `config.rs` | serde models (`LabConfig`, `SoftwareList`, `AllowedPrograms`), embedded defaults and scripts, `deploy()`; `save()` also writes the `JoinPC` kit (`write_join_kit`, always overwritten) |
| `validate.rs` | Pure validation helpers, unit-tested |
| `installers.rs` | Software page "Installer on the share" and the step 5 checklist: Windows Open dialog (`rfd`, Windows only), `destination()` keeps the entry's share path (extension swapped if .msi/.exe changes), runs `Import-LabInstaller.ps1` as `TaskKind::Installer`; the `LABINSTALLER:` line updates Lowest version (and name, Match, MSI args for a new entry) and saves `software.json` |
| `office.rs` | Office card's own configuration file: Open dialog (`rfd`, Windows only), `check` (roxmltree, no DTD: `<Configuration>` root, `<Add>` with `<Product ID>`; warnings for a visible setup and a product other than ProPlus2024Volume), copy (temp file + rename) to `<SoftwareRoot>\Config\OfficeConfiguration.xml`, so backups and restores include it. `Invoke-LabSetup.ps1 -Step Office` (`Write-LabOfficeConfig`) checks it again, sets `SourcePath` on every `<Add>` to `\\<server>\Software\Office` and saves it as `Office\configuration.xml`; without the file it writes the built-in configuration |
| `help.rs` | Help tab: `<exe folder>\Docs` (guide PDF/docx, `Release notes.txt`) and `Scripts`, opened with explorer.exe; how-to list with Go there |
| `printers.rs` | Printers tab: reads the server's printers with `Set-LabPrinter.ps1 -Action List` (read-only, `TaskKind::Printers`, quiet refresh every 15 s while the page is open, paused after a failed background read) and shows the `LABPRINTERS:` line: a picker of the printers on the server (file and fax printers left out), the chosen printer's state, driver verdict, sharing (share name checked by `validate::is_printer_share_name`, not used by another printer), Students can print, Default printer on every lab PC, Pause/Resume, Print a test page, and its queue (Cancel, Cancel all). Stop sharing, students off and Cancel all go through `LabApp::ask`. Every action re-lists, so the page shows the result |
| `custom_scripts.rs` | Custom scripts tab: the teacher's own scripts in `<drive of SoftwareRoot>\LabScripts\<Name>` (`LabConfig::custom_scripts_dir`; not shared, created with `icacls` limited to Administrators and SYSTEM), one folder per script holding `<Name>.ps1\|.cmd\|.bat` and its files. Files are copied in on a background thread with the Open dialog (`rfd`, Windows only; temp file + rename). Run builds `Invoke-LabCustomScript.ps1 -Name -As Admin\|User [-ComputerName]` behind `LabApp::ask`; the Run a command card (PowerShell or cmd, typed text, its own Run as / On choices) builds `-Shell` with the text in the environment; Remove the script is an inline `Remove-Item` task with `After::ReloadCustomScripts` |
| `backup.rs` | Backup file format: zip (`manifest.json`, `App/`, `Config/`, `LabScripts/`, `Wallpaper/`, `Server/`) encrypted with a password in the age format (`age` crate, scrypt; no plugins). `pack`/`unpack`, `collect` (app files + the folder from `Backup-LabSettings.ps1`), safe zip names only, `prune` keeps the newest 8 in `<drive>\Backups` |
| `backup_page.rs` | Backup tab: make a backup (script gathers server parts → background thread packs, encrypts, writes, deletes the staging folder), list, open (background decrypt into `.restore-*`), restore (`Restore-LabSettings.ps1` + re-apply steps in the saved modes, `After::Restored` → `reload_from_disk`), "Use only its settings" for a new server. Passwords stay in the app |
| `schedule.rs` | The monthly update schedule (`schedules.json` in `%ProgramData%\LabManager`, written by the Updates page): day rules (Nth or last weekday, or day 1–28), next start, `updates_due` (run, wait, or skip a start missed by more than 3 hours), the script arguments. `schedule-state.json` keeps the last start the service handled, so saving a schedule never repeats or skips a run |
| `service.rs` | The background service "LabManager" (same exe, `--service`, SYSTEM, automatic start; `windows-service` crate). Every 30 s it writes `service.heartbeat` and checks the schedule; a run switches PCs on (`Start-LabPCs.ps1`), waits 5 minutes, runs `Start-LabWindowsUpdate.ps1`, and again 90 minutes later. Scripts run with the same prelude as the window, output in `Logs\`, one line per event in `activity.log` (shown on the Updates page). The machine-wide lock `task.lock` (`File::try_lock`) is taken by the service for each script and by `Runner` for every changing task, so the two never run one at the same time. It also starts `service_link` and `phone_web` |
| `tray.rs` | The window in the notification area (Windows): `tray-icon` with Open/Quit, close hides the window (`ShowWindow` on the Win32 handle: a hidden eframe window draws no frames), a per-user mutex so a second start shows the first window (named event) and exits, `--tray` starts hidden. `window.json` holds Keep running in the tray / Start at sign-in; the sign-in task "Lab Manager window" (Administrators group by SID, highest rights, no time limit) is made by the app for the installed exe and removed by the .msi on uninstall |
| `client_link.rs` | What Lab Client and the service say to each other over plain HTTP on port 8471 (lab network only): `Report` (check-in, file state, Submit) and `Reply` (PC name, sections, the running practical, folders to clean up); name tidying (`tidy_name`: capitals, letters, dots, hyphens), section/activity-id/extension checks, the work file name `Title_Section_Roll_NAME.ext` |
| `practical.rs` | The practical as the teacher started it (`practical.json` in `%ProgramData%\LabManager`: id `YYYY-MM-DD_HHMMSS_Title`, title, starting file or blank, extension, PCs, optional end time, ended, `CollectAgain`) and what the service knows per seat (`practical-status.json`: check-in, file state, saved/last seen, submitted, collected, open at the end, problem; the last 20 practicals in `Past` so their folders get cleaned up). Starting files live in `<SoftwareRoot>\Practicals\<id>`, collected work in `<drive>\LabWork\Practicals\<date title>` |
| `history.rs` | The practical records: `practicals.db` (SQLite, `rusqlite` with the bundled library, WAL, 5 s busy timeout) in `%ProgramData%\LabManager`. Tables `practicals` (id, kind, title, session, extension, start file, end time, started, ended, closed, folder, end collected, the definition as JSON) and `seats` (practical, PC, section, roll, name as typed, file state, saved/last seen/submitted/collected, files, open at the end, problem). The service writes it on every status save (`record`, then `close_others` for any practical that is no longer running) and reads it when it takes a practical whose `practical-status.json` is missing (`open_seats`); the window only reads the past list (`past`). Backup copies it with `VACUUM INTO` (`App/practicals.db`); Restore adds the practicals that are not here yet (`merge_from`, `INSERT OR IGNORE`). Schema 2 adds `students` (practical, section, roll, name, PC, the classes checked in "1,2", last submitted, last collected, the last collected file on the server), filled by `record` from every seat with a check-in; `last_work` finds a student's file for the next class and `students_csv` writes the Student list (UTF-8 with BOM for Excel) |
| `students.rs` | Settings, Students: classes and sections, kept flat in lab.json as `Sections` ("9 A": the class is everything before the last space) and `ClassSizes` (section → number of students, 1–60; missing means 60). Lab Client gets both in `Reply` and offers roll numbers 1 to the size; the service and the seat plan check against it. No student names are stored |
| `class_mode.rs` | What the lab PCs show while no practical or exam runs on them: `class-mode.json` in `%ProgramData%\LabManager` (`Screen`: `School`, the default, `Class` or `Desktop`), written by the Class page, read by the service when it changes and sent in every `Reply` |
| `logo.rs` | The school's logo: chosen in Settings, saved as `<SoftwareRoot>\LabClient\logo.png` (at most 1200 px), copied next to `lab-client.exe` by the startup script |
| `practical_page.rs` | Class tab: the card "What the lab PCs show" and practicals and exams (one `PracticalPage`; the Type dropdown sets its `ActivityKind`, or the running one's kind wins, which decides the words, the folder and the exam extras: session, seat plan with mismatches in red, exam mode card, also shown whenever exam mode is on). Start form (type, name, blank or starting file, kind, which PCs, optional end), the running practical (stat tiles, same student twice warning, seat grid with each seat's state), End practical now and Collect again (write `practical.json`; the service does the work), End and shut down (ends it, waits up to 3 minutes for each checked-in seat's final work, then runs `Invoke-LabPcAction.ps1 -Action PowerOff` on the PCs taking part whose work is in; `shutdown_check` runs every frame on any page), Open the collected work, Close this practical, one past list of both kinds (`History::past(None, …)`) with a Type column |
| `exam.rs` | Exam mode: `exam-mode.json` in `%ProgramData%\LabManager` (started, applied, the filter and program modes before, the chosen program folders; the file existing means exam mode is on, which also makes the service skip monthly updates), `ALWAYS_ALLOWED` (Lab Client, Veyon), the task bodies to turn it on (Set-LabWebFilter Exam, EdgeExam, New-LabAppLockerPolicy -ExamFolders, Set-LabStudentWorkAccess Block, restart) and off (share Allow, the earlier filter + Edge step, the earlier AppLocker mode, policy refresh). The plan had it in `Config\`; it lives with the app's state instead because it is the server's state, not a list the teacher edits |
| `exam_page.rs` | The exam parts of the Class page: exam mode card (program checkboxes, turn on with a confirmation, turn off, turn on again after a failed run), seat plan field, Export as one zip (`Compress-Archive`) |
| `service_link.rs` | Inside the service: a `tiny_http` listener on port 8471 (firewall rule "Lab Manager - Lab Client", remote addresses = the PC addresses) and a worker every 2 s. The PC is known by its fixed address (`LabConfig::pc_ip`), never by what it says. A check-in is accepted only with a section from Settings and a tidy name. Submit queues that seat; the end of the practical (End now or the end time) queues every seat not yet collected after Submit; PCs that do not answer are tried again every 2 minutes. During an exam (not ended) every checked-in seat not yet collected after Submit is queued every 10 minutes (safety copies), and exam collection adds `-Kind Exam -Manifest`. Collection runs `Get-LabPracticalWork.ps1` under `task.lock` and records each `LABCOLLECT:` line; seats that submitted or are collected at the end get `-Remove`. **Classes:** `PracticalDef.round` (0 for the first class) and `resumed` (Resume or Continue in a new class: `PracticalDef::resumed`); a new round starts with empty seats in the same folder and leaves the past list. A check-in counts only with the report's `Round`; in a later round a check-in without a file is looked up in the records (`last_work`): found, `Send-LabPracticalWork.ps1` copies it to the PC (`Restore::Copying`, then `Done`, or `Failed` and tried again after 2 minutes); not found, `Restore::Fresh` |
| `phone.rs` | Phone access settings: `phone-access.json` in `%ProgramData%\LabManager` (enabled, Cloudflare team name, hostname, Access AUD tag, up to 10 emails, who turned it off from the phone and when). No secrets. `problems()` lists what blocks turning it on |
| `phone_auth.rs` | The check of every phone request: the `Cf-Access-Jwt-Assertion` header must be an RS256 token signed by one of the team's Access keys (`https://<team>.cloudflareaccess.com/cdn-cgi/access/certs`, fetched with PowerShell `Invoke-WebRequest` as a `LABKEYS:` line, kept 6 h, fetched again for an unknown key at most every 5 min), with the AUD tag, the issuer, a valid `exp`/`nbf` (30 s leeway) and an email on the list (`jsonwebtoken`, rust_crypto). Refusals give the phone a plain reason, never the token |
| `phone_web.rs` | Inside the service: a `tiny_http` listener on `127.0.0.1:8470` only (the tunnel's target; no firewall rule). Answers 503 while phone access is off (settings re-read when the file changes). Every request passes `phone_auth`; a POST also needs the `X-Lab-Phone: 1` header and, when an `Origin` is sent, `https://<hostname>` (CSRF). Security headers (CSP `default-src 'self'`, no-store, frame deny). Routes: the page (`phone_site/`), `GET /api/state` (PCs, practical/exam seats with roll numbers only, filter, exam mode, updates, backups, the running job), `GET /api/backup?name=` (only names from `backup::list`), `POST /api/upload?name=` (one starting file, 20 MB, safe name, `PhoneUploads\`), `POST /api/action` (refresh PCs, PC actions incl. Apply rules now, practical or exam start (blank file, uploaded file or website; full screen; all or chosen PCs; exam session and seat plan, parsed by `practical::parse_seat_plan`), end/collect again/continue in a new class/close, resume a closed practical from `History`, site list changes (`Sites`: add / on / off / remove by name, checked with `websites::check_lists`, saved, and the filter re-applied when the changed list is in use), exam mode on with EXAM typed / off, filter with OFF typed for Off, updates now, backup with a password, phone off). Jobs run one at a time under `task.lock`; filter and updates are refused during exam mode; every action goes to `activity.log` as `Phone (<email>): ...` |
| `phone_site/` | The phone page (`index.html`, `app.css`, `app.js`, embedded): tabs PCs (problems filter, one PC's details) / Class (Practical or Exam dropdown, exam mode, past list) / Websites (filter mode, site lists with changes kept on the phone until Apply) / More, a confirm sheet that asks for the typed word, polling `/api/state` every 5 s; server text is always inserted as text |
| `phone_page.rs` | Phone access tab: the Cloudflare steps, settings form (team, hostname, AUD, emails), tunnel token (password field, sent only as `LAB_TUNNEL_TOKEN` to `Install-LabTunnel.ps1 -Action Install` behind `LabApp::ask`, cleared at once), Check (`-Action Status`, read-only, `TaskKind::Tunnel` → `LABTUNNEL:`), Turn phone access off (settings first, then `-Action Stop`), Remove. Refused while `ServerIsStudentSeat`. `After::PhoneAccess(true)` saves enabled; the sidebar shows "Phone access is ON". The window re-reads `phone-access.json` and `setup-progress.json` when another program (the service) changes them, and the two site lists unless the Websites page has unapplied changes (then it warns) |
| `wallpaper.rs` | Wallpaper tab: picture chosen with the Open dialog (`rfd`, Windows only) or dropped on the window, preview texture, `convert_to_jpeg` (image crate, scaled to at most 3840 px, temp file + rename) to `<SoftwareRoot>\Wallpaper\wallpaper.jpg`, then `Set-LabWallpaper.ps1` |

### Lab Client (`client/`)

A second crate in the workspace, `lab-client.exe`, run on every lab PC by the signed-in user
(asInvoker manifest; `build.rs` of the main crate would give every bin of its package
requireAdministrator, hence the separate package). It uses the main crate as a library for
`client_link`, `theme`, `kit` and `tray`.

- `client/src/lib.rs`: arguments (`--server`, `--files`, `--port`), the report thread (every 5 s,
  `ureq`, 4 s timeout), check-in (copies the starting file from
  `\\<server>\Software\Practicals\<id>\` or makes a blank file: empty for documents, sheets and
  slides, an empty database for .accdb and .odb from `client/assets` (see the README there); keeps
  `checkin.json` next to it so a restart resumes; a check-in from another class of the same
  practical (`Round`) is not taken, and at a check-in for a later class leftover files move to
  `Earlier` and Lab Client waits for the server's copy or `Fresh`), Submit, file state (LibreOffice `.~lock.<name>#`,
  Office `~$` owner file, Access `<name>.laccdb`, a file opened without sharing, or a window with the file's
  name in its title: LibreOffice locks a blank file only at its first save, Notepad never), clean-up of old
  practical folders the server names. Open runs the program for the kind of file through App
  Paths (`ShellExecuteW` with `WINWORD.EXE`, `EXCEL.EXE`, `POWERPNT.EXE`, `MSACCESS.EXE` or
  `soffice.exe`), so Windows does not ask which program; if that fails, the file's usual program.
- `client/src/ui.rs`: the window and the icon. No Close, Quit or Exit anywhere: no close button,
  Alt+F4 hides, no Quit in the menu, no taskbar button, hidden after its first frames. The icon
  (green) and its menu (Open Lab Client, What is running now, Help, About Lab Client) bring it
  back; a second start shows the first window. While a practical waits for the student (not
  checked in, or time is up and not submitted) the window comes forward and stays on top.
- Students could still end it with Task Manager: `DisableTaskMgr` is set in Lab - Student
  Restrictions. It comes back at the next sign-in (HKLM `Run`).
- Distribution: the .msi puts `lab-client.exe` next to `lab-manager.exe`; at each start Lab
  Manager copies it to `<SoftwareRoot>\LabClient` when it changed (`config::copy_lab_client`);
  each PC's startup script copies it to `C:\Program Files\Lab Client` and sets the `Run` value
  `LabClient`. `New-LabAppLockerPolicy.ps1` always allows `%PROGRAMFILES%\Lab Client\*`.
- **Website practicals**: an `Activity` with a `Url` needs no check-in; Lab Client opens it in
  Edge's kiosk mode (`--kiosk <url> --edge-kiosk-type=fullscreen`, own profile folder under
  `%LOCALAPPDATA%\Lab Client\Edge`) once per class and closes Edge at the end. Nothing is
  collected.
- **Time up**: once per class Lab Client saves and closes the student's open file itself
  (`client/src/win.rs`: cancels open dialogs with Esc, brings each window whose title holds the file name to the front, Enter
  in a spreadsheet, Ctrl+S, waits up to 15 s for the file to change, WM_CLOSE, ends the process
  after 20 s), then submits. Submit by the student does the same when the file is still open.
  The service waits up to `END_GRACE_SECONDS` (90 s) after the end before the final collection,
  unless every checked-in student has already submitted.
- **Full screen** (`Locked` on the practical, `Phase` in `client/src/lib.rs`, the screen in
  `client/src/guard.rs`): works in the student's normal session, as the student, without a
  restart. Lab Client covers the whole screen and is topmost while it waits for the student
  (`Attend`: check-in, file closed, time up, submitted). While the file or website is open
  (`Work`) the guard, every 300 ms, maximises the program over the hidden taskbar, removes its
  Minimise and Maximise buttons, and keeps Lab Client underneath, so closing the program shows
  it; dialogs are left alone. Programs open at the start are minimised, not closed. A low-level
  keyboard hook blocks the Windows key, Alt+Tab, Alt+Esc and Ctrl+Esc; Lab Client first gives up
  winit's raw keyboard input, or Windows would skip the hook while Lab Client itself is in front. It all ends by
  itself when the practical has ended and the server has the work (`Shared::finished`), or when
  the teacher closes it; a PC whose work could not be collected stays locked until then. Lab Client must never run as administrator: every program it
  starts would be one too.
- **What a PC shows without a practical** (`Shared::free_phase`): the server's `Reply.screen`.
  `School` is `Phase::School`, the school's name and logo on top of everything, with late programs
  minimised; it is also shown until the first answer, so a PC without the server stays there.
  `Class` is `Phase::Home`; `Desktop` is `Phase::Off`. The last answer counts while the server is
  not reachable. A full-screen practical comes first; one that is not in full screen shows the
  desktop (or the home screen) even under `School`. For an administrator (`win::is_administrator`)
  Lab Client stays in the background, unless it was started with `--shell`. On a PC without
  Explorer, `Desktop` starts `explorer.exe`, which brings the desktop and taskbar although the
  policy names another shell; they stay hidden underneath afterwards.
- **Start in Lab Client** (optional, per PC, `Set-LabClientStart.ps1`): the policy "Custom User
  Interface" starts `lab-client.exe --shell` for the student instead of Explorer, so there is no
  desktop, taskbar or Start menu. `--shell` only keeps a second process with the window running
  (`--shell-window`).
- **The home screen** (`Phase::Home`, `client/src/ui/home.rs`): the programs and
  websites in `home.json`, My files, Student Work, Restart and Shut down. The guard pins every
  program as in a full-screen practical (whole screen, no Minimise and Maximise) and keeps Lab
  Client behind it, so the next one is opened after closing it. A website (`HomeWebsites` in
  lab.json, or `HomePage` while that is empty) and the student's .html and .pdf files open in Edge's
  kiosk mode with the profile folder `Lab Client\Home`; it has no title bar, so Lab Client puts a
  small Close window on top of its corner (Edge puts itself back over the whole screen when it is
  moved, so there is no room for a bar). The last `Reply` is kept in
  `<StudentFiles>\.lab-client.json` while a full-screen practical runs (used for up to 12 h), so a
  restart without the server returns to it. While nobody has checked in, programs that open late
  are minimised on every check. The taskbar is hidden and the shortcuts are blocked here too.
  The startup script writes `home.json` and `Icons\` next to `lab-client.exe` from the public
  shortcuts (`Update-LabHome`) and keeps a spare copy of the program (`Confirm-LabClientStart`);
  without any copy it turns automatic sign-in off, so the PC stops at the sign-in screen.
- **Ctrl+Alt+Del**: the startup script (`Set-LabKeyboardFilter`) switches Keyboard Filter on once
  and blocks Ctrl+Alt+Del for everyone but administrators, all the time, not only during a
  practical. Windows 11 Pro has no Keyboard Filter. Its "breakout" key (five presses show the
  sign-in screen) is moved from the Windows key to Scroll Lock. There is no separate exam
  account: practicals and exams run in the student account.
- Files never travel over the HTTP link: the server fetches them with
  `Get-LabPracticalWork.ps1` (WinRM, `Copy-Item -FromSession`), so students get no write access to
  any server folder.

### Where scripts are run from

`LabApp::script_path(name)` uses `D:\Software\Scripts\name` once the share exists. Before that
(first setup steps), it uses the app's private copy in `%ProgramData%\LabManager\Scripts`,
refreshed at every start (`sync_local_scripts`). `LabCommon.ps1` finds its settings at
`..\Config\lab.json` relative to the script folder, so both locations work.

### Task flow

1. A button builds a `PendingTask { kind, title, body, env, after }`.
2. Destructive ones go through `LabApp::ask` (modal; `require_word` for the worst).
3. `Runner::start` spawns `powershell.exe` with secrets in `env`. The runner has two slots: one
   for tasks that change something (one at a time) and one for read-only queries, so a PCs
   refresh or filter check never blocks a button. A task goes to the read-only slot only when
   `is_read_only_task` (lib.rs) agrees: a read-only kind, no env, no follow-up, and a body that
   is exactly one of `READ_ONLY_SCRIPTS` (script + arguments) or a known inline body. Quiet
   read-only tasks (auto refresh) log only their errors.
4. `Runner::poll` (every frame, repaint every 250 ms while busy) collects lines. The finish line
   gives the total time and when the first output came (PowerShell start-up cost).
5. On finish, `handle_finished`: `TaskKind::Status` parses the `LABSTATUS:` JSON line into the
   PCs table, `TaskKind::Filter` the `LABFILTER:` line into `filter_live`.
   `After::DeployToShare` / `After::ReloadLists` run on success only. The result is shown as a
   toast (bottom right); a failure also opens the Activity console.

Start-up file work (local script copy, deploy, list reload) runs on the second frame
(`finish_startup`) so the window appears first; `write_text` skips files whose bytes are
unchanged. `LAB_MANAGER_DEBUG=1` shows frame time and the graphics adapter.

## Settings and lists

| File (on the share, `D:\Software\Config`) | Read by | Written by |
|---|---|---|
| `lab.json` | every script (`Get-LabConfig`) | app (Settings tab; copy also in `%ProgramData%\LabManager`) |
| `software.json` | `Invoke-LabStartup.ps1` on every PC | app (Software tab: programs to install, programs to remove, Windows apps to remove) |
| `allowed-programs.json` | `New-LabAppLockerPolicy.ps1` | app (Allowed programs tab) |
| `printers.json` | `Invoke-LabStartup.ps1` on every PC | `Set-LabPrinter.ps1` (Printers tab) |
| `AllowedSites.txt`, `BlockedSites.txt` | `Set-LabWebFilter.ps1`, `Invoke-LabSetup.ps1 -Step EdgeAllowList` | app (Websites tab) |

PC addresses: `Get-LabPcIp -Lab -Number N` (LabCommon.ps1) and `LabConfig::pc_ip` return the
entry for `"N"` in `PcAddresses` when there is one, else `NetworkPrefix + PcIpOffset + N`.
`PcAddresses` holds only PCs whose address differs from that formula; `tidy_pc_addresses`
drops other entries (and PC numbers above `PcCount`) on save. The Settings page checks that
every address is in the server's network, unique, not a server/router/AdGuard address and
inside `FilterSubnets`.

Placeholders inside `software.json` strings, expanded on each PC: `{SHARE}` (`\\SERVER01\Software`),
`{SERVER}`, `{JAVA_HOME}`, and `%ENVIRONMENT%` variables.

## Scripts (`scripts/`)

| Script | Runs on | Purpose |
|---|---|---|
| `LabCommon.ps1` | — | `Get-LabConfig`, `Get-LabPcNames`, `Get-LabCustomScriptsFolder`, `Write-LabRemoteError`, `Get-LabMacTable`/`Save-LabMacTable`, `Get-LabNeighborMac` |
| `Invoke-LabSetup.ps1 -Step …` | server | ListAdapters, ServerBasics, Domain, Network, Accounts, Shares, GroupPolicy, EdgeAllowList, EdgeOpen, EdgeExam (Edge blocks every site), Veyon, VeyonComputers, Office, RapidTyping, LabComputers (moves LAB-NN computer objects into Lab-Computers), Laps (schema, self-permission, LAPS policy in Lab - Computer Settings) |
| `Get-LabPracticalWork.ps1 -Id -Folder -Seat [-Final] [-Remove] [-Kind Practical\|Exam] [-Manifest]` | server (service) | copies each seat's files from `<StudentFiles>\<Kind>\<Id>` on the PC (remoting session, `Copy-Item -FromSession`, lock and owner files left out) to `<Folder>\<who> (<PC>)`; `-Final` PCs also report whether the file was still open; `-Remove` PCs (after Submit or at the end) then delete their copies whose SHA-256 matches the server's, unless the file is open (`checkin.json` stays); files in the PC folder's `Earlier` subfolder go to `<Folder>\Earlier (<PC>)` and are deleted from the PC; one `LABCOLLECT:` line per PC. `-Manifest` writes `collected.csv` (Seat, File, Bytes, Modified, SHA256) in `<Folder>`. `<Folder>` must be under `<drive>\LabWork` (or `<drive>\Exams` for `-Kind Exam`) and gets an administrators-only ACL when created |
| `Send-LabPracticalWork.ps1 -Id -Pc -Source -Name` | server (service) | a later class of a practical: copies a student's last collected file (`-Source`, under `<drive>\LabWork`) to `<StudentFiles>\Practical\<Id>\<Name>` on the PC they checked in at (`Copy-Item -ToSession`); a file already there is never overwritten; one `LABRETURN:` line |
| `Invoke-LabStartup.ps1` | each PC (GPO startup, SYSTEM) | profile reset, AppIDSvc, student files + desktop shortcuts, wallpaper copy, Wi-Fi allow filters (saved networks + deny-all, marker `C:\ProgramData\Lab\wifi-allowed.txt`), Bluetooth off, software, Windows apps from `WindowsApps` (`Remove-LabWindowsApps`: Store apps deprovisioned + removed for all users at every start; optional features and Windows features only when the list or the Windows build changed, marker `C:\ProgramData\Lab\windows-parts-removed.txt`; `$KeptWindowsApps` never removed; see `docs/WINDOWS-APPS.md`), MySQL Workbench connection for the seat (`labNN`, no password) in the Default profile, printers from `printers.json` (`Sync-LabPrinters`: driver from the share with `pnputil /add-driver /install` + `Add-PrinterDriver`, per-machine connection `printui /ga`, `/gd` for the server's printers no longer listed, Spooler restart when changed, HKLM Run value `LabDefaultPrinter` = `printui /y` for the default) |
| `New-LabAppLockerPolicy.ps1 -Mode Audit\|Enforce [-ExamFolders]` | server | builds AppLocker XML (`-ExamFolders` replaces the allowed folders for exam mode; Lab Client is always added), `Set-AppLockerPolicy -Ldap` into "Lab - AppLocker" |
| `Set-LabWebFilter.ps1 -Mode AllowList\|BlockList\|Exam\|Off\|Show` | server | DNS query resolution policy for the lab client subnets (Exam: only the required Windows sites and the lab domain); `Show` ends with `LABFILTER:{json}` (`TaskKind::Filter`) |
| `Get-LabStatus.ps1` | server | async ping, fixed IP (`Get-LabPcIp`), last log line, ERROR/FATAL/WARNING lines of the last start (`Problems`), last Windows Update log line (`UpdateLog`) → `LABSTATUS:` JSON |
| `Get-LabSetupState.ps1` | server | read-only: which setup steps are done on this server (also those run by hand) and which lab PCs joined outside Lab-Computers → `LABCHECK:` JSON (`TaskKind::Check`). The app only adds ticks from it, never removes them |
| `Set-LabStudentWorkAccess.ps1 -Access Block\|Allow` | server | `Block-SmbShareAccess` / `Unblock-SmbShareAccess` of `<NetBios>\<StudentGroup>` on the StudentWork share (exam mode); Block also closes open files on the share |
| `Invoke-LabPcAction.ps1 -Action Restart\|PowerOff\|SignOut\|Lock`, `Clear-LabStudentFiles.ps1`, `Start-LabWindowsUpdate.ps1 [-Restart At\|Now\|Never] [-RestartAt HH:MM]` (log ends with `LABUPDATE:`) | server → PCs via WinRM | maintenance; restart/power off are forced (`shutdown /f /t 3`); power off is a hybrid shutdown (`/hybrid`, falls back to a full one) and leaves the marker `C:\ProgramData\Lab\restart-after-wake.txt`, sign out/lock use the sessions of the PC's `explorer.exe` processes (`logoff`, `tsdiscon`) |
| `Start-LabPCs.ps1` | server | Wake-on-LAN: magic packets from `ServerIp` to the lab broadcast and 255.255.255.255 (UDP 9 and 7), MACs from `Config\pc-mac.json` (written by `Get-LabStatus.ps1` from the neighbour table); then waits up to 4 minutes and restarts each PC that was off and still has the power-off marker (the startup script removes it at every real start), so the student reset runs after a wake from hybrid shutdown |
| `Set-LabClientStart.ps1 -Mode On\|Off\|Update [-ComputerName]` | server | GPO "Lab - Start in Lab Client" and its OU `Start in Lab Client` in Lab-Computers; moves the PCs' computer accounts in or out and keeps the list in `Config\client-start.json` (only this script writes it). Takes effect at the PC's next restart. The GroupPolicy step runs `Update` when a PC is listed; after moving to a new server, switch the PCs on again |
| `Get-LabAdminPassword.ps1 -ComputerName` | server | `Get-LapsADPassword -AsPlainText`, printed only |
| `Invoke-LabLocalAccounts.ps1 -Mode List\|Remove` | server → PCs via WinRM | local users other than SID RID 500/501/503/504; Remove needs a LAPS entry for the PC first (`-SkipLapsCheck` to override) |
| `Install-LabAdGuard.ps1 -Step Install\|Status\|Remove` | server | second address `AdGuardIp` (SkipAsSource), Windows DNS listens on `ServerIp` only, AdGuard Home service (zip from `<SoftwareRoot>\AdGuard` or GitHub latest + `checksums.txt`), first-run API (web 127.0.0.1:3000, DNS `AdGuardIp:53`), upstream = `DnsForwarders`, rate limit 0, Windows DNS forwarder = AdGuard without root hints. Password only from `LAB_ADGUARD_PASSWORD` |
| `Import-LabInstaller.ps1 -Source <file> -Destination <path in share> [-WithFolder]` | server | copies an installer into the share (temp + rename, robocopy of its folder with `-WithFolder`), previous one to `<SoftwareRoot>\Previous`, reads MSI ProductVersion/ProductName (WindowsInstaller COM) or the exe version; prints `LABINSTALLER:{json}` |
| `Invoke-LabPolicyRefresh.ps1 [-ComputerName]` | server → PCs via WinRM | "Apply now on PCs": `gpupdate /target:computer /force` as SYSTEM, `gpupdate /target:user /force` in the student's session (one-off task); offered after any task that changes Group Policy (`changes_group_policy`) |
| `Backup-LabSettings.ps1 -Destination <folder in Backups>` / `Restore-LabSettings.ps1 -From <folder> [-WithProgress]` | server | gather the server parts of a backup (Backup-GPO, Veyon keys + config, AdGuardHome.yaml, installers.csv, server-info.json) / put an opened backup's files back (Config, app lab.json, LabScripts, wallpaper, Veyon, AdGuard; GPO backup kept for reference) |
| `Install-LabTunnel.ps1 -Action Install\|Stop\|Status\|Remove` | server | Cloudflare Tunnel for phone access: `cloudflared-windows-amd64.exe` from `<SoftwareRoot>\Cloudflared` or the latest GitHub release (SHA256 from the release notes), version 2025.4.0+ (`--token-file`), to `C:\Program Files\cloudflared`; token from `LAB_TUNNEL_TOKEN` (or the saved one) to `%ProgramData%\LabManager\Tunnel\token.txt` (folder: SYSTEM + Administrators, `icacls /inheritance:r`); service "Cloudflared" `tunnel --no-autoupdate --logfile ... run --token-file ...`, restart on failure; waits up to 30 s for "Registered tunnel connection". Stop = stopped + Disabled. Ends with `LABTUNNEL:{Installed,Running,Connected,Version}` |
| `Set-LabWallpaper.ps1 [-Style Fill\|Fit\|Stretch\|Center] [-Remove]` | server | Desktop Wallpaper policy (`Wallpaper`, `WallpaperStyle`) in Lab - Student Restrictions, local copy for the server seat (only when `ServerIsStudentSeat`) |
| `Set-LabPrinter.ps1 -Action List\|Share\|Unshare\|Students\|Default\|Pause\|Resume\|TestPage\|CancelAll\|CancelJob [-Name] [-ShareName] [-Allow] [-JobId]` | server | the printers on the server (`Get-Printer` Local + Print, without PORTPROMPT:/FILE:/NUL:/SHRFAX:/XPSPort:/OneNote ports), their driver (x64, version, package in the DriverStore or inbox), sharing, student permission (SDDL) and queue (`Win32_PrintJob`, with the PC in `HostPrintQueue`) → `LABPRINTERS:{json}`. Share: driver package folder robocopied to `<SoftwareRoot>\Printers\Drivers\<package>`, Spooler automatic and running, `Set-Printer -Shared -ShareName -Published:$false`, `-PermissionSDDL` with BA/SY manage, CO own documents, Lab Teachers print + manage documents, Lab Students print (no Everyone), firewall rules "Lab - Printing from lab PCs (spooler RPC / RPC endpoint mapper)" from `FilterSubnets`, entry in `Config\printers.json`. Unshare and Default only change sharing and that list |
| `Invoke-LabCustomScript.ps1 -Name <script>\|-Shell PowerShell\|Cmd [-As Admin\|User] [-ComputerName] [-TimeoutMinutes 10]` | server → PCs via WinRM | once, now, on the PCs that answer (others listed and skipped): `New-PSSession`, `Copy-Item -ToSession` of the script folder to `C:\ProgramData\Lab\Run\<run id>\<Name>`, the run folder limited to Administrators and SYSTEM, a `run.cmd` wrapper (own folder, output to one file, input from nul). Admin: `Start-Process` in the WinRM session (session 0, no window, no network shares). User: one-off scheduled task `\Lab\...` as the owner of `explorer.exe` (`LogonType Interactive`, `RunLevel Limited`), Modify on the run folder for that user; skipped when nobody is signed in. Waits up to the time limit, prints exit code and the last 40 output lines per PC, deletes the copy; throws when any PC had a problem. `-Shell` runs a typed command instead: the text comes only from `LAB_CUSTOM_COMMAND` (`PendingTask.env`), is saved as `Command.ps1` (UTF-8 BOM) or `Command.cmd` (OEM code page, `@echo off` first) in a temp folder on the server, and is deleted afterwards |
| `Join-LabPC.ps1 [-Number N] [-WhatIf]` | each PC, by hand, from `<SoftwareRoot>\JoinPC` | fixed IP (`Get-LabPcIp`), DNS = server, rename + `Add-Computer`, restart; elevates itself from a local temp copy |
| `Start-LabJoinServer.ps1 [-Hours 4] [-Stop]` | server | scheduled task "Lab Join Server" (SYSTEM) running `Invoke-LabJoinServer.ps1`, firewall rule "Lab - Join server (HTTP)" (TCP 80, LocalSubnet), checks `http://127.0.0.1/join`; `-Stop` removes both |
| `Invoke-LabJoinServer.ps1 [-Prefix] [-Hours]` | server (task) | `HttpListener` on `http://+:80/join/`, GET only, lab network only: `/join` = bootstrap (downloads the three kit files to `%TEMP%\LabJoin-<guid>`, runs Join-LabPC in a child `powershell.exe -ExecutionPolicy Bypass`), `/join/Scripts/Join-LabPC.ps1`, `/join/Scripts/LabCommon.ps1`, `/join/Config/lab.json` from the JoinPC kit; log `<LogRoot>\JoinServer.log`; stops after `-Hours` |
| `New-LabMySqlUsers.ps1 -Mode Create\|Reset [-Seat N] [-Apply]` | server | SQL for labNN databases/logins (password `password` for every seat, reset by Create); `-Apply` runs mysql.exe with a temporary option file; Create also saves the server seat's Workbench connection |

## Group Policy objects created by `-Step GroupPolicy`

| GPO | Linked to | Contents |
|---|---|---|
| Lab - Computer Settings | Lab-Computers | Restricted Groups "Member of": the domain group Lab Manager Servers (only the server's computer account, for the service) joins each PC's Administrators (GptTmpl.inf, written directly, `Set-LabServerGroup`), loopback Merge, wait for network, no first-logon animation, no script timeout, WinRM (listener `*`, firewall from server only), ping from server, Windows Update notify-only + no notifications, no sleep, no Store, removable storage always denied (`Deny_All`; the same user setting in Lab - Student Restrictions covers the server seat), auto-logon GPP registry, WinRM service auto, Edge `HideFirstRunExperience`, LibreOffice policies (`HKLM\Software\Policies\LibreOffice`, `Value` + `Final`), apps may not access radios, no ICS/hotspot, no network bridge, Point and Print restricted (`RestrictDriverInstallationToAdministrators` 1, connections only to the server's names, warning and elevation prompts kept), Windows Security: Defender real-time/behaviour/script/download scanning, PUA block, cloud protection (advanced MAPS, safe samples, block at first sight, `MpCloudBlockLevel` 2), network protection (block), 14 attack surface reduction rules in block mode (`Set-LabDefenderPolicy`), Windows and Edge SmartScreen without override, enhanced phishing protection, exploit protection locked (`Set-LabSmartScreenPolicy`), memory integrity and LSA protection without UEFI lock, `RunAsPPL` policy value (24H2+), vulnerable driver block list via memory integrity (`Set-LabDeviceSecurityPolicy`) |
| Lab - Student Restrictions | Lab-Computers + Domain Controllers | user side, security-filtered to Lab Students (+ Read for Domain Computers/Controllers): no Control Panel/Run/cmd/regedit/lock/change password, no network icon, wallpaper locked (and set by `Set-LabWallpaper.ps1`), Edge policies incl. no first-run/promotions, Office first-run/sign-in/Start screen off, Documents → `C:\StudentFiles` (GPP registry User Shell Folders), `LegacyDefaultPrinterMode` 1 (GPP registry: Windows does not move the default printer) |
| Lab - AppLocker | Lab-Computers | AppLocker rules (script-written), AppIDSvc auto (GPP registry; also enforced by the startup script) |
| Lab - Startup | Lab-Computers | `Machine\Scripts\scripts.ini` (written directly) + Scripts CSE in `gPCMachineExtensionNames` |
| Lab - Start in Lab Client | Lab-Computers / Start in Lab Client | only when switched on for a PC: loopback Merge, `Shell` = Lab Client for the student group; administrators keep Explorer |
| Server - Student Seat | Domain Controllers | loopback Merge, Edge `HideFirstRunExperience`, LibreOffice policies |
| Default Domain Controllers Policy | (existing) | `SeInteractiveLogonRight` += Lab Students (GptTmpl.inf, written directly) |

The two Domain Controllers rows (and the DC link of Lab - Student Restrictions) apply only when
`ServerIsStudentSeat` is true (`Test-LabServerSeat`; a lab.json without the key counts as true).
With a dedicated server, `Remove-LabServerSeat` undoes an earlier seat setup: it removes both DC
OU links (the GPOs stay) and only the Lab Students `*SID` from `SeInteractiveLogonRight` (with
`Step-GpoVersion`); it refuses to leave the right empty. The Shares step then creates no
StudentFiles folder on the server, and `New-LabMySqlUsers.ps1` makes `PcCount` seats instead of
`PcCount + 1`.

Things without a PowerShell cmdlet are written as files (scripts.ini, the two GptTmpl.inf) followed by
`Step-GpoVersion`. Drive mapping and desktop shortcuts were replaced by public-desktop shortcuts
created by the startup script, to avoid more direct GPP XML editing.

## Web filter

`Set-LabWebFilter.ps1` keeps one server-level DNS query resolution policy named
"Lab web filter" with `-Action DENY`, criteria `ClientSubnet EQ,LabPCs` AND `FQDN NE,<list>`
(allow-list) or `FQDN EQ,<list>` (block-list). Each domain is added as `d` and `*.d`.
The client subnet "LabPCs" comes from `FilterSubnets` in lab.json (default .96/27 and .128/28,
covering the fixed LAB-NN addresses; Settings warns when a PC address is outside them). The server itself is not filtered. Edge has a second layer
(URLBlocklist `*` + URLAllowlist) that is kept in step by `EdgeAllowList` / `EdgeOpen`.
Running the GroupPolicy step again keeps Edge open when it was opened (block-list or off): it
rewrites the Edge allow-list only for a new GPO or when `URLBlocklist` is already set.
