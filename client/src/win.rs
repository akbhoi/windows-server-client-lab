//! What Lab Client does to other windows on the PC, as the signed-in student (no administrator
//! rights needed): save and close the student's file at time up, bring the work program to the
//! front, and in a locked practical keep the student's program full screen (no minimise, no
//! resize) and the shortcuts that leave the screen away. Windows only; elsewhere every call
//! says so.
//!
//! None of this has run on a lab PC yet (see docs/KNOWN-ISSUES.md, "Locked mode").

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// How long to wait for Ctrl+S to change the file before closing the program anyway.
const SAVE_WAIT: Duration = Duration::from_secs(15);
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
        imp::bring_to_front(w.hwnd)?;
        std::thread::sleep(Duration::from_millis(300));
        if spreadsheet {
            // A cell being typed in blocks saving: Enter finishes it (and only moves the
            // cursor when no cell is being edited). Never in a document, where it adds a line.
            imp::press(&[imp::VK_RETURN])?;
            std::thread::sleep(Duration::from_millis(200));
        }
        imp::press(&[imp::VK_CONTROL, u16::from(b'S')])?;
    }
    let started = Instant::now();
    let mut saved = false;
    while started.elapsed() < SAVE_WAIT {
        std::thread::sleep(Duration::from_millis(500));
        if modified(path) != before {
            saved = true;
            // The program may still be writing: give it a moment before closing.
            std::thread::sleep(Duration::from_secs(1));
            break;
        }
    }
    for w in &windows {
        imp::ask_to_close(w.hwnd)?;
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

/// Locked practical: keeps each window whose title holds `title_part` covering the whole screen
/// (the taskbar too) and on top, without its minimise, maximise and resize controls; restores
/// it if it was minimised. Cheap when nothing needs changing, so it can be called every half
/// second. Returns how many windows were found.
pub fn hold_full_screen(title_part: &str) -> Result<usize, String> {
    let windows = imp::windows_with_title(title_part)?;
    for w in &windows {
        imp::hold(w.hwnd)?;
    }
    Ok(windows.len())
}

/// Gives the windows [`hold_full_screen`] held their controls back and lets other windows over
/// them again (the locked practical was closed).
pub fn let_go(title_part: &str) -> Result<(), String> {
    for w in imp::windows_with_title(title_part)? {
        imp::release(w.hwnd)?;
    }
    Ok(())
}

/// Locked practical: swallows the Windows key, Alt+Tab, Alt+Esc and Ctrl+Esc while
/// [`set_blocking`] is on. Installed once, when Lab Client starts. A backup only: Windows drops
/// a hook that is slow to answer, and Ctrl+Alt+Del never reaches it (the server blocks those
/// keys with Keyboard Filter, see Set-LabKeyLock.ps1).
pub fn block_shortcuts() -> Result<(), String> {
    imp::block_shortcuts()
}

/// Whether the keyboard hook swallows the shortcuts now.
pub fn set_blocking(on: bool) {
    BLOCKING.store(on, std::sync::atomic::Ordering::Relaxed);
}

static BLOCKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(not(windows), allow(dead_code))]
fn blocking() -> bool {
    BLOCKING.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_TAB,
    };
    pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_RETURN};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, EnumWindows, GetMessageW, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        IsZoomed, PostMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
        SetWindowsHookExW, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HC_ACTION, HWND_NOTOPMOST,
        HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, MSG, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SW_MAXIMIZE, SW_RESTORE, WH_KEYBOARD_LL, WM_CLOSE, WM_KEYDOWN,
        WM_SYSKEYDOWN, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
    };

    pub struct Found {
        pub hwnd: HWND,
        pub pid: u32,
    }

    // SAFETY (whole module): every call gets handles that Windows handed out moments before,
    // or null where the API allows it; buffers are sized as the API asks.

    fn title_of(hwnd: HWND) -> String {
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
        if unsafe { IsWindowVisible(hwnd) } != 0
            && title_of(hwnd).to_lowercase().contains(&search.part)
        {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid != std::process::id() {
                search.found.push(Found { hwnd, pid });
            }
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
        // Windows lets a program bring another window forward only after it sent input
        // itself: a lone Alt press is the usual way, and does nothing else.
        send(&[key(VK_MENU, false), key(VK_MENU, true)])?;
        if unsafe { SetForegroundWindow(hwnd) } == 0 {
            return Err("Windows did not bring the program to the front".into());
        }
        Ok(())
    }

    pub fn ask_to_close(hwnd: HWND) -> Result<(), String> {
        if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
            return Err(format!(
                "cannot close the window: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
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

    /// The controls a held window loses: minimise, maximise and the resizing border.
    const CONTROLS: isize = (WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME) as isize;

    fn os_error(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    pub fn hold(hwnd: HWND) -> Result<(), String> {
        unsafe {
            if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
        }
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return Err(os_error("cannot read the screen size"));
        }
        let screen = info.rcMonitor;
        let mut now: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(hwnd, &mut now) } == 0 {
            return Err(os_error("cannot read the window's size"));
        }
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        let on_top = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST as isize != 0;
        let placed = now.left == screen.left
            && now.top == screen.top
            && now.right == screen.right
            && now.bottom == screen.bottom;
        if style & CONTROLS == 0 && on_top && placed {
            return Ok(());
        }
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, style & !CONTROLS) };
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                screen.left,
                screen.top,
                screen.right - screen.left,
                screen.bottom - screen.top,
                SWP_FRAMECHANGED | SWP_NOACTIVATE,
            )
        };
        if ok == 0 {
            return Err(os_error("cannot place the window"));
        }
        Ok(())
    }

    pub fn release(hwnd: HWND) -> Result<(), String> {
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, style | CONTROLS) };
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            )
        };
        if ok == 0 {
            return Err(os_error("cannot release the window"));
        }
        unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
        Ok(())
    }

    fn down(vk: u16) -> bool {
        // The high bit is set while the key is down.
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    }

    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if super::blocking()
            && code == HC_ACTION as i32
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

    pub fn block_shortcuts() -> Result<(), String> {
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

    pub struct Found {
        pub hwnd: usize,
        pub pid: u32,
    }

    const ONLY: &str = "only on Windows";

    pub fn windows_with_title(_part: &str) -> Result<Vec<Found>, String> {
        Err(ONLY.into())
    }
    pub fn press(_keys: &[u16]) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn bring_to_front(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn ask_to_close(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn end_process(_pid: u32) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn hold(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn release(_hwnd: usize) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn block_shortcuts() -> Result<(), String> {
        Err(ONLY.into())
    }
}
