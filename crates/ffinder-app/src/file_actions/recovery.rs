//! One protected pending batch and one independent undo slot. A transition
//! records its intention and observed outcome separately. Recovery always
//! reconstructs actual positions from handles, never from the cursor alone.
use super::{TrustedStore, checked};
use ffinder_gui::{ChangeKind, ChangeStatus, FileStamp};
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

const MAX: usize = 16 * 1024 * 1024;
const INVALID: &str = "Invalid or unsupported recovery record. Export it for inspection.";
const PENDING: &str = "pending.bin";
const UNDO: &str = "undo.bin";
pub(super) const LOCK: &str = "mutation.lock";
const VERSION: &[u8] = b"FFINDER-CHANGES\x01";

pub(super) use super::collections::guid as id;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub source: String,
    pub destination: String,
    pub stamp: FileStamp,
    pub from_parent: FileStamp,
    /// Absent only for a child of a folder to be created during copy.
    pub to_parent: Option<FileStamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Step {
    Prepared,
    StageIntent,
    StageDone,
    FinalIntent,
    FinalDone,
    Transfer,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub id: u128,
    pub kind: ChangeKind,
    pub inverse_of: u128,
    pub step: Step,
    pub index: usize,
    pub restoring: bool,
    pub entries: Vec<Entry>,
}

impl Record {
    pub fn new(id: u128, kind: ChangeKind) -> Self {
        Self {
            id,
            kind,
            inverse_of: 0,
            step: Step::Prepared,
            index: 0,
            restoring: false,
            entries: Vec::new(),
        }
    }

