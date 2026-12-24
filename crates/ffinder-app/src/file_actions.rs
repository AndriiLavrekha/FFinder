//! Actions on result files that need the Windows shell: copy as files, drag
//! to other programs and move to the Recycle Bin.
//!
//! Unsafe boundary: documented shell, clipboard and COM calls only, see
//! `docs/adr/0012-file-actions-boundary.md`. No handle or pointer leaves
//! this module.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use ffinder_gui::FileActions;
use windows_sys::Win32::Foundation::{E_ABORT, E_NOINTERFACE, GlobalFree, HWND, S_OK};
use windows_sys::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_LINK, OleInitialize, OleUninitialize,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    BHID_DataObject, DROPFILES, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING,
    FOFX_RECYCLEONDELETE, FileOperation, ILCreateFromPathW, ILFree,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    KillTimer, PostMessageW, SetTimer, WM_LBUTTONUP,
};
use windows_sys::core::{GUID, HRESULT};

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IDATA_OBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
const IID_IFILE_OPERATION: GUID = GUID::from_u128(0x947aab5f_0a5c_4c13_b4d6_4bf7836fc9f8);
const IID_IFILE_OPERATION_PROGRESS_SINK: GUID =
    GUID::from_u128(0x04b0f1a7_9490_44bc_96e1_4296a31252e2);

pub struct WindowsFileActions;

impl FileActions for WindowsFileActions {
    fn copy(&self, paths: &[String]) -> Result<(), String> {
        let text = wide(&paths.join("\r\n"));
        let files = drop_files(paths);
        // SAFETY: no window is needed to own the clipboard here.
        if unsafe { OpenClipboard(null_mut()) } == 0 {
            return Err("Another program is using the clipboard. Try again.".into());
        }
        let _close = Defer(|| {
            // SAFETY: this thread opened the clipboard above.
            unsafe { CloseClipboard() };
        });
        // SAFETY: this thread has the clipboard open.
        if unsafe { EmptyClipboard() } == 0 {
            return Err(last_error("Cannot empty the clipboard"));
        }
        set_clipboard(CF_HDROP.into(), &files)?;
        let text: Vec<u8> = text.iter().flat_map(|unit| unit.to_ne_bytes()).collect();
        set_clipboard(CF_UNICODETEXT.into(), &text)
    }

    fn drag(&self, paths: &[String]) -> Result<(), String> {
        DRAGGED.with(|dragged| *dragged.borrow_mut() = paths.to_vec());
        // Dragging runs its own message loop until the button is released.
        // Start it from the message loop, not from inside a frame, so the
        // window can keep drawing.
        // SAFETY: the callback has the required signature and lives forever.
        if unsafe { SetTimer(null_mut(), 0, 0, Some(start_drag)) } == 0 {
            return Err(last_error("Cannot start dragging"));
        }
        Ok(())
    }

    fn recycle(&self, paths: &[String]) -> Result<(), String> {
        // SAFETY: balanced below. The caller runs this on its own thread.
        let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        check(initialized, "Cannot use the Recycle Bin")?;
        let _uninitialize = Defer(|| {
            // SAFETY: balances the successful call above, after every COM
            // object of this function is released.
            unsafe { CoUninitialize() };
        });
        recycle(paths)
    }
}

fn recycle(paths: &[String]) -> Result<(), String> {
    let failed = "Cannot move to the Recycle Bin";
    let items = item_array(paths)?;
    let mut raw = null_mut();
    // SAFETY: both GUIDs are valid and raw is writable.
    let created = unsafe {
        CoCreateInstance(
            &FileOperation,
            null_mut(),
            CLSCTX_ALL,
            &IID_IFILE_OPERATION,
            &mut raw,
        )
    };
    check(created, failed)?;
    let operation = ComPointer(raw);
    // FFinder asked already. Windows still asks if an item cannot be recycled.
    let flags = FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING;
    let sink: *const ProgressSink = &KEEP_UNLESS_RECYCLED;
    let mut cookie = 0;
    let mut aborted = 0;
    // SAFETY: operation is a live IFileOperation, whose table has the layout
    // of FileOperationTable. The sink is static and items outlives the calls.
    unsafe {
        let table = &**operation.0.cast::<*const FileOperationTable>();
        check((table.set_operation_flags)(operation.0, flags), failed)?;
        check(
            (table.advise)(operation.0, sink.cast_mut().cast(), &mut cookie),
            failed,
        )?;
        check((table.delete_items)(operation.0, items.0), failed)?;
        check((table.perform_operations)(operation.0), failed)?;
        check(
            (table.get_any_operations_aborted)(operation.0, &mut aborted),
            failed,
        )?;
    }
    if aborted != 0 {
        return Err("Some items were not moved to the Recycle Bin.".into());
    }
    Ok(())
}

