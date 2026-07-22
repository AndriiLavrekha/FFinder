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
//! SetWindowLongPtrW/GetWindowLongPtrW, LoadIconW, Shell_NotifyIconW,
//! CreatePopupMenu, AppendMenuW, TrackPopupMenu, DestroyMenu,
//! SetForegroundWindow, GetCursorPos. The taskbar icon is removed with
//! NIM_DELETE before the window is destroyed. Verified manually and by the
//! clean-VM smoke; the logic layer is unit-tested in `tray.rs`.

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
        let state = Box::new(TrayShellState { events, menu, wake });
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

fn tray_thread_main(state: Box<TrayShellState>, hwnd_tx: &Sender<Result<usize, String>>) {
    let class_name = wide_null("FFinderTrayWindow");
    // SAFETY: module handle for the current process; class registration and
    // window creation use storage that outlives the calls. The state pointer
    // is passed as lpParam, attached to the window in WM_NCCREATE, and
    // reclaimed exactly once in WM_DESTROY.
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
        let state_ptr = Box::into_raw(state);
        let hwnd = tray_sys::CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            tray_sys::HWND_MESSAGE,
            std::ptr::null_mut(),
            module,
            state_ptr.cast(),
        );
        if hwnd.is_null() {
            // Window creation failed: reclaim the state box and report.
            drop(Box::from_raw(state_ptr));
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
                        tray_sys::WM_LBUTTONUP => {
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
            tray_sys::WM_CLOSE => {
                remove_tray_icon(hwnd);
                let _ = tray_sys::DestroyWindow(hwnd);
                0
            }
            tray_sys::WM_DESTROY => {
                let state = tray_sys::GetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA)
                    as *mut TrayShellState;
                if !state.is_null() {
                    tray_sys::SetWindowLongPtrW(hwnd, tray_sys::GWLP_USERDATA, 0);
                    drop(Box::from_raw(state));
                }
                tray_sys::PostQuitMessage(0);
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

unsafe fn add_tray_icon(hwnd: tray_sys::Hwnd) -> bool {
    // SAFETY: NOTIFYICONDATAW is fully initialized (zeroed then populated);
    // IDI_APPLICATION is a stock icon owned by the system.
    unsafe {
        let mut data = std::mem::zeroed::<tray_sys::NotifyIconDataW>();
        data.cb_size = std::mem::size_of::<tray_sys::NotifyIconDataW>() as u32;
        data.hwnd = hwnd;
        data.id = TRAY_ICON_ID;
        data.flags = tray_sys::NIF_MESSAGE | tray_sys::NIF_ICON | tray_sys::NIF_TIP;
        data.callback_message = TRAY_CALLBACK_MESSAGE;
        data.icon = tray_sys::LoadIconW(std::ptr::null_mut(), tray_sys::IDI_APPLICATION);
        let tip = "FFinder";
        for (slot, unit) in data.tip.iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        tray_sys::Shell_NotifyIconW(tray_sys::NIM_ADD, &mut data) != 0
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

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

mod tray_sys {
    use std::ffi::c_void;

    pub type Hwnd = *mut c_void;

    pub const WM_APP: u32 = 0x8000;
    pub const WM_CLOSE: u32 = 0x0010;
    pub const WM_DESTROY: u32 = 0x0002;
    pub const WM_NCCREATE: u32 = 0x0081;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_RBUTTONUP: u32 = 0x0205;
    pub const WM_CONTEXTMENU: u32 = 0x007B;
    pub const GWLP_USERDATA: i32 = -21;
    pub const HWND_MESSAGE: Hwnd = -3_isize as Hwnd;
    pub const MF_STRING: u32 = 0x0000;
    pub const MF_GRAYED: u32 = 0x0001;
    pub const TPM_RETURNCMD: u32 = 0x0100;
    pub const TPM_NONOTIFY: u32 = 0x0080;
    pub const NIM_ADD: u32 = 0x0000;
    pub const NIM_DELETE: u32 = 0x0002;
    pub const NIF_MESSAGE: u32 = 0x0001;
    pub const NIF_ICON: u32 = 0x0002;
    pub const NIF_TIP: u32 = 0x0004;
    pub const IDI_APPLICATION: *const u16 = 32512 as *const u16;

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
        pub fn PostMessageW(hWnd: Hwnd, msg: u32, wParam: usize, lParam: isize) -> i32;
        pub fn PostQuitMessage(nExitCode: i32);
        pub fn DestroyWindow(hWnd: Hwnd) -> i32;
        pub fn SetWindowLongPtrW(hWnd: Hwnd, nIndex: i32, dwNewLong: isize) -> isize;
        pub fn GetWindowLongPtrW(hWnd: Hwnd, nIndex: i32) -> isize;
        pub fn LoadIconW(hInstance: *mut c_void, lpIconName: *const u16) -> *mut c_void;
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
        pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *mut NotifyIconDataW) -> i32;
    }
}
