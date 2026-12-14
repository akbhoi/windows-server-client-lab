# Windows apps on the lab PCs

The startup script (`Invoke-LabStartup.ps1`, `Remove-LabWindowsApps`) takes the apps that come
with Windows and the lab does not need off every lab PC. The list is `WindowsApps` in
`Config\software.json`, shown in Lab Manager under **Software > Windows apps to remove**, one
tick per line. Untick a line to keep those apps; add a Store app by its package name.

## How it works

- **Store apps** (`Packages`, matched against `Get-AppxPackage` `Name`, `*` = any text): first
  deprovisioned (`Remove-AppxProvisionedPackage -Online`), so a new or reset student profile
  does not get the app again, then removed for every existing user (`Remove-AppxPackage
  -AllUsers`). Checked at every start, because a Windows feature update can bring an app back.
  Frameworks and packages Windows marks as not removable are skipped.
- **Optional features** (`Capabilities`, the name before `~~~~` in `Get-WindowsCapability`):
  removed with `Remove-WindowsCapability -Online`.
- **Windows features** (`Features`): turned off with `Disable-WindowsOptionalFeature -NoRestart`.
- Optional features and Windows features are slow to list, so they are checked again only when
  the list or the Windows build (including the monthly update number) changed since the last
  check without errors (marker `C:\ProgramData\Lab\windows-parts-removed.txt`). They finish at
  the next restart.
- **OneDrive** is installed by Windows outside the Store, so its line also turns it off by
  policy, takes its first-sign-in setup out of the Default profile and uninstalls the copy in
  Program Files. A copy an administrator already has in their own profile is not uninstalled,
  but the policy stops it syncing. These are checked at every start.
- Every action is a line in the PC's startup log (`DEPROV`, `REMOVED`, `FEATURE`/`OFF`, `ERROR`).
- **One way only.** Unticking a line stops the removal, it does not reinstall anything. The
  Store is closed on the lab PCs, so a removed app has to be put back by hand (Store or
  `winget` as an administrator, `Add-WindowsCapability`, `Enable-WindowsOptionalFeature`).

Microsoft's own "Remove Default Microsoft Store packages" policy (Windows 11 25H2, Enterprise and
Education) is not used: it needs Entra ID–joined PCs and does not support shared PCs, and the lab
is an on-premises Active Directory domain with one shared student account.

## Removed by default

