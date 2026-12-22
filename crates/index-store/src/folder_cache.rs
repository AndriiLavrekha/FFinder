//! Disposable, per-user folder snapshots. Root identifiers are never used as paths.
use ffinder_core_model::SegmentPayloadChecksum;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MARKER: &[u8] = b"FFinder folder index cache v1\n";
const AUTOMATIC: &[u8] = b"FFinder automatic cache v1\n";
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
        self.temp.persist(self.destination).map_err(|e| e.error)?;
        Ok(())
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
        match value.as_slice() {
            MARKER => Ok(Some(true)),
            AUTOMATIC => Ok(Some(self.allow_default)),
            DISABLED => Ok(Some(false)),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub fn enabled(&self) -> io::Result<bool> {
        Ok(self.policy()? == Some(true))
    }

    fn set_policy(&self, marker: &[u8]) -> io::Result<()> {
        let old = self.policy()?;
        if marker != DISABLED {
            fs::create_dir_all(&self.directory)?;
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(self.directory.parent().unwrap_or(Path::new(".")))?;
        temp.write_all(marker)?;
        temp.as_file().sync_all()?;
        if old.is_none() {
            temp.persist_noclobber(self.policy_path())
        } else {
            temp.persist(self.policy_path())
        }
        .map_err(|e| e.error)?;
        Ok(())
    }

    pub fn enable(&self) -> io::Result<()> {
        if self.policy()? == Some(false) {
            self.purge(true)?;
        }
        self.set_policy(MARKER)
    }

    /// The caller holds the exclusive settings lock. Finish any interrupted
    /// disable operation before the host can read or stage another snapshot.
    pub fn recover(&self) -> io::Result<bool> {
        let enabled = match self.policy()? {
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
        self.purge(!enabled)?;
        Ok(enabled)
    }

    pub fn clear(&self, disable: bool) -> io::Result<()> {
        if disable {
            self.set_policy(DISABLED)?;
        }
        if self.policy()?.is_some() {
            self.purge(true)?;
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
            let snapshot = name
                .strip_prefix(PREFIX)
                .and_then(|n| n.strip_suffix(EXT))
                .is_some_and(|key| key.len() == 16 && key.bytes().all(|c| c.is_ascii_hexdigit()));
            if (name.starts_with(".ffinder-pending-") || (snapshots && snapshot))
                && ordinary(&entry.path(), false)?
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
    pub fn read(&self, id: &str, limit: usize) -> io::Result<Vec<u8>> {
        let file = self.file(id);
        if !self.enabled()? || !ordinary(&file, false)? {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut bytes = Vec::new();
        let input = fs::File::open(file)?;
        if input.metadata()?.len() > limit as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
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
        temp.write_all(data)?;
        temp.as_file().sync_all()?;
        Ok(StagedFolder {
            temp,
            destination,
            _lease: lease,
        })
    }
    pub fn discard(&self, id: &str) -> io::Result<()> {
        self.recover()?;
        let file = self.file(id);
        if ordinary(&self.directory, true)? && ordinary(&file, false)? {
            fs::remove_file(file)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
