//! Lab Manager in the notification area: closing the window hides it (the app keeps running
//! for the next task), one window per user (starting Lab Manager again brings it back), and a
//! scheduled task that starts it hidden when an administrator signs in.
//!
//! Showing and hiding use the window's own Win32 handle: a hidden eframe window draws no
//! frames, so it would never see a request from egui to show itself again.

use crate::config::{self, app_data_dir};
use crate::runner::{ps_quote, TaskKind};
use crate::PendingTask;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The scheduled task that starts the window at sign-in.
pub const SIGN_IN_TASK: &str = "Lab Manager window";
/// The command line switch of that task: start without showing the window.
pub const TRAY_ARG: &str = "--tray";

/// What the user chose for the window (`%ProgramData%\LabManager\window.json`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct WindowPrefs {
    /// Closing the window hides it in the notification area.
    pub keep_in_tray: bool,
    /// Start Lab Manager (hidden) when an administrator signs in.
    pub start_at_sign_in: bool,
    /// The exe the sign-in task was last made for; empty when there is none.
    pub sign_in_task_for: String,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        WindowPrefs {
            keep_in_tray: true,
            start_at_sign_in: true,
            sign_in_task_for: String::new(),
        }
    }
}

fn prefs_path() -> PathBuf {
    app_data_dir().join("window.json")
}

impl WindowPrefs {
    pub fn load() -> Result<Self, String> {
        let path = prefs_path();
        if path.exists() {
            config::load_json(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&prefs_path(), self)
    }

    /// True when the sign-in task must be made (again) or removed to match the choice.
    pub fn sign_in_task_outdated(&self, exe: &Path) -> bool {
        let exe = exe.to_string_lossy();
        if self.start_at_sign_in {
            !self.sign_in_task_for.eq_ignore_ascii_case(&exe)
        } else {
            !self.sign_in_task_for.is_empty()
        }
    }
}

/// True when this start came from the sign-in task.
pub fn started_hidden() -> bool {
    std::env::args().skip(1).any(|a| a == TRAY_ARG)
}

/// Creates (or replaces) the sign-in task for `exe`, or removes it. It runs for any member
/// of Administrators who signs in (by SID, so it also works on a Windows in another
/// language), with full rights, and never stops by itself. LAB\student is not one of them.
pub fn sign_in_task(exe: &Path, on: bool) -> PendingTask {
    let name = ps_quote(SIGN_IN_TASK);
    let body = if on {
        format!(
            "$action = New-ScheduledTaskAction -Execute {exe} -Argument {arg}\n\
             $trigger = New-ScheduledTaskTrigger -AtLogOn\n\
             $principal = New-ScheduledTaskPrincipal -GroupId 'S-1-5-32-544' -RunLevel Highest\n\
             $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) \
             -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew\n\
             $null = Register-ScheduledTask -TaskName {name} -Action $action -Trigger $trigger \
             -Principal $principal -Settings $settings -Force\n\
             Write-Output 'Lab Manager now starts in the notification area when an administrator signs in.'",
            exe = ps_quote(&exe.to_string_lossy()),
            arg = ps_quote(TRAY_ARG),
        )
    } else {
        // Get-ScheduledTask -TaskName errors when there is none: list all and filter.
        format!(
            "$task = @(Get-ScheduledTask | Where-Object {{ $_.TaskName -eq {name} -and $_.TaskPath -eq '\\' }})\n\
             if ($task.Count -gt 0) {{ Unregister-ScheduledTask -TaskName {name} -Confirm:$false }}\n\
             Write-Output 'Lab Manager no longer starts when an administrator signs in.'"
        )
    };
    PendingTask {
        kind: TaskKind::Generic,
        title: if on {
            "Start Lab Manager at sign-in".into()
        } else {
            "Do not start Lab Manager at sign-in".into()
        },
        body,
        env: Vec::new(),
        after: None,
        setup_step: None,
    }
}

/// Lab Manager's icon colour (the app's blue).
pub const MANAGER_BLUE: [u8; 4] = [0x25, 0x63, 0xEB, 0xFF];

/// A 32 x 32 picture for the notification area: the app mark (white screen on `color`).
pub fn icon_rgba(color: [u8; 4]) -> (Vec<u8>, u32, u32) {
    const SIZE: u32 = 32;
    let blue = color;
    let white = [0xFF, 0xFF, 0xFF, 0xFF];
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            // Rounded square: leave out the corners outside a radius of 7.
            let corner = |c: u32| {
                if c < 7 {
                    7 - c
                } else {
                    c.saturating_sub(SIZE - 8)
                }
            };
            let (dx, dy) = (corner(x), corner(y));
            let inside = dx * dx + dy * dy <= 49;
            let screen = (7..=24).contains(&x) && (8..=19).contains(&y);
            let screen_inner = (9..=22).contains(&x) && (10..=17).contains(&y);
            let stand = (14..=17).contains(&x) && (20..=22).contains(&y)
                || (11..=20).contains(&x) && y == 23;
            let pixel = if !inside {
                [0, 0, 0, 0]
            } else if (screen && !screen_inner) || stand {
                white
            } else {
                blue
            };
            pixels.extend_from_slice(&pixel);
        }
    }
    (pixels, SIZE, SIZE)
}

