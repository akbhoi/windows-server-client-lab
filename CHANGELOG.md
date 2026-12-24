# Changelog

## Unreleased

- Fixed: the startup log could leave out Windows' error code for a shared printer that was not added.

## 2.7.0 — 2026-12-24

- New: the Practical & exam page is now the **Class** page. At its top, **What the lab PCs show**
  has three choices for all lab PCs, which change within a few seconds:
  - **School screen** (the default): the school's name and logo in large letters over the whole
    screen. Students cannot open anything.
  - **Class**: the screen with programs, websites and files, now on every PC, also those that start
    with the Windows desktop.
  - **Windows desktop**: Lab Client is hidden, also on PCs that start in Lab Client.

  A practical or an exam comes first on the PCs taking part. The choice stays until you change it.
  Administrators who sign in on a PC keep the desktop.
- **After this update the PCs show the school screen until you choose something else** on the Class
  page, also when the server cannot be reached after a PC starts. (A PC that starts in Lab Client used
  to show the programs after a minute without the server.)
- New: **School logo** in Settings, "School and class screen". It is part of the backup.
- Changed: the Windows key, Alt+Tab and the taskbar no longer work on the class screen.
- New: **Websites** on Lab Client's home screen, next to the programs and files. Choose them in
  Settings, "School and class screen". A website opens in Edge without tabs and without an address
  bar, over the whole screen, with a Close button in the top right corner. While the list is empty,
  the home screen shows the Edge home page.
- Changed: on that home screen **one program is open at a time**. It covers the whole screen and has
  only its Close button; closing it shows the home screen, where the next one can be opened. The
  bar with the open programs is gone, and the clock is at the top.
- Changed: Microsoft Edge is no longer a program button there. The student's web pages and PDFs open
  without tabs too.
- Fixed: a shared printer that is switched off or cannot be added no longer marks every PC with an
  error on the PCs page. The startup log says `PRINTER ... not added now` with Windows' error code, and the PC tries again at
  its next start.

## 2.6.0 — 2026-12-22

- New: **Start in Lab Client** (PCs page and its right-click menu, off by default). The chosen PCs
  show Lab Client's home screen instead of the Windows desktop from the moment the student signs
  in: the school's name, buttons for the allowed programs, the student's files, Student Work,
  Restart and Shut down. There is no taskbar, Start menu or desktop. Administrators keep the
  normal desktop. It takes effect at the PC's next restart; **Start with the desktop** brings the
  desktop back. Try it on one PC first.
- New: **School name** in Settings, shown on that home screen.
- Fixed: a program that was still starting when a full-screen practical began could stay open in
  front of the check-in. Lab Client now minimises it until the student has checked in.

## 2.5.2 — 2026-12-22

- Fixed: PCs could **switch themselves on again after Power off**. The network card was allowed to
  wake the PC for ordinary network traffic, not only for Power on's signal. The startup script now
  turns that off ("Wake on pattern match"). Restart each PC twice after the update: the first
  restart changes the setting, the second makes sure the network card uses it.

## 2.5.1 — 2026-12-22

- Changed: the default time zone of a new lab is **UTC**, and **Detect** in the setup wizard
  takes the server's own time zone while the setting is still that default. Existing `lab.json`
  files keep their time zone.
- Changed: the README, AGENTS.md and the setup guide describe any school's lab: the names,
  addresses and PC count are defaults to change, and the student PCs can be any mix of
  Windows 11 Pro, Education, Enterprise and IoT Enterprise.

## 2.5.0 — 2026-12-21

- Changed: the **Practical** and **Exam** tabs are now one **Practical & exam** page. A Type
  dropdown (Practical or Exam) at the top of the form chooses which one to start; Exam adds the
  session and the seat plan. Past practicals and exams are in one list with a Type column.
- New: **End and shut down** on the Practical & exam page. It ends the practical or exam, waits
  until each student's work is collected, then powers off the PCs that took part. A PC whose work
  is not in after 3 minutes stays on and is named on the page. Lab Manager must stay open while
  it waits.
- New: **phone access** can start a practical or exam with a blank file, a starting file or a
  website, in full screen, on all or some PCs, and resume a past one. Exam mode moved to the
  Class tab. The new Websites tab shows the allowed and blocked lists: add, switch off or remove a
  site, then Apply to the lab. The PCs tab has Apply rules now, a Problems filter and the details
  of one PC.
- Fixed: the startup check no longer shows an **ERROR for Keyboard Filter** while the PC waits
  for a real restart after the filter was switched on. It logs that it waits instead, and a
  service that still does not start logs Windows' own reason. Windows Pro PCs log once that they
  have no Keyboard Filter.

## 2.4.2 — 2026-12-21

- Fixed: **Power on (Wake-on-LAN) works on PCs without a Wake-on-LAN setting in the BIOS.** The
  startup script now also allows the wired network card to wake the PC ("Allow this device to
  wake the computer"), which Windows had left off on the IoT Enterprise PCs.
- Changed: **Power off uses a hybrid shutdown**, because those PCs wake only from that and not
  from a full shutdown. Power on then restarts each PC once, so students still get a fresh
  student account. Keep the PCs plugged in: after a power cut, switch them on by hand. The
  students' own Shut down stays a full shutdown.

## 2.4.1 — 2026-12-21

- Fixed: **unsaved work in a blank LibreOffice file is no longer lost** at Submit and at time up.
  Lab Client took the open file for a closed one until its first save, so it neither saved nor
  closed it. Files in Notepad (.txt, .java, .py) had the same problem. In a full-screen practical
  Lab Client also no longer covers such a file after a minute.
- Fixed: in a full-screen practical the Windows key, Alt+Tab, Alt+Esc and Ctrl+Esc are blocked on
  Lab Client's own screen too (check-in, file closed, time up), not only over the student's program.
- Fixed: the check-in form is empty for each new practical and class. It kept the last student's
  section, roll number and name.
- Fixed: a practical that starts right after another one is shown at once, without the last
  student's file and messages for a few seconds.
- Fixed: in a full-screen practical the save at time up could miss the student's program, because
  Lab Client came to the front at the same moment; the work since the last save was then lost. Lab
  Client now checks that the program is in front before it presses Ctrl+S, and tries again.
- Fixed: at time up, a question left open in the program ("Save changes?") is cancelled first, so
  the file is saved instead of the program being ended.
- Fixed: the desktop no longer shows at the rounded corners and the top edge of the full-screen
  Lab Client.
- Changed: screen readers read the names of the class and roll number buttons and of the pages.

## 2.4.0 — 2026-12-19

- Changed: a **full-screen** practical or exam needs no restart. When it starts, Lab Client
  covers the whole screen on every PC taking part, the taskbar included, in the student's
  normal sign-in. The student's program fills the screen too, without Minimise and Resize (only
  Close), and the bar over the work is gone: closing the program shows Lab Client with the time
  left and Submit. Students cannot close Lab Client; each PC goes back to the
  normal desktop by itself when the practical has ended and its work is collected. "Full screen" is
  now ticked by default.
