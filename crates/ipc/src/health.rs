//! A disposable last-success checkpoint. It contains numeric observations
//! keyed by position in the exact saved root list, never user-supplied text.
use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &str = "ffinder-health-v1";
const MAX_BYTES: u64 = 1024 * 1024;
pub(super) const STAGING_PREFIX: &str = ".ffinder-health-stage-";

#[derive(Default)]
pub(super) struct History {
    pub records: BTreeMap<String, Success>,
    pub unavailable: bool,
}

pub(super) struct Success {
    pub at: u64,
    pub count: usize,
    pub millis: u128,
}

fn path(config: &Path) -> PathBuf {
    let mut name = config.as_os_str().to_owned();
    name.push(".health");
    name.into()
}

fn header(config: &ServiceFolderRootConfig) -> io::Result<String> {
    let metadata = fs::metadata(&config.path)?;
    let timestamp = metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    Ok(format!(
        "{MAGIC} {} {}",
        timestamp.as_nanos(),
        metadata.len()
    ))
}

impl History {
    pub fn load(service: &ServiceCore) -> Self {
        let Some(config) = &service.folder_root_config else {
            return Self::default();
        };
        let config = config.borrow();
        let file = path(&config.path);
        let Ok(metadata) = fs::symlink_metadata(&file) else {
            return Self::default();
        };
        let history = Self {
            unavailable: true,
            ..Self::default()
        };
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return history;
        }
        let (Ok(text), Ok(expected)) = (fs::read_to_string(file), header(&config)) else {
            return history;
        };
        let mut lines = text.lines();
        if lines.next() != Some(expected.as_str()) {
            return history;
        }
        let mut records = BTreeMap::new();
        for line in lines {
            let mut fields = line.split_whitespace();
            let (Some(index), Some(at), Some(count), Some(millis), None) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                return history;
            };
            let (Ok(index), Ok(at), Ok(count), Ok(millis)) = (
                index.parse::<usize>(),
                at.parse::<u64>(),
                count.parse::<usize>(),
                millis.parse::<u128>(),
            ) else {
                return history;
            };
            let Some(root) = config.store.roots().get(index) else {
                return history;
            };
            if at > now()
                || records
                    .insert(root.id().as_str().to_owned(), Success { at, count, millis })
                    .is_some()
            {
                return history;
            }
        }
        Self {
            records,
            unavailable: false,
        }
    }

    pub fn record(&mut self, service: &ServiceCore, id: &str, count: usize, duration: Duration) {
        self.records.insert(
            id.to_owned(),
            Success {
                at: now(),
                count,
                millis: duration.as_millis(),
            },
        );
        self.save(service);
    }

    pub fn save(&mut self, service: &ServiceCore) {
        if let Some(config) = &service.folder_root_config {
            self.unavailable = self.write(&config.borrow()).is_err();
        }
    }

    fn write(&self, config: &ServiceFolderRootConfig) -> io::Result<()> {
        use std::io::Read;
        let file = path(&config.path);
        // Never replace an unrelated file at a custom config's sibling path.
        match fs::symlink_metadata(&file) {
            Ok(meta) => {
                if !meta.is_file() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut magic = [0; MAGIC.len()];
                fs::File::open(&file)?.read_exact(&mut magic)?;
                if magic != MAGIC.as_bytes() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut text = header(config)?;
        text.push('\n');
        for (index, root) in config.store.roots().iter().enumerate() {
            if let Some(success) = self.records.get(root.id().as_str()) {
                text.push_str(&format!(
                    "{index} {} {} {}\n",
                    success.at, success.count, success.millis
                ));
            }
        }
        if text.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        write_atomic(&file, text.as_bytes(), STAGING_PREFIX)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl ServiceCore {
    /// Writes to our own checkpoint must not trigger another full scan.
    pub fn is_health_file(&self, candidate: &Path) -> bool {
        let Some(config) = &self.folder_root_config else {
            return false;
        };
        let config = config.borrow();
        if let Some(cache) = &config.cache
            && (candidate.starts_with(cache.directory())
                || candidate.parent().is_some_and(|p| {
                    p.as_os_str()
                        .eq_ignore_ascii_case(cache.directory().as_os_str())
                }))
        {
            return true;
        }
        let Some(name) = candidate.file_name() else {
            return false;
        };
        let checkpoint = path(&config.path);
        let same_name = checkpoint
            .file_name()
            .is_some_and(|expected| expected.eq_ignore_ascii_case(name));
        if !same_name && !name.to_string_lossy().starts_with(STAGING_PREFIX) {
            return false;
        }
        // lexical absolute paths resolve a relative config and dot components
        // without opening a watched directory (which may be offline).
        let (Ok(left), Ok(right)) = (
            std::path::absolute(candidate),
            std::path::absolute(&config.path),
        ) else {
            return false;
        };
        match (left.parent(), right.parent()) {
            (Some(left), Some(right)) => {
                left == right
                    || (cfg!(windows) && left.as_os_str().eq_ignore_ascii_case(right.as_os_str()))
            }
            _ => false,
        }
    }
}

#[cfg(all(test, windows))]
#[test]
fn checkpoint_matching_resolves_parent_aliases_without_hiding_unrelated_files() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings");
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
        ServiceLimits::default(),
        config,
    )
    .unwrap();
    let alias = PathBuf::from(dir.path().to_string_lossy().to_ascii_uppercase());
    assert!(service.is_health_file(&alias.join("settings.health")));
    assert!(service.is_health_file(&alias.join(".ffinder-health-stage-aaa")));
    assert!(!service.is_health_file(&alias.join("other.health")));
    assert!(!service.is_health_file(&alias.join("child/settings.health")));
}
