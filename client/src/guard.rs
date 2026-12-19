//! Holds the screen during a locked practical, in the student's normal session: hides the
//! taskbar, keeps the student's program over the whole screen without Minimise and Resize, and
//! keeps Lab Client underneath it, so closing the program shows Lab Client again.
//!
//! No administrator rights and no restart are needed: these are the student's own windows. Lab
//! Client must not run as administrator, because every program it starts (Word, Edge) would
//! then be an administrator too.

use crate::{lock, Phase, SharedState};
use lab_manager::tray::WindowHandle;
use std::time::{Duration, Instant};

/// How often the windows are checked.
const TICK: Duration = Duration::from_millis(300);
/// How long the student's program must be gone before it counts as closed (between its start
/// screen and its main window there is a short gap).
const GONE: Duration = Duration::from_secs(2);

/// The student's own window, which is left alone when the other programs are minimised.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    /// Part of the window's title: the file's name.
    pub title: Option<String>,
    /// The process of the website's Edge.
    pub pid: Option<u32>,
}

/// Notices when the student's program was closed.
#[derive(Default)]
struct Closing {
    seen: bool,
    gone_since: Option<Instant>,
}

impl Closing {
    /// `present`: a program window is on the screen. True once, when it has been gone a while.
    fn closed(&mut self, present: bool, now: Instant) -> bool {
        if present {
            self.seen = true;
            self.gone_since = None;
            return false;
        }
        if !self.seen {
            return false;
        }
        let since = *self.gone_since.get_or_insert(now);
        if now.duration_since(since) < GONE {
            return false;
        }
        *self = Closing::default();
        true
    }
}

/// What a window of Word, Excel, PowerPoint or LibreOffice shows, by its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// The student's own file.
    Own,
    /// Another file from the disk.
    Other,
    /// No file: the start screen, or a program still loading.
    Nothing,
    /// Something the program made: a new document, a mail merge, a chart's data.
    Made,
}

/// `class`: the window's class. `own`: the student's file name without its extension.
/// `None`: not a document window of these programs.
fn shows(class: &str, title: &str, own: &str) -> Option<Shows> {
    if !["OpusApp", "XLMAIN", "PPTFrameClass", "SALFRAME"].contains(&class) {
        return None;
    }
    let title = title.to_lowercase();
    if title.contains(&own.to_lowercase()) {
        return Some(Shows::Own);
    }
    // "Notes.docx - Word", "Notes.odt \u{2014} LibreOffice Writer"
    let ends = [" - ", " \u{2013} ", " \u{2014} "];
    let Some(at) = ends.iter().filter_map(|e| title.rfind(e)).max() else {
        return Some(Shows::Nothing);
    };
    let program = title[at..].trim_start_matches([' ', '-', '\u{2013}', '\u{2014}']);
    if !["word", "excel", "powerpoint", "libreoffice"]
        .iter()
        .any(|p| program.starts_with(p))
    {
        return Some(Shows::Nothing);
    }
    let name = title[..at].trim();
    if name.is_empty() || name.starts_with("opening") {
        return Some(Shows::Nothing);
    }
    // "Document2", "Letters1", "Untitled 1", "Chart in Microsoft Word"
    let words = [
        "document",
        "book",
        "presentation",
        "letters",
        "labels",
        "envelopes",
        "directory",
        "catalog",
        "form letters",
        "e-mail messages",
        "untitled",
        "sheet",
        "chart",
    ];
    let first = name.split(" - ").next().unwrap_or(name).trim();
    let made = words.iter().any(|w| {
        first
            .strip_prefix(w)
            .is_some_and(|n| !n.is_empty() && n.trim().chars().all(|c| c.is_ascii_digit()))
    });
    if made || name.contains(" in microsoft ") {
        return Some(Shows::Made);
    }
    Some(Shows::Other)
}

