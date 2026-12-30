//! Independent, bounded local tag catalog (`FFTAG\0\x01`).
//! Preserves the 0.7.0 `profile.ffprofile` schema untouched. Never stores
//! `content:` clauses or modifies referenced files.

use crate::collections::{FileStamp, valid_path};
use std::collections::{HashMap, HashSet};

pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TAGS: usize = 512;
pub const MAX_TAG_NAME_BYTES: usize = 128;
pub const MAX_BINDINGS: usize = 10_000;
pub const MAX_SMART_FOLDERS: usize = 200;
pub const MAX_PATH_BYTES: usize = 32_767 * 3;
const HEADER: &[u8] = b"FFTAG\0\x01";
const INVALID: &str = "Invalid tag catalog data.";
const LIMIT: &str = "Tag catalog exceeds the 16 MiB limit.";
const CONFLICT: &str = "Tags changed in another window. Reload and retry.";

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct TagColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Tag {
    pub id: u64,
    pub name: String,
    pub color: Option<TagColor>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TagBinding {
    pub path: String,
    pub stamp: FileStamp,
    pub tag_ids: Vec<u64>,
}

/// Segment of an ID-bound tagged smart folder. Tag names are regenerated from
/// `tag_id` on read so renames propagate and deletes block evaluation safely.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum SmartSegment {
    Metadata(String),
    TagId(u64),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TaggedSmartFolder {
    pub id: u64,
    pub name: String,
    pub segments: Vec<SmartSegment>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct TagCatalog {
    instance: u128,
    revision: u64,
    next_id: u64,
    pub tags: Vec<Tag>,
    pub bindings: Vec<TagBinding>,
    pub smart_folders: Vec<TaggedSmartFolder>,
}

#[derive(Debug, Clone)]
pub struct BindingRemap {
    pub old_path: String,
    pub new_path: String,
    pub old_stamp: FileStamp,
    pub new_stamp: FileStamp,
}

#[derive(Debug, Clone)]
pub enum TagAction {
    CreateTag {
        name: String,
        color: Option<TagColor>,
    },
    RenameTag {
        tag_id: u64,
        name: String,
    },
    RecolorTag {
        tag_id: u64,
        color: Option<TagColor>,
    },
    DeleteTag {
        tag_id: u64,
    },
    Assign {
        path: String,
        stamp: FileStamp,
        tag_id: u64,
    },
    Unassign {
        path: String,
        stamp: FileStamp,
        tag_id: u64,
    },
    Relink {
        old_path: String,
        old_stamp: FileStamp,
        new_path: String,
        new_stamp: FileStamp,
    },
    RemoveBinding {
        path: String,
        stamp: FileStamp,
    },
    Remap(Vec<BindingRemap>),
    SaveSmartFolder {
        name: String,
        segments: Vec<SmartSegment>,
    },
    DeleteSmartFolder {
        id: u64,
    },
    Clear,
}

#[derive(Debug, Clone)]
pub struct TagEdit {
    instance: u128,
    revision: u64,
    action: TagAction,
}

/// Validates and trims a tag name: nonempty, <= 128 UTF-8 bytes, no control
/// chars, quotes, or colons.
pub fn validate_tag_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a tag name.".into());
    }
    if trimmed.len() > MAX_TAG_NAME_BYTES {
        return Err("Tag names are limited to 128 UTF-8 bytes.".into());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '"' | ':' | '\r' | '\n'))
    {
        return Err("Tag names cannot contain quotes, colons, or control characters.".into());
    }
    Ok(trimmed.to_owned())
}

/// Formats a tag name for query generation, quoting names that contain whitespace.
#[must_use]
pub fn format_tag_clause(name: &str) -> String {
    if name.chars().any(char::is_whitespace) {
        format!("tag:\"{name}\"")
    } else {
        format!("tag:{name}")
    }
}

fn fold_tag(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// NTFS single-unit UTF-16 case-folding matching `ffinder_gui::fold_name`.
pub fn fold_path(path: &str) -> String {
    path.replace('/', "\\")
        .chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        })
        .collect()
}

