//! What Lab Client does to other windows on the PC, as the signed-in student (no administrator
//! rights needed): save and close the student's file at time up, bring the work program to the
//! front, and keep the shortcuts that leave the screen away in locked mode (the rest of the
//! lock is in guard.rs). Windows only; elsewhere every call says so.
//!
//! None of this has run on a lab PC yet (see docs/KNOWN-ISSUES.md, "Full screen").

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How long to wait for Ctrl+S to change the file before closing the program anyway.
const SAVE_WAIT: Duration = Duration::from_secs(15);
/// How long after Ctrl+S it is pressed again when the file did not change.
const SAVE_AGAIN: Duration = Duration::from_secs(5);
/// How long a program may take to close before it is ended.
const CLOSE_WAIT: Duration = Duration::from_secs(20);

/// What happened to the student's file at time up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// Saved (the file changed after Ctrl+S) and closed.
    Saved,
    /// Closed, but the file did not change: it had no unsaved changes, or the save failed.
    Unchanged,
    /// The program did not close: it was ended, so changes after the last save are lost.
    Ended,
    /// No window with the file's name was found.
    NoWindow,
}

/// The file's last-modified time, if it can be read.
fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Brings the program to the front and presses Ctrl+S in it.
fn press_save(window: &imp::Found, spreadsheet: bool) -> Result<(), String> {
    imp::hold_front(window)?;
    if spreadsheet {
        // A cell being typed in blocks saving: Enter finishes it (and only moves the cursor when
        // no cell is being edited). Never in a document, where it adds a line.
        imp::press(&[imp::VK_RETURN])?;
        std::thread::sleep(Duration::from_millis(200));
        imp::hold_front(window)?;
    }
    imp::press(&[imp::VK_CONTROL, u16::from(b'S')])
}

/// Saves and closes the program that has `path` open: brings each window whose title holds the
/// file's name (Office and LibreOffice show it) to the front, presses Ctrl+S, waits for the file
/// to change, asks the window to close and, when it does not, ends its process. `is_open`
/// tells whether the file is still open (lock files, see lib.rs).
pub fn save_and_close(path: &Path, is_open: impl Fn() -> bool) -> Result<Closed, String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if stem.is_empty() {
        return Err(format!("{} has no file name", path.display()));
    }
    let windows = imp::windows_with_title(&stem)?;
    if windows.is_empty() {
        return Ok(Closed::NoWindow);
    }
    let spreadsheet = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("ods"));
    let before = modified(path);
    for w in &windows {
        // A question left open ("Save changes?") would swallow Ctrl+S: Esc cancels it.
        if let Err(e) = imp::cancel_dialogs(w.hwnd) {
            eprintln!("cancelling a dialog before saving: {e}");
        }
        // Not the end: it is tried again below, and the file tells whether it was saved.
        if let Err(e) = press_save(w, spreadsheet) {
            eprintln!("saving: {e}");
        }
    }
    let started = Instant::now();
    let mut pressed = Instant::now();
    let mut saved = false;
    while started.elapsed() < SAVE_WAIT {
        std::thread::sleep(Duration::from_millis(500));
        if modified(path) != before {
            saved = true;
            // The program may still be writing: give it a moment before closing.
            std::thread::sleep(Duration::from_secs(1));
            break;
        }
        if !is_open() {
            break;
        }
        if pressed.elapsed() >= SAVE_AGAIN {
            // The keys may have been lost (a busy program). With nothing to save this does nothing.
            for w in &windows {
                if let Err(e) = press_save(w, spreadsheet) {
                    eprintln!("saving once more: {e}");
                }
            }
            pressed = Instant::now();
        }
    }
    for w in &windows {
        if let Err(e) = imp::ask_to_close(w.hwnd) {
            // A window that closed by itself after saving is gone, which is what was wanted.
            if is_open() {
                return Err(e);
            }
        }
    }
    let started = Instant::now();
    while started.elapsed() < CLOSE_WAIT {
        std::thread::sleep(Duration::from_millis(500));
        if !is_open() {
            return Ok(if saved {
                Closed::Saved
            } else {
                Closed::Unchanged
            });
        }
    }
    // Several windows of one program share a process: end each process once, or the second
    // try fails on a process that is already gone.
    let mut pids: Vec<u32> = windows.iter().map(|w| w.pid).collect();
    pids.sort_unstable();
    pids.dedup();
    let mut problems = Vec::new();
    for pid in pids {
        if let Err(e) = imp::end_process(pid) {
            problems.push(e);
        }
    }
    if problems.is_empty() {
        Ok(Closed::Ended)
    } else {
        Err(problems.join("; "))
    }
}