/// Starts the guard. `changed` is called when the window must be drawn again.
pub fn spawn(
    shared: SharedState,
    files: std::path::PathBuf,
    ours: WindowHandle,
    changed: impl Fn() + Send + 'static,
) {
    std::thread::spawn(move || {
        let mut screen = imp::Screen::new(ours);
        let mut closing = Closing::default();
        let mut was = Phase::Off;
        loop {
            let (phase, keep) = {
                let state = lock(&shared);
                (state.phase(), state.keep())
            };
            if phase != was {
                closing = Closing::default();
            }
            let problem = match phase {
                Phase::Off => {
                    screen.release();
                    None
                }
                Phase::Attend => screen.hold(&keep, was == Phase::Off).err(),
                Phase::Work => {
                    let held = screen.hold(&keep, was == Phase::Off);
                    match held.and_then(|()| screen.follow_programs(&keep)) {
                        Ok(present) => {
                            if closing.closed(present, Instant::now()) {
                                lock(&shared).program_closed(&files);
                                changed();
                            }
                            None
                        }
                        Err(e) => Some(e),
                    }
                }
            };
            let problem = problem.unwrap_or_default();
            let mut state = lock(&shared);
            if state.lock_problem != problem {
                state.lock_problem = problem;
                drop(state);
                changed();
            } else {
                drop(state);
            }
            if phase != was {
                was = phase;
                changed();
            }
            std::thread::sleep(TICK);
        }
    });
}

