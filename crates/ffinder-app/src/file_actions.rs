//! Actions on result files that need the Windows shell: copy as files, drag
//! to other programs, move to the Recycle Bin and show a picture.
//!
//! Unsafe boundary: documented shell, clipboard and COM calls only, see
//! `docs/adr/0012-file-actions-boundary.md` and
//! `docs/adr/0013-reading-file-contents-on-request.md`. No handle or pointer
//! leaves this module.

mod changes;
pub(crate) mod checked;
pub(crate) mod collections;
mod copy;
mod recovery;
use collections::TrustedStore;

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use ffinder_gui::{FileActions, Picture};
use windows_sys::Win32::Foundation::{E_ABORT, E_NOINTERFACE, GlobalFree, HWND, S_OK};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits, GetObjectW,
    HBITMAP, ReleaseDC,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
};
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
    FOFX_RECYCLEONDELETE, FileOperation, ILCreateFromPathW, ILFree, LocalThumbnailCache,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
    TSF_DELETE_RECYCLE_IF_POSSIBLE, WTS_EXTRACTDONOTCACHE, WTS_FORCEEXTRACTION,
    WTS_REQUIRESURROGATE,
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

const IID_ISHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
const IID_ITHUMBNAIL_CACHE: GUID = GUID::from_u128(0xf676c15d_596a_4ce2_8234_33996f445db1);

/// More than this is not a thumbnail.
const MAX_PICTURE_SIDE: i32 = 4096;

pub struct WindowsFileActions;

/// Holds off file changes while something else touches files.
pub(crate) fn update_guard() -> Result<Option<std::fs::File>, String> {
    let store = dirs::data_local_dir()
        .ok_or("Cannot verify FFinder's private location.")?
        .join(r"FFinder\Tools");
    guard_for(TrustedStore::open(), &store)
}

/// Where the private folder was never made, no change can be running or
/// pending, so the Recycle Bin and updates keep working. An existing folder
/// that fails its checks may hold an unresolved record.
fn guard_for(
    opened: Result<TrustedStore, String>,
    store: &std::path::Path,
) -> Result<Option<std::fs::File>, String> {
    match opened {
        Ok(store) => recovery::lock_clear(&store).map(Some),
        Err(reason) => match std::fs::symlink_metadata(store) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(reason),
        },
    }
}

pub(crate) fn change_active() -> bool {
    TrustedStore::open()
        .and_then(|store| store.lock(recovery::LOCK))
        .is_err_and(|reason| reason.contains("busy"))
}