- Changed: **Ctrl+Alt+Del is always blocked** for students (Keyboard Filter; Windows IoT
  Enterprise, Enterprise and Education, not Pro). Administrators can still use it. Pressing
  Scroll Lock five times shows the sign-in screen, for the teacher.
- Removed: the exam account (`LAB\exam`), its setting and policy, and the buttons that restarted
  the PCs for it. Practicals and exams both run in the student account. Run step 4 (it switches
  the old account off) and step 8 (it removes the old policy) again.
- Fixed: a practical with a blank Excel file opens. Lab Client gave the student an empty .xlsx,
  which Excel refuses ("the file format or extension is not valid"); it now gets a blank workbook.

## 2.3.0 — 2026-12-19

- New: **locked mode** for practicals and exams ("Full screen" when starting one). After
  "Restart PCs into locked mode" the PCs sign in as a separate account (`LAB\exam`, made in
  step 4) whose whole screen is Lab Client: full screen for the check-in, a bar at the top with
  the time left and Submit while the student works. Ctrl+Alt+Del, the Windows key, Alt+Tab and
  similar keys are blocked by Keyboard Filter on Windows IoT Enterprise, Enterprise and
  Education (switched on by the startup script; one extra restart). Closing the practical
  restarts the PCs back to the normal student account. Needs step 4 and step 8 again.
- New: **website practicals.** "Students get: a website" opens the address in Edge's kiosk mode
  (no tabs, no address bar) on every taking-part PC, with no check-in. The site must be allowed
  on the Websites page.
- New: at the end time Lab Client **saves, closes and submits** the student's file itself. The
  server waits up to 90 seconds for this before its final collection. Submit also saves and
  closes a file that is still open.
- New: **Export as zips**: one zip of everything plus one zip per class and section, each with
  that section's rows of Students.csv.
- Changed: Lab Client looks like a desktop app: title strip, page list on the left, status bar,
  big buttons for the class and roll number instead of drop-down lists.

## 2.2.0 — 2026-12-18

- New: **a practical over several classes.** Each past practical has **Resume**, and an ended
  practical has **Continue in a new class**: the same practical runs again, collected into the
  same folder. A student checks in on any PC and the server copies their last collected file
  there (Lab Client shows "Getting your work from the last class" and opens it when it
  arrives); a student with nothing collected yet starts from the starting file.
- New: **Student list (CSV)** on the running practical and on every past practical and exam:
  one row per student with the classes they came to, when they last submitted and were
  collected, and the file. It is saved as `Students.csv` in the collected-work folder and opens
  in Excel.
- Changed: once the server has a copy with the same SHA-256 (after Submit, or at the end), the
  file on the PC is deleted, so the next student on the shared student account cannot open it.
  A file that is still open is kept. Exam safety copies do not delete anything.
- Fixed: files a student saved on the desktop, in Downloads or in Documents could still be
  there after a restart when Windows did not delete the student profile. The startup script now
  also empties those folders of any student profile left behind, so only the student files
  folder keeps files across a restart.
- Changed: Word, Excel and PowerPoint save to the student files folder by default, not to
  OneDrive (step 8, then a restart of the PCs).
- Fixed: step 8 (Group Policy) could stop with "Access is denied (E_ACCESSDENIED)" partway
  through. When Windows briefly refuses a write to a Group Policy file, the step now waits and
  tries again (up to five times, about 30 seconds in all) instead of failing.
- Changed: when a task fails, the lines under **ERROR:** now show which script and line it
  failed on, so a problem can be traced.
- Fixed: step 8 no longer fills the activity log with Group Policy details (DisplayName,
  UserVersion, ...).
- Note for servers set up before 2.1.1: 2.1.1 unticked cmd.exe only in the default programs
  list, and Lab Manager never overwrites your own list. For NetBeans to run Maven projects,
  untick both cmd.exe entries under **Allowed programs > Blocked Windows tools**, click
  **Save and apply to the lab**, and restart the PCs. Students still cannot open a command
  prompt themselves (step 8).

## 2.1.1 — 2026-12-17

- Fixed: a blank LibreOffice Base practical file could fail the first time it was opened with
  "The connection to the data source ... could not be established. No storage or URL was
  given." (it worked when opened again). The blank file now includes the empty database folder
  LibreOffice expects.
- Changed: in Lab Client, **Open my file** is greyed out while the file is opening (up to a
  minute) and while it is open, so a student cannot open it several times.

## 2.1.0 — 2026-12-16

- New: **practical records**. Every practical and exam, with each seat's check-in, submit and
  collection, is kept in a database file on the server (`practicals.db` in
  `%ProgramData%\LabManager`, SQLite built into Lab Manager: no password, administrators only,
  the lab PCs cannot reach it). If the server or the service restarts during a practical, it
  carries on with every seat as it was. Backups include the records, and Restore adds them back.
- New: **Past practicals** and **Past exams** on the Practical and Exam pages, newest first,
  with how many students checked in and how many were collected, **Open folder** and **Export as
  zip** (now for practicals too, not only exams).
- New: **Students** in Settings: add and remove classes and sections, and set the number of
  students in each section. Lab Client offers only those roll numbers, and seat plans are checked
  against them. Student names are never stored as a class list: each student types their name
  at check-in, so a roll number that changes during the year never shows an old name.
- New: blank **Access database (.accdb)** and **LibreOffice Base database (.odb)** files for a
  practical or exam (an empty database, as a new one made in Access or Base).
- Changed: Lab Client opens the student's file in the program for its kind (Word, Excel,
  PowerPoint, Access; LibreOffice for .odt, .ods, .odp, .odb), so Windows no longer asks which
  program to use when both Office and LibreOffice are installed.
