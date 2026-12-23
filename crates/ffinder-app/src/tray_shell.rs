//! Win32 tray-icon shell: hidden message window plus `Shell_NotifyIconW`
//! icon and `TrackPopupMenu` context menu on a dedicated thread.
//!
//! The shell translates raw window messages into [`TrayEvent`] values sent
//! through a channel to the application loop, and renders whatever menu
//! snapshot the application last published. It owns no business logic.
//!
//! Win32 unsafe boundary (documented APIs only): RegisterClassW,
//! CreateWindowExW, DefWindowProcW, GetMessageW, TranslateMessage,
//! DispatchMessageW, PostMessageW, PostQuitMessage, DestroyWindow,
//! SetWindowLongPtrW/GetWindowLongPtrW, LoadImageW, Shell_NotifyIconW,
//! CreatePopupMenu, AppendMenuW, TrackPopupMenu, DestroyMenu,
//! SetForegroundWindow, GetCursorPos, RegisterHotKey, UnregisterHotKey. The taskbar icon is removed with
//! NIM_DELETE before the window is destroyed. Verify the shell on Windows
//! alongside the controller tests.

#![cfg(windows)]

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::tray::{TrayEvent, TrayMenuItem};

/// One rendered context-menu row: the logical item, its label, and whether
/// it is selectable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub item: TrayMenuItem,
    pub label: String,
    pub enabled: bool,
}

/// Shared snapshot of the current context menu, published by the app loop.
pub type TrayMenuSnapshot = Arc<Mutex<Vec<TrayMenuEntry>>>;

/// Handle owning the tray thread; shutting down removes the icon and joins.
pub struct TrayShell {
    hwnd: usize,
    worker: Option<std::thread::JoinHandle<()>>,
}

struct TrayShellState {
    events: Sender<TrayEvent>,
    menu: TrayMenuSnapshot,
    wake: Box<dyn Fn() + Send>,
    taskbar_created: u32,
    retries_left: std::cell::Cell<u8>,
}