    pub fn stage(&self, i: usize) -> PathBuf {
        Path::new(&self.entries[i].source).with_file_name(format!(".ffinder-{:032x}-{i}", self.id))
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut bytes = VERSION.to_vec();
        bytes.extend(self.id.to_le_bytes());
        bytes.push(match self.kind {
            ChangeKind::Rename => 1,
            ChangeKind::Move => 2,
            ChangeKind::Undo => 3,
            ChangeKind::Copy => 4,
            _ => return Err(INVALID.into()),
        });
        bytes.extend(self.inverse_of.to_le_bytes());
        bytes.push(self.step as u8);
        bytes.extend((self.index as u32).to_le_bytes());
        bytes.push(self.restoring.into());
        bytes.extend((self.entries.len() as u32).to_le_bytes());
        for entry in &self.entries {
            for path in [&entry.source, &entry.destination] {
                checked::user_path(Path::new(path), false)?;
                bytes.extend((path.len() as u16).to_le_bytes());
                bytes.extend(path.as_bytes());
            }
            bytes.push(entry.to_parent.is_some().into());
            for s in [Some(entry.stamp), Some(entry.from_parent), entry.to_parent]
                .into_iter()
                .flatten()
            {
                bytes.extend(s.volume.to_le_bytes());
                bytes.extend(s.id);
                bytes.extend(s.created.to_le_bytes());
                bytes.extend(s.modified.to_le_bytes());
                bytes.extend(s.size.to_le_bytes());
                bytes.push(s.directory.into());
            }
            // Allow space for DPAPI overhead, even before the initial intent.
            if bytes.len() > MAX - 65536 {
                return Err("The review exceeds the storage limit. Choose fewer items.".into());
            }
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes.strip_prefix(VERSION).ok_or(INVALID)?);
        let id = u128::from_le_bytes(r.take()?);
        let kind = match r.byte()? {
            1 => ChangeKind::Rename,
            2 => ChangeKind::Move,
            3 => ChangeKind::Undo,
            4 => ChangeKind::Copy,
            _ => return Err(INVALID.into()),
        };
        let inverse_of = u128::from_le_bytes(r.take()?);
        let step = match r.byte()? {
            0 => Step::Prepared,
            1 => Step::StageIntent,
            2 => Step::StageDone,
            3 => Step::FinalIntent,
            4 => Step::FinalDone,
            5 => Step::Transfer,
            _ => return Err(INVALID.into()),
        };
        let index = u32::from_le_bytes(r.take()?) as usize;
        let restoring = r.flag()?;
        let count = u32::from_le_bytes(r.take()?) as usize;
        if id == 0
            || index >= count
            || count
                > if kind == ChangeKind::Copy {
                    10000
                } else {
                    1000
                }
            || (kind == ChangeKind::Undo) != (inverse_of != 0)
        {
            return Err(INVALID.into());
        }
        let mut entries = Vec::new();
        for _ in 0..count {
            let source = r.path()?;
            let destination = r.path()?;
            let root = r.flag()?;
            let stamp = r.stamp()?;
            let from_parent = r.stamp()?;
            let to_parent = if root { Some(r.stamp()?) } else { None };
            if !from_parent.directory
                || to_parent.is_some_and(|p| !p.directory)
                || (kind != ChangeKind::Copy && (!root || stamp.directory))
            {
                return Err(INVALID.into());
            }
            entries.push(Entry {
                source,
                destination,
                stamp,
                from_parent,
                to_parent,
            });
        }
        if !r.0.is_empty() {
            return Err(INVALID.into());
        }
        Ok(Self {
            id,
            kind,
            inverse_of,
            step,
            index,
            restoring,
            entries,
        })
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (chunk, rest) = self.0.split_at_checked(N).ok_or(INVALID)?;
        self.0 = rest;
        chunk.try_into().map_err(|_| INVALID.into())
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }
    fn flag(&mut self) -> Result<bool, String> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(INVALID.into()),
        }
    }
    fn path(&mut self) -> Result<String, String> {
        let n = u16::from_le_bytes(self.take()?) as usize;
        if n > 3 * 259 {
            return Err(INVALID.into());
        }
        let (part, rest) = self.0.split_at_checked(n).ok_or(INVALID)?;
        self.0 = rest;
        let s = std::str::from_utf8(part).map_err(|_| INVALID)?;
        checked::user_path(Path::new(s), false)?;
        Ok(s.to_owned())
    }
    fn stamp(&mut self) -> Result<FileStamp, String> {
        let volume = u64::from_le_bytes(self.take()?);
        let id = self.take()?;
        let created = u64::from_le_bytes(self.take()?);
        let modified = u64::from_le_bytes(self.take()?);
        let size = u64::from_le_bytes(self.take()?);
        let directory = self.flag()?;
        if volume == 0 || id == [0; 16] || created == 0 {
            return Err(INVALID.into());
        }
        Ok(FileStamp {
            volume,
            id,
            created,
            modified,
            size,
            directory,
        })
    }
}

pub(super) fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    if bytes.is_empty() || bytes.len() > MAX {
        return Err(INVALID.into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads the borrowed input and allocates its own output.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(INVALID.into());
    }
    let _free = super::Defer(|| {
        // SAFETY: DPAPI allocated this block and we release it once.
        unsafe { LocalFree(out.pbData.cast()) };
    });
    if out.cbData as usize > MAX {
        return Err(INVALID.into());
    }
    // SAFETY: successful DPAPI output remains live until _free is dropped.
    Ok(unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec())
}

fn slot(bytes: &[u8], name: &str) -> Result<Option<Record>, String> {
    let clear = protect(bytes, false)?;
    let payload = clear.strip_prefix(name.as_bytes()).ok_or(INVALID)?;
    if payload == VERSION {
        return Ok(None);
    }
    let rec = Record::decode(payload)?;
    if rec.kind == ChangeKind::Copy
        || (name == UNDO
            && (rec.kind != ChangeKind::Rename || rec.step != Step::Transfer || rec.restoring))
    {
        return Err(INVALID.into());
    }
    Ok(Some(rec))
}

fn read(store: &TrustedStore, name: &str) -> Result<Option<Record>, String> {
    store
        .read(name)?
        .map(|bytes| slot(&bytes, name))
        .transpose()
        .map(Option::flatten)
}

pub(super) fn pending(store: &TrustedStore) -> Result<Record, String> {
    read(store, PENDING)?.ok_or("There is no interrupted change.".into())
}
pub(super) fn undo(store: &TrustedStore) -> Result<Record, String> {
    read(store, UNDO)?.ok_or("There is no rename to undo.".into())
}