| Ticked | Line | What it removes |
|---|---|---|
| yes | News, Weather and other Bing apps | Store apps: `Microsoft.BingNews`, `Microsoft.BingWeather`, `Microsoft.BingFinance`, `Microsoft.BingSports`, `Microsoft.BingTravel`, `Microsoft.BingFoodAndDrink`, `Microsoft.BingHealthAndFitness`, `Microsoft.BingTranslator`, `Microsoft.BingSearch` |
| yes | Xbox apps and Game Bar | Store apps: `Microsoft.GamingApp`, `Microsoft.XboxApp`, `Microsoft.XboxGamingOverlay`, `Microsoft.XboxGameOverlay`, `Microsoft.XboxSpeechToTextOverlay`, `Microsoft.XboxIdentityProvider`, `Microsoft.Xbox.TCUI` |
| yes | Solitaire Collection | Store apps: `Microsoft.MicrosoftSolitaireCollection` |
| yes | Clipchamp video editor | Store apps: `Clipchamp.Clipchamp` |
| yes | Microsoft Teams (free and work or school) | Store apps: `MicrosoftTeams`, `MSTeams` |
| yes | Copilot and the Microsoft 365 launcher app (not Office itself) | Store apps: `Microsoft.Copilot`, `Microsoft.MicrosoftOfficeHub`, `Microsoft.M365Companions`, `Microsoft.Windows.AIHub`, `Microsoft.549981C3F5F10` |
| yes | Outlook, Mail, People and To Do | Store apps: `Microsoft.OutlookForWindows`, `microsoft.windowscommunicationsapps`, `Microsoft.People`, `Microsoft.Todos` |
| yes | Phone Link | Store apps: `Microsoft.YourPhone`, `MicrosoftWindows.CrossDevice` |
| yes | Widgets (news feed on the taskbar) | Store apps: `MicrosoftWindows.Client.WebExperience` |
| yes | Tips, Feedback Hub, Maps and Family | Store apps: `Microsoft.Getstarted`, `Microsoft.WindowsFeedbackHub`, `Microsoft.WindowsMaps`, `MicrosoftCorporationII.MicrosoftFamily` |
| yes | Clock, Sound Recorder and Sticky Notes | Store apps: `Microsoft.WindowsAlarms`, `Microsoft.WindowsSoundRecorder`, `Microsoft.MicrosoftStickyNotes` |
| yes | Movies & TV | Store apps: `Microsoft.ZuneVideo` |
| yes | Camera | Store apps: `Microsoft.WindowsCamera` |
| yes | Quick Assist (Veyon does remote help) | Store apps: `MicrosoftCorporationII.QuickAssist` |
| yes | Power Automate, Dev Home, Windows App, Journal, Whiteboard | Store apps: `Microsoft.PowerAutomateDesktop`, `Microsoft.Windows.DevHome`, `MicrosoftCorporationII.Windows365`, `Microsoft.MicrosoftJournal`, `Microsoft.Whiteboard`, `Microsoft.MicrosoftPowerBIForWindows` |
| yes | Older apps (Skype, 3D, Mixed Reality, OneNote for Windows 10) | Store apps: `Microsoft.SkypeApp`, `Microsoft.Microsoft3DViewer`, `Microsoft.3DBuilder`, `Microsoft.Print3D`, `Microsoft.MixedReality.Portal`, `Microsoft.Office.OneNote`, `Microsoft.Office.Sway`, `Microsoft.Messaging`, `Microsoft.OneConnect` |
| yes | Advertised apps (Spotify, Netflix, TikTok, games) | Store apps: `SpotifyAB.SpotifyMusic`, `4DF9E0F8.Netflix`, `Disney.37853FC22B2CE`, `BytedancePte.Ltd.TikTok`, `Facebook.Instagram*`, `FACEBOOK.FACEBOOK`, `AmazonVideo.PrimeVideo`, `Amazon.com.Amazon`, `king.com.*`, `AdobeSystemsIncorporated.AdobePhotoshopExpress` |
| yes | OneDrive | Store apps: `Microsoft.OneDriveSync`<br>Also (`"OneDrive": true`): policy *Prevent the usage of OneDrive for file storage* (`DisableFileSyncNGSC` = 1), `OneDriveSetup` taken out of the Default profile's Run key (new and reset profiles do not install it), and the per-machine copy in Program Files uninstalled |
| **no** (kept) | Media Player (plays music and videos) | Store apps: `Microsoft.ZuneMusic` |
| **no** (kept) | Get Help | Store apps: `Microsoft.GetHelp` |
| yes | Windows Media Player Legacy | Optional features: `Media.WindowsMediaPlayer` |
| yes | Math Input Panel | Optional features: `MathRecognizer` |
| yes | Windows Hello face sign-in | Optional features: `Hello.Face.*` |
| yes | WordPad, Steps Recorder and XPS Viewer | Optional features: `Microsoft.Windows.WordPad`, `App.StepsRecorder`, `XPS.Viewer` |
| yes | Work Folders | Windows features: `WorkFolders-Client` |
| yes | Microsoft XPS Document Writer (printer) | Windows features: `Printing-XPSServices-Features` |
| yes | Recall (Copilot+ PCs) | Windows features: `Recall` |
| yes | SMB 1.0 file sharing (old and unsafe) | Windows features: `SMB1Protocol` |