#[cfg(windows)]
mod imp {
    use super::{shows, Keep, Shows};
    use crate::win;
    use lab_manager::tray::WindowHandle;
    use std::collections::{HashMap, HashSet};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
        GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, SetWindowLongPtrW,
        SetWindowPos, ShowWindowAsync, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_BOTTOM, SM_CXSCREEN,
        SM_CYSCREEN, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SW_SHOWNA, WM_CLOSE,
        WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    };

    /// Explorer's own windows: the desktop and the taskbars.
    const SHELL_CLASSES: [&str; 4] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ];
    /// How often in a row a window is stretched over the screen before it is left as it is.
    const STRETCHES: u8 = 10;
    /// Between two tries to close another document: the program may ask something first.
    const CLOSE_AGAIN: Duration = Duration::from_secs(3);

    // SAFETY (whole module): every call gets window handles that Windows handed out; a handle
    // whose window is gone makes the call fail, which is harmless here. Buffers are sized as
    // the API asks. Sizes and styles are changed asynchronously, so a program that hangs does
    // not stop the guard.

    /// A program's window that was changed.
    struct Pinned {
        /// The Minimise and Maximise bits it had, put back at the end.
        boxes: u32,
        stretches: u8,
    }

    pub struct Screen {
        ours: HWND,
        pinned: HashMap<isize, Pinned>,
        /// Whether the taskbar may be hidden. True at first, so a taskbar left hidden by a Lab
        /// Client that crashed comes back at the next start.
        holding: bool,
        hooked: bool,
        /// Windows that were open when the lock began.
        before: HashSet<isize>,
        /// Windows that showed the student's file; still theirs after "Save As".
        own: HashSet<isize>,
        /// Other documents told to close, and when.
        closed: HashMap<isize, Instant>,
    }

    // The window handles are only numbers for the other thread; Windows allows these calls from
    // any thread of the same session.
    unsafe impl Send for Screen {}

    fn class_of(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let got = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }

    fn style(hwnd: HWND) -> u32 {
        unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 }
    }

    fn covers_screen(hwnd: HWND) -> bool {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe { GetWindowRect(hwnd, &mut r) } != 0;
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        ok && r.left <= 0 && r.top <= 0 && r.right >= w && r.bottom >= h
    }

    fn pid_of(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    /// A window of a program the student can see or bring back: not Explorer's, not an overlay,
    /// not a Store app Windows keeps hidden ("cloaked").
    fn is_program_window(hwnd: HWND) -> bool {
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return false;
        }
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
        if ex & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            )
        };
        if cloaked != 0 {
            return false;
        }
        // Without a title bar only a full-screen program counts (Edge's kiosk mode), not the
        // click-through overlays of drivers and the teacher's Veyon screen.
        let overlay = ex & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST) != 0;
        let framed = style(hwnd) & WS_CAPTION == WS_CAPTION;
        (framed || (!overlay && covers_screen(hwnd)))
            && !SHELL_CLASSES.contains(&class_of(hwnd).as_str())
    }

    struct Seen {
        ours: HWND,
        /// Program windows, the front one first.
        programs: Vec<HWND>,
        /// Lab Client is in front of at least one of them.
        ours_above: bool,
        ours_passed: bool,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        let seen = unsafe { &mut *(lparam as *mut Seen) };
        if hwnd == seen.ours {
            seen.ours_passed = true;
        } else if is_program_window(hwnd) && pid_of(hwnd) != std::process::id() {
            seen.programs.push(hwnd);
            if seen.ours_passed && unsafe { IsIconic(hwnd) } == 0 {
                seen.ours_above = true;
            }
        }
        1
    }

    fn taskbars() -> Vec<HWND> {
        let mut found = Vec::new();
        for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            let name: Vec<u16> = class.encode_utf16().chain([0]).collect();
            let mut last: HWND = std::ptr::null_mut();
            loop {
                last = unsafe {
                    FindWindowExW(std::ptr::null_mut(), last, name.as_ptr(), std::ptr::null())
                };
                if last.is_null() {
                    break;
                }
                found.push(last);
            }
        }
        found
    }

    impl Screen {
        pub fn new(ours: WindowHandle) -> Self {
            Screen {
                ours: ours.raw() as HWND,
                pinned: HashMap::new(),
                holding: true,
                hooked: false,
                before: HashSet::new(),
                own: HashSet::new(),
                closed: HashMap::new(),
            }
        }

        fn look(&self) -> Result<Seen, String> {
            let mut seen = Seen {
                ours: self.ours,
                programs: Vec::new(),
                ours_above: false,
                ours_passed: false,
            };
            if unsafe { EnumWindows(Some(visit), &mut seen as *mut Seen as LPARAM) } == 0 {
                return Err(format!(
                    "cannot list the windows: {}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(seen)
        }

        /// Hides the taskbar, blocks the shortcuts and shows Lab Client. `first`: the lock
        /// just began, so the programs that were open are minimised (nothing is closed).
        pub fn hold(&mut self, keep: &Keep, first: bool) -> Result<(), String> {
            self.holding = true;
            for bar in taskbars() {
                if unsafe { IsWindowVisible(bar) } != 0 {
                    unsafe { ShowWindowAsync(bar, SW_HIDE) };
                }
            }
            if first {
                for hwnd in self.look()?.programs {
                    self.before.insert(hwnd as isize);
                    if unsafe { IsIconic(hwnd) } == 0 && !kept(hwnd, keep) {
                        unsafe { ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE) };
                    }
                }
            }
            unsafe {
                if IsWindowVisible(self.ours) == 0 {
                    ShowWindowAsync(self.ours, SW_SHOWNA);
                }
                if IsIconic(self.ours) != 0 {
                    ShowWindowAsync(self.ours, SW_RESTORE);
                }
            }
            win::set_shortcuts_blocked(true);
            if !self.hooked {
                win::block_shortcuts().map_err(|e| format!("Shortcuts are not blocked: {e}"))?;
                self.hooked = true;
            }
            Ok(())
        }

        /// While the student works: their program covers the screen, has no Minimise and
        /// Resize, and stays in front of Lab Client. True when a program window is open.
        pub fn follow_programs(&mut self, keep: &Keep) -> Result<bool, String> {
            let seen = self.look()?;
            let mut present = false;
            for &hwnd in &seen.programs {
                let iconic = unsafe { IsIconic(hwnd) } != 0;
                if iconic && !self.pinned.contains_key(&(hwnd as isize)) && !kept(hwnd, keep) {
                    // Minimised when the lock began.
                    continue;
                }
                present = true;
                if !self.refuse(hwnd, iconic, keep) {
                    self.pin(hwnd, iconic);
                }
            }
            if seen.ours_above {
                let front = unsafe { GetForegroundWindow() };
                unsafe {
                    SetWindowPos(
                        self.ours,
                        HWND_BOTTOM,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    // Only when Lab Client has the keyboard: a program's own window in front
                    // is left alone. Windows may refuse; the window is in front all the same.
                    if front == self.ours {
                        if let Some(&top) = seen.programs.iter().find(|h| IsIconic(**h) == 0) {
                            SetForegroundWindow(top);
                        }
                    }
                }
            }
            Ok(present)
        }

        /// Students work only on their own file: cancels a program's "Open" dialog and closes
        /// another document that was opened some other way (the list of recent files). True
        /// when the window is one of these. Not for websites, which may ask for a file.
        fn refuse(&mut self, hwnd: HWND, iconic: bool, keep: &Keep) -> bool {
            let Some(own) = &keep.title else {
                return false;
            };
            let key = hwnd as isize;
            let class = class_of(hwnd);
            if class == "#32770" {
                let open = ["Open", "File Open"].iter().any(|t| win::title_is(hwnd, t));
                if open {
                    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
                }
                return open;
            }
            match shows(&class, &win::title_of(hwnd), own) {
                Some(Shows::Own) => {
                    self.own.insert(key);
                    false
                }
                Some(Shows::Nothing) => {
                    // The student's file was closed: what opens here next is not theirs.
                    self.own.remove(&key);
                    false
                }
                Some(Shows::Other) if !self.own.contains(&key) => {
                    if self.before.contains(&key) {
                        // Left open before the practical and may hold unsaved work.
                        if !iconic {
                            unsafe { ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE) };
                        }
                        return true;
                    }
                    let waiting = self
                        .closed
                        .get(&key)
                        .is_some_and(|t| t.elapsed() < CLOSE_AGAIN);
                    if !waiting && unsafe { IsWindowEnabled(hwnd) } != 0 {
                        self.closed.insert(key, Instant::now());
                        close_document(hwnd, &class);
                    }
                    true
                }
                _ => false,
            }
        }

        fn pin(&mut self, hwnd: HWND, iconic: bool) {
            let now = style(hwnd);
            let boxes = now & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
            let entry = match self.pinned.entry(hwnd as isize) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    // Dialogs and other windows without these buttons are left alone.
                    if boxes == 0 || !unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
                        if iconic {
                            unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
                        }
                        return;
                    }
                    v.insert(Pinned {
                        boxes,
                        stretches: 0,
                    })
                }
            };
            if boxes != 0 {
                // Some programs put the buttons back: taken away again each time.
                entry.boxes |= boxes;
                unsafe {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, (now & !boxes) as isize);
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_FRAMECHANGED
                            | SWP_ASYNCWINDOWPOS
                            | SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE,
                    );
                }
            }
            if entry.boxes & WS_MAXIMIZEBOX == 0 {
                // A window of a fixed size cannot cover the screen.
                if iconic {
                    unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
                }
                return;
            }
            if iconic || unsafe { IsZoomed(hwnd) } == 0 {
                unsafe { ShowWindowAsync(hwnd, SW_MAXIMIZE) };
            } else if covers_screen(hwnd) {
                entry.stretches = 0;
            } else if entry.stretches < STRETCHES {
                // Maximised, but it left room for the taskbar.
                entry.stretches += 1;
                unsafe {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        GetSystemMetrics(SM_CXSCREEN),
                        GetSystemMetrics(SM_CYSCREEN),
                        SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }

        /// The lock is over: the taskbar, the shortcuts and the programs' buttons come back.
        pub fn release(&mut self) {
            win::set_shortcuts_blocked(false);
            if !self.holding {
                return;
            }
            self.holding = false;
            self.before.clear();
            self.own.clear();
            self.closed.clear();
            for (hwnd, pinned) in self.pinned.drain() {
                let hwnd = hwnd as HWND;
                if unsafe { IsWindow(hwnd) } == 0 {
                    continue;
                }
                unsafe {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, (style(hwnd) | pinned.boxes) as isize);
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_FRAMECHANGED
                            | SWP_ASYNCWINDOWPOS
                            | SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE,
                    );
                }
            }
            for bar in taskbars() {
                if unsafe { IsWindowVisible(bar) } == 0 {
                    unsafe { ShowWindowAsync(bar, SW_SHOWNA) };
                }
            }
        }
    }

    impl Drop for Screen {
        fn drop(&mut self) {
            self.release();
        }
    }

    fn child(parent: HWND, class: &str) -> HWND {
        let name: Vec<u16> = class.encode_utf16().chain([0]).collect();
        unsafe {
            FindWindowExW(
                parent,
                std::ptr::null_mut(),
                name.as_ptr(),
                std::ptr::null(),
            )
        }
    }

    /// Closes one document. Excel closes every workbook, the student's too, when one of its
    /// windows is closed, so there only the workbook inside the window is.
    fn close_document(hwnd: HWND, class: &str) {
        let target = if class == "XLMAIN" {
            let desk = child(hwnd, "XLDESK");
            if desk.is_null() {
                return;
            }
            child(desk, "EXCEL7")
        } else {
            hwnd
        };
        if !target.is_null() {
            unsafe { PostMessageW(target, WM_CLOSE, 0, 0) };
        }
    }

    fn kept(hwnd: HWND, keep: &Keep) -> bool {
        keep.pid == Some(pid_of(hwnd))
            || keep
                .title
                .as_ref()
                .is_some_and(|t| win::title_contains(hwnd, t))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Keep;
    use lab_manager::tray::WindowHandle;

    /// Other systems run Lab Client only for development: nothing is held.
    pub struct Screen;

    impl Screen {
        pub fn new(_ours: WindowHandle) -> Self {
            Screen
        }
        pub fn hold(&mut self, _keep: &Keep, _first: bool) -> Result<(), String> {
            Ok(())
        }
        pub fn follow_programs(&mut self, _keep: &Keep) -> Result<bool, String> {
            Ok(false)
        }
        pub fn release(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_documents_are_told_apart_by_their_title() {
        let word = |title: &str| shows("OpusApp", title, "9A-12");
        assert_eq!(word("9A-12.docx - Word"), Some(Shows::Own));
        assert_eq!(
            word("9a-12  -  Compatibility Mode - Word"),
            Some(Shows::Own)
        );
        assert_eq!(word("Notes.docx - Word"), Some(Shows::Other));
        assert_eq!(
            word("Notes  -  Read-Only - Compatibility Mode - Word"),
            Some(Shows::Other)
        );
        assert_eq!(word("Book review.docx - Word"), Some(Shows::Other));
        for made in ["Document2", "Letters1", "Document1  -  Compatibility Mode"] {
            assert_eq!(word(&format!("{made} - Word")), Some(Shows::Made), "{made}");
        }
        for empty in ["Word", "", "Opening - Word"] {
            assert_eq!(word(empty), Some(Shows::Nothing), "{empty}");
        }
        assert_eq!(
            shows("XLMAIN", "Chart in Microsoft Word - Excel", "9A-12"),
            Some(Shows::Made)
        );
        let office = |title: &str| shows("SALFRAME", title, "9A-12");
        assert_eq!(
            office("Notes.odt \u{2014} LibreOffice Writer"),
            Some(Shows::Other)
        );
        assert_eq!(office("Notes.ods - LibreOffice Calc"), Some(Shows::Other));
        assert_eq!(
            office("Untitled 1 \u{2014} LibreOffice Writer"),
            Some(Shows::Made)
        );
        assert_eq!(office("LibreOffice"), Some(Shows::Nothing));
        assert_eq!(
            shows("Notepad", "Notes.txt - Notepad", "9A-12"),
            None,
            "only the office programs"
        );
    }

    #[test]
    fn a_program_counts_as_closed_once_and_only_after_a_while() {
        let start = Instant::now();
        let mut c = Closing::default();
        assert!(!c.closed(false, start), "still starting");
        assert!(!c.closed(true, start));
        assert!(!c.closed(false, start), "just gone");
        assert!(!c.closed(true, start + GONE), "the main window came");
        assert!(!c.closed(false, start + GONE));
        assert!(c.closed(false, start + GONE * 2));
        assert!(!c.closed(false, start + GONE * 4), "told once");
    }
}