- Changed: **Select all** and **Clear** for "Only these" PCs on the Practical, Exam and Updates
  pages; "Only these" can now be cleared completely before ticking the PCs you want.

After installing: restart the lab PCs once so they get the new Lab Client (it is needed for
the Access and Base files and for the class sizes). Then check the classes and student numbers
in Settings, Students, and save.

## 2.0.1 — 2026-12-16

- Fixed: reading the web filter mode on the Websites page failed with "The variable cannot be
  validated because the value Unknown is not a valid value for the Mode variable". The filter
  itself kept working; only the status check failed. A new test catches this mistake in any
  script.

## 2.0.0 — 2026-12-16

The first release since 1.13.0. It brings together 1.14 to 1.17 below:

- **Phone access** (1.17): run the lab from your phone through Cloudflare, off until you turn
  it on at the server.
- **Practical** and **Exam** pages with **Lab Client** on every PC, and **exam mode** (1.15, 1.16).
- **Updates** page with a monthly schedule run by the new Lab Manager service (1.14).
- **Backup** page, Apply now on PCs, updates with the web filter left on, pen drives always
  blocked (added after the 1.13.0 release).
- Setup guide 2.6: new section 15.10 Phone access.

After installing: run the Group Policy step (8) once, run Allowed programs again in Enforce
mode (Lab Client), and restart the lab PCs so they install Lab Client.

## 1.17.0 — 2026-12-15

- New: **Phone access** page and a small website for the teacher's phone. From the phone you
  can see the PCs and power them on, restart, shut down, lock or sign them out; start and end a
  practical (the starting file can come from the phone); turn exam mode on and off, see each
  seat and collect now; switch the web filter (allow-list, block-list, or off after typing OFF);
  start Windows updates; make and download a backup; and turn phone access off (panic button).
  Setup, settings, lists, emptying databases, deleting files and restoring stay at the server.