Windows 11 Education and Enterprise do not install the advertised third-party apps, and Windows
11 IoT Enterprise LTSC has almost no Store apps at all: on those PCs most lines find nothing,
which is fine (nothing is logged for an app that is not there). The Pro PCs can have more.

## Always kept

The script refuses to remove these even if a line names them (`$KeptWindowsApps` in the script,
`config::KEPT_WINDOWS_APPS` in the app; a unit test keeps the two the same):

| Package | What it is |
|---|---|
| `Microsoft.SecHealthUI` | Windows Security |
| `Microsoft.WindowsStore` | Microsoft Store (closed to students by policy; updates the apps below) |
| `Microsoft.StorePurchaseApp` | Store purchase service |
| `Microsoft.DesktopAppInstaller` | App Installer (winget) |
| `Microsoft.Winget.Source` | winget package list |
| `Microsoft.MicrosoftEdge*` | Microsoft Edge |
| `Microsoft.WindowsCalculator` | Calculator |
| `Microsoft.WindowsNotepad` | Notepad |
| `Microsoft.Paint` | Paint |
| `Microsoft.ScreenSketch` | Snipping Tool |
| `Microsoft.Windows.Photos` | Photos |
| `Microsoft.WindowsTerminal` | Terminal |
| `Microsoft.*Extension*` | picture, video and audio formats (HEIF, HEVC, WebP, AV1, …) |
| `Microsoft.ApplicationCompatibilityEnhancements` | app compatibility fixes |
| `Microsoft.VCLibs*` | framework used by other apps |
| `Microsoft.UI.Xaml*` | framework used by other apps |
| `Microsoft.NET.Native*` | framework used by other apps |
| `Microsoft.WindowsAppRuntime*` | framework used by other apps |
| `Microsoft.LanguageExperiencePack*` | Windows display language |

Microsoft Office (Word, Excel, PowerPoint; Office LTSC 2024 or Microsoft 365 Apps) is a
Click-to-Run desktop program, not a Store app, so no line here can remove it. The
`Microsoft.MicrosoftOfficeHub` package is only the "Microsoft 365 (Office)" / "Microsoft 365
Copilot" launcher app that links to Office on the web; `Microsoft.Office.OneNote` is the old
OneNote for Windows 10 app, not OneNote in Office.

Not touched at all, because they are not Store apps or the lab's scripts need them: the lab
software (MySQL Server and Workbench, NetBeans, Eclipse Temurin, RapidTyping, Veyon,
LibreOffice, Office), Microsoft Edge itself, Windows PowerShell 5.1, WinRM, the print
spooler and Microsoft Print to PDF, .NET, VBScript (some .msi installers still use it), Remote
Desktop Connection, the OpenSSH client and the classic Notepad. Media Player and Get Help are
in the list but unticked: tick them to remove them too.

## Sources

Package and capability names were checked on 2026-12-14 against:

- Microsoft, [Policy-based removal of pre-installed Microsoft Store apps](https://support.microsoft.com/en-us/servicing/os/windows/docs/2025/08/policy-based-removal-of-pre-installed-microsoft-store-apps) (the in-box app list and its Entra-only limits)
- Microsoft Learn, [Available Features on Demand](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/features-on-demand-non-language-fod) (capability names)
- Microsoft Learn, [Removable packages for Windows IoT Enterprise LTSC](https://learn.microsoft.com/en-us/windows/iot/iot-enterprise/optimize/removable-packages) (not used: those removals cannot be undone without reinstalling Windows)
- The app list of the open-source [Win11Debloat](https://github.com/Raphire/Win11Debloat) project (current package names of Teams, Copilot, Widgets and the advertised apps)

Not verified on a PC yet: see `docs/KNOWN-ISSUES.md`. To see what a PC really has, run as an
administrator: `Get-AppxProvisionedPackage -Online | Sort DisplayName | Select DisplayName` and
`Get-WindowsCapability -Online | ? State -eq Installed | Select Name`.
