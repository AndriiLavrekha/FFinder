//! Read-only Restart Manager lookup and foreground activation.
use crate::file_actions::WindowsFileActions;
use ffinder_gui::{FileActions, FileStamp, LockHolder, LockReport};
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME, HWND, LPARAM},
    System::{
        RemoteDesktop::ProcessIdToSessionId,
        RestartManager::{
            CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
            RmStartSession,
        },
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
        SetForegroundWindow, ShowWindowAsync,
    },
};

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns one successfully started session.
        let status = unsafe { RmEndSession(self.0) };
        #[cfg(test)]
        LAST_SESSION_END_STATUS.set(Some(status));
        let _ = status;
    }
}

#[cfg(test)]
thread_local! {
    static LAST_SESSION_END_STATUS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Lock check cancelled.".into())
    } else {
        Ok(())
    }
}

fn read_list(
    cancel: &AtomicBool,
    mut read: impl FnMut(&mut [RM_PROCESS_INFO]) -> (u32, u32, u32, u32),
) -> Result<(Vec<RM_PROCESS_INFO>, bool), String> {
    let mut list = Vec::new();
    for _ in 0..4 {
        check_cancelled(cancel)?;
        let (status, needed, written, reasons) = read(&mut list);
        match status {
            ERROR_SUCCESS if written as usize <= list.len() => {
                list.truncate(written as usize);
                return Ok((list, reasons != 0));
            }
            ERROR_MORE_DATA if needed as usize > list.len() && needed <= 256 => {
                list.resize(needed as usize, RM_PROCESS_INFO::default());
            }
            ERROR_MORE_DATA => break,
            _ => {
                return Err(format!(
                    "Windows could not list applications (error {status})."
                ));
            }
        }
    }
    Err("Windows returned an incomplete or changing list. Refresh to try again.".into())
}

pub(crate) fn lookup(
    path: &str,
    expected: Option<FileStamp>,
    cancel: &AtomicBool,
) -> Result<LockReport, String> {
    check_cancelled(cancel)?;
    let initial = WindowsFileActions.inspect(path)?;
    if initial.directory {
        return Err("Choose one local file. Windows does not check folders here.".into());
    }
    if expected.is_some_and(|stamp| stamp != initial) {
        return Err("The file changed. Select it again.".into());
    }
    check_cancelled(cancel)?;
    let mut id = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: id and the required session key buffer are writable.
    let status = unsafe { RmStartSession(&mut id, 0, key.as_mut_ptr()) };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Windows could not start a lock check (error {status})."
        ));
    }
    let session = Session(id);
    check_cancelled(cancel)?;
    let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: the session and the one terminated path stay live during registration.
    let status = unsafe { RmRegisterResources(session.0, 1, &name.as_ptr(), 0, null(), 0, null()) };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Windows could not check this file (error {status})."
        ));
    }
    let (list, mut incomplete) = read_list(cancel, |space| {
        let (mut need, mut have, mut flags) = (0, space.len() as u32, 0);
        let buffer = if space.is_empty() {
            null_mut()
        } else {
            space.as_mut_ptr()
        };
        // SAFETY: buffer is null or holds have initialized records.
        let error = unsafe { RmGetList(session.0, &mut need, &mut have, buffer, &mut flags) };
        (error, need, have, flags)
    })?;
    check_cancelled(cancel)?;
    if WindowsFileActions.inspect(path)? != initial {
        return Err("The file changed. Select it again.".into());
    }
    let session_id = process_session(std::process::id())?;
    let mut holders = Vec::new();
    for entry in list {
        check_cancelled(cancel)?;
        if entry.TSSessionId != session_id {
            incomplete = true;
            continue;
        }
        let pid = entry.Process.dwProcessId;
        let started = ticks(entry.Process.ProcessStartTime);
        if pid == std::process::id() {
            continue;
        }
        if !same_process(pid, started) {
            incomplete = true;
            continue;
        }
        let name = decode(&entry.strAppName);
        holders.push(LockHolder {
            name: if name.is_empty() {
                "Application".into()
            } else {
                name
            },
            service: decode(&entry.strServiceShortName),
            pid,
            started,
        });
    }
    Ok(LockReport {
        holders,
        incomplete,
    })
}

fn decode(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
}
fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}
fn process_session(pid: u32) -> Result<u32, String> {
    let mut id = 0;
    // SAFETY: id is a writable session identifier.
    if unsafe { ProcessIdToSessionId(pid, &mut id) } == 0 {
        return Err("Cannot verify the Windows session.".into());
    }
    Ok(id)
}
fn same_process(pid: u32, started: u64) -> bool {
    if started == 0 {
        return false;
    }
    // SAFETY: the successful result is owned and closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: each output is a distinct, writable FILETIME.
    let valid = unsafe { GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) }
        != 0
        && ticks(start) == started
        && ticks(end) == 0;
    // SAFETY: this thread owns the process handle.
    unsafe { CloseHandle(process) };
    valid
}