/// Whether a program shows a window whose title holds `title_part`.
pub fn has_window(title_part: &str) -> bool {
    // Only Windows can list the windows; elsewhere, and if that fails, the lock files decide.
    !title_part.is_empty() && imp::windows_with_title(title_part).is_ok_and(|w| !w.is_empty())
}

/// Brings the window whose title holds `title_part` to the front. True when one was found.
pub fn focus_window(title_part: &str) -> Result<bool, String> {
    let windows = imp::windows_with_title(title_part)?;
    match windows.first() {
        Some(w) => imp::bring_to_front(w.hwnd).map(|()| true),
        None => Ok(false),
    }
}

/// Opens a file, folder or shortcut with its usual program, as a double click does. Works
/// without Explorer (a PC that starts in Lab Client).
pub fn open_path(path: &Path) -> Result<(), String> {
    imp::open_path(path)
}

/// Ends the program a window belongs to. For Edge: asked to close, it could show a question about
/// its other tabs instead.
pub fn end_program(hwnd: isize) -> Result<(), String> {
    match imp::process_of(hwnd as imp::Handle) {
        // Closed already.
        0 => Ok(()),
        pid => imp::end_process(pid),
    }
}

/// Whether an administrator is signed in, also when Lab Client itself runs without those rights.
pub fn is_administrator() -> Result<bool, String> {
    imp::is_administrator()
}

/// Whether Explorer's taskbar exists (it may be hidden).
pub fn has_taskbar() -> bool {
    imp::has_taskbar()
}

/// Starts Explorer, which brings the desktop and the taskbar when there are none: a PC that
/// starts in Lab Client has none until a teacher asks for the Windows desktop.
// Used only by the guard's Windows half (guard.rs).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn start_desktop() -> Result<(), String> {
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot is not set")?;
    std::process::Command::new(Path::new(&system).join("explorer.exe"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("the Windows desktop did not start: {e}"))
}

/// Locked mode: sets the keyboard hook that swallows the Windows key, Alt+Tab, Alt+Esc and
/// Ctrl+Esc while [`set_shortcuts_blocked`] is on. Ctrl+Alt+Del never reaches a hook:
/// Keyboard Filter blocks it for students all the time (Invoke-LabStartup.ps1).
// Used only by the guard's Windows half (guard.rs).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn block_shortcuts() -> Result<(), String> {
    imp::block_shortcuts()
}

/// Whether the hook swallows the shortcuts now.
// Used only by the guard's Windows half (guard.rs).
#[cfg_attr(not(windows), allow(dead_code))]
static BLOCKED: AtomicBool = AtomicBool::new(false);

// Used only by the guard's Windows half (guard.rs).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn set_shortcuts_blocked(on: bool) {
    BLOCKED.store(on, Ordering::SeqCst);
}

#[cfg(windows)]
pub fn title_of(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    imp::title_of(hwnd)
}