fn write(store: &TrustedStore, name: &str, rec: Option<&Record>) -> Result<(), String> {
    let mut payload = name.as_bytes().to_vec();
    match rec {
        Some(r) => payload.extend(r.encode()?),
        None => payload.extend(VERSION),
    }
    store.write(name, &protect(&payload, true)?)
}

pub(super) fn checkpoint(
    store: &TrustedStore,
    rec: &mut Record,
    step: Step,
    index: usize,
) -> Result<(), String> {
    rec.step = step;
    rec.index = index;
    write(store, PENDING, Some(rec))
}

pub(super) fn complete(store: &TrustedStore, rec: &mut Record) -> Result<(), String> {
    // After this marker a restarted process may finish bookkeeping only.
    // Reversing an already consumed undo or restoring an overwritten undo
    // slot would require a third record.
    checkpoint(store, rec, Step::Transfer, 0)?;
    if !rec.restoring {
        match rec.kind {
            ChangeKind::Rename => write(store, UNDO, Some(rec))?,
            ChangeKind::Undo => match read(store, UNDO)? {
                Some(old) if old.id == rec.inverse_of => write(store, UNDO, None)?,
                None => {}
                _ => return Err("Undo changed. Review recovery.".into()),
            },
            _ => {}
        }
    }
    #[cfg(test)]
    interrupt()?;
    write(store, PENDING, None)
}

fn token(name: &str, bytes: &[u8]) -> u128 {
    // Optimistic concurrency token only. DPAPI and the private store are
    // responsible for protecting records, including invalid exported bytes.
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    bytes.hash(&mut h);
    (u128::from(h.finish()) << 64) | bytes.len() as u128
}

fn unresolved(store: &TrustedStore) -> Result<Option<(&'static str, Vec<u8>)>, String> {
    for name in [PENDING, UNDO] {
        if let Some(bytes) = store.read(name)? {
            match slot(&bytes, name) {
                Ok(None) => {}
                Ok(Some(_)) if name == UNDO => {}
                _ => return Ok(Some((name, bytes))),
            }
        }
    }
    Ok(None)
}
pub(super) fn status(store: &TrustedStore) -> Result<ChangeStatus, String> {
    let _guard = store.lock(LOCK)?;
    let pending_id = unresolved(store)?.map(|(name, data)| token(name, &data));
    Ok(ChangeStatus {
        pending_id,
        pending: pending_id.is_some(),
        undo: pending_id.is_none() && read(store, UNDO)?.is_some(),
    })
}
pub(super) fn ensure_clear(store: &TrustedStore) -> Result<(), String> {
    if unresolved(store)?.is_some() {
        return Err("Resolve interrupted file changes first.".into());
    }
    Ok(())
}
pub(super) fn lock_clear(store: &TrustedStore) -> Result<File, String> {
    let lock = store.lock(LOCK)?;
    ensure_clear(store)?;
    Ok(lock)
}
pub(super) fn acknowledge(store: &TrustedStore, expected: u128) -> Result<String, String> {
    let _guard = store.lock(LOCK)?;
    let (name, data) = unresolved(store)?.ok_or("No pending record.")?;
    if expected != token(name, &data) {
        return Err("Recovery changed. Review it again.".into());
    }
    let export = format!("export-{:032x}.bin", id()?);
    if store.read(&export)?.is_some() {
        return Err("Export already exists.".into());
    }
    store.write(&export, &data)?;
    write(store, name, None)?;
    Ok(store.directory().join(export).display().to_string())
}