pub(crate) fn activate(holder: &LockHolder) -> Result<(), String> {
    let session = process_session(std::process::id())?;
    if process_session(holder.pid).ok() != Some(session)
        || !same_process(holder.pid, holder.started)
    {
        return Err("The application changed. Refresh the list.".into());
    }
    struct Found {
        pid: u32,
        hwnd: HWND,
    }
    unsafe extern "system" fn find(hwnd: HWND, state: LPARAM) -> i32 {
        // SAFETY: EnumWindows runs the callback synchronously with a live state.
        let state = unsafe { &mut *(state as *mut Found) };
        let mut pid = 0;
        // SAFETY: hwnd comes from EnumWindows, and pid is writable.
        if unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } != 0
            && pid == state.pid
            && unsafe { IsWindowVisible(hwnd) } != 0
        {
            state.hwnd = hwnd;
            0
        } else {
            1
        }
    }
    let mut found = Found {
        pid: holder.pid,
        hwnd: null_mut(),
    };
    // SAFETY: the synchronous callback cannot outlive this state.
    unsafe { EnumWindows(Some(find), (&raw mut found) as LPARAM) };
    let mut actual = 0;
    if found.hwnd.is_null() || !same_process(holder.pid,holder.started)
        // SAFETY: actual is writable. Windows validates the window handle.
        || unsafe{GetWindowThreadProcessId(found.hwnd,&mut actual)}==0 || actual!=holder.pid
    {
        return Err("No current window for this application.".into());
    }
    // SAFETY: Windows validates the window handle and foreground permission.
    unsafe {
        if IsIconic(found.hwnd) != 0 {
            ShowWindowAsync(found.hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(found.hwnd) == 0 {
            return Err("Windows declined to switch to that window.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_list_is_bounded_and_retries_reallocate() {
        let never = AtomicBool::new(false);
        let mut calls = 0;
        let result = read_list(&never, |space| {
            calls += 1;
            if calls < 3 {
                (ERROR_MORE_DATA, calls, 0, 0)
            } else {
                (ERROR_SUCCESS, 0, space.len() as u32, 0)
            }
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(result.0.len(), 2);
        assert!(read_list(&never, |_| (ERROR_MORE_DATA, 257, 0, 0)).is_err());
        assert!(read_list(&never, |_| (ERROR_MORE_DATA, 4, 0, 0)).is_err());
        assert!(read_list(&never, |_| (5, 0, 0, 0)).is_err());
    }
    #[test]
    fn stale_process_identity_is_rejected_before_window_activation() {
        assert!(!same_process(std::process::id(), 0));
    }

    #[test]
    fn cancelled_lookup_ends_session_and_returns_cancelled() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("held.txt");
        std::fs::write(&path, b"fixture").unwrap();
        let pre_cancelled = AtomicBool::new(true);
        let err = lookup(path.to_str().unwrap(), None, &pre_cancelled).unwrap_err();
        assert!(err.to_lowercase().contains("cancel"), "{err}");

        // Start a real Restart Manager session, cancel before returning, and
        // confirm Session::drop calls RmEndSession with ERROR_SUCCESS.
        LAST_SESSION_END_STATUS.set(None);
        let mut id = 0;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: id and key are writable buffers for RmStartSession.
        assert_eq!(
            unsafe { RmStartSession(&mut id, 0, key.as_mut_ptr()) },
            ERROR_SUCCESS
        );
        let mid_cancel = AtomicBool::new(false);
        let mut calls = 0;
        let err = {
            let _session = Session(id);
            match read_list(&mid_cancel, |_| {
                calls += 1;
                mid_cancel.store(true, Ordering::Relaxed);
                (ERROR_MORE_DATA, 2, 0, 0)
            }) {
                Err(err) => err,
                Ok(_) => panic!("expected cancellation error"),
            }
        };
        assert_eq!(calls, 1);
        assert!(err.to_lowercase().contains("cancel"), "{err}");
        assert_eq!(LAST_SESSION_END_STATUS.get(), Some(ERROR_SUCCESS));
    }

    #[test]
    #[ignore = "helper for the Restart Manager integration fixture"]
    fn hold_local_test_file() {
        let Some(path) = std::env::var_os("FFINDER_LOCK_TEST_FILE") else {
            return;
        };
        let path = std::path::PathBuf::from(path);
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("held.txt")
        );
        let file = std::fs::File::open(&path).unwrap();
        std::fs::write(path.with_extension("ready"), b"ready").unwrap();
        for _ in 0..400 {
            if path.with_extension("stop").is_file() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        drop(file);
    }

    #[test]
    fn refresh_after_the_test_holder_exits() {
        use std::{
            fs,
            process::{Child, Command, Stdio},
            time::{Duration, Instant},
        };
        struct TestChild(Child);
        impl Drop for TestChild {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("held.txt");
        fs::write(&path, b"fixture").unwrap();
        let mut child = TestChild(
            Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "locks::tests::hold_local_test_file"])
                .env("FFINDER_LOCK_TEST_FILE", &path)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(8);
        while !path.with_extension("ready").is_file() {
            assert!(
                Instant::now() < deadline && child.0.try_wait().unwrap().is_none(),
                "Child failed to open test file"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        let expected = WindowsFileActions.inspect(path.to_str().unwrap()).unwrap();
        let never = AtomicBool::new(false);
        let report = lookup(path.to_str().unwrap(), Some(expected), &never).unwrap();
        if let Some(holder) = report.holders.iter().find(|row| row.pid == child.0.id()) {
            assert!(same_process(holder.pid, holder.started));
        }
        fs::write(path.with_extension("stop"), b"stop").unwrap();
        assert!(child.0.wait().unwrap().success());
        let report = lookup(path.to_str().unwrap(), Some(expected), &never).unwrap();
        assert!(
            !report
                .holders
                .iter()
                .any(|holder| holder.pid == child.0.id())
        );
    }
}