- How it reaches the phone: a Cloudflare Tunnel (`cloudflared`, installed by Lab Manager from
  Cloudflare's GitHub releases with a checksum check) makes an outgoing connection, so nothing
  is opened on the school router. Cloudflare Access signs the teacher in (email code or
  Google), and the Lab Manager service checks Cloudflare's signed pass and the email list again
  on every request. Every action from the phone is in the activity log with the teacher's
  email. The phone site shows seats and roll numbers, never student names.
- Phone access is off until you turn it on at the server; it needs a dedicated server (not a
  student seat). While it is on, the sidebar shows "Phone access is ON".
- Changed: the window notices when the service changed the web filter mode (from the phone)
  and shows the new mode.

## 1.16.0 — 2026-12-15

- New: **Exam** page. Start an exam like a practical, with a session (for example 2026-27) and
  an optional **seat plan** (one line per PC, `LAB-07 = 9 A-23`, or CSV `LAB-07,9 A,23`). A
  student who checks in at the wrong PC is shown in red. Work goes to
  `D:\Exams\<session>\<date title>\<class-roll NAME (PC)>` (administrators only, not shared) with
  `collected.csv` (file, size, time, SHA-256). While the exam runs the service takes a
  **safety copy** of every checked-in seat every 10 minutes. Export as one zip when it ends.
- New: **exam mode** on the Exam page, one switch that asks first and then: lets the lab PCs
  reach only the lab itself (web filter Exam and Edge blocks every site), allows only the
  programs you tick (Lab Client and Veyon always), blocks students from the Student Work
  share, and restarts the PCs. Monthly updates by the service are skipped while it is on.
  Turning it off puts back the earlier web filter and program modes and opens the share.
- Changed: Lab Client keeps exam work in `C:\StudentFiles\Exam\<id>` and says "exam" in its
  window during an exam.
- Changed: the Websites and Allowed programs pages warn while exam mode is on.

## 1.15.0 — 2026-12-15

- New: **Practical** page. Start a practical with a starting file or a blank one (Word, Excel,
  PowerPoint, LibreOffice, text, Java, Python), for all or chosen PCs, with an optional end time.
  The page shows each seat live: who checked in, whether the file is open, saved or submitted,
  and warns when the same student checks in twice. The work is collected when a student
  presses Submit and from every PC when the practical ends (End practical now or the end time),
  into `D:\LabWork\Practicals\<date title>\<class-roll NAME (PC)>`; PCs that are off are tried
  again every 2 minutes; Collect again fetches what is still missing.
- New: **Lab Client** on every lab PC: an icon next to the clock, started at every sign-in, that
  cannot be closed (no Close or Quit; closing the window hides it). When a practical starts it
  asks for class, roll number and name, gives the student their own copy of the file and opens
  it; Open my file, Submit my work, and a "time is up" message. Its menu has What is running now,
  Help and About. The PCs install it from the share at their next restart.
- New: Settings, **Classes for practicals** (for example 6 A, 7 A, ... 10 A).
- Changed: students can no longer open Task Manager (Lab - Student Restrictions). Run the Group
  Policy step once. Run Allowed programs again so Lab Client is allowed in Enforce mode.

## 1.14.0 — 2026-12-15

- New: **Updates** page (moved from Maintenance) with a monthly schedule: the third Tuesday (or
  any Nth/last weekday or day 1–28) at a set time, all or chosen PCs, when they restart, switch
  the PCs on first, a second round 90 minutes later, and the server too if you want. The
  **Lab Manager service** on the server runs it, also when nobody is signed in, and the page
  shows what it did. The sidebar shows whether the service is running.
- New: the installer (and "Install Lab Manager" in the wizard) installs the service. Run the
  Group Policy step once: it adds the group **Lab Manager Servers** (only the server) to the
  lab PCs' Administrators, which the service needs to reach them.
- New: closing the window keeps Lab Manager in the notification area; starting it again brings
  the same window back; it starts there when an administrator signs in (Settings, "The Lab
  Manager window").
- Changed: the window and the service never run a task at the same time.

## 1.13.0 — 2026-12-15

- Changed: a fresher look on every page: cards with a light shadow, a blue bar on the chosen
  page in the sidebar, an orange dot on Software, Allowed programs, Websites and Settings while
  they have unsaved changes, the web filter mode and the version at the bottom of the sidebar,
  and the number of errors on the closed Activity bar. Escape closes a confirmation or a log;
  Enter confirms once the required word (DELETE) is typed.
- New: **Backup** page. One file, locked with a password (age format), with every Lab Manager
  setting: the lab policies, Veyon keys and settings, AdGuard Home settings, the installer list,
  the app's settings and lists, custom scripts and the wallpaper. The newest 8 stay in
  `Backups` on the drive of the software root, `D:\Backups` by default (administrators only). Restore shows what the file holds, puts it back and applies
  the policies, web filter, allowed programs, Veyon and wallpaper again in the saved modes. The
  wizard can fill in its settings from a backup when you move to a new server.
- New: **Apply now on PCs** after any Group Policy change (banner, PCs page, right-click menu):
  the PCs that are on refresh their policies at once instead of at the next restart.
- Changed: Windows updates run with the web filter on (it always lets the Windows Update sites
  through) and take a restart choice: at a set time, now or never. Switching the filter off is
  still there as a fallback.
- Changed: pen drives are always blocked for students on the lab PCs and, through Lab - Student
  Restrictions, on the server seat too; administrators keep theirs. `BlockUsbStorage: false` no
  longer turns the block off. Run the Group Policy step once.
- New: Lab PCs: show All, On, Off or only PCs with Problems, and find a seat by name or address.
  Selections add up across searches, but Restart, Power off, Delete student files and the other
  actions only reach the selected PCs on screen; the count shows how many are hidden and left out.
- Fixed: the MySQL step reported mysql.exe's exit code after it could already have changed.
- Fixed: installer paths in setup steps are passed to msiexec in double quotes; a path with a
  double quote is refused.

## 1.12.0 — 2026-12-14

- New: Software > **Windows apps to remove**. The PCs take the apps that come with Windows and
  the lab does not need off at their next restart: News, Weather and the other Bing apps, Xbox
  and Game Bar, Solitaire, Clipchamp, Teams, Copilot, Outlook and Mail, Phone Link, Widgets,
  Tips, Feedback Hub, Maps, Clock, Sound Recorder, Sticky Notes, Movies & TV, Camera, Quick
  Assist, OneDrive and older or advertised apps, plus optional parts (Windows Media Player Legacy, Math
  Input Panel, face sign-in, WordPad, Steps Recorder, XPS Viewer) and features (Work Folders,
  XPS Document Writer, Recall, SMB 1.0). Store apps are removed for every user and from new
  profiles, so the reset student profile does not get them back. One tick per line; untick to
  keep, or add a package name. Windows Security, the Store, App Installer, Edge, Calculator,
  Notepad, Paint, Snipping Tool, Photos, Terminal, media formats and frameworks are always kept.
  Media Player and Get Help are listed unticked. Removing is one way: unticking later does not
  reinstall. Lists saved by 1.11 show the new lines as unsaved additions until you save.
  See `docs/WINDOWS-APPS.md`.
- New: every part of Windows Security that Group Policy can turn on is now on for the lab PCs
  (step 8, "Lab - Computer Settings"). Virus & threat protection: real-time, behaviour, script
  and download scanning, potentially unwanted apps blocked, cloud protection with automatic
  sample submission and block at first sight (cloud block level High), network protection, and
  14 attack surface reduction rules (Office, Adobe Reader, scripts, email, USB, LSASS, vulnerable
  drivers, WMI persistence, Safe Mode). App & browser control: SmartScreen for Windows and Edge
  with no "Run anyway", unwanted-app blocking in Edge, enhanced phishing protection, exploit
  protection locked. Device security: memory integrity and LSA protection (where the hardware
  allows); the vulnerable driver block list stays enforced through memory integrity. The web filter's allow-list mode now always lets the
  SmartScreen sites through. Run step 8 again to apply. Not turned on: tamper protection (only
  in the Windows Security app or Intune, not by Group Policy), controlled folder access (it would
  stop lab programs saving into the students' Documents), Smart App Control (only on a fresh
  Windows install).

## 1.11.0 — 2026-12-14

- New: Printers page. Share the printer that is plugged into the server by USB with every lab
  PC: pick the printer (Print to PDF, OneNote, XPS and Fax are left out), share it, and at their
  next restart the PCs install its driver as SYSTEM and add it for every user, so students never
  need admin rights. Choose whether it is the students' default printer, stop students printing
  for a lesson, pause and resume printing, print a test page, and see the print queue with
  Cancel per document and Cancel all. Stop sharing removes it from the PCs at their next restart.
  Run step 8 (Group Policy) again for the Point and Print settings. The server's Print Spooler
  stays on while a printer is shared; two firewall rules limit printing to the lab network.
- New: Custom scripts page. Type a PowerShell or cmd command, or add your own `.ps1`, `.cmd` or
  `.bat` script with the files and folders it needs, then run it once on the PCs that are
  switched on (all of them, or the ones selected on the PCs page), as Administrator or as the
  signed-in user without admin rights. Each PC's exit code and last output lines are shown; PCs
  that are off are listed as skipped. Scripts are kept in `D:\LabScripts` (Administrators and
  SYSTEM only), not in the Software share, and a typed command never appears on a command line.
- Changed: on the Wallpaper page, **Choose a picture...** opens the Windows Open dialog instead
  of a typed path. Dropping a file on the window still works. The status line shows the share
  path the PCs copy the picture from.

## 1.10.0 — 2026-12-14

- New: tick lists. On the Software, Allowed programs and Websites pages every entry has a tick:
  untick it to switch it off without deleting it, tick it again later without typing it again.
  Unticked entries are saved (`"Enabled": false` in the software Remove list,
  `DisabledProgramFolders` / `DisabledWindowsTools` in `allowed-programs.json`, `# off: site` in
  the site lists), and the scripts skip them. Lists saved by 1.9 load unchanged: everything in
  them stays on.
- New: by default the PCs remove Google Chrome, Adobe Acrobat Reader, Eclipse Temurin JDK 21 and
  WSL. The WSL entry also turns off the Windows features Microsoft-Windows-Subsystem-Linux and
  VirtualMachinePlatform (once, when they are on; finished by the next restart). Each is a tick in
  Software > Programs to remove. On a server set up with 1.9 these appear as unsaved changes
  until you save; JDK 21 comes unticked while the list still installs Java 21.
- Changed: the default Java is Eclipse Temurin 25 (LTS): `Java\temurin-jdk25.msi` on the share.
  An existing server keeps its Java entry; choose the Temurin 25 .msi for it on the Software page,
  then tick the JDK 21 removal.
- New: suggested program folders on the Allowed programs page, unticked: Python, VS Code,
  Notepad++, Code::Blocks, BlueJ, Arduino IDE, Scratch, GIMP, Inkscape, Audacity, VLC, 7-Zip
  and Chrome. Tick one to allow it.
- Changed: one layout for every list page: title, status, a save bar ("Save" or "Apply" with the
  number of unsaved changes and "Undo the changes"), a row of tabs (Software: install / remove;
  Allowed programs: folders / Windows tools / Store apps; Websites: allowed / blocked), then the
  list with its add box and search. The same buttons, fields, disclosure sections and choices
  are used on every page and in the wizard: no more small buttons (Go there, Copy, Reset, Mark
  as done), one field height and width, the Wallpaper fit is a switch like the other choices,
  Settings' check boxes carry their own label, and each card has one blue button.
- Changed: the software lists refuse a program that is ticked in both lists also when the two
  name patterns differ but match the same program (e.g. `Eclipse Temurin JDK*21*` and
  `Eclipse Temurin JDK with Hotspot 21.*`).
- Changed: Apache NetBeans is installed from its binary `.zip`, as Apache no longer makes a
  Windows `.exe` installer (only `netbeans-<version>-bin.zip`). On the Software page choose the
  `.zip` for Apache NetBeans: it goes to the share like an installer, its version is read from
  the file name (`netbeans-29-bin.zip` -> 29), and the install options become the folder to
  unpack into, `%ProgramFiles%\NetBeans`. At startup the PCs unpack it there, list it in
  Installed apps as "Apache NetBeans" with that version (so updates and the Remove list work as
  for any app), point NetBeans at `JAVA_HOME` in `netbeans.conf`, and put a NetBeans icon on the
  desktop. Any program shipped as a `.zip` can be installed the same way, into a folder directly
  in Program Files.
- Changed: the desktop clean-up also removes a kept icon (e.g. an old NetBeans) whose program is
  no longer on the PC.

## 1.9.0 — 2026-12-13

- New: MySQL Workbench opens ready to use on every seat. Each seat's MySQL login (`lab01` …)
  now has the password `password` ("Create the student databases" also resets existing logins
  to it). At every start the startup script saves the seat's Workbench connection (server
  address, login `labNN`, no saved password) in the Default user profile, so it survives the
  student account reset; on the server seat, step 6 saves it. Run step 6 again after updating.
- Fixed: on the PCs page, a long address such as `192.168.10.104` ran past the right edge of its
  tile at some window widths. The address is now set slightly smaller when it would not fit.
- Changed: on the PCs page, the selected PC's details (status, address, last startup line,
  updates, problems, startup log and Administrator password buttons) are in the right half of
  the toolbar instead of a card that appeared above the tiles and pushed them down. The column
  is always there with the same rows, so clicking a PC no longer moves the page.