#[cfg(windows)]
mod imp {
    use super::icon_rgba;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
    };

    fn mutex_name(app: &str) -> String {
        format!("Local\\{app}.Window")
    }

    fn show_event_name(app: &str) -> String {
        format!("Local\\{app}.ShowWindow")
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Keeps the single-instance mutex for as long as the window runs.
    pub struct Instance {
        _mutex: usize,
    }

    /// `Ok(None)` when `app` already runs for this user: that window was asked to show.
    pub fn claim(app: &str) -> Result<Option<Instance>, String> {
        let name = wide(&mutex_name(app));
        // SAFETY: plain Win32 call with a NUL-terminated name; the handle is kept open on purpose.
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if mutex.is_null() {
            // SAFETY: reads the calling thread's last error.
            return Err(format!("CreateMutexW failed ({})", unsafe {
                GetLastError()
            }));
        }
        // SAFETY: reads the calling thread's last error, set by CreateMutexW above.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let event_name = wide(&show_event_name(app));
            // SAFETY: plain Win32 calls; the event handle is only used here.
            unsafe {
                let event = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if !event.is_null() {
                    SetEvent(event);
                }
            }
            return Ok(None);
        }
        Ok(Some(Instance {
            _mutex: mutex as usize,
        }))
    }

    /// The window's handle, kept as a number so it can move between threads.
    #[derive(Clone, Copy)]
    pub struct WindowHandle(isize);

    impl WindowHandle {
        pub fn of(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = cc
                .window_handle()
                .map_err(|e| format!("no window handle: {e}"))?;
            let RawWindowHandle::Win32(win32) = handle.as_raw() else {
                return Err("not a Win32 window".into());
            };
            Ok(WindowHandle(win32.hwnd.get()))
        }

        /// The handle as a number, for other Win32 calls.
        pub fn raw(self) -> isize {
            self.0
        }

        pub fn show(self) {
            let hwnd = self.0 as *mut core::ffi::c_void;
            // SAFETY: the handle belongs to this process's main window, which lives as long
            // as the process; showing a window from another thread is allowed.
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
        }

        pub fn hide(self) {
            // SAFETY: as in `show`.
            unsafe {
                ShowWindow(self.0 as *mut core::ffi::c_void, SW_HIDE);
            }
        }
    }

    /// Shows the window whenever a second start of `app` signals it (see [`claim`]).
    pub fn show_on_second_start(
        app: &str,
        hwnd: WindowHandle,
        ctx: eframe::egui::Context,
    ) -> Result<(), String> {
        let event_name = wide(&show_event_name(app));
        // SAFETY: plain Win32 call; the handle stays open for the life of the process.
        let event: HANDLE = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) };
        if event.is_null() {
            // SAFETY: reads the calling thread's last error.
            return Err(format!("CreateEventW failed ({})", unsafe {
                GetLastError()
            }));
        }
        let event_value = event as usize;
        std::thread::spawn(move || loop {
            // SAFETY: the event handle is never closed while the process runs.
            unsafe { WaitForSingleObject(event_value as HANDLE, INFINITE) };
            hwnd.show();
            ctx.request_repaint();
        });
        Ok(())
    }

    pub struct Background {
        hwnd: WindowHandle,
        quitting: Arc<AtomicBool>,
        _tray: TrayIcon,
    }

    impl Background {
        pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
            let hwnd = WindowHandle::of(cc)?;
            let ctx = cc.egui_ctx.clone();
            let quitting = Arc::new(AtomicBool::new(false));

            let open = MenuItem::new("Open Lab Manager", true, None);
            let quit = MenuItem::new("Quit Lab Manager", true, None);
            let menu = Menu::new();
            menu.append(&open).map_err(|e| e.to_string())?;
            menu.append(&quit).map_err(|e| e.to_string())?;
            let (rgba, width, height) = icon_rgba(super::MANAGER_BLUE);
            let icon = Icon::from_rgba(rgba, width, height).map_err(|e| e.to_string())?;
            let tray = TrayIconBuilder::new()
                .with_tooltip("Lab Manager")
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .build()
                .map_err(|e| format!("cannot add the notification-area icon: {e}"))?;

            let tray_ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let left_click = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if left_click {
                    hwnd.show();
                    tray_ctx.request_repaint();
                }
            }));
            let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
            let menu_ctx = ctx.clone();
            let menu_quitting = quitting.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if event.id == quit_id {
                    menu_quitting.store(true, Ordering::SeqCst);
                    // A hidden window draws no frames: show it so it sees the close request.
                    hwnd.show();
                    menu_ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
                    menu_ctx.request_repaint();
                } else if event.id == open_id {
                    hwnd.show();
                    menu_ctx.request_repaint();
                }
            })));

            // A second start of Lab Manager signals this event (see `claim`).
            show_on_second_start(super::MANAGER_APP, hwnd, ctx)?;

            Ok(Background {
                hwnd,
                quitting,
                _tray: tray,
            })
        }

        pub fn hide(&self) {
            self.hwnd.hide();
        }

        /// True after "Quit Lab Manager" in the icon's menu.
        pub fn quitting(&self) -> bool {
            self.quitting.load(Ordering::SeqCst)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    /// Other systems run Lab Manager only for development: no single-instance check.
    pub struct Instance;

    pub fn claim(_app: &str) -> Result<Option<Instance>, String> {
        Ok(Some(Instance))
    }

    #[derive(Clone, Copy)]
    pub struct WindowHandle;

    impl WindowHandle {
        pub fn of(_cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
            Err("window handles are used only on Windows".into())
        }

        /// Never called: `of` gives no handle here.
        pub fn raw(self) -> isize {
            0
        }

        pub fn show(self) {}

        pub fn hide(self) {}
    }

    pub fn show_on_second_start(
        _app: &str,
        _hwnd: WindowHandle,
        _ctx: eframe::egui::Context,
    ) -> Result<(), String> {
        Ok(())
    }

    pub struct Background;

    impl Background {
        pub fn new(_cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
            Err("the notification-area icon exists only on Windows".into())
        }

        pub fn hide(&self) {}

        pub fn quitting(&self) -> bool {
            false
        }
    }
}