thread_local! {
    /// Paths for the drag that starts with the next timer message.
    static DRAGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn start_drag(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: Windows passes the id of the thread timer that just fired.
    unsafe { KillTimer(null_mut(), timer) };
    let paths = DRAGGED.with(|dragged| std::mem::take(&mut *dragged.borrow_mut()));
    // SAFETY: no preconditions. The window holds the mouse while a button is
    // down, so no window means that the user already let go.
    let window = unsafe { GetCapture() };
    if window.is_null() || paths.is_empty() {
        return;
    }
    // SAFETY: balanced below. The window library uses the same thread mode.
    if unsafe { OleInitialize(null()) } < 0 {
        return;
    }
    let _uninitialize = Defer(|| {
        // SAFETY: balances the successful call above.
        unsafe { OleUninitialize() };
    });
    if let Err(error) = drag_from(window, &paths) {
        eprintln!("ffinder: dragging failed: {error}");
    }
    // The drop took the button release. Tell the window about it, outside of
    // its area, so that nothing there counts as clicked.
    // SAFETY: the message carries only a position and window came from Windows.
    unsafe { PostMessageW(window, WM_LBUTTONUP, 0, 0xffff_ffff_u32 as isize) };
}

fn drag_from(window: HWND, paths: &[String]) -> Result<(), String> {
    let failed = "Cannot drag these files";
    let items = item_array(paths)?;
    let mut raw = null_mut();
    // SAFETY: items is a live IShellItemArray with this table layout, the
    // GUIDs are valid and raw is writable.
    let bound = unsafe {
        let table = &**items.0.cast::<*const ItemArrayTable>();
        (table.bind_to_handler)(
            items.0,
            null_mut(),
            &BHID_DataObject,
            &IID_IDATA_OBJECT,
            &mut raw,
        )
    };
    check(bound, failed)?;
    let data = ComPointer(raw);
    let mut effect = 0;
    // Never offer to move: a search result should not lose its place because
    // of a slip of the mouse.
    let effects = DROPEFFECT_COPY | DROPEFFECT_LINK;
    // SAFETY: data is a live IDataObject. Without a drop source, the shell
    // provides its own.
    let dropped = unsafe { SHDoDragDrop(window, data.0, null_mut(), effects, &mut effect) };
    check(dropped, failed)
}

fn item_array(paths: &[String]) -> Result<ComPointer, String> {
    let mut lists = Vec::with_capacity(paths.len());
    for path in paths {
        let text = wide(path);
        // SAFETY: text is terminated and outlives the call.
        let list = unsafe { ILCreateFromPathW(text.as_ptr()) };
        if list.is_null() {
            return Err(format!("{path} was not found."));
        }
        lists.push(IdList(list));
    }
    let pointers: Vec<*const ITEMIDLIST> = lists.iter().map(|list| list.0.cast_const()).collect();
    let mut raw = null_mut();
    // SAFETY: pointers holds the given number of live absolute lists.
    let created = unsafe {
        SHCreateShellItemArrayFromIDLists(pointers.len() as u32, pointers.as_ptr(), &mut raw)
    };
    check(created, "Cannot open these files")?;
    Ok(ComPointer(raw))
}

/// The clipboard form of a list of files: a header, then every path with a
/// terminator, then one more terminator.
fn drop_files(paths: &[String]) -> Vec<u8> {
    let header = size_of::<DROPFILES>();
    let mut bytes = vec![0; header];
    // pFiles is the first field, fWide the last. Both are four bytes.
    bytes[..4].copy_from_slice(&(header as u32).to_ne_bytes());
    bytes[header - 4..].copy_from_slice(&1u32.to_ne_bytes());
    for path in paths {
        bytes.extend(wide(path).iter().flat_map(|unit| unit.to_ne_bytes()));
    }
    bytes.extend([0, 0]);
    bytes
}

/// The clipboard must be open.
fn set_clipboard(format: u32, bytes: &[u8]) -> Result<(), String> {
    // SAFETY: allocates memory that only this function knows until Windows
    // takes it over.
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
    if memory.is_null() {
        return Err(last_error("Cannot copy"));
    }
    // SAFETY: memory is a live block of bytes.len() bytes. The lock ends
    // before the block is handed over, and it is freed only if Windows
    // did not take it.
    unsafe {
        let target = GlobalLock(memory).cast::<u8>();
        if !target.is_null() {
            target.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(memory);
            if !SetClipboardData(format, memory).is_null() {
                return Ok(());
            }
        }
        let error = last_error("Cannot copy");
        GlobalFree(memory);
        Err(error)
    }
}

fn wide(text: &str) -> Vec<u16> {
    crate::startup_registry::wide_null(text)
}

fn check(result: HRESULT, message: &str) -> Result<(), String> {
    if result < 0 {
        return Err(format!("{message} (Windows error {result:#010x})"));
    }
    Ok(())
}

fn last_error(message: &str) -> String {
    format!("{message}: {}", std::io::Error::last_os_error())
}

struct Defer<F: FnMut()>(F);

impl<F: FnMut()> Drop for Defer<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Owns one item list of the shell.
struct IdList(*mut ITEMIDLIST);

impl Drop for IdList {
    fn drop(&mut self) {
        // SAFETY: the list came from ILCreateFromPathW and is freed once.
        unsafe { ILFree(self.0) };
    }
}

/// Owns one reference to a COM object.
struct ComPointer(*mut c_void);

impl Drop for ComPointer {
    fn drop(&mut self) {
        // SAFETY: self.0 is a live COM object, whose table starts with the
        // three methods of IUnknown. This gives back the owned reference.
        unsafe {
            let table = &**self.0.cast::<*const UnknownTable>();
            (table.release)(self.0);
        }
    }
}

#[repr(C)]
struct UnknownTable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct ItemArrayTable {
    unknown: UnknownTable,
    bind_to_handler: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const GUID,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    // The remaining methods are not used.
}

/// `IFileOperation` in the order of `shobjidl_core.h`.
#[repr(C)]
struct FileOperationTable {
    unknown: UnknownTable,
    advise: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32) -> HRESULT,
    unadvise: usize,
    set_operation_flags: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    /// `SetProgressMessage` to `DeleteItem`.
    unused: [usize; 13],
    delete_items: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    new_item: usize,
    perform_operations: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    get_any_operations_aborted: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

/// Refuses every deletion that would not go to the Recycle Bin.
static KEEP_UNLESS_RECYCLED: ProgressSink = ProgressSink {
    table: &ProgressSinkTable {
        unknown: UnknownTable {
            query_interface: sink_query_interface,
            add_ref: sink_reference,
            release: sink_reference,
        },
        start_operations: sink_ok,
        finish_operations: sink_ok_1,
        pre_rename_item: sink_ok_3,
        post_rename_item: sink_ok_5,
        pre_move_item: sink_ok_4,
        post_move_item: sink_ok_6,
        pre_copy_item: sink_ok_4,
        post_copy_item: sink_ok_6,
        pre_delete_item: sink_pre_delete,
        post_delete_item: sink_ok_post_delete,
        pre_new_item: sink_ok_3,
        post_new_item: sink_ok_post_new,
        update_progress: sink_ok_2,
        reset_timer: sink_ok,
        pause_timer: sink_ok,
        resume_timer: sink_ok,
    },
};

type P = *mut c_void;

#[repr(C)]
struct ProgressSink {
    table: &'static ProgressSinkTable,
}

/// `IFileOperationProgressSink` in the order of `shobjidl_core.h`.
#[repr(C)]
struct ProgressSinkTable {
    unknown: UnknownTable,
    start_operations: unsafe extern "system" fn(P) -> HRESULT,
    finish_operations: unsafe extern "system" fn(P, HRESULT) -> HRESULT,
    pre_rename_item: unsafe extern "system" fn(P, u32, P, P) -> HRESULT,
    post_rename_item: unsafe extern "system" fn(P, u32, P, P, HRESULT, P) -> HRESULT,
    pre_move_item: unsafe extern "system" fn(P, u32, P, P, P) -> HRESULT,
    post_move_item: unsafe extern "system" fn(P, u32, P, P, P, HRESULT, P) -> HRESULT,
    pre_copy_item: unsafe extern "system" fn(P, u32, P, P, P) -> HRESULT,
    post_copy_item: unsafe extern "system" fn(P, u32, P, P, P, HRESULT, P) -> HRESULT,
    pre_delete_item: unsafe extern "system" fn(P, u32, P) -> HRESULT,
    post_delete_item: unsafe extern "system" fn(P, u32, P, HRESULT, P) -> HRESULT,
    pre_new_item: unsafe extern "system" fn(P, u32, P, P) -> HRESULT,
    post_new_item: unsafe extern "system" fn(P, u32, P, P, P, u32, HRESULT, P) -> HRESULT,
    update_progress: unsafe extern "system" fn(P, u32, u32) -> HRESULT,
    reset_timer: unsafe extern "system" fn(P) -> HRESULT,
    pause_timer: unsafe extern "system" fn(P) -> HRESULT,
    resume_timer: unsafe extern "system" fn(P) -> HRESULT,
}

unsafe extern "system" fn sink_query_interface(
    this: P,
    interface: *const GUID,
    result: *mut P,
) -> HRESULT {
    // SAFETY: COM passes a valid interface id and a writable result.
    unsafe {
        let same = |known: &GUID| {
            let asked = &*interface;
            (asked.data1, asked.data2, asked.data3, asked.data4)
                == (known.data1, known.data2, known.data3, known.data4)
        };
        if same(&IID_IUNKNOWN) || same(&IID_IFILE_OPERATION_PROGRESS_SINK) {
            *result = this;
            S_OK
        } else {
            *result = null_mut();
            E_NOINTERFACE
        }
    }
}

/// The sink is static, so references are not counted.
unsafe extern "system" fn sink_reference(_: P) -> u32 {
    1
}

unsafe extern "system" fn sink_pre_delete(_: P, flags: u32, _: P) -> HRESULT {
    if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE as u32 == 0 {
        E_ABORT
    } else {
        S_OK
    }
}

unsafe extern "system" fn sink_ok(_: P) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_1(_: P, _: HRESULT) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_2(_: P, _: u32, _: u32) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_3(_: P, _: u32, _: P, _: P) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_4(_: P, _: u32, _: P, _: P, _: P) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_5(_: P, _: u32, _: P, _: P, _: HRESULT, _: P) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_6(_: P, _: u32, _: P, _: P, _: P, _: HRESULT, _: P) -> HRESULT {
    S_OK
}
unsafe extern "system" fn sink_ok_post_delete(_: P, _: u32, _: P, _: HRESULT, _: P) -> HRESULT {
    S_OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn sink_ok_post_new(
    _: P,
    _: u32,
    _: P,
    _: P,
    _: P,
    _: u32,
    _: HRESULT,
    _: P,
) -> HRESULT {
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_files_have_a_header_and_two_terminators() {
        let bytes = drop_files(&["C:\\a".into(), "D:\\й".into()]);
        assert_eq!(bytes[..4], 20u32.to_ne_bytes());
        assert_eq!(bytes[16..20], 1u32.to_ne_bytes());
        let text: Vec<u16> = bytes[20..]
            .chunks_exact(2)
            .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(String::from_utf16(&text).unwrap(), "C:\\a\0D:\\й\0\0");
    }

    #[test]
    fn a_deletion_without_the_recycle_bin_is_refused() {
        // SAFETY: the function reads only the flags.
        let decide = |flags| unsafe { sink_pre_delete(null_mut(), flags, null_mut()) };
        assert_eq!(decide(0), E_ABORT);
        assert_eq!(decide(TSF_DELETE_RECYCLE_IF_POSSIBLE as u32), S_OK);
    }

    #[test]
    fn a_missing_file_is_reported_before_anything_is_recycled() {
        let directory = tempfile::tempdir().unwrap();
        let kept = directory.path().join("kept.txt");
        std::fs::write(&kept, "x").unwrap();
        let missing = directory.path().join("missing.txt");
        let paths = [&kept, &missing].map(|path| path.to_str().unwrap().to_owned());
        assert!(WindowsFileActions.recycle(&paths).is_err());
        assert!(kept.exists());
    }

    /// Puts one small file in the Recycle Bin of this user.
    #[test]
    #[ignore = "changes the Recycle Bin"]
    fn files_and_folders_go_to_the_recycle_bin() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("ffinder recycle test.txt");
        let folder = directory.path().join("ffinder recycle test");
        std::fs::write(&file, "x").unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("inside.txt"), "x").unwrap();
        let paths = [&file, &folder].map(|path| path.to_str().unwrap().to_owned());
        WindowsFileActions.recycle(&paths).unwrap();
        assert!(!file.exists() && !folder.exists());
    }
}