- New: `mysql` works in a command prompt on the PCs. At every start the startup script adds the
  folder of `mysql.exe` to the system PATH: MySQL Server's `bin` folder (newest version), or the
  MySQL Workbench folder, which has its own `mysql.exe`. A MySQL folder of an older version is
  taken out of PATH. Step 6 ("Create the student databases") does the same on the server.
- New: a tidy desktop on the PCs. At every start the startup script removes every shortcut
  (`.lnk`, `.url`) from the public desktop and the Default profile's desktop except Student Files,
  Student Work, LibreOffice, NetBeans, MySQL Workbench and RapidTyping. The Recycle Bin stays;
  other files on the desktop are not touched. The server is not changed (its desktop is shared
  with the admins).
- New (step 8, Lab - Student Restrictions): no This PC, Network, user's files, Control Panel,
  Libraries or "Learn about this picture" icons on the student desktop; the Recycle Bin is always
  shown. Run step 8 (Group Policy) again; the PCs pick it up at the next sign-in.
- Changed: the student password can be simple, e.g. `password`, so it is easy to type after
  someone signs out. Step 4 (Accounts) now creates the fine-grained password policy
  **Lab Students Password** for the student group only (no complexity, at least 4 characters, no
  history, no lockout); every other account keeps the domain's rules. The app asks only for 4
  characters for the student password. To change it: step 4 with the new password, then step 8.

## 1.8.0 — 2026-12-12

- Changed: a new, lighter look (white sidebar and wizard rail, slate and blue colours with
  readable contrast, status dots on PC tiles and pills, outlined red buttons for risky actions,
  a "With N selected" action row on the PCs page, a page counter and progress bar in the wizard).
- Changed: the app no longer waits on PowerShell. One changing task and one read-only task can
  run at the same time, so a status refresh never blocks other work; the PCs page refreshes
  itself every 60 seconds while open. Results show at the top of the page that started them or
  as a toast; the console is a collapsible Activity bar that opens on a failure.
- Changed: the **Websites** page has an add box that accepts any pasted address (duplicates and
  sites already covered are refused as you type), a mode switch, search, and one **Apply to the
  lab** button. It shows the web filter mode the server really has
  (`Set-LabWebFilter.ps1 -Mode Show` ends with a `LABFILTER:` line). A red bar shows on every page
  while the web filter is off.
- Changed: fewer duplicated pages and buttons. The First-time setup page is gone (the Setup
  wizard is the one place for setup); the Office and RapidTyping cards are on the Software page;
  Restart and Delete student files act on the PCs page selection; AdGuard is under Settings, "Web
  filter extras"; "copy scripts again" and the logs folder are under Help, Troubleshooting.
  Selecting one PC shows its status, address, last log lines and problems.
- Fixed: Veyon Master reported that no key files exist, because Veyon gives a new private key to
  Administrators only and Master runs without elevation. Step 7 (and the Accounts step) now
  create the domain group **Lab Teachers**, add the lab admin account, and give that group read
  access to the teacher key.
- New: **Power on** (Wake-on-LAN, `Start-LabPCs.ps1`), **Power off**, **Sign out** and **Lock**
  on the PCs page, next to Restart. The MAC address of every PC is recorded in
  `Config\pc-mac.json` each time Refresh status sees it online; a PC must have been seen once
  before it can be switched on. The startup script turns on "Wake on Magic Packet" on the wired
  network card (only when it is off, with `-NoRestart`).
