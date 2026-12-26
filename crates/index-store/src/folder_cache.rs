//! Disposable, per-user folder snapshots. Root identifiers are never used as paths.
use ffinder_core_model::SegmentPayloadChecksum;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

// Older hosts must skip the cache because they ignore pending cleanup markers.
const LEGACY: &[u8] = b"FFinder folder index cache v1\n";
const LEGACY_AUTO: &[u8] = b"FFinder automatic cache v1\n";
const MARKER: &[u8] = b"FFinder folder index cache v2\n";
const AUTOMATIC: &[u8] = b"FFinder automatic cache v2\n";
const DISABLED: &[u8] = b"FFinder cache disabled v1\n";
const PREFIX: &str = "root-";
const EXT: &str = ".ffidx";

#[derive(Clone, Debug)]
pub struct FolderCache {
    directory: PathBuf,
    allow_default: bool,
    owner: Option<std::sync::Weak<fs::File>>,
}

pub struct StagedFolder {
    temp: tempfile::NamedTempFile,
    destination: PathBuf,
    _lease: Option<std::sync::Arc<fs::File>>,
}

impl StagedFolder {
    pub fn publish(self) -> io::Result<()> {
        // A sharing violation can block both replacement and deletion.
        // Mark the old bytes untrusted before attempting to supersede them.
        let pending = invalidation(&self.destination);
        mark_pending(&pending)?;
        self.temp.persist(self.destination).map_err(|e| e.error)?;
        fs::remove_file(pending)
    }
}

fn ordinary(path: &Path, dir: bool) -> io::Result<bool> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if (dir && !info.is_dir()) || (!dir && !info.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(true)
}

/// Root identifiers never contain a line break.
fn update_id(id: &str) -> String {
    format!("{id}\nupdate")
}

fn invalidation(snapshot: &Path) -> PathBuf {
    snapshot.with_extension("ffidx.invalid")
}

fn pending(path: &Path) -> io::Result<bool> {
    if !ordinary(path, false)? {
        return Ok(false);
    }
    if fs::metadata(path)?.len() != 0 {
        return Err(io::Error::other("invalid cache operation marker"));
    }
    Ok(true)
}

fn mark_pending(path: &Path) -> io::Result<()> {
    if !pending(path)? {
        fs::File::create_new(path)?.sync_all()?;
    }
    Ok(())
}