#[cfg(test)]
thread_local! {pub(super) static FAIL_AT:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

#[cfg(test)]
pub(super) fn interrupt() -> Result<(), String> {
    if FAIL_AT.get() > 0 {
        FAIL_AT.set(FAIL_AT.get() - 1);
        if FAIL_AT.get() == 0 {
            return Err("Simulated interruption".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{
        TrustedStore,
        changes::{
            apply, preview,
            tests::{RUN, birth, born, pair},
        },
    };
    use ffinder_gui::ChangeKind;
    use std::fs;

    #[test]
    fn interrupt_after_each_transition() {
        for n in 1..=13 {
            for choice in [ChangeKind::Finish, ChangeKind::Restore] {
                let root = tempfile::tempdir().unwrap();
                let dir = root.path();
                let store = TrustedStore::at(&dir.join("private")).unwrap();
                fs::write(dir.join("A"), b"first").unwrap();
                fs::write(dir.join("B"), b"second").unwrap();
                born(&dir.join("A"), 1);
                born(&dir.join("B"), 2);
                let (a, b) = (birth(&dir.join("A")), birth(&dir.join("B")));
                let plan = preview(
                    &store,
                    ChangeKind::Rename,
                    &[pair(dir, "A", "B"), pair(dir, "B", "A")],
                    RUN,
                )
                .unwrap();
                super::FAIL_AT.set(n);
                assert!(apply(&store, &plan, RUN).unwrap().pending);
                drop(store);
                let store = TrustedStore::at(&dir.join("private")).unwrap();
                // Restore is refused once every file change finished.
                let choice = preview(&store, choice, &[], RUN)
                    .map(|p| (p, choice))
                    .unwrap_or_else(|_| {
                        (
                            preview(&store, ChangeKind::Finish, &[], RUN).unwrap(),
                            ChangeKind::Finish,
                        )
                    });
                assert!(!apply(&store, &choice.0, RUN).unwrap().pending, "{n}");
                let content = |name: &str| fs::read(dir.join(name)).unwrap();
                if choice.1 == ChangeKind::Finish {
                    assert_eq!(
                        (content("A"), content("B")),
                        (b"second".to_vec(), b"first".to_vec()),
                        "{n}"
                    );
                    assert_eq!(
                        (birth(&dir.join("A")), birth(&dir.join("B"))),
                        (b, a),
                        "{n}"
                    );
                    let undo = preview(&store, ChangeKind::Undo, &[], RUN).unwrap();
                    assert!(!apply(&store, &undo, RUN).unwrap().pending, "{n}");
                }
                assert_eq!(
                    (content("A"), content("B")),
                    (b"first".to_vec(), b"second".to_vec()),
                    "{n}"
                );
                assert_eq!(
                    (birth(&dir.join("A")), birth(&dir.join("B"))),
                    (a, b),
                    "{n}"
                );
            }
        }
    }

    #[test]
    fn corrupt_state_cannot_authorize_changes_or_silently_disappear() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::write(dir.join("A"), b"preserve").unwrap();
        store.write(super::PENDING, b"forged").unwrap();
        let stale = super::status(&store).unwrap().pending_id.unwrap();
        assert!(super::lock_clear(&store).is_err());
        assert!(preview(&store, ChangeKind::Finish, &[], RUN).is_err());
        store.write(super::PENDING, b"another record").unwrap();
        assert!(super::acknowledge(&store, stale).is_err());
        let token = super::status(&store).unwrap().pending_id.unwrap();
        let exported = super::acknowledge(&store, token).unwrap();
        assert_eq!(fs::read(exported).unwrap(), b"another record");
        assert!(!super::status(&store).unwrap().pending);
        assert_eq!(fs::read(dir.join("A")).unwrap(), b"preserve");
    }

    #[test]
    fn active_change_defers_exit_and_update() {
        const CHILD: &str = "FFINDER_TEST_CHANGE_LOCK";
        if let Some(dir) = std::env::var_os(CHILD) {
            let store = TrustedStore::at(std::path::Path::new(&dir)).unwrap();
            assert!(super::lock_clear(&store).unwrap_err().contains("busy"));
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("private");
        let store = TrustedStore::at(&path).unwrap();
        let guard = super::lock_clear(&store).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "file_actions::recovery::tests::active_change_defers_exit_and_update",
            ])
            .env(CHILD, &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stdout)
        );
        assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
        drop(guard);
        assert!(super::lock_clear(&store).is_ok());
    }
}