- Changed: Restart is forced and immediate (`shutdown /r /f /t 3`) instead of a 30-second
  warning; Power off is `shutdown /s /f /t 3`. The 3 seconds let the remote session report back.
  `Restart-LabPCs.ps1` is replaced by `Invoke-LabPcAction.ps1 -Action Restart|PowerOff|SignOut|Lock`.
- New (step 8, Lab - Computer Settings): Windows Update never restarts a PC while the student is
  signed in, active hours 7:00 to 18:00, feature updates deferred 365 days; Delivery Optimization
  in LAN mode (`DODownloadMode` 1); Fast Startup off (`HiberbootEnabled` 0, a preference item),
  so a shutdown is a real one and the startup script runs at the next start; AutoRun/AutoPlay off;
  Microsoft Defender real-time and behaviour monitoring on, potentially unwanted apps blocked, USB
  drives scanned; LLMNR and NetBIOS look-ups off; Microsoft accounts blocked.
- New: Windows Firewall enforced by policy on all profiles (inbound blocked unless allowed,
  outbound allowed, local rules still merged). Rules from the server only: WinRM, ping, Veyon
  (port read from the exported Veyon configuration, default 11100); between lab PCs: Delivery
  Optimization (TCP 7680). The rules are now recreated on every run, so a changed server address
  or Veyon port is picked up.
- New: separate Administrator passwords with Windows LAPS (`Invoke-LabSetup.ps1 -Step Laps`,
  button under step 8): AD schema extension, self-permission on Lab-Computers, policy with a new
  password every 30 days and 24 hours after use. The PCs page shows a PC's current password
  (`Get-LabAdminPassword.ps1`, on screen only).
- New: **List / Remove local accounts** on the PCs page (`Invoke-LabLocalAccounts.ps1 -Mode
  List|Remove`): removes every local account except the built-in Administrator, Guest,
  DefaultAccount and WDAGUtilityAccount (by SID 500/501/503/504). Typing DELETE confirms; a PC
  without a LAPS password in AD is skipped; profile folders stay.
- New: the web filter's allow-list always lets through the Microsoft Defender update and cloud
  protection sites (`$RequiredSites` in `Set-LabWebFilter.ps1`), also with an older
  `AllowedSites.txt`; the default list names them too.

## 1.7.2 — 2026-12-12

- Fixed: LibreOffice never installed on the PCs ("Installer finished but "LibreOffice*" is not in
  Installed apps"). With `REMOVE=gm_o_Onlineupdate` and no `ADDLOCAL`, Windows Installer selects no
  features on a first install, reports success and keeps nothing. The default LibreOffice line now
  has `ADDLOCAL=ALL`, and `Invoke-LabStartup.ps1` adds `ADDLOCAL=ALL` to any .msi whose arguments
  have `REMOVE=` without a list of features to add, so an existing `software.json` works unchanged.
- Fixed: MySQL Workbench was installed for the SYSTEM account only (files in its own profile,
  nothing in Program Files or the Start menu), because its .msi installs per-user unless
  `ALLUSERS=1` is given. The startup script now adds `ALLUSERS=1` to every .msi that does not set
  it (the default Workbench line has it too), and removes a per-user copy left by an earlier start
  so the app is installed again for all users.
- New: the PCs get desktop shortcuts for LibreOffice and MySQL Workbench once they are installed
  (their installers make none). A desktop shortcut whose program moved, e.g. to a new Workbench
  version folder, is updated.

## 1.7.1 — 2026-12-12

- Fixed: on a PC with Apache NetBeans, every software check at startup failed with
  `Specified cast is not valid.` (and the Remove list too). The NetBeans installer writes a broken
  `NoModify` value in its uninstall key; `Get-InstalledApp` in `Invoke-LabStartup.ps1` now reads
  the uninstall keys with .NET and only the values it needs.
- Fixed: Bluetooth devices that refuse to turn off no longer count as a startup error. Child
  devices are turned off before the radio; one that is still on afterwards is a WARNING.

## 1.7.0 — 2026-12-12

- Fixed: the PCs page never showed startup errors. The last log line
  `--- Finished with 2 error(s) ---` was not recognised, so a PC with failed installs looked fine.
  `Get-LabStatus.ps1` now reads the count and returns the error and warning lines of the last
  start ("Startup problems" and the tile tooltip).
- Fixed: running step 8 again re-locked Edge to the allowed sites even with the web filter in
  block-list mode or off. Step 8 now rewrites the Edge allow-list only for a new policy or when
  Edge is already locked.
- Fixed: Maintenance step 3 (after Windows updates) always switched to the allow-list. It now
  restores the web filter mode the app last set.
- Fixed: steps silently used the saved settings while the page showed unsaved edits, and copying
  to the share saved unchecked edits. A banner (Save / Undo) now shows unsaved settings, and
  deploy uses the saved ones.
- Fixed: the Accounts step printed a fixed `LAB\labadmin`; step 1 clears saved addresses and
  default routes before setting the gateway.
- New: **Check what is already set up** (wizard and First-time setup). The read-only
  `Get-LabSetupState.ps1` ticks the steps it finds done on the server; each step can also be
  marked done or not done by hand. A progress card lists the 11 steps.
- New: wizard page **Office and RapidTyping**; the RapidTyping card shows its stage, notices an
  updated RapidTyping.exe and offers to apply the allowed programs again.
- New: PCs that joined outside Lab-Computers are listed, with a button to move them
  (`Invoke-LabSetup.ps1 -Step LabComputers`).
- New: Windows Update progress per PC on the PCs page; changing the server IP in Settings moves the
  router and PC addresses too.

## 1.6.0 — 2026-12-11

- Fixed: setup step 8 (Group Policy) stopped with "Windows PowerShell is in NonInteractive
  mode. Read and Prompt functionality is not available." Removing Authenticated Users from
  "Lab - Student Restrictions" makes Set-GPPermission ask for confirmation by itself. They now
  keep Read and only lose Apply, which is the usual security filtering and asks nothing.
- New: **RapidTyping for the whole class** (Setup page, below the Office card). One copy of
  RapidTyping on the server in `<data drive>\RapidTyping`, shared as `\\<server>\RapidTyping`
  (`Invoke-LabSetup.ps1 -Step RapidTyping`). Run once before installing RapidTyping there (folder
  and share, administrators only) and once after (students may change the files and work in the
  subfolders but add no file next to `RapidTyping.exe`; every `.exe` and `.dll` is protected
  against changes by students). The AppLocker rules then let students start
  `\\<server>\RapidTyping\RapidTyping.exe` (short and full server name), and the startup script
  puts a RapidTyping shortcut on each PC's desktop; the server seat gets one too. Student results
  stay in the shared folder, so the teacher sees everyone's progress in RapidTyping's own
  administrator account.

## 1.5.0 — 2026-12-10

- New: **dedicated server**. "Students can also use this server" (Settings and the wizard's
  server page, setting `ServerIsStudentSeat`, default on as before). Off: the Group Policy step
  links the student policies to the lab PCs only and, if the server was a seat before, removes
  the Domain Controllers links and the students' "Allow log on locally" right on the server
  (after the usual Group Policy backup). The Shares step makes no StudentFiles folder on the
  server, MySQL gets one seat per PC and the wallpaper is no longer copied to the server.
- New: **address of each PC**. Settings and the wizard's lab page show the number of PCs
  (1–99, no longer hidden), the first PC's address (instead of the "network + this + PC number"
  spin box) and a table with every PC's address; any PC can get its own address
  (`PcAddresses`). Join this PC, the PCs page, the Network step and Veyon use it. Settings are
  not saved while an address is outside the network, used twice, or outside the web filter's
  address ranges.