#[cfg(windows)]
pub fn title_contains(hwnd: windows_sys::Win32::Foundation::HWND, part: &str) -> bool {
    imp::title_of(hwnd)
        .to_lowercase()
        .contains(&part.to_lowercase())
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevationType, TokenElevationTypeDefault, TOKEN_ELEVATION_TYPE,
        TOKEN_QUERY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, TerminateProcess, PROCESS_TERMINATE,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_TAB,
    };
    pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_RETURN};
    use windows_sys::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
    use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, EnumWindows, FindWindowW, GetForegroundWindow, GetLastActivePopup,
        GetMessageW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, SetWindowsHookExW,
        ShowWindow, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, MSG, SW_RESTORE, WH_KEYBOARD_LL,
        WM_CLOSE, WM_KEYDOWN, WM_SYSKEYDOWN,
    };

    pub type Handle = HWND;

    pub fn open_path(path: &std::path::Path) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // Programs start in the file's folder, not in Lab Client's (a shortcut has its own).
        let folder: Vec<u16> = path
            .parent()
            .unwrap_or(path)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // No verb: Windows takes the file's default one.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                file.as_ptr(),
                std::ptr::null(),
                folder.as_ptr(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns a value above 32 when it worked.
        match result as isize {
            code if code > 32 => Ok(()),
            31 => Err("no program for this kind of file".into()),
            code => Err(format!("Windows error {code}")),
        }
    }

    pub struct Found {
        pub hwnd: HWND,
        pub pid: u32,
    }

    // SAFETY (whole module): every call gets handles that Windows handed out moments before,
    // or null where the API allows it; buffers are sized as the API asks.

    pub fn title_of(hwnd: HWND) -> String {
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let got = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }

    struct Search {
        part: String,
        found: Vec<Found>,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // Lab Client's own window first: reading its title waits for the window's thread, which
        // may be waiting for the shared state the caller holds, and then both stand still.
        if pid != std::process::id()
            && unsafe { IsWindowVisible(hwnd) } != 0
            && title_of(hwnd).to_lowercase().contains(&search.part)
        {
            search.found.push(Found { hwnd, pid });
        }
        1
    }

    /// Visible top-level windows of other programs whose title holds `part` (any case).
    pub fn windows_with_title(part: &str) -> Result<Vec<Found>, String> {
        let mut search = Search {
            part: part.to_lowercase(),
            found: Vec::new(),
        };
        let ok = unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
        if ok == 0 {
            return Err(format!(
                "cannot list the windows: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(search.found)
    }

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send(inputs: &[INPUT]) -> Result<(), String> {
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(format!(
                "keys not sent: {}",
                std::io::Error::last_os_error()
            ))
        }
    }

    /// Presses the keys together (down in order, up in reverse).
    pub fn press(keys: &[u16]) -> Result<(), String> {
        let mut inputs: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
        inputs.extend(keys.iter().rev().map(|k| key(*k, true)));
        send(&inputs)
    }

    pub fn bring_to_front(hwnd: HWND) -> Result<(), String> {
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
        }
        // In front already: the Alt press below would open its menu, and the menu would swallow
        // the next key.
        if unsafe { GetForegroundWindow() } == hwnd {
            return Ok(());
        }
        // Windows lets a program bring another window forward only after it sent input
        // itself: a lone Alt press is the usual way, and does nothing else.
        send(&[key(VK_MENU, false), key(VK_MENU, true)])?;
        if unsafe { SetForegroundWindow(hwnd) } == 0 {
            return Err("Windows did not bring the program to the front".into());
        }
        Ok(())
    }

    /// Brings the program's window to the front and makes sure it stays there for a moment, so
    /// keys pressed next reach it and no other window.
    pub fn hold_front(window: &Found) -> Result<(), String> {
        let mut problem = String::new();
        for _ in 0..5 {
            problem = bring_to_front(window.hwnd).err().unwrap_or_default();
            std::thread::sleep(std::time::Duration::from_millis(300));
            if unsafe { GetForegroundWindow() } == window.hwnd {
                return Ok(());
            }
        }
        // A dialog of the same program that does not go away: the keys do no harm there.
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        if pid == window.pid {
            return Ok(());
        }
        Err(format!("the program did not stay in front {problem}"))
    }

    /// Presses Esc in the dialogs `hwnd` has open, the front one first.
    pub fn cancel_dialogs(hwnd: HWND) -> Result<(), String> {
        for _ in 0..3 {
            let dialog = unsafe { GetLastActivePopup(hwnd) };
            if dialog.is_null() || dialog == hwnd || unsafe { IsWindowVisible(dialog) } == 0 {
                break;
            }
            bring_to_front(dialog)?;
            std::thread::sleep(std::time::Duration::from_millis(200));
            press(&[VK_ESCAPE])?;
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        Ok(())
    }

    pub fn ask_to_close(hwnd: HWND) -> Result<(), String> {
        // Gone already, for example closed by the program itself after saving.
        if unsafe { IsWindow(hwnd) } == 0 {
            return Ok(());
        }
        if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
            return Err(format!(
                "cannot close the window: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn has_taskbar() -> bool {
        let class: Vec<u16> = "Shell_TrayWnd".encode_utf16().chain([0]).collect();
        !unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }.is_null()
    }

    pub fn is_administrator() -> Result<bool, String> {
        if unsafe { IsUserAnAdmin() } != 0 {
            return Ok(true);
        }
        // An administrator's programs normally run without the rights, but their token is one
        // half of a pair ("limited"); a student's token has no other half ("default").
        let mut token: HANDLE = std::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut kind: TOKEN_ELEVATION_TYPE = TokenElevationTypeDefault;
        let mut size = 0u32;
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenElevationType,
                (&mut kind as *mut TOKEN_ELEVATION_TYPE).cast(),
                size_of::<TOKEN_ELEVATION_TYPE>() as u32,
                &mut size,
            )
        };
        let error = std::io::Error::last_os_error();
        unsafe { CloseHandle(token) };
        if ok == 0 {
            return Err(error.to_string());
        }
        Ok(kind != TokenElevationTypeDefault)
    }

    /// The process of a window, 0 when the window is gone.
    pub fn process_of(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    pub fn end_process(pid: u32) -> Result<(), String> {
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        if handle.is_null() {
            return Err(format!(
                "cannot end process {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let ended = unsafe { TerminateProcess(handle, 1) };
        let error = std::io::Error::last_os_error();
        unsafe { CloseHandle(handle) };
        if ended == 0 {
            return Err(format!("cannot end process {pid}: {error}"));
        }
        Ok(())
    }

    fn down(vk: u16) -> bool {
        // The high bit is set while the key is down.
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    }

    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32
            && super::BLOCKED.load(super::Ordering::SeqCst)
            && (wparam == WM_KEYDOWN as WPARAM || wparam == WM_SYSKEYDOWN as WPARAM)
        {
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let vk = info.vkCode as u16;
            let alt = info.flags & LLKHF_ALTDOWN != 0;
            let blocked = vk == VK_LWIN
                || vk == VK_RWIN
                || (alt && (vk == VK_TAB || vk == VK_ESCAPE))
                || (vk == VK_ESCAPE && down(VK_CONTROL));
            if blocked {
                return 1;
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// Windows does not call a program's own keyboard hook while that program is in front and
    /// takes raw keyboard input, which the window library (winit) asks for at its start. Nothing
    /// here uses it, so it is given up: the shortcuts are then blocked on Lab Client's own
    /// screen too.
    fn give_up_raw_keyboard() -> Result<(), String> {
        let keyboard = RAWINPUTDEVICE {
            // The generic desktop page (1) and its keyboard (6).
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: std::ptr::null_mut(),
        };
        if unsafe { RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }

    pub fn block_shortcuts() -> Result<(), String> {
        if let Err(e) = give_up_raw_keyboard() {
            // The hook still works while the student's program is in front.
            eprintln!("shortcuts may work on Lab Client's own screen: {e}");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let module = unsafe { GetModuleHandleW(std::ptr::null()) };
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0) };
            if hook.is_null() {
                let _ = tx.send(Err(format!(
                    "keyboard hook not set: {}",
                    std::io::Error::last_os_error()
                )));
                return;
            }
            let _ = tx.send(Ok(()));
            // A low-level hook is called on the thread that set it, through its message loop.
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {}
        });
        rx.recv()
            .map_err(|_| "the keyboard hook thread stopped".to_string())?
    }
}

#[cfg(not(windows))]
mod imp {
    pub const VK_CONTROL: u16 = 0x11;
    pub const VK_RETURN: u16 = 0x0D;

    pub type Handle = usize;

    pub fn open_path(_path: &std::path::Path) -> Result<(), String> {
        Err(ONLY.into())
    }

    pub struct Found {
        pub hwnd: usize,
        pub pid: u32,
    }

    const ONLY: &str = "only on Windows";

    pub fn is_administrator() -> Result<bool, String> {
        Ok(false)
    }
    pub fn has_taskbar() -> bool {
        false
    }

    pub fn windows_with_title(_part: &str) -> Result<Vec<Found>, String> {
        Err(ONLY.into())
    }
    pub fn press(_keys: &[u16]) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn bring_to_front(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn hold_front(_window: &Found) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn cancel_dialogs(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn ask_to_close(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn process_of(_hwnd: usize) -> u32 {
        0
    }
    pub fn end_process(_pid: u32) -> Result<(), String> {
        Err(ONLY.into())
    }
    #[allow(dead_code)] // called only through the Windows guard
    pub fn block_shortcuts() -> Result<(), String> {
        Err(ONLY.into())
    }
}