fn reliable_stamp(s: FileStamp) -> bool {
    s.volume != 0 && s.id != [0; 16] && s.created != 0
}

fn same_identity(a: FileStamp, b: FileStamp) -> bool {
    a.volume == b.volume && a.id == b.id && a.created == b.created && a.directory == b.directory
}

impl TagCatalog {
    #[must_use]
    pub const fn instance(&self) -> u128 {
        self.instance
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn edit(&self, action: TagAction) -> TagEdit {
        TagEdit {
            instance: self.instance,
            revision: self.revision,
            action,
        }
    }

    /// Reconstructs the display/evaluation query string for a saved tagged
    /// smart folder from stable tag IDs. Returns `Err` if any referenced tag
    /// was deleted so evaluation blocks pending explicit repair.
    pub fn render_smart_folder(&self, id: u64) -> Result<String, String> {
        let folder = self
            .smart_folders
            .iter()
            .find(|f| f.id == id)
            .ok_or("Smart folder not found.")?;
        let mut parts = Vec::new();
        for seg in &folder.segments {
            match seg {
                SmartSegment::Metadata(text) => {
                    if !text.trim().is_empty() {
                        parts.push(text.trim().to_owned());
                    }
                }
                SmartSegment::TagId(tag_id) => {
                    let tag = self.tags.iter().find(|t| t.id == *tag_id).ok_or(
                        "A tag used by this smart folder was deleted. Repair it before searching.",
                    )?;
                    parts.push(format_tag_clause(&tag.name));
                }
            }
        }
        Ok(parts.join(" "))
    }

    pub fn apply(mut self, edit: TagEdit, fresh_instance: u128) -> Result<Self, String> {
        if (self.instance, self.revision) != (edit.instance, edit.revision) {
            return Err(CONFLICT.into());
        }
        if self.instance == 0 {
            if fresh_instance == 0 || matches!(edit.action, TagAction::Clear) {
                return Err(CONFLICT.into());
            }
            self.instance = fresh_instance;
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or("Tag catalog revision exhausted.")?;
        match edit.action {
            TagAction::CreateTag { name, color } => {
                let name = validate_tag_name(&name)?;
                let folded = fold_tag(&name);
                if self.tags.iter().any(|t| fold_tag(&t.name) == folded) {
                    return Err("A tag with that name already exists.".into());
                }
                self.next_id = self.next_id.checked_add(1).ok_or("Tag ID exhausted.")?;
                let id = self.next_id;
                self.tags.push(Tag { id, name, color });
            }
            TagAction::RenameTag { tag_id, name } => {
                let name = validate_tag_name(&name)?;
                let folded = fold_tag(&name);
                if self
                    .tags
                    .iter()
                    .any(|t| t.id != tag_id && fold_tag(&t.name) == folded)
                {
                    return Err("Another tag already uses that name.".into());
                }
                self.tags
                    .iter_mut()
                    .find(|t| t.id == tag_id)
                    .ok_or("Tag not found.")?
                    .name = name;
            }
            TagAction::RecolorTag { tag_id, color } => {
                self.tags
                    .iter_mut()
                    .find(|t| t.id == tag_id)
                    .ok_or("Tag not found.")?
                    .color = color;
            }
            TagAction::DeleteTag { tag_id } => {
                let pos = self
                    .tags
                    .iter()
                    .position(|t| t.id == tag_id)
                    .ok_or("Tag not found.")?;
                self.tags.remove(pos);
                for binding in &mut self.bindings {
                    binding.tag_ids.retain(|id| *id != tag_id);
                }
                self.bindings.retain(|b| !b.tag_ids.is_empty());
            }
            TagAction::Assign {
                path,
                stamp,
                tag_id,
            } => {
                if !reliable_stamp(stamp) {
                    return Err("Cannot save a tag without a reliable file identity.".into());
                }
                if !valid_path(&path) {
                    return Err("Choose a valid local path.".into());
                }
                if !self.tags.iter().any(|t| t.id == tag_id) {
                    return Err("Tag not found.".into());
                }
                if let Some(existing) = self
                    .bindings
                    .iter_mut()
                    .find(|b| fold_path(&b.path) == fold_path(&path))
                {
                    if !same_identity(existing.stamp, stamp) {
                        return Err(
                            "The file at this path was replaced. Relink or remove the old binding first."
                                .into(),
                        );
                    }
                    if !existing.tag_ids.contains(&tag_id) {
                        existing.tag_ids.push(tag_id);
                    }
                    existing.path = path;
                    existing.stamp = stamp;
                } else {
                    self.bindings.push(TagBinding {
                        path,
                        stamp,
                        tag_ids: vec![tag_id],
                    });
                }
            }
            TagAction::Unassign {
                path,
                stamp,
                tag_id,
            } => {
                let target = fold_path(&path);
                if let Some(existing) = self
                    .bindings
                    .iter_mut()
                    .find(|b| fold_path(&b.path) == target && same_identity(b.stamp, stamp))
                {
                    existing.tag_ids.retain(|id| *id != tag_id);
                }
                self.bindings.retain(|b| !b.tag_ids.is_empty());
            }
            TagAction::Relink {
                old_path,
                old_stamp,
                new_path,
                new_stamp,
            } => {
                if !reliable_stamp(new_stamp) || !valid_path(&new_path) {
                    return Err("Cannot relink without a valid local path and identity.".into());
                }
                let old_folded = fold_path(&old_path);
                let new_folded = fold_path(&new_path);
                let pos = self
                    .bindings
                    .iter()
                    .position(|b| {
                        fold_path(&b.path) == old_folded && same_identity(b.stamp, old_stamp)
                    })
                    .ok_or("Original binding not found.")?;
                if self
                    .bindings
                    .iter()
                    .enumerate()
                    .any(|(i, b)| i != pos && fold_path(&b.path) == new_folded)
                {
                    return Err("The target path already has its own tag binding.".into());
                }
                self.bindings[pos].path = new_path;
                self.bindings[pos].stamp = new_stamp;
            }
            TagAction::RemoveBinding { path, stamp } => {
                let target = fold_path(&path);
                self.bindings
                    .retain(|b| !(fold_path(&b.path) == target && same_identity(b.stamp, stamp)));
            }
            TagAction::Remap(remaps) => {
                // Apply all verified transitions simultaneously so swaps,
                // case-only renames, and cycles move tags without clobbering.
                let mut updated = Vec::with_capacity(self.bindings.len());
                let mut seen_new_paths = HashSet::new();
                for mut binding in std::mem::take(&mut self.bindings) {
                    let b_folded = fold_path(&binding.path);
                    if let Some(r) = remaps.iter().find(|r| {
                        fold_path(&r.old_path) == b_folded
                            && same_identity(r.old_stamp, binding.stamp)
                    }) {
                        if !reliable_stamp(r.new_stamp) || !valid_path(&r.new_path) {
                            return Err("Invalid destination identity during tag remap.".into());
                        }
                        if !same_identity(r.old_stamp, r.new_stamp) {
                            return Err("Destination identity does not match renamed file.".into());
                        }
                        binding.path = r.new_path.clone();
                        binding.stamp = r.new_stamp;
                    }
                    if !seen_new_paths.insert(fold_path(&binding.path)) {
                        return Err("Tag remap produced duplicate paths.".into());
                    }
                    updated.push(binding);
                }
                self.bindings = updated;
            }
            TagAction::SaveSmartFolder { name, segments } => {
                let name = name.trim();
                if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                    return Err("Enter a smart folder name up to 256 bytes.".into());
                }
                if segments.is_empty() {
                    return Err("Smart folder must contain at least one filter.".into());
                }
                let mut has_tag = false;
                for seg in &segments {
                    match seg {
                        SmartSegment::Metadata(text) => {
                            if text.chars().any(char::is_control)
                                || text.to_lowercase().contains("content:")
                            {
                                return Err(
                                    "Smart folders cannot contain content: filters or control characters."
                                        .into(),
                                );
                            }
                        }
                        SmartSegment::TagId(id) => {
                            if !self.tags.iter().any(|t| t.id == *id) {
                                return Err("Smart folder references an unknown tag.".into());
                            }
                            has_tag = true;
                        }
                    }
                }
                if !has_tag {
                    return Err("Use ordinary saved searches when no tag is selected.".into());
                }
                self.next_id = self
                    .next_id
                    .checked_add(1)
                    .ok_or("Smart folder ID exhausted.")?;
                let id = self.next_id;
                self.smart_folders.push(TaggedSmartFolder {
                    id,
                    name: name.to_owned(),
                    segments,
                });
            }
            TagAction::DeleteSmartFolder { id } => {
                let pos = self
                    .smart_folders
                    .iter()
                    .position(|f| f.id == id)
                    .ok_or("Smart folder not found.")?;
                self.smart_folders.remove(pos);
            }
            TagAction::Clear => {
                self.tags.clear();
                self.bindings.clear();
                self.smart_folders.clear();
            }
        }
        self.validate()?;
        Ok(self)
    }

    fn validate(&self) -> Result<(), String> {
        if self.instance == 0 || self.revision == 0 {
            return Err(INVALID.into());
        }
        if self.tags.len() > MAX_TAGS {
            return Err("At most 512 tags are supported.".into());
        }
        if self.bindings.len() > MAX_BINDINGS {
            return Err("At most 10,000 tag bindings are supported.".into());
        }
        if self.smart_folders.len() > MAX_SMART_FOLDERS {
            return Err("At most 200 tagged smart folders are supported.".into());
        }
        let mut tag_ids = HashSet::new();
        let mut tag_names = HashSet::new();
        for t in &self.tags {
            let valid = validate_tag_name(&t.name)?;
            if valid != t.name
                || t.id == 0
                || t.id > self.next_id
                || !tag_ids.insert(t.id)
                || !tag_names.insert(fold_tag(&t.name))
            {
                return Err(INVALID.into());
            }
        }
        let mut paths = HashSet::new();
        let mut total_size = HEADER.len() + 16 + 8 + 8 + 12;
        for b in &self.bindings {
            if !valid_path(&b.path)
                || !reliable_stamp(b.stamp)
                || b.tag_ids.is_empty()
                || !paths.insert(fold_path(&b.path))
            {
                return Err(INVALID.into());
            }
            let mut seen = HashSet::new();
            for id in &b.tag_ids {
                if !tag_ids.contains(id) || !seen.insert(*id) {
                    return Err(INVALID.into());
                }
            }
            total_size = total_size
                .checked_add(4 + b.path.len() + 49 + 4 + b.tag_ids.len() * 8)
                .ok_or(LIMIT)?;
            if total_size > MAX_BYTES {
                return Err(LIMIT.into());
            }
        }
        let mut sf_ids = HashSet::new();
        for f in &self.smart_folders {
            if f.id == 0
                || f.id > self.next_id
                || !sf_ids.insert(f.id)
                || f.name.trim().is_empty()
                || f.name.len() > 256
                || f.name.chars().any(char::is_control)
                || f.segments.is_empty()
                || f.segments.len() > 64
            {
                return Err(INVALID.into());
            }
            total_size = total_size
                .checked_add(8 + 4 + f.name.len() + 4)
                .ok_or(LIMIT)?;
            for seg in &f.segments {
                match seg {
                    SmartSegment::Metadata(s) => {
                        if s.len() > 4096
                            || s.chars().any(char::is_control)
                            || s.to_lowercase().contains("content:")
                        {
                            return Err(INVALID.into());
                        }
                        total_size = total_size.checked_add(1 + 4 + s.len()).ok_or(LIMIT)?;
                    }
                    SmartSegment::TagId(_) => {
                        total_size = total_size.checked_add(1 + 8).ok_or(LIMIT)?;
                    }
                }
                if total_size > MAX_BYTES {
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
        bytes.extend(self.next_id.to_le_bytes());
        bytes.extend((self.tags.len() as u32).to_le_bytes());
        for t in &self.tags {
            bytes.extend(t.id.to_le_bytes());
            write_str(&mut bytes, &t.name);
            match t.color {
                Some(c) => {
                    bytes.push(1);
                    bytes.extend([c.r, c.g, c.b]);
                }
                None => bytes.push(0),
            }
        }
        bytes.extend((self.bindings.len() as u32).to_le_bytes());
        for b in &self.bindings {
            write_str(&mut bytes, &b.path);
            bytes.extend(b.stamp.volume.to_le_bytes());
            bytes.extend(b.stamp.id);
            bytes.extend(b.stamp.created.to_le_bytes());
            bytes.extend(b.stamp.modified.to_le_bytes());
            bytes.extend(b.stamp.size.to_le_bytes());
            bytes.push(u8::from(b.stamp.directory));
            bytes.extend((b.tag_ids.len() as u32).to_le_bytes());
            for id in &b.tag_ids {
                bytes.extend(id.to_le_bytes());
            }
        }
        bytes.extend((self.smart_folders.len() as u32).to_le_bytes());
        for f in &self.smart_folders {
            bytes.extend(f.id.to_le_bytes());
            write_str(&mut bytes, &f.name);
            bytes.extend((f.segments.len() as u32).to_le_bytes());
            for seg in &f.segments {
                match seg {
                    SmartSegment::Metadata(text) => {
                        bytes.push(0);
                        write_str(&mut bytes, text);
                    }
                    SmartSegment::TagId(id) => {
                        bytes.push(1);
                        bytes.extend(id.to_le_bytes());
                    }
                }
            }
        }
        if bytes.len() > MAX_BYTES {
            return Err(LIMIT.into());
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err(LIMIT.into());
        }
        let mut r = Reader(
            bytes
                .strip_prefix(HEADER)
                .ok_or("Unsupported tag catalog file or version.")?,
        );
        let instance = u128::from_le_bytes(r.array()?);
        let revision = r.u64()?;
        let next_id = r.u64()?;
        let tag_count = r.count(MAX_TAGS)?;
        let mut tags = Vec::with_capacity(tag_count);
        for _ in 0..tag_count {
            let id = r.u64()?;
            let name = r.string(MAX_TAG_NAME_BYTES)?;
            let color = if r.flag()? {
                let rgb: [u8; 3] = r.array()?;
                Some(TagColor {
                    r: rgb[0],
                    g: rgb[1],
                    b: rgb[2],
                })
            } else {
                None
            };
            tags.push(Tag { id, name, color });
        }
        let binding_count = r.count(MAX_BINDINGS)?;
        let mut bindings = Vec::with_capacity(binding_count);
        for _ in 0..binding_count {
            let path = r.string(MAX_PATH_BYTES)?;
            let stamp = FileStamp {
                volume: r.u64()?,
                id: r.array()?,
                created: r.u64()?,
                modified: r.u64()?,
                size: r.u64()?,
                directory: r.flag()?,
            };
            let id_count = r.count(MAX_TAGS)?;
            let mut tag_ids = Vec::with_capacity(id_count);
            for _ in 0..id_count {
                tag_ids.push(r.u64()?);
            }
            bindings.push(TagBinding {
                path,
                stamp,
                tag_ids,
            });
        }
        let sf_count = r.count(MAX_SMART_FOLDERS)?;
        let mut smart_folders = Vec::with_capacity(sf_count);
        for _ in 0..sf_count {
            let id = r.u64()?;
            let name = r.string(256)?;
            let seg_count = r.count(64)?;
            let mut segments = Vec::with_capacity(seg_count);
            for _ in 0..seg_count {
                let kind = r.array::<1>()?[0];
                match kind {
                    0 => segments.push(SmartSegment::Metadata(r.string(4096)?)),
                    1 => segments.push(SmartSegment::TagId(r.u64()?)),
                    _ => return Err(INVALID.into()),
                }
            }
            smart_folders.push(TaggedSmartFolder { id, name, segments });
        }
        if !r.0.is_empty() {
            return Err(INVALID.into());
        }
        let catalog = Self {
            instance,
            revision,
            next_id,
            tags,
            bindings,
            smart_folders,
        };
        catalog.validate()?;
        Ok(catalog)
    }

    /// Snapshots existing bindings matching the given old `(path, stamp)` pairs
    /// before a rename or move runs.
    #[must_use]
    pub fn snapshot_for_paths(&self, items: &[(String, FileStamp)]) -> Vec<(String, FileStamp)> {
        items
            .iter()
            .filter(|(path, stamp)| {
                let target = fold_path(path);
                self.bindings
                    .iter()
                    .any(|b| fold_path(&b.path) == target && same_identity(b.stamp, *stamp))
            })
            .cloned()
            .collect()
    }

    /// Resolves bindings whose names match all requested positive tag names
    /// (case-insensitive intersection). Returns `(missing_tag_names, bindings)`.
    #[must_use]
    pub fn matching_tag_bindings<'a>(
        &'a self,
        names: &[String],
    ) -> (Vec<String>, Vec<&'a TagBinding>) {
        let mut required_ids = Vec::new();
        let mut missing = Vec::new();
        for raw in names {
            let folded = fold_tag(raw.trim());
            if let Some(tag) = self.tags.iter().find(|t| fold_tag(&t.name) == folded) {
                required_ids.push(tag.id);
            } else {
                missing.push(raw.clone());
            }
        }
        if !missing.is_empty() || required_ids.is_empty() {
            return (missing, Vec::new());
        }
        let matched = self
            .bindings
            .iter()
            .filter(|b| required_ids.iter().all(|id| b.tag_ids.contains(id)))
            .collect();
        (missing, matched)
    }

    #[must_use]
    pub fn tag_names_by_id(&self) -> HashMap<u64, &Tag> {
        self.tags.iter().map(|t| (t.id, t)).collect()
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (chunk, rest) = self.0.split_at_checked(N).ok_or(INVALID)?;
        self.0 = rest;
        chunk.try_into().map_err(|_| INVALID.into())
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn flag(&mut self) -> Result<bool, String> {
        match self.array::<1>()?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(INVALID.into()),
        }
    }
    fn count(&mut self, max: usize) -> Result<usize, String> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        if n > max {
            return Err(INVALID.into());
        }
        Ok(n)
    }
    fn string(&mut self, max: usize) -> Result<String, String> {
        let n = self.count(max)?;
        let (chunk, rest) = self.0.split_at_checked(n).ok_or(INVALID)?;
        self.0 = rest;
        std::str::from_utf8(chunk)
            .map(str::to_owned)
            .map_err(|_| INVALID.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(id: u8) -> FileStamp {
        FileStamp {
            volume: 1,
            id: [id; 16],
            created: 100 + id as u64,
            modified: 200,
            size: 10,
            directory: false,
        }
    }

    fn step(cat: TagCatalog, action: TagAction, id: u128) -> TagCatalog {
        let edit = cat.edit(action);
        cat.apply(edit, id).unwrap()
    }

    fn err_step(cat: &TagCatalog, action: TagAction, id: u128) {
        let edit = cat.edit(action);
        assert!(cat.clone().apply(edit, id).is_err());
    }

    #[test]
    fn rename_tag_keeps_bindings_and_file_names() {
        let cat = TagCatalog::default();
        let cat = step(
            cat,
            TagAction::CreateTag {
                name: "Work".into(),
                color: Some(TagColor {
                    r: 10,
                    g: 100,
                    b: 200,
                }),
            },
            42,
        );
        let cat = step(
            cat,
            TagAction::CreateTag {
                name: "Temp".into(),
                color: Some(TagColor {
                    r: 200,
                    g: 50,
                    b: 50,
                }),
            },
            42,
        );
        let work_id = cat.tags[0].id;
        let temp_id = cat.tags[1].id;
        let cat = step(
            cat,
            TagAction::Assign {
                path: r"C:\docs\a.txt".into(),
                stamp: stamp(1),
                tag_id: work_id,
            },
            42,
        );
        let cat = step(
            cat,
            TagAction::Assign {
                path: r"C:\docs\a.txt".into(),
                stamp: stamp(1),
                tag_id: temp_id,
            },
            42,
        );
        // Rename Work -> Needs review (quoted on query generation), delete Temp.
        let cat = step(
            cat,
            TagAction::RenameTag {
                tag_id: work_id,
                name: "  Needs review  ".into(),
            },
            42,
        );
        assert_eq!(cat.tags[0].name, "Needs review");
        assert_eq!(
            format_tag_clause(&cat.tags[0].name),
            r#"tag:"Needs review""#
        );
        let cat = step(cat, TagAction::DeleteTag { tag_id: temp_id }, 42);
        assert_eq!(cat.bindings.len(), 1);
        assert_eq!(cat.bindings[0].path, r"C:\docs\a.txt");
        assert_eq!(cat.bindings[0].tag_ids, vec![work_id]);
        // Validation rejects empty, duplicate-by-case, quotes, colons, control chars, >128 bytes.
        for bad in [
            "",
            "   ",
            "needs review",
            "bad\"name",
            "bad:name",
            "bad\nname",
            &"x".repeat(129),
        ] {
            err_step(
                &cat,
                TagAction::CreateTag {
                    name: bad.into(),
                    color: None,
                },
                42,
            );
        }
        // Round-trip encode/decode preserves catalog cleanly.
        let encoded = cat.encode().unwrap();
        assert_eq!(TagCatalog::decode(&encoded).unwrap(), cat);
        // Rejects corrupt and unknown version headers.
        assert!(TagCatalog::decode(b"FFTAG\0\x02").is_err());
        // Smart folders track tag renames and block on deletion; refuse content:.
        let cat = step(
            cat,
            TagAction::SaveSmartFolder {
                name: "Review PDFs".into(),
                segments: vec![
                    SmartSegment::TagId(work_id),
                    SmartSegment::Metadata("ext:pdf".into()),
                ],
            },
            42,
        );
        let sf_id = cat.smart_folders[0].id;
        assert_eq!(
            cat.render_smart_folder(sf_id).unwrap(),
            r#"tag:"Needs review" ext:pdf"#
        );
        err_step(
            &cat,
            TagAction::SaveSmartFolder {
                name: "Bad".into(),
                segments: vec![
                    SmartSegment::TagId(work_id),
                    SmartSegment::Metadata(r#"content:"secret""#.into()),
                ],
            },
            42,
        );
        let cat = step(cat, TagAction::DeleteTag { tag_id: work_id }, 42);
        assert!(cat.render_smart_folder(sf_id).is_err());
    }

    #[test]
    fn replacement_and_alias_do_not_inherit_tags() {
        let cat = TagCatalog::default();
        let cat = step(
            cat,
            TagAction::CreateTag {
                name: "Invoice".into(),
                color: None,
            },
            9,
        );
        let tag_id = cat.tags[0].id;
        // Missing identity cannot create a durable binding.
        let no_id = FileStamp {
            volume: 0,
            id: [0; 16],
            created: 0,
            modified: 0,
            size: 0,
            directory: false,
        };
        err_step(
            &cat,
            TagAction::Assign {
                path: r"C:\a.pdf".into(),
                stamp: no_id,
                tag_id,
            },
            9,
        );
        let cat = step(
            cat,
            TagAction::Assign {
                path: r"C:\a.pdf".into(),
                stamp: stamp(1),
                tag_id,
            },
            9,
        );
        let cat = step(
            cat,
            TagAction::Assign {
                path: r"C:\b.pdf".into(),
                stamp: stamp(2),
                tag_id,
            },
            9,
        );
        // Replacement at same path is refused without explicit relink/removal.
        err_step(
            &cat,
            TagAction::Assign {
                path: r"C:\a.pdf".into(),
                stamp: stamp(99),
                tag_id,
            },
            9,
        );
        // Simultaneous swap preserves each file's own binding.
        let swapped = step(
            cat.clone(),
            TagAction::Remap(vec![
                BindingRemap {
                    old_path: r"C:\a.pdf".into(),
                    new_path: r"C:\b.pdf".into(),
                    old_stamp: stamp(1),
                    new_stamp: stamp(1),
                },
                BindingRemap {
                    old_path: r"C:\b.pdf".into(),
                    new_path: r"C:\a.pdf".into(),
                    old_stamp: stamp(2),
                    new_stamp: stamp(2),
                },
            ]),
            9,
        );
        assert_eq!(
            swapped
                .bindings
                .iter()
                .find(|b| b.stamp.id == [1; 16])
                .unwrap()
                .path,
            r"C:\b.pdf"
        );
        // Stale writer after Clear cannot revive removed bindings.
        let stale = cat.edit(TagAction::Assign {
            path: r"C:\c.pdf".into(),
            stamp: stamp(3),
            tag_id,
        });
        let cleared = step(swapped, TagAction::Clear, 9);
        assert!(cleared.clone().apply(stale, 9).is_err());

        // Case-only rename updates casing cleanly; colliding case path is refused.
        let cat = step(
            cleared,
            TagAction::CreateTag {
                name: "Case".into(),
                color: None,
            },
            9,
        );
        let tid = cat.tags[0].id;
        let cat = step(
            cat,
            TagAction::Assign {
                path: r"C:\a.pdf".into(),
                stamp: stamp(5),
                tag_id: tid,
            },
            9,
        );
        // Same path in different case with different identity is treated as replacement.
        err_step(
            &cat,
            TagAction::Assign {
                path: r"C:\A.PDF".into(),
                stamp: stamp(6),
                tag_id: tid,
            },
            9,
        );
        // Case-only rename of the same identity succeeds.
        let recased = step(
            cat,
            TagAction::Remap(vec![BindingRemap {
                old_path: r"C:\a.pdf".into(),
                new_path: r"C:\A.PDF".into(),
                old_stamp: stamp(5),
                new_stamp: stamp(5),
            }]),
            9,
        );
        assert_eq!(recased.bindings[0].path, r"C:\A.PDF");
        // Move then undo restores original path.
        let moved = step(
            recased,
            TagAction::Remap(vec![BindingRemap {
                old_path: r"C:\A.PDF".into(),
                new_path: r"C:\moved\A.PDF".into(),
                old_stamp: stamp(5),
                new_stamp: stamp(5),
            }]),
            9,
        );
        let undone = step(
            moved,
            TagAction::Remap(vec![BindingRemap {
                old_path: r"C:\moved\A.PDF".into(),
                new_path: r"C:\A.PDF".into(),
                old_stamp: stamp(5),
                new_stamp: stamp(5),
            }]),
            9,
        );
        assert_eq!(undone.bindings[0].path, r"C:\A.PDF");
        // Rejects control characters in SmartSegment::Metadata.
        err_step(
            &undone,
            TagAction::SaveSmartFolder {
                name: "Ctrl".into(),
                segments: vec![
                    SmartSegment::TagId(tid),
                    SmartSegment::Metadata("ext:pdf\0".into()),
                ],
            },
            9,
        );
        // Enforce MAX_BINDINGS (10,000) ceiling.
        let mut full = undone;
        full.bindings.reserve(MAX_BINDINGS);
        for i in 1..MAX_BINDINGS {
            full.bindings.push(TagBinding {
                path: format!(r"C:\b\f{i:05}.txt"),
                stamp: FileStamp {
                    volume: 1,
                    id: (i as u128 + 100).to_le_bytes(),
                    created: 500 + i as u64,
                    modified: 600,
                    size: 1,
                    directory: false,
                },
                tag_ids: vec![tid],
            });
        }
        assert_eq!(full.bindings.len(), MAX_BINDINGS);
        assert!(full.encode().is_ok());
        err_step(
            &full,
            TagAction::Assign {
                path: r"C:\b\overflow.txt".into(),
                stamp: FileStamp {
                    volume: 1,
                    id: 999_999u128.to_le_bytes(),
                    created: 999_999,
                    modified: 999_999,
                    size: 1,
                    directory: false,
                },
                tag_id: tid,
            },
            9,
        );
    }
}
