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

/// The open programs in the order of the buttons in the bar: a button stays where it is when
/// another program comes to the front, and a new one goes to the end.
fn in_bar_order(before: &[(isize, String)], mut now: Vec<(isize, String)>) -> Vec<(isize, String)> {
    now.sort_by_key(|(hwnd, _)| {
        let place = before.iter().position(|(h, _)| h == hwnd);
        place.unwrap_or(before.len())
    });
    now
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
            let (phase, keep, sweep, bar) = {
                let state = lock(&shared);
                (
                    state.phase(),
                    state.keep(),
                    state.sweeps(),
                    state.bar_pixels,
                )
            };
            // Coming from the desktop or the home screen: other programs may be open.
            let first = matches!(was, Phase::Off | Phase::Home);
            if phase != was {
                closing = Closing::default();
            }
            let problem = match phase {
                Phase::Off => {
                    screen.release();
                    None
                }
                Phase::Home => match screen.home(bar) {
                    Ok(open) => {
                        let mut state = lock(&shared);
                        let open = in_bar_order(&state.open, open);
                        if state.open != open {
                            state.open = open;
                            drop(state);
                            changed();
                        }
                        None
                    }
                    Err(e) => Some(e),
                },
                Phase::Attend => screen.hold(&keep, first, sweep).err(),
                Phase::Work => {
                    let held = screen.hold(&keep, first, false);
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
    use super::Keep;
    use crate::win;
    use lab_manager::tray::WindowHandle;
    use std::collections::HashMap;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAKED,
        DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT,
        DWMWCP_DONOTROUND,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
        GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow, SetWindowLongPtrW,
        SetWindowPlacement, SetWindowPos, ShowWindowAsync, SystemParametersInfoW, ARW_HIDE,
        GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_BOTTOM, MINIMIZEDMETRICS, SM_CXSCREEN, SM_CYSCREEN,
        SPIF_SENDCHANGE, SPI_GETMINIMIZEDMETRICS, SPI_GETWORKAREA, SPI_SETMINIMIZEDMETRICS,
        SPI_SETWORKAREA, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SW_SHOWNA,
        WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT, WPF_SETMINPOSITION, WS_CAPTION,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX,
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

    /// Where Windows itself puts minimised windows while Explorer runs.
    const OFF_SCREEN: i32 = -32000;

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
        /// The home screen's bar is kept free: the height set last, in pixels.
        bar: Option<i32>,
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

    /// Windows 11 rounds the corners of Lab Client's window and draws a thin border, so the
    /// desktop shows at the edges of a full-screen one: both off while the screen is held.
    fn square_edges(hwnd: HWND, on: bool) {
        let (corner, border) = if on {
            (DWMWCP_DONOTROUND as u32, DWMWA_COLOR_NONE)
        } else {
            (DWMWCP_DEFAULT as u32, DWMWA_COLOR_DEFAULT)
        };
        for (attribute, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, corner),
            (DWMWA_BORDER_COLOR, border),
        ] {
            // Only looks: Windows 10 has neither and refuses, which is fine.
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    attribute as u32,
                    (&value as *const u32).cast(),
                    size_of::<u32>() as u32,
                )
            };
        }
    }

    impl Screen {
        pub fn new(ours: WindowHandle) -> Self {
            Screen {
                ours: ours.raw() as HWND,
                pinned: HashMap::new(),
                holding: true,
                hooked: false,
                bar: None,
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

        /// The home screen instead of a desktop: maximised programs leave its bar at the bottom
        /// free. Returns the open programs (window and title), the front one first.
        pub fn home(&mut self, bar: i32) -> Result<Vec<(isize, String)>, String> {
            self.release();
            if self.bar != Some(bar) || !work_area_ends_at(bar) {
                square_edges(self.ours, true);
                hide_minimised()?;
                set_work_area(bar)?;
                self.bar = Some(bar);
            }
            self.show_ours();
            let programs = self.look()?.programs;
            for &hwnd in &programs {
                if unsafe { IsIconic(hwnd) } != 0 {
                    tuck_away(hwnd);
                    continue;
                }
                // Still over the whole screen after a full-screen practical. (A program's own
                // full-screen mode has no title bar and is left alone.)
                let framed = style(hwnd) & WS_CAPTION == WS_CAPTION;
                if framed && unsafe { IsZoomed(hwnd) } != 0 && covers_screen(hwnd) {
                    let area = screen_without(bar);
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            0,
                            0,
                            area.right,
                            area.bottom,
                            SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            Ok(programs
                .into_iter()
                // Dialogs belong to a window that is in the list already.
                .filter(|h| unsafe { GetWindow(*h, GW_OWNER) }.is_null())
                .map(|h| (h as isize, win::title_of(h)))
                .filter(|(_, title)| !title.is_empty())
                .collect())
        }

        fn show_ours(&self) {
            unsafe {
                if IsWindowVisible(self.ours) == 0 {
                    ShowWindowAsync(self.ours, SW_SHOWNA);
                }
                if IsIconic(self.ours) != 0 {
                    ShowWindowAsync(self.ours, SW_RESTORE);
                }
            }
        }

        /// Hides the taskbar, blocks the shortcuts and shows Lab Client. `first`: the lock
        /// just began, so the programs that were open are minimised (nothing is closed).
        /// `sweep`: nobody has checked in yet, so programs that open late are minimised too.
        pub fn hold(&mut self, keep: &Keep, first: bool, sweep: bool) -> Result<(), String> {
            self.holding = true;
            if self.bar.take().is_some() {
                set_work_area(0)?;
            }
            for bar in taskbars() {
                if unsafe { IsWindowVisible(bar) } != 0 {
                    unsafe { ShowWindowAsync(bar, SW_HIDE) };
                }
            }
            if first {
                square_edges(self.ours, true);
            }
            if first || sweep {
                for hwnd in self.look()?.programs {
                    if unsafe { IsIconic(hwnd) } == 0
                        && !kept(hwnd, keep)
                        && (first || !is_teachers(hwnd))
                    {
                        unsafe { ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE) };
                    }
                }
            }
            self.show_ours();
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
                self.pin(hwnd, iconic);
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
            square_edges(self.ours, false);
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

    /// A window of Veyon (the teacher's screen shown on the PC), or of a program with more rights
    /// than the student: never minimised again and again.
    fn is_teachers(hwnd: HWND) -> bool {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid_of(hwnd)) };
        if process.is_null() {
            return true;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) };
        unsafe { CloseHandle(process) };
        ok == 0
            || String::from_utf16_lossy(&buf[..len as usize])
                .to_lowercase()
                .contains(r"\veyon\")
    }

    /// Without Explorer a minimised window becomes a small title bar at the bottom left of the
    /// screen: hidden instead, as Explorer does.
    fn hide_minimised() -> Result<(), String> {
        let size = size_of::<MINIMIZEDMETRICS>() as u32;
        let mut metrics: MINIMIZEDMETRICS = unsafe { std::mem::zeroed() };
        metrics.cbSize = size;
        parameters(SPI_GETMINIMIZEDMETRICS, size, (&raw mut metrics).cast(), 0)?;
        metrics.iArrange |= ARW_HIDE;
        parameters(SPI_SETMINIMIZEDMETRICS, size, (&raw mut metrics).cast(), 0)
    }

    /// A minimised window that still shows its small title bar, which could cover the bar's
    /// buttons: moved off the screen, where Explorer puts it. Its button brings it back.
    fn tuck_away(hwnd: HWND) {
        let mut r = screen_without(0);
        if unsafe { GetWindowRect(hwnd, &mut r) } == 0 || r.left <= OFF_SCREEN {
            return;
        }
        let mut place: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        // A window that closed meanwhile fails here, and there is nothing left to move.
        if unsafe { GetWindowPlacement(hwnd, &mut place) } == 0 {
            return;
        }
        place.flags |= WPF_SETMINPOSITION | WPF_ASYNCWINDOWPLACEMENT;
        place.showCmd = SW_SHOWMINNOACTIVE as u32;
        place.ptMinPosition.x = OFF_SCREEN;
        place.ptMinPosition.y = OFF_SCREEN;
        unsafe { SetWindowPlacement(hwnd, &place) };
    }

    fn parameters(
        action: u32,
        size: u32,
        data: *mut core::ffi::c_void,
        tell: u32,
    ) -> Result<(), String> {
        if unsafe { SystemParametersInfoW(action, size, data, tell) } == 0 {
            return Err(format!(
                "Windows did not take a screen setting: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    fn screen_without(bar: i32) -> RECT {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h - bar,
        }
    }

    /// Whether maximised windows end above the bar (Windows forgets it when the screen changes).
    fn work_area_ends_at(bar: i32) -> bool {
        let mut area = screen_without(0);
        let asked = parameters(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
        asked.is_ok() && area.bottom == screen_without(bar).bottom
    }

    /// Maximised programs leave `bar` pixels free at the bottom of the screen.
    fn set_work_area(bar: i32) -> Result<(), String> {
        let mut area = screen_without(bar);
        // SPIF_SENDCHANGE: programs that are maximised now follow.
        parameters(SPI_SETWORKAREA, 0, (&raw mut area).cast(), SPIF_SENDCHANGE)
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
        pub fn hold(&mut self, _keep: &Keep, _first: bool, _sweep: bool) -> Result<(), String> {
            Ok(())
        }
        pub fn home(&mut self, _bar: i32) -> Result<Vec<(isize, String)>, String> {
            Ok(Vec::new())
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
    fn the_bars_buttons_keep_their_places() {
        let list = |ids: &[isize]| -> Vec<(isize, String)> {
            ids.iter().map(|i| (*i, format!("window {i}"))).collect()
        };
        assert_eq!(in_bar_order(&[], list(&[3, 1])), list(&[3, 1]));
        assert_eq!(
            in_bar_order(&list(&[1, 2, 3]), list(&[4, 3, 1])),
            list(&[1, 3, 4]),
            "2 closed, 4 opened, 3 came to the front"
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
