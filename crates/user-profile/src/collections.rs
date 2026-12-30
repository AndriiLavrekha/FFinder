//! Independent, bounded collection snapshots. The host serializes edits under a stable lock.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct FileStamp {
    pub volume: u64,
    pub id: [u8; 16],
    /// Windows FILETIME ticks since 1601.
    pub created: u64,
    pub modified: u64,
    pub size: u64,
    pub directory: bool,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Item {
    pub path: String,
    pub stamp: Option<FileStamp>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub files: Vec<Item>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct Catalog {
    instance: u128,
    revision: u64,
    pub items: Vec<Collection>,
}

#[derive(Debug, Clone)]
pub enum Action {
    Save(String, Vec<Item>),
    Rename(u64, String),
    Delete(u64),
    Clear,
}

#[derive(Debug, Clone)]
pub struct Edit {
    instance: u128,
    revision: u64,
    action: Action,
}

pub const MAX_FILES: usize = 1_000;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_COLLECTIONS: usize = 100;
const MAX_NAME: usize = 256;
const MAX_PATH: usize = 32_767 * 3;
const HEADER: &[u8] = b"FFCOL\0\x01";
const INVALID: &str = "Invalid collection data.";
const LIMIT: &str = "Collection storage is limited to 16 MiB.";
const CONFLICT: &str =
    "Collections changed in another window. Reload and retry, or save a new collection.";

impl Catalog {
    pub fn edit(&self, action: Action) -> Edit {
        Edit {
            instance: self.instance,
            revision: self.revision,
            action,
        }
    }

    /// The caller reads the current catalog under lock. Only an explicit save
    /// based on a missing store can initialize a fresh random instance.
    pub fn apply(mut self, edit: Edit, fresh_instance: u128) -> Result<Self, String> {
        if (self.instance, self.revision) != (edit.instance, edit.revision) {
            return Err(CONFLICT.into());
        }
        if self.instance == 0 {
            if fresh_instance == 0 || !matches!(edit.action, Action::Save(..)) {
                return Err(CONFLICT.into());
            }
            self.instance = fresh_instance;
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or("Collection revision exhausted.")?;
        match edit.action {
            Action::Save(name, files) => {
                self.items.push(Collection {
                    id: self.revision,
                    name,
                    files,
                });
            }
            Action::Rename(id, name) => {
                self.items
                    .iter_mut()
                    .find(|c| c.id == id)
                    .ok_or(CONFLICT)?
                    .name = name;
            }
            Action::Delete(id) => {
                let index = self.items.iter().position(|c| c.id == id).ok_or(CONFLICT)?;
                self.items.remove(index);
            }
            Action::Clear => self.items.clear(),
        }
        self.validate()?;
        Ok(self)
    }

    fn validate(&self) -> Result<(), String> {
        use std::collections::HashSet;
        if self.instance == 0 || self.revision == 0 {
            return Err(INVALID.into());
        }
        if self.items.len() > MAX_COLLECTIONS {
            return Err("Save up to 100 collections.".into());
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut size = HEADER.len() + 16 + 8 + 4;
        for c in &self.items {
            if c.id == 0 || c.id > self.revision || !ids.insert(c.id) {
                return Err(INVALID.into());
            }
            if c.name.trim().is_empty()
                || c.name.trim() != c.name
                || c.name.len() > MAX_NAME
                || c.name.chars().any(char::is_control)
                || !names.insert(c.name.to_lowercase())
            {
                return Err("Choose a unique, nonempty name up to 256 UTF-8 bytes.".into());
            }
            if !(1..=MAX_FILES).contains(&c.files.len()) {
                return Err("Choose 1 to 1,000 items.".into());
            }
            size += 8 + 4 + c.name.len() + 4;
            let mut paths = HashSet::new();
            for item in &c.files {
                if !valid_path(&item.path) || !paths.insert(&item.path) {
                    return Err("A path is invalid or duplicated. Use distinct local paths.".into());
                }
                size += 4 + item.path.len() + 1 + if item.stamp.is_some() { 49 } else { 0 };
                if size > MAX_BYTES {
                    return Err(LIMIT.into());
                }
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes = HEADER.to_vec();
        bytes.extend(self.instance.to_le_bytes());
        bytes.extend(self.revision.to_le_bytes());
        bytes.extend((self.items.len() as u32).to_le_bytes());
        for c in &self.items {
            bytes.extend(c.id.to_le_bytes());
            write_string(&mut bytes, &c.name);
            bytes.extend((c.files.len() as u32).to_le_bytes());
            for item in &c.files {
                write_string(&mut bytes, &item.path);
                bytes.push(u8::from(item.stamp.is_some()));
                if let Some(s) = item.stamp {
                    bytes.extend(s.volume.to_le_bytes());
                    bytes.extend(s.id);
                    bytes.extend(s.created.to_le_bytes());
                    bytes.extend(s.modified.to_le_bytes());
                    bytes.extend(s.size.to_le_bytes());
                    bytes.push(u8::from(s.directory));
                }
            }
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err(LIMIT.into());
        }
        let mut input = Reader(
            bytes
                .strip_prefix(HEADER)
                .ok_or("Unsupported collection file or version.")?,
        );
        let mut catalog = Self {
            instance: u128::from_le_bytes(input.array()?),
            revision: input.number()?,
            items: Vec::new(),
        };
        for _ in 0..input.count(MAX_COLLECTIONS)? {
            let id = input.number()?;
            let name = input.string(MAX_NAME)?;
            let mut files = Vec::new();
            for _ in 0..input.count(MAX_FILES)? {
                let path = input.string(MAX_PATH)?;
                let stamp = if input.flag()? {
                    Some(FileStamp {
                        volume: input.number()?,
                        id: input.array()?,
                        created: input.number()?,
                        modified: input.number()?,
                        size: input.number()?,
                        directory: input.flag()?,
                    })
                } else {
                    None
                };
                files.push(Item { path, stamp });
            }
            catalog.items.push(Collection { id, name, files });
        }
        if !input.0.is_empty() {
            return Err(INVALID.into());
        }
        catalog.validate()?;
        Ok(catalog)
    }
}

pub fn validate_file_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > 255
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return Err("Enter a single valid Windows name, up to 255 characters.".into());
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    {
        return Err("Windows reserves this device name.".into());
    }
    Ok(())
}

pub(crate) fn valid_path(path: &str) -> bool {
    let b = path.as_bytes();
    path.len() <= MAX_PATH
        && path.encode_utf16().count() < 32_767
        && b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1..3] == *b":\\"
        && path[3..]
            .split('\\')
            .all(|part| validate_file_name(part).is_ok())
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend((value.len() as u32).to_le_bytes());
    bytes.extend(value.as_bytes());
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (data, rest) = self.0.split_first_chunk().ok_or(INVALID)?;
        self.0 = rest;
        Ok(*data)
    }
    fn number(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn count(&mut self, max: usize) -> Result<usize, String> {
        let count = u32::from_le_bytes(self.array()?) as usize;
        if count > max {
            return Err(INVALID.into());
        }
        Ok(count)
    }
    fn flag(&mut self) -> Result<bool, String> {
        match self.array()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(INVALID.into()),
        }
    }
    fn string(&mut self, max: usize) -> Result<String, String> {
        let n = self.count(max)?;
        let (data, rest) = self.0.split_at_checked(n).ok_or(INVALID)?;
        self.0 = rest;
        Ok(std::str::from_utf8(data).map_err(|_| INVALID)?.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_version_lengths_flags_and_truncation_are_rejected() {
        let empty = Catalog::default();
        let data = empty
            .clone()
            .apply(save(&empty), 8)
            .unwrap()
            .encode()
            .unwrap();
        for n in 0..data.len() {
            assert!(Catalog::decode(&data[..n]).is_err());
        }
        let mut bad = data.clone();
        bad[HEADER.len() - 1] = 2;
        assert!(Catalog::decode(&bad).is_err());
        let mut bad = data.clone();
        let path_len = HEADER.len() + 16 + 8 + 4 + 8 + 4 + 4 + 4;
        bad[path_len..path_len + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Catalog::decode(&bad).is_err());
        let mut bad = data;
        *bad.last_mut().unwrap() = 2;
        assert!(Catalog::decode(&bad).is_err());
    }

    #[test]
    fn quotas_and_names_apply_before_publishing() {
        let empty = Catalog::default();
        let items: Vec<_> = (0..MAX_FILES)
            .map(|id| Item {
                path: format!(r"C:\{id}"),
                stamp: None,
            })
            .collect();
        let mut c = empty
            .clone()
            .apply(empty.edit(Action::Save("First".into(), items)), 1)
            .unwrap();
        let extra = c.items[0].files[0].clone();
        assert!(
            c.clone()
                .apply(c.edit(Action::Save("first".into(), vec![extra.clone()])), 2)
                .is_err()
        );
        c.items[0].files.push(Item {
            path: r"C:\extra".into(),
            stamp: None,
        });
        assert!(c.encode().is_err());
        c.items[0].files.pop();
        let mut c = c
            .clone()
            .apply(c.edit(Action::Rename(1, "New".into())), 2)
            .unwrap();
        assert_eq!(c.items[0].name, "New");
        for n in 1..=MAX_COLLECTIONS {
            let edit = c.edit(Action::Save(n.to_string(), vec![extra.clone()]));
            let next = c.clone().apply(edit, 2);
            if n == MAX_COLLECTIONS {
                assert!(next.is_err());
                break;
            }
            c = next.unwrap();
        }
        let edit = c.edit(Action::Delete(1));
        assert_eq!(c.apply(edit, 2).unwrap().items.len(), MAX_COLLECTIONS - 1);
        assert!(Catalog::decode(&vec![0; MAX_BYTES + 1]).is_err());
    }

    #[test]
    fn only_local_unambiguous_paths_are_persisted() {
        for path in [
            r"relative",
            r"\\server\share",
            r"C:\..\A",
            r"C:\file:stream",
            r"C:\foo.",
            r"C:\NUL.txt",
            r"C:\COM¹",
        ] {
            assert!(!valid_path(path), "{path}");
        }
    }

    fn save(catalog: &Catalog) -> Edit {
        let stamp = FileStamp {
            volume: 3,
            id: [1; 16],
            created: 10,
            modified: 11,
            size: 12,
            directory: false,
        };
        catalog.edit(Action::Save(
            "Work".into(),
            vec![
                Item {
                    path: r"C:\A".into(),
                    stamp: Some(stamp),
                },
                Item {
                    path: r"C:\a".into(),
                    stamp: None,
                },
            ],
        ))
    }

    #[test]
    fn stale_save_never_revives_a_removed_collection() {
        let empty = Catalog::default();
        let saved = empty.clone().apply(save(&empty), 1).unwrap();
        assert_eq!(Catalog::decode(&saved.encode().unwrap()).unwrap(), saved);
        let stale = save(&saved);
        let cleared = saved.clone().apply(saved.edit(Action::Clear), 2).unwrap();
        assert!(cleared.items.is_empty());
        assert!(cleared.apply(stale.clone(), 3).is_err());
        assert!(empty.clone().apply(stale.clone(), 4).is_err());
        let recreated = empty.clone().apply(save(&empty), 5).unwrap();
        assert!(recreated.apply(stale, 6).is_err());
    }
}
