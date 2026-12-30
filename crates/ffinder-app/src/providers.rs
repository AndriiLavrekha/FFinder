//! Optional external local providers, built-in isolated image/PDF conversions,
//! and interactive handoffs (ADR 0017).
//!
//! Unsafe boundary: `run_external_provider_sandboxed` reuses B3's Low-IL token,
//! Job Object, 3-handle allowlist, and watchdog termination primitives from
//! `crate::extract`. Real external providers remain disabled and hidden in the
//! shipping UI unless explicitly installed, allowlisted, pinned by SHA-256, and
//! able to satisfy confinement checks.

use crate::extract::{
    AttrList, convert_image_in_worker_with_exe, create_pipe_pair, create_restricted_token,
    create_worker_job, fingerprint_image_in_worker_with_exe, images_to_pdf_in_worker_with_exe,
    minimal_env_block, verify_pdf_in_worker_with_exe, wide_null,
};
use crate::file_actions::checked;
use ffinder_user_profile::providers::{ProviderApproval, ProviderRole, ProviderStore, sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GENERIC_READ, GENERIC_WRITE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, TerminateJobObject};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, TerminateProcess, WaitForSingleObject,
};

pub const MAX_STDERR_BYTES: usize = 64 * 1024;
pub const MAX_STDOUT_BYTES: usize = 64 * 1024;
pub const MAX_PROVIDER_OUTPUT_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_PROVIDER_BINARY_BYTES: u64 = 256 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Compiled-in trust policy independent of the editable `FFPRV\0\x01` store.
pub fn allowed_binary_names(role: ProviderRole) -> &'static [&'static str] {
    match role {
        ProviderRole::MediaConverter => &["ffmpeg.exe"],
        ProviderRole::ImageConverter => &["magick.exe"],
        ProviderRole::DiffViewer => &["winmergeu.exe"],
        ProviderRole::ArchiveManager => &["7zfm.exe", "7z.exe"],
    }
}

/// Supported built-in isolated conversion presets (zero external executables).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinPreset {
    PngToJpeg { quality: u8, matte: [u8; 3] },
    PngToWebp,
    JpegToPng,
    JpegToWebp,
    ImagesToPdf,
}

impl BuiltinPreset {
    pub fn target_ext(self) -> &'static str {
        match self {
            Self::PngToJpeg { .. } => "jpg",
            Self::PngToWebp | Self::JpegToWebp => "webp",
            Self::JpegToPng => "png",
            Self::ImagesToPdf => "pdf",
        }
    }

    pub fn supports_input(self, path: &str) -> bool {
        let ext = Path::new(path)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        match self {
            Self::PngToJpeg { .. } | Self::PngToWebp => ext == "png",
            Self::JpegToPng | Self::JpegToWebp => matches!(ext.as_str(), "jpg" | "jpeg"),
            Self::ImagesToPdf => matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
            ),
        }
    }

    pub fn split_selection(self, inputs: &[String]) -> (Vec<String>, Vec<String>) {
        let mut supported = Vec::new();
        let mut unsupported = Vec::new();
        for p in inputs {
            if self.supports_input(p) {
                supported.push(p.clone());
            } else {
                unsupported.push(p.clone());
            }
        }
        (supported, unsupported)
    }
}

fn check_magic_matches_ext(bytes: &[u8], target_ext: &str) -> bool {
    match target_ext {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "webp" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "pdf" => bytes.starts_with(b"%PDF-1.4"),
        _ => false,
    }
}