- The step 3 and wizard texts list the real PC addresses, including changed ones.
- New: **join a PC with one command**. Step 9 starts a join web server on the server for 4 hours
  (`Start-LabJoinServer.ps1`, scheduled task + firewall rule for the local subnet); on each PC
  `irm <server>/join | iex` in PowerShell downloads the Join this PC script and runs it. Plain
  HTTP, lab network only, three files served, every request logged; Stop removes it again.
- Join this PC (also through the one command) now shows the name and address and asks "Is this
  right?" before changing anything; a wrong number can be typed again. Before that it checks that
  no other device uses the address (also PCs that ignore ping: their network card still answers)
  and warns when the name is already in the domain (joining would take over that PC's name; if
  the server cannot be asked yet, this is checked right before joining). If setting the address
  fails, the PC gets its address from the router again, so it stays online and Join this PC can
  simply be run again; old saved addresses and gateways of the adapter are removed first. When no
  answer can be typed (input ended), it stops instead of asking forever. Guide 9.3 and A.8 updated.
- Fixed: the Copy buttons (output panel "Copy all") did nothing: eframe was built without its
  clipboard feature.
- Setup guide 2.4: the server seat is optional (1.1, 8.2, 8.5, Phase 13), one-command join (9.3), addresses of single PCs
  (1.8, 9.3, Phase 9), MySQL seats (6.2), appendix A.8/A.9 and B.

## 1.4.0 — 2026-12-09

