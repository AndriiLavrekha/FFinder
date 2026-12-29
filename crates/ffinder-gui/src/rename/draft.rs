//! Exact ordered inputs. Inspection pins selection identities once. Rechecking
//! may resolve access errors, but cannot adopt a changed file at the same path.
use super::*;
use rules::{Compiled, Rules};

#[derive(Clone)]
pub(super) struct Item {
    pub source: String,
    pub expected: Option<FileStamp>,
    pub included: bool,
    pub alias: Option<String>,
    pub issue: Option<String>,
}

#[derive(Clone)]
pub(super) struct Draft {
    pub kind: ChangeKind,
    pub origin: &'static str,
    pub items: Vec<Item>,
    pub folder: String,
    pub rules: Rules,
}

#[derive(Default)]
pub(super) struct Preview {
    pub rows: Vec<ChangeRow>,
    pub inputs: Vec<ChangeInput>,
    pub skipped: Vec<ChangeRow>,
    pub errors: usize,
}

impl Draft {
    pub fn new(kind: ChangeKind, files: Vec<(String, Option<FileStamp>)>) -> Self {
        let origin = if files.is_empty() {
            "Local record"
        } else if files.iter().all(|(_, stamp)| stamp.is_some()) {
            "Shelf"
        } else {
            "Selection"
        };
        Self {
            kind,
            origin,
            folder: String::new(),
            rules: Rules::default(),
            items: files
                .into_iter()
                .map(|(path, expected)| Item {
                    source: path.replace('/', r"\"),
                    expected,
                    included: true,
                    alias: None,
                    issue: None,
                })
                .collect(),
        }
    }

    pub fn retry(kind: ChangeKind, row: &ChangeRow) -> Self {
        let mut draft = Self::new(kind, vec![(row.source.clone(), row.stamp)]);
        draft.origin = "Retry";
        if let Some((folder, name)) = row.destination.rsplit_once('\\') {
            draft.folder = format!(r"{folder}\");
            draft.items[0].alias = Some(name.into());
        }
        draft
    }

    pub fn inspect(mut self, host: &dyn FileActions, cancel: &AtomicBool) -> Result<Self, String> {
        for item in &mut self.items {
            if cancel.load(Ordering::Relaxed) {
                return Err("Inspection stopped.".into());
            }
            item.issue = match host.inspect(&item.source) {
                Ok(actual) if item.expected.is_some_and(|expected| expected != actual) => {
                    Some("File changed. Select it again to review the new file.".into())
                }
                Ok(stamp) => {
                    item.expected = Some(stamp);
                    None
                }
                Err(reason) => Some(reason),
            };
        }
        Ok(self)
    }

    pub fn build(&self, cancel: &AtomicBool) -> Result<Preview, String> {
        let rules = self.rules.compile()?;
        let mut preview = Preview::default();
        let mut destinations = std::collections::HashMap::new();
        let mut duplicates = std::collections::HashSet::new();
        for (index, item) in self.items.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Preview stopped.".into());
            }
            let mut row = ChangeRow {
                source: item.source.clone(),
                destination: String::new(),
                stamp: item.expected,
                blocked: None,
            };
            if !item.included {
                row.blocked = Some(
                    item.issue
                        .as_ref()
                        .map_or_else(|| "Skipped".into(), |reason| format!("Skipped. {reason}")),
                );
            } else {
                match self.destination(&rules, item, index) {
                    Err(e) => row.blocked = Some(e),
                    Ok(path) => {
                        if path != row.source
                            && let Some(previous) =
                                destinations.insert(crate::fold_name(&path), index)
                        {
                            duplicates.extend([index, previous]);
                        }
                        row.destination = path;
                    }
                }
            }
            preview.rows.push(row);
        }
        for index in duplicates {
            preview.rows[index].blocked = Some("Two outputs have the same name.".into());
        }
        // A skipped or blocked source still occupies its name. Walk the
        // reverse dependencies once. Closed cycles have no blocked seed.
        let mut occupied: Vec<_> = preview
            .rows
            .iter()
            .filter(|row| row.blocked.is_some() || row.destination == row.source)
            .map(|row| crate::fold_name(&row.source))
            .collect();
        while let Some(path) = occupied.pop() {
            if let Some(index) = destinations.remove(&path) {
                let row = &mut preview.rows[index];
                if row.blocked.is_none() {
                    row.blocked = Some(
                        "The destination is held by a skipped, unchanged or blocked item.".into(),
                    );
                    occupied.push(crate::fold_name(&row.source));
                }
            }
        }
        for (index, row) in preview.rows.iter_mut().enumerate() {
            if !self.items[index].included || row.destination == row.source {
                row.blocked.get_or_insert_with(|| "Unchanged".into());
                preview.skipped.push(row.clone());
            } else if row.blocked.is_some() {
                preview.errors += 1;
            } else {
                preview.inputs.push(ChangeInput {
                    source: row.source.clone(),
                    destination: row.destination.clone(),
                    expected: row.stamp,
                });
            }
        }
        Ok(preview)
    }

    fn destination(
        &self,
        rules: &Compiled<'_>,
        item: &Item,
        index: usize,
    ) -> Result<String, String> {
        if let Some(e) = &item.issue {
            return Err(e.clone());
        }
        let stamp = item.expected.ok_or("Check the original file first.")?;
        if stamp.directory && self.kind != ChangeKind::Copy {
            return Err(
                "Only Copy to supports folders. Skip this folder or choose Copy to.".into(),
            );
        }
        let (parent, leaf) = item
            .source
            .rsplit_once('\\')
            .ok_or("Expected a complete source path.")?;
        let name = match &item.alias {
            Some(name) => {
                validate_file_name(name)?;
                name.clone()
            }
            None => rules.name(leaf, index, stamp)?,
        };
        let folder = if self.kind == ChangeKind::Rename {
            parent.to_owned()
        } else {
            let folder = self.folder.replace('/', r"\");
            if !folder
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                || folder.as_bytes().get(1..3) != Some(br":\")
            {
                return Err("Enter a full local folder path, including the drive letter.".into());
            }
            folder.strip_suffix('\\').unwrap_or(&folder).to_owned()
        };
        let path = format!(r"{folder}\{name}");
        if path.encode_utf16().count() > 259 {
            return Err("Destination exceeds 259 UTF-16 units.".into());
        }
        Ok(path)
    }
}