/// Validates an approved external provider executable against the compiled-in
/// trust allowlist, local NTFS non-reparse path checks, pinned `FileStamp`, and
/// exact SHA-256 digest. Fails closed on any mismatch or ambiguity.
///
/// `allow_fixture_test` is strictly for integration tests exercising the
/// unshipped `provider-fixture.exe`; all shipping callers must pass `false`.
pub fn verify_approved_binary(
    approval: &ProviderApproval,
    allow_fixture_test: bool,
) -> Result<File, String> {
    if !approval.enabled {
        return Err("External provider is disabled.".into());
    }
    if approval.version.trim().is_empty() {
        return Err("External provider version is unverified.".into());
    }
    let raw = approval.path.trim();
    if raw.is_empty()
        || approval.path != raw
        || raw.starts_with(r"\\")
        || !raw.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || raw.as_bytes().get(1..3) != Some(b":\\")
        || raw.contains(['"', '/', '\0'])
    {
        return Err("Provider executable path must be an unambiguous local drive path.".into());
    }
    let p = Path::new(raw);
    let leaf = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Provider executable name is invalid.")?
        .to_ascii_lowercase();
    let allowed = allowed_binary_names(approval.role);
    let fixture_ok = allow_fixture_test && leaf == "provider-fixture.exe";
    if !allowed.contains(&leaf.as_str()) && !fixture_ok {
        return Err("Provider executable is not in the compiled-in trust allowlist.".into());
    }
    let mut item = checked::item(p, GENERIC_READ, false)
        .map_err(|_| "Provider executable is missing or inaccessible.".to_owned())?;
    if item.stamp.directory {
        return Err("Provider path points to a directory.".into());
    }
    if item.stamp.size == 0 || item.stamp.size > MAX_PROVIDER_BINARY_BYTES {
        return Err("Provider executable size is outside safe bounds.".into());
    }
    if !checked::same_object(item.stamp, approval.stamp)
        || item.stamp.modified != approval.stamp.modified
    {
        return Err("Provider executable changed since approval; review again.".into());
    }
    let mut hasher = ffinder_user_profile::providers::Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = item
            .file
            .read(&mut buf)
            .map_err(|_| "Could not verify provider executable digest.".to_owned())?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_PROVIDER_BINARY_BYTES {
            return Err("Provider executable exceeded safe size limit.".into());
        }
        hasher.update(&buf[..n]);
    }
    if hasher.finalize() != approval.sha256 {
        return Err("Provider executable SHA-256 digest changed; review again.".into());
    }
    Ok(item.file)
}

/// Result of one isolated external provider process execution.
#[derive(Clone, Debug)]
pub struct ProviderRunOutput {
    pub exit_code: u32,
    pub stdout: Vec<u8>,
    pub stderr_len: usize,
    pub timed_out: bool,
    pub cancelled: bool,
}

fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(other);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Runs a verified external provider binary inside B3's Low-IL token + Job Object
/// with a minimal environment, `cwd = scratch_dir`, `NUL` stdin, capped stdout
/// and stderr pipes, and watchdog reaping. Rechecks `approval_revision` via
/// `get_revision` before launch, periodically during execution, and again after
/// exit (failing closed with `Err` on revision error or change). Callers that
/// publish external provider output must also revalidate the approved binary
/// SHA-256 and `approval_revision` immediately prior to publication.
#[allow(clippy::too_many_arguments)]
pub fn run_external_provider_sandboxed(
    approval: &ProviderApproval,
    expected_revision: u64,
    get_revision: &dyn Fn() -> Result<u64, String>,
    args: &[String],
    scratch_dir: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
    allow_fixture_test: bool,
) -> Result<ProviderRunOutput, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Provider run cancelled.".into());
    }
    if args.iter().any(|a| a.contains('\0')) {
        return Err("Provider arguments must not contain NUL bytes.".into());
    }
    if get_revision()? != expected_revision {
        return Err("Provider approval changed or was revoked before launch.".into());
    }
    let _pinned_bin = verify_approved_binary(approval, allow_fixture_test)?;
    if scratch_dir.as_os_str().is_empty() {
        return Err("Missing provider scratch directory.".into());
    }
    let (stdout_read, stdout_write) = create_pipe_pair()?;
    let (stderr_read, stderr_write) = create_pipe_pair()?;
    // SAFETY: parent pipe ends must never be inherited.
    unsafe {
        if SetHandleInformation(stdout_read.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
            || SetHandleInformation(stderr_read.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
        {
            return Err("Could not secure provider output pipes.".into());
        }
    }
    let nul_sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let nul_name = wide_null(r"\\.\NUL");
    // SAFETY: NUL device provides closed non-interactive stdin.
    let nul_raw = unsafe {
        CreateFileW(
            nul_name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &nul_sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if nul_raw == INVALID_HANDLE_VALUE || nul_raw.is_null() {
        return Err("Could not open NUL stdin handle.".into());
    }
    // SAFETY: owned once.
    let nul_in = unsafe { OwnedHandle::from_raw_handle(nul_raw) };
    let token = create_restricted_token()?;
    let job = Arc::new(create_worker_job()?);
    let handles = [
        nul_in.as_raw_handle(),
        stdout_write.as_raw_handle(),
        stderr_write.as_raw_handle(),
    ];
    let mut attrs = AttrList::new_handle_list(&handles)?;
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = nul_in.as_raw_handle();
    si.StartupInfo.hStdOutput = stdout_write.as_raw_handle();
    si.StartupInfo.hStdError = stderr_write.as_raw_handle();
    si.lpAttributeList = attrs.as_ptr();

    let exe_w = wide_null(&approval.path);
    let mut cmd_str = quote_win_arg(&approval.path);
    for a in args {
        cmd_str.push(' ');
        cmd_str.push_str(&quote_win_arg(a));
    }
    let mut cmd_w = wide_null(&cmd_str);
    let (env_w, _) = minimal_env_block();
    let cwd_w: Vec<u16> = scratch_dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: fail closed if CreateProcessAsUserW rejects restricted launch.
    let ok = unsafe {
        CreateProcessAsUserW(
            token.as_raw_handle(),
            exe_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            env_w.as_ptr().cast(),
            cwd_w.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err("Sandboxed external provider could not be started.".into());
    }
    // SAFETY: newly returned owned handles.
    let process = Arc::new(unsafe { OwnedHandle::from_raw_handle(pi.hProcess) });
    let thread = unsafe { OwnedHandle::from_raw_handle(pi.hThread) };
    // SAFETY: suspended child assigned to job before resuming.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        return Err("Could not assign provider to job object.".into());
    }
    drop(nul_in);
    drop(stdout_write);
    drop(stderr_write);
    drop(attrs);
    // SAFETY: child is confined in job object.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        return Err("Could not resume provider thread.".into());
    }
    drop(thread);

    let read_capped = |handle: OwnedHandle, cap: usize| -> (Vec<u8>, usize) {
        let mut f = File::from(handle);
        let mut kept = Vec::new();
        let mut total = 0usize;
        let mut buf = [0u8; 4096];
        loop {
            match f.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    total = total.saturating_add(n);
                    let space = cap.saturating_sub(kept.len());
                    if space > 0 {
                        kept.extend_from_slice(&buf[..n.min(space)]);
                    }
                }
            }
        }
        (kept, total)
    };
    let out_thread = std::thread::spawn(move || read_capped(stdout_read, MAX_STDOUT_BYTES));
    let err_thread = std::thread::spawn(move || read_capped(stderr_read, MAX_STDERR_BYTES));

    let started = Instant::now();
    let mut last_rev_check = started;
    let rev_poll_interval = Duration::from_millis(100);
    let mut timed_out = false;
    let mut cancelled = false;
    let mut rev_err: Option<String> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            // SAFETY: live job/process handles.
            unsafe {
                if TerminateJobObject(job.as_raw_handle(), 1) == 0 {
                    TerminateProcess(process.as_raw_handle(), 1);
                }
            }
            break;
        }
        if last_rev_check.elapsed() >= rev_poll_interval {
            last_rev_check = Instant::now();
            match get_revision() {
                Ok(rev) if rev == expected_revision => {}
                Ok(_) => {
                    rev_err = Some("Provider approval changed or was revoked during run.".into());
                }
                Err(_) => {
                    rev_err = Some("Could not recheck provider approval during run.".into());
                }
            }
            if rev_err.is_some() {
                // SAFETY: live job/process handles.
                unsafe {
                    if TerminateJobObject(job.as_raw_handle(), 1) == 0 {
                        TerminateProcess(process.as_raw_handle(), 1);
                    }
                }
                break;
            }
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            // SAFETY: live job/process handles.
            unsafe {
                if TerminateJobObject(job.as_raw_handle(), 1) == 0 {
                    TerminateProcess(process.as_raw_handle(), 1);
                }
            }
            break;
        }
        // SAFETY: bounded wait polls exit.
        if unsafe { WaitForSingleObject(process.as_raw_handle(), POLL_INTERVAL.as_millis() as u32) }
            == WAIT_OBJECT_0
        {
            break;
        }
    }
    // Drop job before final wait so KILL_ON_JOB_CLOSE immediately reaps descendants.
    drop(job);
    let mut exit_code = 1u32;
    // SAFETY: wait for child exit before querying exit code and joining pipe readers.
    unsafe {
        WaitForSingleObject(process.as_raw_handle(), 5_000);
        windows_sys::Win32::System::Threading::GetExitCodeProcess(
            process.as_raw_handle(),
            &mut exit_code,
        );
    }
    drop(process);
    let (stdout, _) = out_thread.join().unwrap_or_default();
    let (_, stderr_len) = err_thread.join().unwrap_or_default();
    if let Some(err) = rev_err {
        return Err(err);
    }
    if get_revision()? != expected_revision {
        return Err("Provider approval changed or was revoked before completion.".into());
    }
    Ok(ProviderRunOutput {
        exit_code,
        stdout,
        stderr_len,
        timed_out,
        cancelled,
    })
}