- New: **installer**. `installer\build.ps1` builds `dist\LabManager-<version>.msi` and
  `dist\LabManager-Setup-<version>.exe` (WiX Toolset v7: the .exe is the setup wizard with the
  .msi inside). It installs `lab-manager.exe`, `Scripts\` (all PowerShell scripts), `Config\`
  (default lists) and `Docs\` (setup guide as PDF and Word, release notes) into
  `C:\Program Files\Lab Manager`, with Start menu shortcuts (Lab Manager, setup guide) and a
  Lab Manager shortcut on the all-users desktop. It is listed in Installed apps with an
  uninstaller; a newer version replaces the older one. Uninstalling keeps the settings in
  `C:\ProgramData\LabManager` and everything in the Software share. Lab Manager still runs the
  scripts built into the exe; the copies in Program Files are for reading.
- New: **Help** page (under Setting up): opens the setup guide (PDF or Word), the release
  notes, the scripts folder, the Software share and the settings folder, and answers everyday
  questions with a "Go there" button.
- New: **choose installers instead of copying them by hand.** Software page → "Installer on the
  share": "Choose the installer file..." / "Update: choose the new installer..." (and "... with
  its folder" for installers that need their other files). `Import-LabInstaller.ps1` copies the
  file into the share under the name the list expects (temporary file, then renamed), keeps
  the old one in `<SoftwareRoot>\Previous`, and reads the version (MSI ProductVersion, or the
  .exe's version information). Lab Manager then sets **Lowest version** and saves the list, so
  every PC updates at its next restart. For a new program it also fills in the name, the name
  in Installed apps and (for an .msi) `/qn /norestart`.
- Setup step 5 lists every installer with a tick or a **Choose.../Update...** button (also in
  the wizard); steps 6 and 7 have a **Browse...** button for the MySQL and Veyon installers.
- The Software page refuses an installer path outside the share (drive letter, `..`).
- Startup script: versions are compared with 4 parts, so `25` and `25.0.0.0` count as the same
  version (an .exe installer reporting 25.0.0.0 is no longer reinstalled at every start).
- The desktop shortcut prompt is skipped when the installer's all-users shortcut exists.
- `lab-manager.exe` now carries a version resource (Properties > Details shows 1.4.0), so the
  installer replaces older copies by version.

## 1.3.0 — 2026-12-09

- New: **ad and tracker blocker (AdGuard Home)** on the server, managed from Websites →
  "Ad and tracker blocker". `Install-LabAdGuard.ps1 -Step Install|Status|Remove` gives the
  server a second address (`AdGuardIp`, default `NetworkPrefix + 11`), runs AdGuard Home there
  as a service and points Windows DNS at it (no root hints). Its web page (block lists, own
  rules) opens on the server only: http://127.0.0.1:3000, user = the lab admin account. The lab
  web filter, Active Directory and the lab zone stay in Windows DNS.
- New setting **AdGuard address** (an older lab.json gets `NetworkPrefix + 11`); checked like the
  server address and moved with it in the wizard.
- Step 3 keeps forwarding to AdGuard Home when it is installed. The server's own DNS client is
  its lab address instead of 127.0.0.1.
- New: **Wallpaper** page. Drag a JPG, PNG or BMP onto the window, preview it, choose
  Fill/Fit/Stretch/Centre and "Use this picture on every PC": the app saves it as
  `<SoftwareRoot>\Wallpaper\wallpaper.jpg` (scaled to at most 3840 px), `Set-LabWallpaper.ps1` sets
  the Desktop Wallpaper policy for students, and the startup script copies the picture to
  `C:\ProgramData\Lab` on each PC. "Use the Windows default" removes it.
- Group Policy step: students cannot change the wallpaper (`NoChangingWallPaper`) and have no
  network icon; apps may not switch radios; no connection sharing, hotspot or network bridge.
- Group Policy step: no first-run screens. Edge: no first-run page, import, default-browser
  prompt, recommendations, Rewards, sidebar, shopping or feedback. Office: no opt-in wizard,
  first-run movie or sign-in, optional connected experiences off, Word/Excel/PowerPoint open a
  blank document. LibreOffice (lab PCs and the server seat): no tip of the day, no what's-new
  dialog, no automatic update check, no format warning — all locked.
- Startup script: Wi-Fi only to the networks an administrator saved on the PC (netsh allow
  filters + deny-all), Bluetooth turned off (devices and the Bluetooth service).
- `software.json` (new installs only): LibreOffice without the online-update feature
  (`REMOVE=gm_o_Onlineupdate`). An existing `D:\Software\Config\software.json` is not changed.
- New dependency: `image` (JPEG, PNG, BMP only).
- Word guide 2.3: AdGuard Home (13.4), first-run settings and wallpaper (8.1, 8.2), Wi-Fi and
  Bluetooth (8.4, 9.2), new rows in 1.2, 15.1 and 16, startup script listing A.1 updated.

## 1.2.0 — 2026-12-09

- **No DHCP server in the lab any more.** The router keeps its DHCP for other devices; every
  student PC gets a fixed address (`NetworkPrefix + PcIpOffset + number`, LAB-07 =
  192.168.10.107) with the server as DNS server.
- New: **"Join this PC" kit** in `D:\Software\JoinPC`, written with the settings. Run
  `Join this PC.cmd` on each PC: it asks for the PC number and the lab admin password, sets
  the fixed address, renames the PC, joins the domain and restarts (`Join-LabPC.ps1`).
- Step 2 installs Active Directory and DNS only. Step 3 is "Internet look-ups (DNS)" and asks
  you to check that the router's DHCP range leaves out the server and PC addresses. Step 9
  explains the kit and lists every PC's address. Step 10 is "Add the PCs to Veyon".
- Removed: `New-LabDhcpReservations.ps1`, the DHCP settings (`DhcpStart`, `DhcpEnd`,
  `DhcpReservedEnd`; an older lab.json still loads) and Maintenance → "Fixed IP addresses".
- Veyon's PC list and the PCs page use the computed fixed addresses; Veyon gets MAC addresses
  from the PCs that are switched on.
- Settings warns when the server or router address is also a PC address, or when a PC address
  is outside the filtered ranges.
- Wizard ticks whose meaning changed (Welcome router check, steps 3 and 10) must be ticked again.

## 1.1.1 — 2026-12-05

- Fix: the exe did not start on a fresh Windows Server 2025. It needed the Visual C++
  Redistributable (`VCRUNTIME140.dll`), and then failed with "egui_glow requires opengl 2.0+"
  because a server without a graphics driver has only OpenGL 1.1. The C runtime is now built
  in, and the window is drawn with DirectX 12, falling back to Windows' software renderer.
- Start-up errors are shown in a message box and saved in
  `C:\ProgramData\LabManager\startup-error.log` instead of the app closing silently.
- The title bar follows the Windows light/dark setting; the pages stay light.

## 1.1.0 — 2026-12-05

- New: first-run **setup wizard**, like a Windows installer. Back / Next pages: Welcome
  checklist, This server (name, IP, router, time zone and adapter, with **Detect**), The lab
  (domain, PCs, accounts), each with a collapsed **Advanced settings** section, Install, one
  page per setup step with the manual work before and after it, and a summary. It continues
  after restarts and can be reopened from the sidebar.
- New: **Install** copies Lab Manager to `C:\Program Files\Lab Manager` and creates a desktop
  and Start menu shortcut. Each admin who opens the installed app gets a desktop shortcut.
- The setup step cards are shared by the First-time setup page and the wizard.

## 1.0.1 — 2026-12-05

- Fix: warnings and errors from the scripts appeared as one long block of XML (CLIXML) at the
  end of a task. They are now decoded and shown line by line as they happen.
- Fix: `cargo test` failed on Windows ("requires elevation"): the code moved into a library,
  the admin-manifest executable has no test harness.
- Fix: the Settings page could crash on a folder path with a non-ASCII character after the
  drive letter.
- Fix: deleting a new, never-saved program from the software list added an empty entry to the
  Remove list, which then blocked saving; a program in both lists is now refused.
- Fix: IP addresses were accepted as website names; AppLocker lines made only of wildcards
  (e.g. `%OSDRIVE%\*\*`) were accepted and would allow everything.
- Fix: PCs that no longer exist after lowering the PC count stayed selected.
- Fix: the Software, Allowed programs and Websites pages were blank before setup step 5;
  they now say which step creates the lists.
- Fix: `New-LabAppLockerPolicy.ps1` gives a clear message when "Lab - AppLocker" does not
  exist yet (it used `Get-GPO -Name`, which fails with a generic error).
- New look: sidebar navigation, white cards with numbered setup steps, red buttons for
  actions that delete or restart, a seating-plan view of the lab PCs, a console-style output
  panel, Segoe UI fonts.

## 1.0.0 — 2026-12-05

First version of Lab Manager.

- Desktop app (Rust, egui 0.38) with tabs: First-time setup, PCs, Software, Allowed programs,
  Websites, Maintenance, Settings. Runs elevated (manifest), one PowerShell task at a time,
  output panel, confirmations for destructive actions.
- Scripts moved from hard-coded values to `Config\lab.json`, `software.json`,
  `allowed-programs.json`, `AllowedSites.txt`, `BlockedSites.txt`.
- New: `Invoke-LabSetup.ps1` (all first-time setup steps incl. Group Policy creation),
  `LabCommon.ps1`, `Get-LabStatus.ps1`, `Restart-LabPCs.ps1`.
- Student account reset at every restart; files in `C:\StudentFiles` kept (replaces the
  Unified Write Filter approach of the guide's version 1).
- Review fixes before release: WinRM listener filter, Edge kept in step with the web filter
  mode, idempotent startup-script/AppLocker GPO steps, native-command error handling under
  PS 5.1, MySQL login for the server seat, fail-open warning in the web filter.