impl TrayShell {
    /// Spawns the tray thread: registers the hidden window class, adds the
    /// tray icon, and pumps messages until shutdown. `wake` is invoked after
    /// every delivered event so the app loop can drain the channel promptly.
    pub fn spawn(
        events: Sender<TrayEvent>,
        menu: TrayMenuSnapshot,
        wake: Box<dyn Fn() + Send>,
    ) -> Result<Self, String> {
        // SAFETY: the UTF-16 message name is terminated and valid for this call.
        let taskbar_created =
            unsafe { tray_sys::RegisterWindowMessageW(wide_null("TaskbarCreated").as_ptr()) };
        if taskbar_created == 0 {
            return Err("cannot register Explorer restart notification".into());
        }
        let state = Box::new(TrayShellState {
            events,
            menu,
            wake,
            taskbar_created,
            retries_left: std::cell::Cell::new(0),
        });
        let (hwnd_tx, hwnd_rx) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("ffinder-tray-shell".to_owned())
            .spawn(move || tray_thread_main(state, &hwnd_tx))
            .map_err(|error| format!("tray thread spawn failed: {error}"))?;
        match hwnd_rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                worker: Some(worker),
            }),
            Ok(Err(message)) => {
                let _ = worker.join();
                Err(message)
            }
            Err(_) => {
                let _ = worker.join();
                Err("tray thread exited before reporting a window".to_owned())
            }
        }
    }

    /// Shows a Windows notification. Selecting it acts like the tray icon.
    pub fn notify(&self, title: &str, text: &str) -> bool {
        // SAFETY: the structure is zeroed, sized and names an icon of this
        // process. Copies stop before the last unit, so both strings stay
        // terminated. Windows reads them during the call only.
        unsafe {
            let mut data = std::mem::zeroed::<tray_sys::NotifyIconDataW>();
            data.cb_size = std::mem::size_of::<tray_sys::NotifyIconDataW>() as u32;
            data.hwnd = self.hwnd as tray_sys::Hwnd;
            data.id = TRAY_ICON_ID;
            data.flags = tray_sys::NIF_INFO;
            for (slot, unit) in data.info_title[..63].iter_mut().zip(title.encode_utf16()) {
                *slot = unit;
            }
            for (slot, unit) in data.info[..255].iter_mut().zip(text.encode_utf16()) {
                *slot = unit;
            }
            tray_sys::Shell_NotifyIconW(tray_sys::NIM_MODIFY, &mut data) != 0
        }
    }

    /// Replaces the keys that open the window. The tray thread reports
    /// `ShortcutRegistered`, because Windows ties them to that thread.
    pub fn set_shortcut(&self, keys: Option<(u32, u32)>) {
        let (modifiers, key) = keys.unwrap_or_default();
        // SAFETY: posting integers to a window owned by the still-running
        // tray thread.
        unsafe {
            let _ = tray_sys::PostMessageW(
                self.hwnd as tray_sys::Hwnd,
                SHORTCUT_MESSAGE,
                modifiers as usize,
                key as isize,
            );
        }
    }

    /// Removes the tray icon and joins the tray thread.
    pub fn shutdown(mut self) {
        // SAFETY: posting WM_CLOSE to a window owned by the still-running
        // tray thread; the thread removes the icon and quits its loop.
        unsafe {
            let _ = tray_sys::PostMessageW(self.hwnd as tray_sys::Hwnd, tray_sys::WM_CLOSE, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn tray_thread_main(mut state: Box<TrayShellState>, hwnd_tx: &Sender<Result<usize, String>>) {
    let class_name = wide_null("FFinderTrayWindow");
    // SAFETY: module handle for the current process; class registration and
    // window creation use storage that outlives the calls. The state pointer
    // is passed as lpParam, attached to the window in WM_NCCREATE, and
    // borrowed only while the owning box lives on this thread.
    unsafe {
        let module = tray_sys::GetModuleHandleW(std::ptr::null());
        let class = tray_sys::WndClassW {
            style: 0,
            wnd_proc: Some(tray_window_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance: module,
            icon: std::ptr::null_mut(),
            cursor: std::ptr::null_mut(),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        // Re-registration in the same process returns ERROR_CLASS_ALREADY_EXISTS;
        // treat that as success so a restarted tray in-process keeps working.
        let _ = tray_sys::RegisterClassW(&class);
        let state_ptr = std::ptr::from_mut(state.as_mut());
        // Explorer sends TaskbarCreated to top-level windows only.
        let hwnd = tray_sys::CreateWindowExW(
            tray_sys::WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            class_name.as_ptr(),
            tray_sys::WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            state_ptr.cast(),
        );
        if hwnd.is_null() {
            let _ = hwnd_tx.send(Err(format!(
                "CreateWindowExW failed with Win32 error {}",
                tray_sys::GetLastError()
            )));
            return;
        }
        if !add_tray_icon(hwnd) {
            let _ = hwnd_tx.send(Err(format!(
                "Shell_NotifyIconW(NIM_ADD) failed with Win32 error {}",
                tray_sys::GetLastError()
            )));
            let _ = tray_sys::DestroyWindow(hwnd);
            return;
        }
        let _ = hwnd_tx.send(Ok(hwnd as usize));

        let mut message = std::mem::zeroed::<tray_sys::Msg>();
        while tray_sys::GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            tray_sys::TranslateMessage(&message);
            tray_sys::DispatchMessageW(&message);
        }
    }
}

const TRAY_CALLBACK_MESSAGE: u32 = tray_sys::WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;
const SHORTCUT_MESSAGE: u32 = tray_sys::WM_APP + 2;
const SHORTCUT_ID: i32 = 1;

/// # Safety
/// Standard window procedure contract: called by the system on the tray
/// thread with a valid window handle.
unsafe extern "system" fn tray_window_proc(
    hwnd: tray_sys::Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    unsafe {
        match message {
            tray_sys::WM_NCCREATE => {
                let create = lparam as *const tray_sys::CreateStructW;
                let state = (*create).create_params;
                tray_sys::SetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA, state as isize);
                tray_sys::DefWindowProcW(hwnd, message, wparam, lparam)
            }
            TRAY_CALLBACK_MESSAGE => {
                let state = shell_state(hwnd);
                if let Some(state) = state {
                    match lparam as u32 {
                        tray_sys::WM_LBUTTONUP | tray_sys::NIN_BALLOONUSERCLICK => {
                            deliver(state, TrayEvent::IconClicked);
                        }
                        tray_sys::WM_RBUTTONUP | tray_sys::WM_CONTEXTMENU => {
                            show_context_menu(hwnd, state);
                        }
                        _ => {}
                    }
                }
                0
            }
            tray_sys::WM_TIMER if wparam == RESTORE_TIMER => {
                if let Some(state) = shell_state(hwnd)
                    && state.retries_left.get() > 0
                {
                    state.retries_left.set(state.retries_left.get() - 1);
                    restore_icon(hwnd, state);
                }
                0
            }
            SHORTCUT_MESSAGE => {
                // Fails harmlessly when nothing is registered.
                tray_sys::UnregisterHotKey(hwnd, SHORTCUT_ID);
                if lparam != 0
                    && let Some(state) = shell_state(hwnd)
                {
                    let modifiers = wparam as u32 | tray_sys::MOD_NOREPEAT;
                    let registered =
                        tray_sys::RegisterHotKey(hwnd, SHORTCUT_ID, modifiers, lparam as u32);
                    deliver(state, TrayEvent::ShortcutRegistered(registered != 0));
                }
                0
            }
            tray_sys::WM_HOTKEY => {
                if let Some(state) = shell_state(hwnd) {
                    deliver(state, TrayEvent::ShortcutPressed);
                }
                0
            }
            tray_sys::WM_CLOSE => {
                tray_sys::UnregisterHotKey(hwnd, SHORTCUT_ID);
                remove_tray_icon(hwnd);
                let _ = tray_sys::DestroyWindow(hwnd);
                0
            }
            tray_sys::WM_DESTROY => {
                let state = tray_sys::GetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA)
                    as *mut TrayShellState;
                if !state.is_null() {
                    tray_sys::SetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA, 0);
                }
                tray_sys::PostQuitMessage(0);
                0
            }
            _ if message >= 0xc000
                && shell_state(hwnd).is_some_and(|s| s.taskbar_created == message) =>
            {
                if let Some(state) = shell_state(hwnd) {
                    state.retries_left.set(3);
                    restore_icon(hwnd, state);
                }
                0
            }
            _ => tray_sys::DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe fn shell_state<'a>(hwnd: tray_sys::Hwnd) -> Option<&'a TrayShellState> {
    // SAFETY: the pointer was attached in WM_NCCREATE and cleared in
    // WM_DESTROY, so a non-null value refers to the live boxed state.
    unsafe {
        let raw =
            tray_sys::GetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA) as *const TrayShellState;
        raw.as_ref()
    }
}

fn deliver(state: &TrayShellState, event: TrayEvent) {
    let _ = state.events.send(event);
    (state.wake)();
}

unsafe fn show_context_menu(hwnd: tray_sys::Hwnd, state: &TrayShellState) {
    let entries = match state.menu.lock() {
        Ok(entries) => entries.clone(),
        Err(_) => return,
    };
    if entries.is_empty() {
        return;
    }
    // SAFETY: documented popup-menu sequence; the menu handle is destroyed
    // on every exit path, and SetForegroundWindow before TrackPopupMenu is
    // the documented requirement for tray menus to dismiss correctly.
    unsafe {
        let menu = tray_sys::CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (index, entry) in entries.iter().enumerate() {
            let id = index + 1;
            let mut flags = tray_sys::MF_STRING;
            if !entry.enabled {
                flags |= tray_sys::MF_GRAYED;
            }
            let label = wide_null(&entry.label);
            let _ = tray_sys::AppendMenuW(menu, flags, id, label.as_ptr());
        }
        let mut point = tray_sys::Point { x: 0, y: 0 };
        let _ = tray_sys::GetCursorPos(&mut point);
        let _ = tray_sys::SetForegroundWindow(hwnd);
        let selected = tray_sys::TrackPopupMenu(
            menu,
            tray_sys::TPM_RETURNCMD | tray_sys::TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        let _ = tray_sys::DestroyMenu(menu);
        if selected > 0
            && let Some(entry) = entries.get((selected - 1) as usize)
        {
            deliver(state, TrayEvent::MenuSelected(entry.item));
        }
    }
}

const RESTORE_TIMER: usize = 2;

unsafe fn restore_icon(hwnd: tray_sys::Hwnd, state: &TrayShellState) {
    // SAFETY: the tray procedure owns hwnd and its state. A null callback
    // routes the timer back to WM_TIMER, without a second state pointer.
    unsafe {
        tray_sys::KillTimer(hwnd, RESTORE_TIMER);
        if notify_icon(hwnd, tray_sys::NIM_MODIFY) || add_tray_icon(hwnd) {
            state.retries_left.set(0);
            deliver(state, TrayEvent::IconRestored);
        } else if state.retries_left.get() == 0
            || tray_sys::SetTimer(hwnd, RESTORE_TIMER, 1000, None) == 0
        {
            state.retries_left.set(0);
            deliver(state, TrayEvent::IconUnavailable);
        }
    }
}

unsafe fn add_tray_icon(hwnd: tray_sys::Hwnd) -> bool {
    // SAFETY: caller owns the live tray window.
    unsafe { notify_icon(hwnd, tray_sys::NIM_ADD) }
}

unsafe fn notify_icon(hwnd: tray_sys::Hwnd, operation: u32) -> bool {
    // SAFETY: NOTIFYICONDATAW is fully initialized (zeroed then populated);
    // Resource 1 is embedded by build.rs. LR_SHARED keeps ownership with Windows.
    unsafe {
        let mut data = std::mem::zeroed::<tray_sys::NotifyIconDataW>();
        data.cb_size = std::mem::size_of::<tray_sys::NotifyIconDataW>() as u32;
        data.hwnd = hwnd;
        data.id = TRAY_ICON_ID;
        data.flags = tray_sys::NIF_MESSAGE | tray_sys::NIF_ICON | tray_sys::NIF_TIP;
        data.callback_message = TRAY_CALLBACK_MESSAGE;
        let module = tray_sys::GetModuleHandleW(std::ptr::null());
        data.icon = tray_sys::LoadImageW(
            module,
            std::ptr::without_provenance::<u16>(1),
            tray_sys::IMAGE_ICON,
            tray_sys::GetSystemMetrics(tray_sys::SM_CXSMICON),
            tray_sys::GetSystemMetrics(tray_sys::SM_CYSMICON),
            tray_sys::LR_SHARED,
        );
        if data.icon.is_null() {
            return false;
        }
        let tip = "FFinder — Click to search. Right-click for options.";
        for (slot, unit) in data.tip.iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        tray_sys::Shell_NotifyIconW(operation, &mut data) != 0
    }
}

unsafe fn remove_tray_icon(hwnd: tray_sys::Hwnd) {
    // SAFETY: mirrors add_tray_icon with NIM_DELETE for the same icon id.
    unsafe {
        let mut data = std::mem::zeroed::<tray_sys::NotifyIconDataW>();
        data.cb_size = std::mem::size_of::<tray_sys::NotifyIconDataW>() as u32;
        data.hwnd = hwnd;
        data.id = TRAY_ICON_ID;
        let _ = tray_sys::Shell_NotifyIconW(tray_sys::NIM_DELETE, &mut data);
    }
}

/// Windows drops notifications while the screen is locked, during
/// presentations and while a full-screen program runs.
pub(crate) fn accepts_notifications() -> bool {
    let mut state = 0;
    // SAFETY: Windows writes one integer to valid storage.
    let result = unsafe { tray_sys::SHQueryUserNotificationState(&mut state) };
    // An unknown state must not hide the message forever.
    result < 0
        || matches!(
            state,
            tray_sys::QUNS_ACCEPTS_NOTIFICATIONS | tray_sys::QUNS_APP
        )
}

pub(crate) fn detach_private_console() {
    let mut processes = [0u32; 2];
    // SAFETY: valid storage for two PIDs. Never detach a shared terminal.
    unsafe {
        if tray_sys::GetConsoleProcessList(processes.as_mut_ptr(), 2) != 1 {
            return;
        }
        // The console handles die with the console, but Windows can give the
        // same numbers to unrelated objects. Child processes would inherit
        // those and sometimes fail to start. Redirected output is kept.
        for id in [
            tray_sys::STD_INPUT_HANDLE,
            tray_sys::STD_OUTPUT_HANDLE,
            tray_sys::STD_ERROR_HANDLE,
        ] {
            let mut mode = 0;
            if tray_sys::GetConsoleMode(tray_sys::GetStdHandle(id), &mut mode) != 0 {
                tray_sys::SetStdHandle(id, std::ptr::null_mut());
            }
        }
        tray_sys::FreeConsole();
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Hidden winit windows may receive no redraws. Keep the existing tray
/// heartbeat alive so it can process the next show signal and child exit.
pub(crate) fn install_hidden_wake(
    window: raw_window_handle::WindowHandle<'_>,
    interval: std::time::Duration,
) -> Result<HiddenWindow, std::io::Error> {
    let raw_window_handle::RawWindowHandle::Win32(handle) = window.as_raw() else {
        return Err(std::io::Error::other("expected a Windows HUD"));
    };
    // SAFETY: called during creation on the HUD thread with a live HWND.
    // The timer is owned by that window and removed when it is destroyed.
    let timer = unsafe {
        tray_sys::SetTimer(
            handle.hwnd.get() as tray_sys::Hwnd,
            0x4646494e,
            interval.as_millis() as u32,
            Some(hidden_wake),
        )
    };
    if timer == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(HiddenWindow(handle.hwnd.get() as usize))
}

/// The search window, which exists until the process ends.
#[derive(Clone, Copy)]
pub(crate) struct HiddenWindow(usize);

impl HiddenWindow {
    /// Lets a hidden window react now instead of at its next timer.
    pub(crate) fn wake(self) {
        // SAFETY: the callback only checks and posts to the window. Windows
        // rejects both calls for a window that no longer exists.
        unsafe { hidden_wake(self.0 as tray_sys::Hwnd, 0, 0, 0) }
    }
}

unsafe extern "system" fn hidden_wake(hwnd: tray_sys::Hwnd, _msg: u32, _id: usize, _time: u32) {
    // SAFETY: USER32 supplies the window that owns this timer. No Rust
    // references cross the callback. Post rather than reenter the event loop.
    unsafe {
        if tray_sys::IsWindowVisible(hwnd) == 0 {
            tray_sys::PostMessageW(hwnd, tray_sys::WM_PAINT, 0, 0);
        }
    }
}

mod tray_sys {
    use std::ffi::c_void;

    pub type Hwnd = *mut c_void;

    pub const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    pub const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    pub const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    pub const WM_TIMER: u32 = 0x0113;
    pub const NIM_MODIFY: u32 = 1;
    pub const WM_PAINT: u32 = 0x000F;
    pub const WM_APP: u32 = 0x8000;
    pub const WM_CLOSE: u32 = 0x0010;
    pub const WM_HOTKEY: u32 = 0x0312;
    pub const MOD_NOREPEAT: u32 = 0x4000;
    pub const WM_DESTROY: u32 = 0x0002;
    pub const WM_NCCREATE: u32 = 0x0081;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_RBUTTONUP: u32 = 0x0205;
    pub const WM_CONTEXTMENU: u32 = 0x007B;
    pub const GWLP_USERDATA: i32 = -21;
    pub const WS_EX_TOOLWINDOW: u32 = 0x80;
    pub const WS_POPUP: u32 = 0x80000000;
    pub const MF_STRING: u32 = 0x0000;
    pub const MF_GRAYED: u32 = 0x0001;
    pub const TPM_RETURNCMD: u32 = 0x0100;
    pub const TPM_NONOTIFY: u32 = 0x0080;
    pub const NIM_ADD: u32 = 0x0000;
    pub const NIM_DELETE: u32 = 0x0002;
    pub const NIF_MESSAGE: u32 = 0x0001;
    pub const NIF_ICON: u32 = 0x0002;
    pub const NIF_TIP: u32 = 0x0004;
    pub const NIF_INFO: u32 = 0x0010;
    pub const QUNS_ACCEPTS_NOTIFICATIONS: i32 = 5;
    pub const QUNS_APP: i32 = 7;
    pub const NIN_BALLOONUSERCLICK: u32 = 0x0405;
    pub const IMAGE_ICON: u32 = 1;
    pub const SM_CXSMICON: i32 = 49;
    pub const SM_CYSMICON: i32 = 50;
    pub const LR_SHARED: u32 = 0x8000;

    #[repr(C)]
    pub struct WndClassW {
        pub style: u32,
        pub wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
        pub cls_extra: i32,
        pub wnd_extra: i32,
        pub instance: *mut c_void,
        pub icon: *mut c_void,
        pub cursor: *mut c_void,
        pub background: *mut c_void,
        pub menu_name: *const u16,
        pub class_name: *const u16,
    }

    #[repr(C)]
    pub struct CreateStructW {
        pub create_params: *mut c_void,
        pub instance: *mut c_void,
        pub menu: *mut c_void,
        pub parent: Hwnd,
        pub cy: i32,
        pub cx: i32,
        pub y: i32,
        pub x: i32,
        pub style: i32,
        pub name: *const u16,
        pub class: *const u16,
        pub ex_style: u32,
    }

    #[repr(C)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub struct Msg {
        pub hwnd: Hwnd,
        pub message: u32,
        pub wparam: usize,
        pub lparam: isize,
        pub time: u32,
        pub pt: Point,
    }

    #[repr(C)]
    pub struct NotifyIconDataW {
        pub cb_size: u32,
        pub hwnd: Hwnd,
        pub id: u32,
        pub flags: u32,
        pub callback_message: u32,
        pub icon: *mut c_void,
        pub tip: [u16; 128],
        pub state: u32,
        pub state_mask: u32,
        pub info: [u16; 256],
        pub version_or_timeout: u32,
        pub info_title: [u16; 64],
        pub info_flags: u32,
        pub guid_item: [u8; 16],
        pub balloon_icon: *mut c_void,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetConsoleProcessList(buffer: *mut u32, count: u32) -> u32;
        pub fn FreeConsole() -> i32;
        pub fn GetConsoleMode(handle: *mut c_void, mode: *mut u32) -> i32;
        pub fn GetStdHandle(id: u32) -> *mut c_void;
        pub fn SetStdHandle(id: u32, handle: *mut c_void) -> i32;
        pub fn GetModuleHandleW(lpModuleName: *const u16) -> *mut c_void;
        pub fn GetLastError() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn RegisterClassW(lpWndClass: *const WndClassW) -> u16;
        pub fn CreateWindowExW(
            dwExStyle: u32,
            lpClassName: *const u16,
            lpWindowName: *const u16,
            dwStyle: u32,
            x: i32,
            y: i32,
            nWidth: i32,
            nHeight: i32,
            hWndParent: Hwnd,
            hMenu: *mut c_void,
            hInstance: *mut c_void,
            lpParam: *mut c_void,
        ) -> Hwnd;
        pub fn DefWindowProcW(hWnd: Hwnd, msg: u32, wParam: usize, lParam: isize) -> isize;
        pub fn GetMessageW(
            lpMsg: *mut Msg,
            hWnd: Hwnd,
            wMsgFilterMin: u32,
            wMsgFilterMax: u32,
        ) -> i32;
        pub fn TranslateMessage(lpMsg: *const Msg) -> i32;
        pub fn DispatchMessageW(lpMsg: *const Msg) -> isize;
        pub fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
        pub fn SetTimer(
            hwnd: Hwnd,
            id: usize,
            millis: u32,
            callback: Option<unsafe extern "system" fn(Hwnd, u32, usize, u32)>,
        ) -> usize;
        pub fn IsWindowVisible(hwnd: Hwnd) -> i32;
        pub fn PostMessageW(hWnd: Hwnd, msg: u32, wParam: usize, lParam: isize) -> i32;
        pub fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, key: u32) -> i32;
        pub fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
        pub fn PostQuitMessage(nExitCode: i32);
        pub fn DestroyWindow(hWnd: Hwnd) -> i32;
        pub fn SetWindowLongPtrW(hWnd: Hwnd, nIndex: i32, dwNewLong: isize) -> isize;
        pub fn GetWindowLongPtrW(hWnd: Hwnd, nIndex: i32) -> isize;
        pub fn LoadImageW(
            module: *mut c_void,
            name: *const u16,
            kind: u32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> *mut c_void;
        pub fn GetSystemMetrics(index: i32) -> i32;
        pub fn RegisterWindowMessageW(name: *const u16) -> u32;
        pub fn CreatePopupMenu() -> *mut c_void;
        pub fn AppendMenuW(
            hMenu: *mut c_void,
            uFlags: u32,
            uIDNewItem: usize,
            lpNewItem: *const u16,
        ) -> i32;
        pub fn TrackPopupMenu(
            hMenu: *mut c_void,
            uFlags: u32,
            x: i32,
            y: i32,
            nReserved: i32,
            hWnd: Hwnd,
            prcRect: *const c_void,
        ) -> i32;
        pub fn DestroyMenu(hMenu: *mut c_void) -> i32;
        pub fn SetForegroundWindow(hWnd: Hwnd) -> i32;
        pub fn GetCursorPos(lpPoint: *mut Point) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        pub fn SHQueryUserNotificationState(state: *mut i32) -> i32;
        pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *mut NotifyIconDataW) -> i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an interactive Windows notification area"]
    fn native_tray_recovers_its_own_icon_and_routes_a_click() {
        let (tx, rx) = std::sync::mpsc::channel();
        let shell =
            TrayShell::spawn(tx, Arc::new(Mutex::new(Vec::new())), Box::new(|| {})).unwrap();
        let hwnd = shell.hwnd as tray_sys::Hwnd;
        // SAFETY: this test owns the tray instance and addresses only
        // its own window. All messages have integral payloads.
        let result = unsafe {
            remove_tray_icon(hwnd);
            let taskbar = tray_sys::RegisterWindowMessageW(wide_null("TaskbarCreated").as_ptr());
            let posted = tray_sys::PostMessageW(hwnd, taskbar, 0, 0);
            let restored = rx.recv_timeout(std::time::Duration::from_secs(6));
            let click = tray_sys::PostMessageW(
                hwnd,
                TRAY_CALLBACK_MESSAGE,
                TRAY_ICON_ID as usize,
                tray_sys::WM_LBUTTONUP as isize,
            );
            let clicked = rx.recv_timeout(std::time::Duration::from_secs(2));
            (posted, restored, click, clicked)
        };
        // Unusual keys, so the test never collides with a real shortcut.
        let keys = Some((7, 0x87));
        shell.set_shortcut(keys);
        let registered = rx.recv_timeout(std::time::Duration::from_secs(2));
        // SAFETY: an integer message to the window of this test.
        unsafe { tray_sys::PostMessageW(hwnd, tray_sys::WM_HOTKEY, SHORTCUT_ID as usize, 0) };
        let pressed = rx.recv_timeout(std::time::Duration::from_secs(2));
        let (other_tx, other_rx) = std::sync::mpsc::channel();
        let other =
            TrayShell::spawn(other_tx, Arc::new(Mutex::new(Vec::new())), Box::new(|| {})).unwrap();
        other.set_shortcut(keys);
        let taken = other_rx.recv_timeout(std::time::Duration::from_secs(2));
        shell.set_shortcut(None);
        std::thread::sleep(std::time::Duration::from_millis(200));
        other.set_shortcut(keys);
        let free_again = other_rx.recv_timeout(std::time::Duration::from_secs(2));
        other.shutdown();
        shell.shutdown();
        assert_ne!(result.0, 0);
        assert_eq!(result.1, Ok(TrayEvent::IconRestored));
        assert_ne!(result.2, 0);
        assert_eq!(result.3, Ok(TrayEvent::IconClicked));
        assert_eq!(registered, Ok(TrayEvent::ShortcutRegistered(true)));
        assert_eq!(pressed, Ok(TrayEvent::ShortcutPressed));
        assert_eq!(taken, Ok(TrayEvent::ShortcutRegistered(false)));
        assert_eq!(free_again, Ok(TrayEvent::ShortcutRegistered(true)));
    }
}