impl FileActions for WindowsFileActions {
    fn preview_changes(
        &self,
        kind: ffinder_gui::ChangeKind,
        inputs: &[ffinder_gui::ChangeInput],
        exclusions: &[ffinder_gui::RootExclusions],
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ChangePlan, String> {
        changes::preview_with_exclusions(&TrustedStore::open()?, kind, inputs, exclusions, cancel)
    }

    fn apply_changes(
        &self,
        plan: &ffinder_gui::ChangePlan,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ChangeReport, String> {
        changes::apply(&TrustedStore::open()?, plan, cancel)
    }

    fn change_status(&self) -> Result<ffinder_gui::ChangeStatus, String> {
        recovery::status(&TrustedStore::open()?)
    }

    fn acknowledge_changes(&self, expected_id: u128) -> Result<String, String> {
        recovery::acknowledge(&TrustedStore::open()?, expected_id)
    }

    fn find_locks(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::LockReport, String> {
        crate::locks::lookup(path, expected, cancel)
    }

    fn switch_to_holder(&self, holder: &ffinder_gui::LockHolder) -> Result<(), String> {
        crate::locks::activate(holder)
    }
    fn inspect(&self, path: &str) -> Result<ffinder_gui::FileStamp, String> {
        checked::item(std::path::Path::new(path), 0, false).map(|item| item.stamp)
    }

    fn collections(
        &self,
        edit: Option<ffinder_user_profile::collections::Edit>,
    ) -> Result<ffinder_user_profile::collections::Catalog, String> {
        collections::access(edit)
    }

    fn tags(
        &self,
        edit: Option<ffinder_user_profile::tags::TagEdit>,
    ) -> Result<ffinder_user_profile::tags::TagCatalog, String> {
        collections::access_tags(edit)
    }

    fn extract_document(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::DocumentExtraction, String> {
        use std::io::Read;
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let path_ref = std::path::Path::new(path);
        let item = checked::item(path_ref, GENERIC_READ, false)?;
        if item.stamp.directory {
            return Err("Folders cannot be scanned as documents.".into());
        }
        if let Some(exp) = expected
            && (!checked::same_object(item.stamp, exp) || item.stamp.modified != exp.modified)
        {
            return Err("The file changed before extraction began.".into());
        }
        if item.stamp.size > crate::extract::MAX_DOC_BYTES as u64 {
            return Ok(ffinder_gui::DocumentExtraction {
                status: ffinder_gui::ExtractionStatus::TooLarge,
                part_label: String::new(),
                complete: false,
                excerpt_truncated: false,
                text: String::new(),
                detail: "Document exceeds the 8 MiB extraction limit.".into(),
            });
        }
        let mut data = Vec::new();
        (&item.file)
            .take(crate::extract::MAX_DOC_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Cannot read the document.".to_owned())?;
        if data.len() > crate::extract::MAX_DOC_BYTES {
            return Ok(ffinder_gui::DocumentExtraction {
                status: ffinder_gui::ExtractionStatus::TooLarge,
                part_label: String::new(),
                complete: false,
                excerpt_truncated: false,
                text: String::new(),
                detail: "Document exceeds the 8 MiB extraction limit.".into(),
            });
        }
        let after = checked::stamp(&item.file)?;
        if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
            return Err("The file changed while being read.".into());
        }
        let ext = path_ref
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        crate::extract::extract_document_bytes(&ext, &data, cancel)
    }

    fn open_verified_read(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
    ) -> Result<(std::fs::File, ffinder_gui::FileStamp), String> {
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let item = checked::item(std::path::Path::new(path), GENERIC_READ, false)
            .map_err(|_| "Could not open image safely.".to_owned())?;
        if item.stamp.directory {
            return Err("Folders cannot be scanned as files.".into());
        }
        if let Some(exp) = expected
            && !checked::same_object(item.stamp, exp)
        {
            return Err("The file changed before reading began.".into());
        }
        Ok((item.file, item.stamp))
    }

    fn stamp_open(&self, file: &std::fs::File) -> Result<ffinder_gui::FileStamp, String> {
        checked::stamp(file)
    }

    fn write_new_report(&self, destination: &str, bytes: &[u8]) -> Result<(), String> {
        copy::write_new_file(std::path::Path::new(destination), bytes)
    }

    fn list_verified_dir(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
    ) -> Result<Vec<String>, String> {
        use windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY;
        let path_ref = std::path::Path::new(path);
        let item = checked::item(path_ref, FILE_LIST_DIRECTORY, false)?;
        if !item.stamp.directory {
            return Err("Path is not a folder.".into());
        }
        if let Some(exp) = expected
            && !checked::same_object(item.stamp, exp)
        {
            return Err("Folder changed before listing.".into());
        }
        let mut names = Vec::new();
        for entry in
            std::fs::read_dir(path_ref).map_err(|_| "Folder could not be listed.".to_owned())?
        {
            let entry = entry.map_err(|_| "Folder entry could not be read.".to_owned())?;
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        // Hold the pinned directory handle until listing completes.
        drop(item);
        Ok(names)
    }

    fn inspect_shortcut(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ShortcutStatus, String> {
        crate::lnk::inspect_shortcut(path, expected, cancel)
    }

    fn fingerprint_image(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ImageFingerprint, String> {
        use std::io::Read;
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let item = checked::item(std::path::Path::new(path), GENERIC_READ, false)
            .map_err(|_| "Could not open image safely.".to_owned())?;
        if item.stamp.directory {
            return Err("Folders are not images.".into());
        }
        if let Some(exp) = expected
            && (!checked::same_object(item.stamp, exp) || item.stamp.modified != exp.modified)
        {
            return Err("Image changed before fingerprinting.".into());
        }
        if item.stamp.size > crate::extract::MAX_IMAGE_INPUT_BYTES as u64 {
            return Err("Image exceeds the 32 MiB limit.".into());
        }
        let mut data = Vec::new();
        (&item.file)
            .take(crate::extract::MAX_IMAGE_INPUT_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Could not read image.".to_owned())?;
        if data.len() > crate::extract::MAX_IMAGE_INPUT_BYTES {
            return Err("Image exceeds the 32 MiB limit.".into());
        }
        let after = checked::stamp(&item.file)?;
        if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
            return Err("Image changed while being read.".into());
        }
        crate::extract::fingerprint_image_in_worker(&data, cancel)
    }

    fn inspect_archive(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ArchiveListing, String> {
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let path_ref = std::path::Path::new(path);
        let mut item = checked::item(path_ref, GENERIC_READ, false)
            .map_err(|_| "Could not open archive safely.".to_owned())?;
        if item.stamp.directory {
            return Err("Folders cannot be inspected as archives.".into());
        }
        if let Some(exp) = expected
            && (!checked::same_object(item.stamp, exp) || item.stamp.modified != exp.modified)
        {
            return Err("Archive changed before inspection.".into());
        }
        let read_only = path_ref
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"));
        let res = crate::extract::inspect_archive_file(
            &mut item.file,
            item.stamp.size,
            read_only,
            cancel,
        )?;
        let after = checked::stamp(&item.file)?;
        if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
            return Err("Archive changed while being inspected.".into());
        }
        Ok(res)
    }

    fn verify_archive(
        &self,
        path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        ordinals: &[u32],
        expanded_budget: u64,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ArchiveIntegrityReport, String> {
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let path_ref = std::path::Path::new(path);
        let mut item = checked::item(path_ref, GENERIC_READ, false)
            .map_err(|_| "Could not open archive safely.".to_owned())?;
        if item.stamp.directory {
            return Err("Folders cannot be verified as archives.".into());
        }
        if let Some(exp) = expected
            && (!checked::same_object(item.stamp, exp) || item.stamp.modified != exp.modified)
        {
            return Err("Archive changed before integrity testing.".into());
        }
        let read_only = path_ref
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"));
        let res = crate::extract::verify_archive_file(
            &mut item.file,
            item.stamp.size,
            read_only,
            ordinals,
            expanded_budget,
            cancel,
        )?;
        let after = checked::stamp(&item.file)?;
        if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
            return Err("Archive changed while being tested.".into());
        }
        Ok(res)
    }

    fn create_archive(
        &self,
        sources: &[(String, String)],
        destination: &str,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        crate::archives::create_archive_local(sources, destination, cancel)
    }

    fn extract_archive(
        &self,
        archive_path: &str,
        expected: Option<ffinder_gui::FileStamp>,
        ordinals: &[u32],
        destination: &str,
        expanded_budget: u64,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        crate::archives::extract_archive_local(
            archive_path,
            expected,
            ordinals,
            destination,
            expanded_budget,
            cancel,
        )
    }

    fn convert_images(
        &self,
        preset: ffinder_gui::ConversionKind,
        inputs: &[String],
        destinations: &[String],
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ffinder_gui::ConversionSummary, String> {
        let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
        let p = match preset {
            ffinder_gui::ConversionKind::PngToJpeg { quality, matte } => {
                crate::providers::BuiltinPreset::PngToJpeg { quality, matte }
            }
            ffinder_gui::ConversionKind::PngToWebp => crate::providers::BuiltinPreset::PngToWebp,
            ffinder_gui::ConversionKind::JpegToPng => crate::providers::BuiltinPreset::JpegToPng,
            ffinder_gui::ConversionKind::JpegToWebp => crate::providers::BuiltinPreset::JpegToWebp,
            ffinder_gui::ConversionKind::ImagesToPdf => {
                crate::providers::BuiltinPreset::ImagesToPdf
            }
        };
        let res = crate::providers::convert_images_builtin_with_exe(
            &exe,
            p,
            inputs,
            destinations,
            cancel,
        )?;
        Ok(ffinder_gui::ConversionSummary {
            completed: res.completed,
            failed: res.failed,
            cancelled: res.cancelled,
        })
    }

    fn images_to_pdf(
        &self,
        ordered_inputs: &[String],
        destination: &str,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
        crate::providers::images_to_pdf_builtin_with_exe(&exe, ordered_inputs, destination, cancel)
    }

    fn provider_store(&self) -> Result<ffinder_user_profile::providers::ProviderStore, String> {
        collections::access_providers(None)
    }

    fn launcher_mode(
        &self,
    ) -> Result<
        (
            ffinder_user_profile::launcher::ShortcutMode,
            Option<&'static str>,
        ),
        String,
    > {
        collections::access_launcher(None)
    }

    fn set_launcher_mode(
        &self,
        mode: ffinder_user_profile::launcher::ShortcutMode,
    ) -> Result<(), String> {
        collections::access_launcher(Some(mode)).map(|_| ())
    }

    fn list_launch_apps(&self) -> Vec<ffinder_gui::LaunchAppEntry> {
        crate::launch_targets::enumerate_trusted_start_menu_apps()
            .into_iter()
            .map(|a| ffinder_gui::LaunchAppEntry {
                display_name: a.display_name,
                shortcut_path: a.shortcut_path,
                target_exe: a.target_exe,
            })
            .collect()
    }

    fn launch_trusted_app(&self, shortcut_path: &str, expected_exe: &str) -> Result<(), String> {
        crate::launch_targets::launch_trusted_app(shortcut_path, expected_exe)
    }

    fn open_approved_setting(&self, uri: &str) -> Result<(), String> {
        crate::launch_targets::open_approved_setting(uri)
    }

    fn can_open_directly(&self, path: &str) -> bool {
        crate::launch_targets::classify_file_activation(std::path::Path::new(path))
            == crate::launch_targets::FileActivationPolicy::OpenAllowed
    }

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

    fn seen(&self, path: &str) -> Result<ffinder_gui::Seen, String> {
        checked::seen(std::path::Path::new(path))
    }

    fn recycle(&self, items: &[(String, ffinder_gui::Seen)]) -> Result<(), String> {
        let paths: Vec<String> = items.iter().map(|(path, _)| path.clone()).collect();
        let paths = paths.as_slice();
        // A missing item is reported before anything else happens.
        for path in paths {
            std::fs::symlink_metadata(path).map_err(|error| format!("{path}: {error}"))?;
        }
        let _guard = update_guard()?;
        // Keep FFinder's own data out of it.
        for path in paths {
            checked::unprotected(std::path::Path::new(path))?;
        }
        // SAFETY: balanced below. The caller runs this on its own thread.
        let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        check(initialized, "Cannot use the Recycle Bin")?;
        let _uninitialize = Defer(|| {
            // SAFETY: balances the successful call above, after every COM
            // object of this function is released.
            unsafe { CoUninitialize() };
        });
        // The shell takes paths, so compare as late as possible.
        checked::unchanged(items)?;
        recycle(paths)
    }

    fn picture(&self, path: &str, size: u32) -> Result<Picture, String> {
        // SAFETY: balanced below. The caller runs this on its own thread.
        let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        check(initialized, "Cannot show pictures")?;
        let _uninitialize = Defer(|| {
            // SAFETY: balances the successful call above, after every COM
            // object of this function is released.
            unsafe { CoUninitialize() };
        });
        picture(path, size)
    }

    fn identity(&self, file: &std::fs::File) -> Option<(u64, [u8; 16])> {
        use std::os::windows::io::AsRawHandle;
        let mut info = FILE_ID_INFO::default();
        // SAFETY: the handle is open while file is borrowed, and info is
        // writable and has the size that belongs to FileIdInfo.
        let known = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut info).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        (known != 0).then_some((info.VolumeSerialNumber, info.FileId.Identifier))
    }
}

/// Asks Windows for a thumbnail. Another process decodes the file, and the
/// result does not go to the thumbnail cache.
fn picture(path: &str, size: u32) -> Result<Picture, String> {
    let failed = "Windows has no preview for this file";
    let text = wide(path);
    let mut raw = null_mut();
    // SAFETY: text is terminated, the GUID is valid and raw is writable.
    let created = unsafe {
        SHCreateItemFromParsingName(text.as_ptr(), null_mut(), &IID_ISHELL_ITEM, &mut raw)
    };
    check(created, failed)?;
    let item = ComPointer(raw);
    let mut raw = null_mut();
    // SAFETY: both GUIDs are valid and raw is writable.
    let created = unsafe {
        CoCreateInstance(
            &LocalThumbnailCache,
            null_mut(),
            CLSCTX_ALL,
            &IID_ITHUMBNAIL_CACHE,
            &mut raw,
        )
    };
    check(created, failed)?;
    let cache = ComPointer(raw);
    let flags = WTS_FORCEEXTRACTION | WTS_EXTRACTDONOTCACHE | WTS_REQUIRESURROGATE;
    let mut raw = null_mut();
    // SAFETY: cache is a live IThumbnailCache with this table layout, item is
    // a live IShellItem, and the last two results are optional.
    let extracted = unsafe {
        let table = &**cache.0.cast::<*const ThumbnailCacheTable>();
        (table.get_thumbnail)(
            cache.0,
            item.0,
            size,
            flags as u32,
            &mut raw,
            null_mut(),
            null_mut(),
        )
    };
    check(extracted, failed)?;
    if raw.is_null() {
        return Err(failed.into());
    }
    let shared = ComPointer(raw);
    let mut bitmap: HBITMAP = null_mut();
    // SAFETY: shared is a live ISharedBitmap with this table layout. It keeps
    // the bitmap, which is only read while shared lives.
    let found = unsafe {
        let table = &**shared.0.cast::<*const SharedBitmapTable>();
        (table.get_shared_bitmap)(shared.0, &mut bitmap)
    };
    check(found, failed)?;
    pixels(bitmap).ok_or_else(|| failed.to_owned())
}

/// Copies a bitmap, top row first.
fn pixels(bitmap: HBITMAP) -> Option<Picture> {
    let mut about = BITMAP::default();
    // SAFETY: about is writable and has the given size.
    let read = unsafe { GetObjectW(bitmap, size_of::<BITMAP>() as i32, (&raw mut about).cast()) };
    let (width, height) = (about.bmWidth, about.bmHeight.checked_abs()?);
    let sides = 1..=MAX_PICTURE_SIDE;
    if read == 0 || !sides.contains(&width) || !sides.contains(&height) {
        return None;
    }
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative means that the top row comes first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: rgba holds height rows of width pixels with four bytes each, as
    // format says. The screen context is released right after its only use.
    let rows = unsafe {
        let screen = GetDC(null_mut());
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            height as u32,
            rgba.as_mut_ptr().cast(),
            &mut format,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), screen);
        rows
    };
    if rows != height {
        return None;
    }
    // Bitmaps without transparency leave the fourth byte at zero.
    let opaque = about.bmBitsPixel != 32 || rgba.chunks_exact(4).all(|pixel| pixel[3] == 0);
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if opaque {
            pixel[3] = u8::MAX;
        }
    }
    Some(Picture {
        size: [width as usize, height as usize],
        rgba,
    })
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

/// `IThumbnailCache` in the order of `thumbcache.h`.
#[repr(C)]
struct ThumbnailCacheTable {
    unknown: UnknownTable,
    get_thumbnail: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        u32,
        *mut *mut c_void,
        *mut u32,
        *mut c_void,
    ) -> HRESULT,
    // The remaining method is not used.
}

/// `ISharedBitmap` in the order of `thumbcache.h`.
#[repr(C)]
struct SharedBitmapTable {
    unknown: UnknownTable,
    get_shared_bitmap: unsafe extern "system" fn(*mut c_void, *mut HBITMAP) -> HRESULT,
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
    fn only_a_store_that_was_never_made_is_skipped() {
        let root = tempfile::tempdir().unwrap();
        let failed = || Err("unsupported".to_owned());
        assert!(matches!(
            super::guard_for(failed(), &root.path().join("missing")),
            Ok(None)
        ));
        assert!(super::guard_for(failed(), root.path()).is_err());
    }

    fn unseen(paths: &[String]) -> Vec<(String, ffinder_gui::Seen)> {
        paths.iter().map(|path| (path.clone(), None)).collect()
    }

    #[test]
    fn a_missing_file_is_reported_before_anything_is_recycled() {
        let directory = tempfile::tempdir().unwrap();
        let kept = directory.path().join("kept.txt");
        std::fs::write(&kept, "x").unwrap();
        let missing = directory.path().join("missing.txt");
        let paths = [&kept, &missing].map(|path| path.to_str().unwrap().to_owned());
        assert!(WindowsFileActions.recycle(&unseen(&paths)).is_err());
        assert!(kept.exists());
    }

    /// A bitmap file with four pixels in one column: red, green, blue, white.
    fn column() -> Vec<u8> {
        let colors: [[u8; 4]; 4] = [[255; 4], [255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0]];
        let mut file = b"BM".to_vec();
        for value in [70u32, 0, 54, 40, 1, 4] {
            file.extend(value.to_le_bytes());
        }
        file.extend([1, 0, 24, 0]);
        for value in [0u32, 16, 0, 0, 0, 0] {
            file.extend(value.to_le_bytes());
        }
        // The bottom row comes first. Each has three bytes and one unused.
        file.extend(colors.concat());
        file
    }

    #[test]
    fn windows_shows_a_picture_the_right_way_up() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("column.bmp");
        std::fs::write(&file, column()).unwrap();
        let picture = WindowsFileActions
            .picture(file.to_str().unwrap(), 256)
            .unwrap();
        let [width, height] = picture.size;
        assert_eq!(picture.rgba.len(), width * height * 4);
        let first = &picture.rgba[..4];
        let last = &picture.rgba[picture.rgba.len() - 4..];
        assert!(first[0] > 200 && first[2] < 60, "{first:?}");
        assert!(last.iter().all(|value| *value > 200), "{last:?}");

        let text = directory.path().join("text.unknown-type");
        std::fs::write(&text, "x").unwrap();
        assert!(
            WindowsFileActions
                .picture(text.to_str().unwrap(), 256)
                .is_err()
        );
    }

    #[test]
    fn two_names_of_one_file_have_the_same_identity() {
        let directory = tempfile::tempdir().unwrap();
        let [first, second, other] = ["a", "b", "c"].map(|name| directory.path().join(name));
        std::fs::write(&first, "x").unwrap();
        std::fs::write(&other, "x").unwrap();
        std::fs::hard_link(&first, &second).unwrap();
        let identity = |path| WindowsFileActions.identity(&std::fs::File::open(path).unwrap());
        assert!(identity(&first).is_some());
        assert_eq!(identity(&first), identity(&second));
        assert_ne!(identity(&first), identity(&other));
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
        let items: Vec<_> = paths
            .iter()
            .map(|path| (path.clone(), WindowsFileActions.seen(path).unwrap()))
            .collect();
        // A replaced item stops the whole batch.
        std::fs::rename(&file, directory.path().join("away")).unwrap();
        std::fs::write(&file, "another").unwrap();
        assert!(WindowsFileActions.recycle(&items).is_err());
        assert!(file.exists() && folder.exists());
        std::fs::remove_file(&file).unwrap();
        std::fs::rename(directory.path().join("away"), &file).unwrap();
        WindowsFileActions.recycle(&items).unwrap();
        assert!(!file.exists() && !folder.exists());
    }
}
