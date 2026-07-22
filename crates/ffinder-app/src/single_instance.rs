//! Per-session single-instance guard for the tray role.
//!
//! A named mutex in the `Local\` (session-scoped) namespace decides which
//! process is the primary tray; a named auto-reset event lets a secondary
//! invocation ask the primary to show the HUD before exiting.
//!
//! Win32 unsafe boundary: documented `CreateMutexW`, `CreateEventW`,
//! `SetEvent`, `WaitForSingleObject`, `CloseHandle`, and `GetLastError`
//! usage only; every handle is RAII-owned.

use std::fmt;
use std::time::Duration;

/// Production single-instance name for the tray role.
pub const TRAY_SINGLE_INSTANCE_NAME: &str = "FFinder-Tray-SingleInstance";

/// Win32 failure while acquiring or signaling the single-instance guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleInstanceError {
    operation: &'static str,
    code: u32,
}

impl fmt::Display for SingleInstanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} failed with Win32 error {}",
            self.operation, self.code
        )
    }
}

impl std::error::Error for SingleInstanceError {}

#[cfg(windows)]
pub struct SingleInstance {
    primary: bool,
    _mutex: OwnedInstanceHandle,
    show_event: OwnedInstanceHandle,
}

#[cfg(windows)]
impl SingleInstance {
    /// Acquires the named guard. The first acquirer in the session becomes
    /// primary; later acquirers can signal it to show the HUD.
    pub fn acquire(name: &str) -> Result<Self, SingleInstanceError> {
        let mutex_name = wide_null(&format!("Local\\{name}-mutex"));
        // SAFETY: `mutex_name` is NUL-terminated UTF-16 living for the call;
        // a created or opened mutex handle is owned by the RAII wrapper.
        let mutex =
            unsafe { instance_sys::CreateMutexW(std::ptr::null_mut(), 0, mutex_name.as_ptr()) };
        if mutex.is_null() {
            return Err(last_error("CreateMutexW"));
        }
        // GetLastError distinguishes creating the mutex (primary) from
        // opening an existing one (secondary).
        let primary = unsafe { instance_sys::GetLastError() } != instance_sys::ERROR_ALREADY_EXISTS;
        let mutex = OwnedInstanceHandle { raw: mutex };

        let event_name = wide_null(&format!("Local\\{name}-show"));
        // SAFETY: as above; auto-reset (FALSE), initially non-signaled.
        let show_event =
            unsafe { instance_sys::CreateEventW(std::ptr::null_mut(), 0, 0, event_name.as_ptr()) };
        if show_event.is_null() {
            return Err(last_error("CreateEventW"));
        }
        let show_event = OwnedInstanceHandle { raw: show_event };

        Ok(Self {
            primary,
            _mutex: mutex,
            show_event,
        })
    }

    #[must_use]
    pub const fn is_primary(&self) -> bool {
        self.primary
    }

    /// Asks the primary instance to show the HUD.
    pub fn signal_show_hud(&self) -> Result<(), SingleInstanceError> {
        // SAFETY: the event handle is live and RAII-owned.
        if unsafe { instance_sys::SetEvent(self.show_event.raw) } == 0 {
            return Err(last_error("SetEvent"));
        }
        Ok(())
    }

    /// Consumes a pending show-HUD signal, waiting up to `timeout`.
    #[must_use]
    pub fn take_show_hud_signal(&self, timeout: Duration) -> bool {
        let timeout_ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: bounded wait on a live auto-reset event handle.
        let wait = unsafe { instance_sys::WaitForSingleObject(self.show_event.raw, timeout_ms) };
        wait == instance_sys::WAIT_OBJECT_0
    }
}

/// Single-instance guard; only implemented on Windows.
#[cfg(not(windows))]
pub struct SingleInstance;

#[cfg(not(windows))]
impl SingleInstance {
    pub fn acquire(_name: &str) -> Result<Self, SingleInstanceError> {
        Err(SingleInstanceError {
            operation: "SingleInstance::acquire",
            code: 0,
        })
    }

    #[must_use]
    pub const fn is_primary(&self) -> bool {
        false
    }

    pub fn signal_show_hud(&self) -> Result<(), SingleInstanceError> {
        Ok(())
    }

    #[must_use]
    pub fn take_show_hud_signal(&self, _timeout: Duration) -> bool {
        false
    }
}

#[cfg(windows)]
struct OwnedInstanceHandle {
    raw: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl Drop for OwnedInstanceHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this wrapper and closed exactly once.
        unsafe {
            let _ = instance_sys::CloseHandle(self.raw);
        }
    }
}

// SAFETY: Win32 mutex/event handles are process-wide kernel objects usable
// from any thread; the wrapper is single-owner.
#[cfg(windows)]
unsafe impl Send for OwnedInstanceHandle {}
#[cfg(windows)]
unsafe impl Sync for OwnedInstanceHandle {}

#[cfg(windows)]
fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn last_error(operation: &'static str) -> SingleInstanceError {
    SingleInstanceError {
        operation,
        // SAFETY: GetLastError reads calling-thread state only.
        code: unsafe { instance_sys::GetLastError() },
    }
}

#[cfg(windows)]
mod instance_sys {
    use std::ffi::c_void;

    pub const ERROR_ALREADY_EXISTS: u32 = 183;
    pub const WAIT_OBJECT_0: u32 = 0;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateMutexW(
            lpMutexAttributes: *mut c_void,
            bInitialOwner: i32,
            lpName: *const u16,
        ) -> *mut c_void;
        pub fn CreateEventW(
            lpEventAttributes: *mut c_void,
            bManualReset: i32,
            bInitialState: i32,
            lpName: *const u16,
        ) -> *mut c_void;
        pub fn SetEvent(hEvent: *mut c_void) -> i32;
        pub fn WaitForSingleObject(hHandle: *mut c_void, dwMilliseconds: u32) -> u32;
        pub fn CloseHandle(hObject: *mut c_void) -> i32;
        pub fn GetLastError() -> u32;
    }
}