fn is_snapshot(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|n| n.strip_suffix(EXT))
        .is_some_and(|key| key.len() == 16 && key.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn remove_snapshot(file: &Path) -> io::Result<()> {
    if ordinary(file, false)? {
        fs::remove_file(file)?;
    }
    Ok(())
}

impl FolderCache {
    #[must_use]
    pub fn beside(config: &Path) -> Self {
        let mut path = config.as_os_str().to_owned();
        path.push(".cache");
        Self {
            directory: path.into(),
            allow_default: false,
            owner: None,
        }
    }
    /// Only the service host can verify its current profile location.
    #[must_use]
    pub fn with_profile_default(mut self, allowed: bool) -> Self {
        self.allow_default = allowed;
        self
    }

    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    /// Keep the privacy preference outside the disposable snapshot directory.
    pub fn policy_path(&self) -> PathBuf {
        self.directory.with_extension("cache-policy")
    }
    fn file(&self, id: &str) -> PathBuf {
        let key = SegmentPayloadChecksum::from_bytes(id.as_bytes()).get();
        self.directory.join(format!("{PREFIX}{key:016x}{EXT}"))
    }
    /// Missing policy is distinct from an explicit opt-out. Only the
    /// standard per-user host chooses to initialize a missing policy.
    pub fn policy(&self) -> io::Result<Option<bool>> {
        self.read_policy(false)
    }

    // Only the exclusive settings owner may upgrade a legacy policy.
    fn read_policy(&self, upgrade: bool) -> io::Result<Option<bool>> {
        let exists = ordinary(&self.directory, true)?;
        if !ordinary(&self.policy_path(), false)? {
            if exists && fs::read_dir(&self.directory)?.next().is_some() {
                return Err(io::Error::other(
                    "nonempty directory without an FFinder cache policy",
                ));
            }
            return Ok(None);
        }
        let mut value = Vec::new();
        fs::File::open(self.policy_path())?
            .take(MARKER.len().max(DISABLED.len()).max(AUTOMATIC.len()) as u64 + 1)
            .read_to_end(&mut value)?;
        let marker = value.as_slice();
        if upgrade {
            match marker {
                LEGACY => self.write_policy(MARKER, true)?,
                LEGACY_AUTO => self.write_policy(AUTOMATIC, true)?,
                _ => {}
            }
        }
        match marker {
            LEGACY | MARKER => Ok(Some(true)),
            LEGACY_AUTO | AUTOMATIC => Ok(Some(self.allow_default)),
            DISABLED => Ok(Some(false)),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    fn clear_marker(&self) -> PathBuf {
        self.directory.join(".ffinder-clear-pending")
    }

    pub fn enabled(&self) -> io::Result<bool> {
        Ok(self.policy()? == Some(true) && !pending(&self.clear_marker())?)
    }

    // The enabled policy alone cannot distinguish an interrupted clear
    // from an ordinary startup. Record intent before removing any files.
    fn begin_clear(&self) -> io::Result<()> {
        mark_pending(&self.clear_marker())
    }

    fn finish_cleanup(&self, disabled: bool) -> io::Result<()> {
        let pending = pending(&self.clear_marker())?;
        self.purge(disabled || pending)?;
        if pending {
            fs::remove_file(self.clear_marker())?;
        }
        Ok(())
    }

    fn set_policy(&self, marker: &[u8]) -> io::Result<()> {
        self.write_policy(marker, self.policy()?.is_some())
    }

    fn write_policy(&self, marker: &[u8], replace: bool) -> io::Result<()> {
        if marker != DISABLED {
            fs::create_dir_all(&self.directory)?;
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(self.directory.parent().unwrap_or(Path::new(".")))?;
        temp.write_all(marker)?;
        temp.as_file().sync_all()?;
        if !replace {
            temp.persist_noclobber(self.policy_path())
        } else {
            temp.persist(self.policy_path())
        }
        .map_err(|e| e.error)?;
        Ok(())
    }

    pub fn enable(&self) -> io::Result<()> {
        if let Some(enabled) = self.read_policy(true)? {
            self.finish_cleanup(!enabled)?;
        }
        self.set_policy(MARKER)
    }

    /// The caller holds the exclusive settings lock. Finish any interrupted
    /// disable operation before the host can read or stage another snapshot.
    pub fn recover(&self) -> io::Result<bool> {
        let enabled = match self.read_policy(true)? {
            Some(value) => value,
            None if self.allow_default => {
                self.set_policy(AUTOMATIC)?;
                true
            }
            None => return Ok(false),
        };
        if enabled {
            fs::create_dir_all(&self.directory)?;
        }
        self.finish_cleanup(!enabled)?;
        Ok(enabled)
    }

    pub fn clear(&self, disable: bool) -> io::Result<()> {
        if disable {
            self.set_policy(DISABLED)?;
        }
        if let Some(enabled) = self.read_policy(true)? {
            if enabled && ordinary(&self.directory, true)? {
                self.begin_clear()?;
            }
            self.finish_cleanup(!enabled)?;
        }
        Ok(())
    }

    fn purge(&self, snapshots: bool) -> io::Result<()> {
        if !ordinary(&self.directory, true)? {
            return Ok(());
        }
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if let Some(snapshot) = name
                .strip_suffix(".invalid")
                .filter(|name| is_snapshot(name))
            {
                if pending(&entry.path())? {
                    remove_snapshot(&self.directory.join(snapshot))?;
                    fs::remove_file(entry.path())?;
                }
            } else if name.starts_with(".ffinder-pending-") || (snapshots && is_snapshot(name)) {
                remove_snapshot(&entry.path())?;
            }
        }
        Ok(())
    }
    /// The decoder checks this length again while reading the same handle.
    pub fn open_snapshot(&self, id: &str, limit: usize) -> io::Result<(fs::File, usize)> {
        let file = self.file(id);
        if !self.enabled()? || pending(&invalidation(&file))? || !ordinary(&file, false)? {
            return Err(io::ErrorKind::NotFound.into());
        }
        let input = fs::File::open(file)?;
        let len = input.metadata()?.len();
        if len > limit as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((input, len as usize))
    }
    pub fn read(&self, id: &str, limit: usize) -> io::Result<Vec<u8>> {
        let (input, _) = self.open_snapshot(id, limit)?;
        let mut bytes = Vec::new();
        input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
    /// A detached worker must not begin writing after its owner exits.
    /// A write already in progress holds the settings lock until publication
    /// or until the staging file is cleaned up.
    pub fn bind_owner(&mut self, owner: &std::sync::Arc<fs::File>) {
        self.owner = Some(std::sync::Arc::downgrade(owner));
    }
    pub fn stage(&self, id: &str, data: &[u8]) -> io::Result<StagedFolder> {
        self.stage_with(id, |file| file.write_all(data))
    }

    fn stage_with(
        &self,
        id: &str,
        write: impl FnOnce(&mut fs::File) -> io::Result<()>,
    ) -> io::Result<StagedFolder> {
        let lease = match &self.owner {
            Some(owner) => Some(
                owner
                    .upgrade()
                    .ok_or_else(|| io::Error::other("cache owner stopped"))?,
            ),
            None => None,
        };
        if !self.enabled()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let destination = self.file(id);
        ordinary(&destination, false)?;
        let mut temp = tempfile::Builder::new()
            .prefix(".ffinder-pending-")
            .tempfile_in(&self.directory)?;
        write(temp.as_file_mut())?;
        temp.as_file().sync_all()?;
        Ok(StagedFolder {
            temp,
            destination,
            _lease: lease,
        })
    }
    /// Changes since the saved folder. They have a file of their own, which
    /// clearing and cleanup treat like any other snapshot.
    pub fn stage_update(&self, id: &str, data: &[u8]) -> io::Result<StagedFolder> {
        self.stage(&update_id(id), data)
    }
    pub fn read_update(&self, id: &str, limit: usize) -> io::Result<Vec<u8>> {
        self.read(&update_id(id), limit)
    }
    pub fn open_update(&self, id: &str, limit: usize) -> io::Result<(fs::File, usize)> {
        self.open_snapshot(&update_id(id), limit)
    }
    pub fn discard_update(&self, id: &str) -> io::Result<()> {
        self.discard_file(&update_id(id))
    }
    pub fn discard(&self, id: &str) -> io::Result<()> {
        let update = self.discard_update(id);
        self.discard_file(id).and(update)
    }

    fn discard_file(&self, id: &str) -> io::Result<()> {
        // Validate ownership without sweeping unrelated roots. A sharing
        // violation elsewhere must never block this invalidation.
        if self.policy()?.is_none() {
            return Ok(());
        }
        let file = self.file(id);
        if ordinary(&self.directory, true)? && ordinary(&file, false)? {
            let marker = invalidation(&file);
            // Deleting an obsolete file is still safe if the volume lacks
            // space to create a marker. Retain the marker if deletion fails.
            let marked = mark_pending(&marker).is_ok();
            fs::remove_file(file)?;
            if marked {
                fs::remove_file(marker)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_update_is_removed_with_its_folder_and_by_clearing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = FolderCache::beside(&dir.path().join("settings"));
        cache.enable().unwrap();
        let save = || {
            cache.stage("docs", b"main").unwrap().publish().unwrap();
            let update = cache.stage_update("docs", b"update").unwrap();
            update.publish().unwrap();
        };
        let files = || fs::read_dir(cache.directory()).unwrap().count();
        save();
        assert_eq!(cache.read("docs", 10).unwrap(), b"main");
        assert_eq!(cache.read_update("docs", 10).unwrap(), b"update");
        cache.discard("docs").unwrap();
        assert_eq!(files(), 0);
        save();
        cache.clear(false).unwrap();
        assert_eq!(files(), 0);
    }

    #[test]
    fn short_write_with_a_full_disk_preserves_the_committed_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let cache = FolderCache::beside(&dir.path().join("settings"));
        cache.enable().unwrap();
        cache.stage("docs", b"old").unwrap().publish().unwrap();
        for bytes in [0, 1, 7] {
            let failed = cache.stage_with("docs", |output| {
                output.write_all(&b"updated"[..bytes])?;
                Err(io::ErrorKind::StorageFull.into())
            });
            assert_eq!(failed.err().unwrap().kind(), io::ErrorKind::StorageFull);
            assert_eq!(cache.read("docs", 10).unwrap(), b"old");
            assert_eq!(fs::read_dir(cache.directory()).unwrap().count(), 1);
        }
        cache.stage("docs", b"updated").unwrap().publish().unwrap();
        assert_eq!(cache.read("docs", 10).unwrap(), b"updated");
    }

    #[test]
    fn process_exit_at_publication_boundaries_recovers_only_complete_data() {
        // Run each fault in a new test process. exit bypasses every Rust
        // destructor, including NamedTempFile cleanup. No production hooks.
        const POINT: &str = "FFINDER_TEST_CACHE_EXIT_POINT";
        const EXIT: i32 = 86;
        if let Ok(point) = std::env::var(POINT) {
            let cache = FolderCache::beside(Path::new("fixture"));
            assert_eq!(cache.read("docs", 20).unwrap(), b"old");
            match point.as_str() {
                "writing" => {
                    let _ = cache.stage_with("docs", |file| {
                        file.write_all(b"half")?;
                        std::process::exit(EXIT);
                    });
                    panic!("never reached write boundary");
                }
                "staged" => {
                    let _stage = cache.stage("docs", b"replacement").unwrap();
                    std::process::exit(EXIT);
                }
                "invalidated" | "replaced" => {
                    let staged = cache.stage("docs", b"replacement").unwrap();
                    mark_pending(&invalidation(&staged.destination)).unwrap();
                    if point == "replaced" {
                        staged.temp.persist(&staged.destination).unwrap();
                    }
                    std::process::exit(EXIT);
                }
                "published" => cache
                    .stage("docs", b"replacement")
                    .unwrap()
                    .publish()
                    .unwrap(),
                "clear" => cache.begin_clear().unwrap(),
                "disable" => cache.set_policy(DISABLED).unwrap(),
                _ => panic!("invalid boundary"),
            }
            std::process::exit(EXIT);
        }
        for point in [
            "writing",
            "staged",
            "invalidated",
            "replaced",
            "published",
            "clear",
            "disable",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("fixture");
            let cache = FolderCache::beside(&config);
            cache.enable().unwrap();
            cache.stage("docs", b"old").unwrap().publish().unwrap();
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","folder_cache::tests::process_exit_at_publication_boundaries_recovers_only_complete_data"])
                .current_dir(dir.path()).env(POINT,point).output().unwrap();
            assert_eq!(result.status.code(), Some(EXIT), "{point}: {result:?}");
            if matches!(point, "writing" | "staged") {
                assert_eq!(fs::read_dir(cache.directory()).unwrap().count(), 2);
            }
            let reopened = FolderCache::beside(&config);
            assert_eq!(reopened.recover().unwrap(), point != "disable");
            let expected = match point {
                "published" => Some(b"replacement".as_slice()),
                "clear" | "disable" | "invalidated" | "replaced" => None,
                _ => Some(b"old".as_slice()),
            };
            assert_eq!(
                reopened.read("docs", 20).ok().as_deref(),
                expected,
                "{point}"
            );
            assert_eq!(
                fs::read_dir(reopened.directory()).unwrap().count(),
                usize::from(expected.is_some())
            );
            assert_eq!(reopened.recover().unwrap(), point != "disable");
        }
    }
    #[cfg(windows)]
    #[test]
    fn locked_snapshot_cannot_be_restored_after_failed_publish_and_discard() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("settings");
        let cache = FolderCache::beside(&config);
        cache.enable().unwrap();
        cache.stage("docs", b"old").unwrap().publish().unwrap();
        cache
            .stage("empty", b"obsolete")
            .unwrap()
            .publish()
            .unwrap();
        cache.stage("keep", b"other").unwrap().publish().unwrap();
        let staged = cache.stage("docs", b"replacement").unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(cache.file("docs"))
            .unwrap();
        assert!(staged.publish().is_err());
        assert!(cache.discard("docs").is_err());
        // A second root became empty while the first remained locked.
        cache.discard("empty").unwrap();
        drop(lock);
        let reopened = FolderCache::beside(&config);
        assert!(
            reopened.read("docs", 16).is_err(),
            "superseded cache was readable"
        );
        assert!(reopened.recover().unwrap());
        assert!(!reopened.file("docs").exists());
        assert!(!reopened.file("empty").exists());
        assert_eq!(reopened.read("keep", 16).unwrap(), b"other");
        reopened
            .stage("docs", b"current")
            .unwrap()
            .publish()
            .unwrap();
        assert_eq!(reopened.read("docs", 16).unwrap(), b"current");
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_clear_is_finished_before_any_snapshot_can_be_restored() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("settings");
        let cache = FolderCache::beside(&config);
        cache.enable().unwrap();
        cache.stage("docs", b"old").unwrap().publish().unwrap();
        cache.stage("other", b"old").unwrap().publish().unwrap();
        let unrelated = cache.directory().join("unrelated");
        fs::write(&unrelated, b"unchanged").unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(cache.file("docs"))
            .unwrap();
        assert!(cache.clear(false).is_err());
        drop(lock);
        let reopened = FolderCache::beside(&config);
        assert!(reopened.recover().unwrap());
        for id in ["docs", "other"] {
            assert!(
                reopened.read(id, 16).is_err(),
                "an interrupted clear restored {id}"
            );
        }
        assert_eq!(fs::read(unrelated).unwrap(), b"unchanged");
        reopened
            .stage("next", b"current")
            .unwrap()
            .publish()
            .unwrap();
        assert!(reopened.recover().unwrap());
        assert_eq!(reopened.read("next", 16).unwrap(), b"current");
    }
    #[test]
    fn late_writes_cannot_cross_the_settings_lock_lifetime() {
        let dir = tempfile::tempdir().unwrap();
        let mut cache = FolderCache::beside(&dir.path().join("settings"));
        cache.enable().unwrap();
        let lease = std::sync::Arc::new(fs::File::create(dir.path().join("lock")).unwrap());
        let observer = std::sync::Arc::downgrade(&lease);
        cache.bind_owner(&lease);
        let stage = cache.stage("a", b"data").unwrap();
        drop(lease);
        assert!(observer.upgrade().is_some());
        drop(stage);
        assert!(observer.upgrade().is_none());
        assert!(cache.stage("a", b"late").is_err());
    }

    #[test]
    fn legacy_readers_cannot_restore_after_upgrade_or_interrupted_clear() {
        for (old, new) in [
            (b"FFinder folder index cache v1\n".as_slice(), MARKER),
            (b"FFinder automatic cache v1\n".as_slice(), AUTOMATIC),
        ] {
            for clear in [false, true] {
                let base = tempfile::tempdir().unwrap();
                let cache =
                    FolderCache::beside(&base.path().join("settings")).with_profile_default(true);
                fs::write(cache.policy_path(), old).unwrap();
                fs::create_dir(cache.directory()).unwrap();
                fs::write(cache.file("docs"), b"legacy").unwrap();
                if clear {
                    // Simulate a blocked cleanup from Preview 11.
                    fs::write(cache.clear_marker(), b"invalid").unwrap();
                    assert!(cache.clear(false).is_err());
                } else {
                    assert!(cache.recover().unwrap());
                    assert_eq!(cache.read("docs", 16).unwrap(), b"legacy");
                }
                let policy = fs::read(cache.policy_path()).unwrap();
                assert_ne!(policy, old);
                assert_eq!(policy, new);
            }
        }
    }

    #[test]
    fn unknown_policy_does_not_authorize_cache_cleanup() {
        let base = tempfile::tempdir().unwrap();
        let cache = FolderCache::beside(&base.path().join("settings"));
        cache.enable().unwrap();
        fs::write(cache.file("docs"), b"keep").unwrap();
        fs::write(cache.policy_path(), b"unknown").unwrap();
        assert!(cache.recover().is_err());
        assert!(cache.enable().is_err());
        assert!(cache.clear(true).is_err());
        assert!(cache.discard("docs").is_err());
        assert!(cache.read("docs", 16).is_err());
        assert_eq!(fs::read(cache.file("docs")).unwrap(), b"keep");
    }

    #[test]
    fn automatic_policy_requires_verified_location_on_every_restart() {
        let base = tempfile::tempdir().unwrap();
        let config = base.path().join("settings");
        let verified = FolderCache::beside(&config).with_profile_default(true);
        assert!(verified.recover().unwrap());
        verified
            .stage("docs", b"private")
            .unwrap()
            .publish()
            .unwrap();
        let redirected = FolderCache::beside(&config);
        assert!(!redirected.recover().unwrap());
        assert!(!redirected.file("docs").exists());
        redirected.enable().unwrap();
        assert!(redirected.recover().unwrap());
        redirected.clear(true).unwrap();
        assert!(!verified.recover().unwrap());
    }

    #[test]
    fn opt_out_survives_removal_of_the_disposable_directory() {
        let base = tempfile::tempdir().unwrap();
        let cache = FolderCache::beside(&base.path().join("settings"));
        cache.enable().unwrap();
        cache.clear(true).unwrap();
        std::fs::remove_dir(cache.directory()).unwrap();
        assert_eq!(cache.policy().unwrap(), Some(false));
        assert!(!cache.recover().unwrap());
        assert!(!cache.directory().exists());
        cache.enable().unwrap();
        assert!(cache.enabled().unwrap());
    }

    #[test]
    fn disabled_by_default_and_only_committed_snapshots_are_visible() {
        let dir = tempfile::tempdir().unwrap();
        let cache = FolderCache::beside(&dir.path().join("settings"));
        assert!(!cache.enabled().unwrap());
        assert!(!cache.directory().exists());
        assert!(cache.stage("a", b"data").is_err());
        cache.enable().unwrap();
        cache.stage("a", b"first").unwrap().publish().unwrap();
        drop(cache.stage("a", b"second").unwrap());
        assert_eq!(cache.read("a", 5).unwrap(), b"first");
        assert!(cache.read("a", 4).is_err());
        let other = cache.directory().join("other.txt");
        fs::write(&other, "preserve").unwrap();
        cache.clear(false).unwrap();
        assert!(cache.enabled().unwrap());
        assert!(cache.read("a", 5).is_err());
        cache.stage("a", b"next").unwrap().publish().unwrap();
        cache.clear(true).unwrap();
        assert!(!cache.enabled().unwrap());
        assert!(!cache.file("a").exists());
        assert!(other.exists());
    }
}