/// Verifies that a provider scratch directory contains ONLY `expected_name` as a
/// regular non-reparse, non-offline file (rejecting unexpected extra files or
/// links), opening the output once without following reparse points and reading
/// strictly within `max_bytes`.
pub fn verify_single_scratch_output(
    scratch_dir: &Path,
    expected_name: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    let mut found = None;
    let entries = std::fs::read_dir(scratch_dir)
        .map_err(|_| "Could not inspect provider scratch directory.".to_owned())?;
    for entry in entries {
        let entry =
            entry.map_err(|_| "Could not read provider scratch directory entry.".to_owned())?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|_| "Could not inspect provider scratch output.".to_owned())?;
        if meta.file_attributes() & 0x400 != 0 || !meta.is_file() {
            return Err("Provider created a link or non-regular output entry.".into());
        }
        let leaf = entry
            .file_name()
            .to_str()
            .ok_or("Provider created a non-UTF-8 output file.")?
            .to_owned();
        if !leaf.eq_ignore_ascii_case(expected_name) {
            return Err("Provider created unexpected extra output files.".into());
        }
        if meta.len() == 0 || meta.len() > max_bytes {
            return Err("Provider output size is outside allowed bounds.".into());
        }
        found = Some(path);
    }
    let out_path = found.ok_or("Provider did not produce the expected output file.")?;
    let path_w: Vec<u16> = out_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: NUL-terminated UTF-16 path; open once with no reparse following or recall.
    let raw = unsafe {
        CreateFileW(
            path_w.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Err("Could not open verified provider output safely.".into());
    }
    // SAFETY: single owned handle returned by CreateFileW.
    let mut file = unsafe { File::from_raw_handle(raw) };
    let st = checked::stamp(&file)
        .map_err(|_| "Provider output failed safety or attribute checks.".to_owned())?;
    if st.directory || st.size == 0 || st.size > max_bytes {
        return Err("Provider output size is outside allowed bounds.".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read verified provider output.".to_owned())?;
    if bytes.is_empty() || bytes.len() as u64 > max_bytes {
        return Err("Provider output size exceeded allowed bounds while reading.".into());
    }
    Ok(bytes)
}

/// Publishes verified bytes through pinned-parent exclusive staging, optional
/// `:Zone.Identifier:$DATA` propagation, and atomic no-replace rename.
pub fn publish_verified_new_file(
    destination: &Path,
    bytes: &[u8],
    zone: Option<&[u8]>,
) -> Result<(), String> {
    checked::user_path(destination, false)
        .map_err(|_| "Destination path is invalid or protected.")?;
    let parent = destination.parent().ok_or("Missing destination folder.")?;
    let pins =
        checked::pin_directory(parent).map_err(|_| "Destination folder could not be verified.")?;
    let parent_handle = pins
        .last()
        .ok_or("Could not pin destination parent folder.")?;
    if checked::occupant(destination)
        .map_err(|_| "Destination path could not be checked safely.")?
        .is_some()
    {
        return Err("Destination file already exists; FFinder never overwrites files.".into());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let hash = (nanos ^ (u128::from(std::process::id()) << 64)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let tmp_path = parent.join(format!(".ffinder-{hash:032x}.tmp"));
    let mut tmp = if zone.is_some() {
        checked::create_zoned_stage_file_relative(parent_handle, &tmp_path)?
    } else {
        checked::create_stage_file_relative(parent_handle, &tmp_path)?
    };
    // Attach origin restrictions before writing payload bytes.
    if let Some(z) = zone
        && let Err(err) = checked::write_zone_identifier(&tmp, z)
    {
        let _ = checked::delete_by_handle(&tmp);
        return Err(err);
    }
    let write_res = tmp
        .write_all(bytes)
        .and_then(|_| tmp.flush())
        .map_err(|_| "Could not write converted output (disk may be full).".to_owned());
    if let Err(err) = write_res {
        let _ = checked::delete_by_handle(&tmp);
        return Err(err);
    }
    if checked::publish(&tmp, destination, false).is_err() {
        let _ = checked::delete_by_handle(&tmp);
        return Err("Could not publish converted output without overwriting.".into());
    }
    Ok(())
}

/// Summary of a built-in conversion run.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConversionBatchResult {
    pub completed: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

/// Built-in isolated still-image conversion batch. One output at a time under
/// A4 no-replace staging, independent isolated post-conversion re-decode, and
/// `:Zone.Identifier:$DATA` propagation. Prior successes stay on cancel/fault.
pub fn convert_images_builtin_with_exe(
    worker_exe: &Path,
    preset: BuiltinPreset,
    inputs: &[String],
    destinations: &[String],
    cancel: &AtomicBool,
) -> Result<ConversionBatchResult, String> {
    if matches!(preset, BuiltinPreset::ImagesToPdf) {
        return Err("Use images_to_pdf_builtin for PDF batches.".into());
    }
    if inputs.is_empty() || inputs.len() != destinations.len() {
        return Err("Each input must map to exactly one destination path.".into());
    }
    let (_, unsupported) = preset.split_selection(inputs);
    if !unsupported.is_empty() {
        return Err(
            "Selection includes unsupported file types; remove them before converting.".into(),
        );
    }
    let (target_fmt, quality, matte) = match preset {
        BuiltinPreset::PngToJpeg { quality, matte } => (0u8, quality, matte),
        BuiltinPreset::JpegToPng => (1u8, 100, [255, 255, 255]),
        BuiltinPreset::PngToWebp | BuiltinPreset::JpegToWebp => (2u8, 90, [255, 255, 255]),
        BuiltinPreset::ImagesToPdf => unreachable!(),
    };
    let mut out = ConversionBatchResult::default();
    for (src, dest) in inputs.iter().zip(destinations) {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        let step: Result<(), String> = (|| {
            let src_p = Path::new(src);
            let mut item = checked::item(src_p, GENERIC_READ, false)
                .map_err(|_| "Source image could not be opened safely.".to_owned())?;
            if item.stamp.directory {
                return Err("Folders cannot be converted as images.".into());
            }
            if item.stamp.size > crate::extract::MAX_IMAGE_INPUT_BYTES as u64 {
                return Err("Source image exceeds the 32 MiB limit.".into());
            }
            let zone = checked::read_zone_identifier(&item.file)?;
            let mut data = Vec::new();
            (&mut item.file)
                .take(crate::extract::MAX_IMAGE_INPUT_BYTES as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|_| "Could not read source image.".to_owned())?;
            let after = checked::stamp(&item.file)
                .map_err(|_| "Could not verify source image stability.".to_owned())?;
            if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
                return Err("Source image changed while reading.".into());
            }
            let converted = convert_image_in_worker_with_exe(
                worker_exe, &data, target_fmt, quality, matte, cancel,
            )?;
            let ext = preset.target_ext();
            if !check_magic_matches_ext(&converted, ext) {
                return Err("Converted output magic bytes did not match target format.".into());
            }
            let verified = fingerprint_image_in_worker_with_exe(worker_exe, &converted, cancel)?;
            if verified.width == 0 || verified.height == 0 {
                return Err("Converted image failed independent dimension verification.".into());
            }
            publish_verified_new_file(Path::new(dest), &converted, zone.as_deref())
        })();
        match step {
            Ok(()) => out.completed.push(dest.clone()),
            Err(err) => {
                if cancel.load(Ordering::Relaxed) {
                    out.cancelled = true;
                    break;
                }
                out.failed.push((src.clone(), err));
            }
        }
    }
    Ok(out)
}

/// Built-in isolated ordered image-set -> single PDF 1.4 writer. Any single
/// failure or cancellation aborts publication completely (zero partial PDF).
pub fn images_to_pdf_builtin_with_exe(
    worker_exe: &Path,
    ordered_inputs: &[String],
    destination: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if ordered_inputs.is_empty() || ordered_inputs.len() > crate::extract::MAX_PDF_INPUT_IMAGES {
        return Err("Select 1 to 64 images to combine into a PDF.".into());
    }
    let (_, unsupported) = BuiltinPreset::ImagesToPdf.split_selection(ordered_inputs);
    if !unsupported.is_empty() {
        return Err(
            "Selection includes unsupported files; remove them before creating a PDF.".into(),
        );
    }
    let mut raw_images = Vec::with_capacity(ordered_inputs.len());
    let mut total_bytes = 0usize;
    let mut zone_mark: Option<(Option<u32>, Vec<u8>)> = None;
    for src in ordered_inputs {
        if cancel.load(Ordering::Relaxed) {
            return Err("PDF creation cancelled; nothing was published.".into());
        }
        let mut item = checked::item(Path::new(src), GENERIC_READ, false)
            .map_err(|_| "An input image could not be opened safely.".to_owned())?;
        if item.stamp.directory {
            return Err("Folders cannot be added as PDF pages.".into());
        }
        if item.stamp.size > crate::extract::MAX_IMAGE_INPUT_BYTES as u64 {
            return Err("An input image exceeds the 32 MiB limit.".into());
        }
        let remaining = crate::extract::MAX_PDF_BATCH_BYTES.saturating_sub(total_bytes);
        if item.stamp.size > remaining as u64 {
            return Err("Combined image batch exceeds the 24 MiB PDF limit.".into());
        }
        if let Some(z) = checked::read_zone_identifier(&item.file)? {
            let z_id = parse_zone_id(&z);
            let replace = match &zone_mark {
                None => true,
                Some((prev_id, _)) => match (z_id, *prev_id) {
                    (Some(cur), Some(prev)) => cur > prev,
                    (Some(_), None) => true,
                    (None, Some(_)) | (None, None) => false,
                },
            };
            if replace {
                zone_mark = Some((z_id, z));
            }
        }
        let mut bytes = Vec::new();
        (&mut item.file)
            .take(remaining as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read an input image.".to_owned())?;
        if bytes.len() > remaining {
            return Err("Combined image batch exceeds the 24 MiB PDF limit.".into());
        }
        total_bytes += bytes.len();
        let after = checked::stamp(&item.file)
            .map_err(|_| "Could not verify input image stability.".to_owned())?;
        if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
            return Err("An input image changed during PDF preparation.".into());
        }
        raw_images.push(bytes);
    }
    let pdf = images_to_pdf_in_worker_with_exe(worker_exe, &raw_images, cancel)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("PDF creation cancelled; nothing was published.".into());
    }
    verify_pdf_in_worker_with_exe(worker_exe, &pdf, ordered_inputs.len(), cancel)?;
    let zone_bytes = zone_mark.as_ref().map(|(_, b)| b.as_slice());
    publish_verified_new_file(Path::new(destination), &pdf, zone_bytes)
}

fn parse_zone_id(bytes: &[u8]) -> Option<u32> {
    let text = String::from_utf8_lossy(bytes);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("ZoneId=")
            .or_else(|| trimmed.strip_prefix("zoneid="))
            && let Ok(val) = rest.trim().parse::<u32>()
        {
            return Some(val);
        }
    }
    None
}

/// Interactive handoff to an explicitly approved external viewer or archive
/// manager using a literal argument vector (zero shell evaluation). Runs
/// outside the conversion sandbox after revalidating binary + target paths.
pub fn handoff_open_external(
    approval: &ProviderApproval,
    targets: &[String],
    extra_args: &[String],
    allow_fixture_test: bool,
) -> Result<std::process::Child, String> {
    let _pinned = verify_approved_binary(approval, allow_fixture_test)?;
    for t in targets {
        checked::item(Path::new(t), 0, false)
            .map_err(|_| "A target file for external handoff is missing or unsafe.".to_owned())?;
    }
    let mut cmd = std::process::Command::new(&approval.path);
    for a in extra_args {
        cmd.arg(a);
    }
    for t in targets {
        cmd.arg(t);
    }
    cmd.spawn()
        .map_err(|_| "Could not launch the approved external application.".to_owned())
}

/// Helper for tests that build a `ProviderApproval` matching an on-disk binary.
pub fn pin_approval_for_binary(
    role: ProviderRole,
    path: &Path,
    version: &str,
) -> Result<ProviderApproval, String> {
    let mut item = checked::item(path, GENERIC_READ, false)
        .map_err(|_| "Could not inspect provider executable.".to_owned())?;
    let mut bytes = Vec::new();
    item.file
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read provider executable.".to_owned())?;
    Ok(ProviderApproval {
        role,
        path: path.to_string_lossy().into_owned(),
        sha256: sha256(&bytes),
        stamp: item.stamp,
        version: version.to_owned(),
        enabled: true,
    })
}

/// Evaluates whether an installed `C:\ffmpeg\bin\ffmpeg.exe` passes the sandbox
/// probe using fixed protocol-restricted argv. Returns `(ok, note)`.
/// Real FFmpeg presets remain disabled in the shipping UI per ADR 0017 because
/// Low-IL does not enforce AppContainer/WFP network or arbitrary-read isolation.
pub fn probe_installed_ffmpeg() -> Option<(bool, String)> {
    let path = Path::new(r"C:\ffmpeg\bin\ffmpeg.exe");
    if !path.is_file() {
        return None;
    }
    let approval = match pin_approval_for_binary(ProviderRole::MediaConverter, path, "installed") {
        Ok(a) => a,
        Err(e) => return Some((false, e)),
    };
    let dir = std::env::temp_dir().join(format!("ffinder-ffprobe-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let args = vec![
        "-nostdin".into(),
        "-hide_banner".into(),
        "-protocol_whitelist".into(),
        "file,pipe".into(),
        "-version".into(),
    ];
    let res = run_external_provider_sandboxed(
        &approval,
        1,
        &|| Ok(1),
        &args,
        &dir,
        Duration::from_secs(5),
        &AtomicBool::new(false),
        false,
    );
    let _ = std::fs::remove_dir_all(&dir);
    match res {
        Ok(out) if out.exit_code == 0 && !out.timed_out && !out.cancelled => {
            Some((true, "ffmpeg.exe ran under Low-IL JobObject, but real presets stay disabled/hidden because Low-IL lacks AppContainer/WFP network and arbitrary-read blocking.".into()))
        }
        Ok(_) => Some((false, "ffmpeg.exe failed sandbox probe; keeping disabled.".into())),
        Err(e) => Some((false, e)),
    }
}

/// Helper to load/save provider store in `TrustedStore`.
pub fn load_provider_store() -> Result<ProviderStore, String> {
    crate::file_actions::collections::access_providers(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_changed_binary_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let fake_exe = dir.path().join("provider-fixture.exe");
        std::fs::write(&fake_exe, b"MZ-original").unwrap();

        let approval =
            pin_approval_for_binary(ProviderRole::MediaConverter, &fake_exe, "1.0.0").unwrap();
        // Not on compiled-in allowlist when allow_fixture_test == false.
        assert!(verify_approved_binary(&approval, false).is_err());
        // Passes when fixture test mode is enabled.
        assert!(verify_approved_binary(&approval, true).is_ok());

        // Disabled fails closed.
        let mut disabled = approval.clone();
        disabled.enabled = false;
        assert!(verify_approved_binary(&disabled, true).is_err());

        // Empty version fails closed.
        let mut no_ver = approval.clone();
        no_ver.version.clear();
        assert!(verify_approved_binary(&no_ver, true).is_err());

        // Leading/trailing whitespace path divergence fails closed.
        let mut padded = approval.clone();
        padded.path = format!(" {} ", padded.path);
        assert!(verify_approved_binary(&padded, true).is_err());

        // Highest parsed ZoneId wins across mixed inputs.
        assert_eq!(parse_zone_id(b"[ZoneTransfer]\r\nZoneId=1\r\n"), Some(1));
        assert_eq!(parse_zone_id(b"[ZoneTransfer]\r\nZoneId=3\r\n"), Some(3));
        assert_eq!(parse_zone_id(b"malformed"), None);

        // Interior NUL argument is rejected before process creation.
        assert!(
            run_external_provider_sandboxed(
                &approval,
                1,
                &|| Ok(1),
                &["bad\0arg".into()],
                dir.path(),
                Duration::from_secs(1),
                &AtomicBool::new(false),
                true,
            )
            .is_err()
        );

        // Ambiguous bare name, UNC path, and script path fail closed.
        for bad in [
            "ffmpeg.exe",
            r"\\server\share\ffmpeg.exe",
            r"C:\bin\run.bat",
        ] {
            let mut a = approval.clone();
            a.path = bad.into();
            assert!(verify_approved_binary(&a, true).is_err(), "{bad}");
        }

        // Modified binary triggers SHA-256 mismatch.
        std::fs::write(&fake_exe, b"MZ-tampered").unwrap();
        assert!(verify_approved_binary(&approval, true).is_err());

        // Missing binary fails closed.
        std::fs::remove_file(&fake_exe).unwrap();
        assert!(verify_approved_binary(&approval, true).is_err());

        // Junction path rejected cleanly.
        let real = dir.path().join("real");
        let junc = dir.path().join("junc");
        std::fs::create_dir(&real).unwrap();
        let real_exe = real.join("ffmpeg.exe");
        std::fs::write(&real_exe, b"MZ-ok").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junc, &real])
            .output()
            .unwrap();
        assert!(made.status.success());
        let mut j_app =
            pin_approval_for_binary(ProviderRole::MediaConverter, &real_exe, "7.1").unwrap();
        j_app.path = junc.join("ffmpeg.exe").to_string_lossy().into_owned();
        assert!(verify_approved_binary(&j_app, false).is_err());
    }
}
