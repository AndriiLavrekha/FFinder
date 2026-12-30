//! Copy on the destination volume through an exclusive file handle.
use super::{checked, collections::guid, last_error};
use ffinder_gui::FileStamp;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Foundation::ERROR_HANDLE_EOF;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_ENCRYPTED, FILE_DISPOSITION_INFO, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_STREAM_INFO, FileDispositionInfo, FileStreamInfo, GetFileInformationByHandleEx,
    SetFileInformationByHandle,
};

pub(super) fn check_directory_streams(file: &File) -> Result<(), String> {
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED != 0 {
        return Err("The directory uses unsupported storage protection.".into());
    }
    let mut buffer = [0u64; 64];
    // SAFETY: the aligned writable buffer holds the stated number of bytes.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
        )
    };
    if ok == 0 && std::io::Error::last_os_error().raw_os_error() == Some(ERROR_HANDLE_EOF as i32) {
        return Ok(());
    }
    Err("A directory contains extra streams or its streams cannot be verified.".into())
}

pub(super) fn check_streams(file: &File) -> Result<(), String> {
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED != 0 {
        return Err("Copying an encrypted file could lose its protection.".into());
    }
    // A verified, ordinary NTFS file must have exactly the unnamed data stream.
    // On overflow or extra streams refuse the copy instead of losing data.
    let mut buffer = [0u64; 64];
    let capacity = size_of_val(&buffer);
    // SAFETY: this aligned buffer lives through the call and has capacity bytes.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            capacity as u32,
        )
    };
    let offset = std::mem::offset_of!(FILE_STREAM_INFO, StreamName);
    // SAFETY: buffer is initialized and the fixed header fits in the buffer.
    let info = unsafe { &*buffer.as_ptr().cast::<FILE_STREAM_INFO>() };
    const DEFAULT: &[u16] = &[58, 58, 36, 68, 65, 84, 65];
    if ok == 0 || info.NextEntryOffset != 0 || info.StreamNameLength as usize != DEFAULT.len() * 2 {
        return Err("Copy requires the default data stream only. Additional or unknown streams would be lost.".into());
    }
    // SAFETY: the initialized buffer includes the bounded name at this aligned offset.
    let name = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>().add(offset).cast::<u16>(),
            DEFAULT.len(),
        )
    };
    if name != DEFAULT {
        return Err("The file contains an unsupported stream.".into());
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Countdown (0 = disabled, N = fail on Nth chunk write with ERROR_DISK_FULL).
    pub(super) static SIMULATE_DISK_FULL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn copy_file(
    file: &mut File,
    stamp: FileStamp,
    destination: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    fn running(cancel: &AtomicBool) -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            Err("Copy stopped.".into())
        } else {
            Ok(())
        }
    }
    fn io(result: std::io::Error) -> String {
        result.to_string()
    }

    running(cancel)?;
    if checked::stamp(file)? != stamp || stamp.directory {
        return Err("The source changed. Review it again.".into());
    }
    check_streams(file)?;
    let parent = destination.parent().ok_or("Missing destination folder.")?;
    let path = parent.join(format!(".ffinder-{:032x}.tmp", guid()?));
    checked::path_text(&path)?;
    // The creation is exclusive. Until the handle closes other callers
    // cannot open this file for reading, writing or deletion.
    // std refuses create_new without write(true), even though access_mode sets the rights.
    let mut stage = OpenOptions::new()
        .write(true)
        .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
        .share_mode(0)
        .create_new(true)
        .open(&path)
        .map_err(io)?;
    let result = (|| {
        file.rewind().map_err(io)?;
        let mut original = vec![0u8; 256 * 1024];
        let mut copy = vec![0u8; original.len()];
        let mut left = stamp.size;
        while left != 0 {
            running(cancel)?;
            #[cfg(test)]
            {
                let countdown = SIMULATE_DISK_FULL.get();
                if countdown > 0 {
                    SIMULATE_DISK_FULL.set(countdown - 1);
                    if countdown == 1 {
                        return Err(std::io::Error::from_raw_os_error(112).to_string());
                    }
                }
            }
            let n = left.min(original.len() as u64) as usize;
            file.read_exact(&mut original[..n]).map_err(io)?;
            stage.write_all(&original[..n]).map_err(io)?;
            left -= n as u64;
        }
        stage.sync_all().map_err(io)?;
        #[cfg(test)]
        super::recovery::interrupt()?;
        file.rewind().map_err(io)?;
        stage.rewind().map_err(io)?;
        let mut left = stamp.size;
        while left != 0 {
            running(cancel)?;
            let n = left.min(original.len() as u64) as usize;
            file.read_exact(&mut original[..n]).map_err(io)?;
            stage.read_exact(&mut copy[..n]).map_err(io)?;
            if original[..n] != copy[..n] {
                return Err("The staged copy failed verification.".into());
            }
            left -= n as u64;
        }
        if file.read(&mut original[..1]).map_err(io)? != 0
            || checked::stamp(file)? != stamp
            || stage.metadata().map_err(io)?.len() != stamp.size
        {
            return Err("The source changed before publication.".into());
        }
        check_streams(file)?;
        running(cancel)?;
        checked::publish(&stage, destination, false)
    })();
    if let Err(error) = result {
        let dispose = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: stage is the original exclusive staging handle, with DELETE access.
        let removed = unsafe {
            SetFileInformationByHandle(
                stage.as_raw_handle(),
                FileDispositionInfo,
                (&raw const dispose).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if removed == 0 {
            return Err(format!(
                "{error} {} at {}.",
                last_error("Could not remove the temporary copy"),
                path.display()
            ));
        }
        return Err(error);
    }
    Ok(())
}

/// Writes bounded report bytes through an exclusive staging file and publishes
/// without replacement (A4). Never overwrites an occupied destination.
pub(super) fn write_new_file(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    const MAX_REPORT_BYTES: usize = 16 * 1024 * 1024;
    if bytes.len() > MAX_REPORT_BYTES {
        return Err("Report exceeds the 16 MiB size limit.".into());
    }
    checked::user_path(destination, false)?;
    let parent = destination.parent().ok_or("Missing destination folder.")?;
    let _pinned = checked::pin_directory(parent)?;
    if checked::occupant(destination)?.is_some() {
        return Err("Destination already exists. Choose a new file name.".into());
    }
    let stage_path = parent.join(format!(".ffinder-{:032x}.tmp", guid()?));
    checked::path_text(&stage_path)?;
    let mut stage = OpenOptions::new()
        .write(true)
        .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
        .share_mode(0)
        .create_new(true)
        .open(&stage_path)
        .map_err(|_| "Could not create a temporary report file.".to_owned())?;
    let result = (|| {
        stage
            .write_all(bytes)
            .map_err(|_| "Could not write the report file.".to_owned())?;
        stage
            .sync_all()
            .map_err(|_| "Could not flush the report file.".to_owned())?;
        checked::publish(&stage, destination, false).map_err(|_| {
            "Could not publish the report file without replacing an existing file.".to_owned()
        })
    })();
    if let Err(error) = result {
        let dispose = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: stage is the original exclusive staging handle, with DELETE access.
        let removed = unsafe {
            SetFileInformationByHandle(
                stage.as_raw_handle(),
                FileDispositionInfo,
                (&raw const dispose).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if removed == 0 {
            return Err(format!(
                "{error} A temporary report file could not be removed."
            ));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn write_new_file_refuses_occupied_destination() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("report.json");
        write_new_file(&dest, br#"{"ok":true}"#).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), br#"{"ok":true}"#);
        assert!(write_new_file(&dest, b"overwrite").is_err());
        assert_eq!(fs::read(&dest).unwrap(), br#"{"ok":true}"#);
        assert!(
            fs::read_dir(root.path()).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
    }

    #[test]
    fn streams_are_rejected_and_late_conflicts_preserve_both_files() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.txt");
        let target = root.path().join("target.txt");
        fs::write(&source, b"contents").unwrap();
        fs::write(&target, b"keep").unwrap();
        let mut file = File::open(&source).unwrap();
        let stamp = checked::stamp(&file).unwrap();
        let refused = copy_file(&mut file, stamp, &target, &AtomicBool::new(false)).unwrap_err();
        assert!(refused.starts_with("Could not publish"), "{refused}");
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert_eq!(fs::read(&source).unwrap(), b"contents");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
        drop(file);
        fs::write(
            format!("{}:Zone.Identifier", source.display()),
            b"[ZoneTransfer]\r\nZoneId=3",
        )
        .unwrap();
        assert!(check_streams(&File::open(&source).unwrap()).is_err());
    }

    #[test]
    fn failure_after_staging_leaves_no_file() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.txt");
        fs::write(&source, b"contents").unwrap();
        let mut file = File::open(&source).unwrap();
        let stamp = checked::stamp(&file).unwrap();
        crate::file_actions::recovery::FAIL_AT.set(1);
        let failed = copy_file(
            &mut file,
            stamp,
            &root.path().join("target.txt"),
            &AtomicBool::new(false),
        );
        assert_eq!(failed.unwrap_err(), "Simulated interruption");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn copying_a_directory_requires_no_alternate_streams() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("folder");
        fs::create_dir(&path).unwrap();
        let item = checked::item(&path, FILE_GENERIC_READ, false).unwrap();
        assert!(check_directory_streams(&item.file).is_ok());
        drop(item);
        fs::write(format!("{}:test", path.display()), b"metadata").unwrap();
        let item = checked::item(&path, FILE_GENERIC_READ, false).unwrap();
        assert!(check_directory_streams(&item.file).is_err());
    }

    #[test]
    fn full_disk_during_copy_cleans_staging_and_leaves_no_final_file() {
        struct ResetDiskFull;
        impl Drop for ResetDiskFull {
            fn drop(&mut self) {
                SIMULATE_DISK_FULL.set(0);
            }
        }
        let _reset = ResetDiskFull;
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.txt");
        let target = root.path().join("target.txt");
        // Fail on the 2nd chunk write so a non-empty staged file (256 KiB) must be cleaned up.
        fs::write(&source, vec![7u8; 512 * 1024]).unwrap();
        let mut file = File::open(&source).unwrap();
        let stamp = checked::stamp(&file).unwrap();
        SIMULATE_DISK_FULL.set(2);
        let err = copy_file(&mut file, stamp, &target, &AtomicBool::new(false)).unwrap_err();
        assert!(
            err.to_lowercase().contains("space") || err.contains("112"),
            "{err}"
        );
        assert!(!target.exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