pub use imp::{claim, show_on_second_start, Background, Instance, WindowHandle};

/// The name Lab Manager's window uses for its single-instance mutex and show event.
pub const MANAGER_APP: &str = "LabManager";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_task_follows_the_choice_and_the_exe() {
        let exe = Path::new(r"C:\Program Files\Lab Manager\lab-manager.exe");
        let mut prefs = WindowPrefs::default();
        assert!(prefs.sign_in_task_outdated(exe));
        prefs.sign_in_task_for = exe.to_string_lossy().to_uppercase();
        assert!(!prefs.sign_in_task_outdated(exe));
        prefs.start_at_sign_in = false;
        assert!(prefs.sign_in_task_outdated(exe));
        prefs.sign_in_task_for.clear();
        assert!(!prefs.sign_in_task_outdated(exe));
    }

    #[test]
    fn sign_in_task_scripts() {
        let exe = Path::new(r"C:\Program Files\Lab Manager\lab-manager.exe");
        let on = sign_in_task(exe, true);
        assert!(on
            .body
            .contains("'C:\\Program Files\\Lab Manager\\lab-manager.exe'"));
        assert!(on.body.contains("-GroupId 'S-1-5-32-544'"));
        assert!(on.body.contains("-Argument '--tray'"));
        assert!(on.body.contains("[TimeSpan]::Zero"));
        let off = sign_in_task(exe, false);
        assert!(off
            .body
            .contains("Unregister-ScheduledTask -TaskName 'Lab Manager window'"));
        let json = serde_json::to_value(WindowPrefs::default()).unwrap();
        for key in ["KeepInTray", "StartAtSignIn", "SignInTaskFor"] {
            assert!(json.get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn icon_is_square_rgba() {
        let (rgba, w, h) = icon_rgba(MANAGER_BLUE);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // Corners transparent, centre of the frame white, background blue.
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        let at = |x: u32, y: u32| &rgba[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        assert_eq!(at(7, 12), &[0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(at(15, 13), &[0x25, 0x63, 0xEB, 0xFF]);
    }
}
