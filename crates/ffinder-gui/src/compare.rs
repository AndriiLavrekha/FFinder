//! Ordered file and folder comparison with byte verification, bounded text
//! diff, UTF-8 JSON report export (no-replace A4), and directional no-overwrite
//! copying (ADR 0013, ADR 0014).

use super::theme::{self, icon};
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

pub(super) const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_DIFF_LINES: usize = 20_000;
pub(super) const MAX_DIFF_STEPS: usize = 2_000_000;
pub(super) const MAX_VERIFY_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_COMPARE_ENTRIES: usize = 100_000;
const VERIFY_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CompareStatus {
    Equal,
    Unverified,
    Different,
    LeftOnly,
    RightOnly,
    TypeConflict,
    Unknown,
}

impl CompareStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Equal => "Equal",
            Self::Unverified => "Unverified",
            Self::Different => "Different",
            Self::LeftOnly => "Left only",
            Self::RightOnly => "Right only",
            Self::TypeConflict => "Type conflict",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CopyDirection {
    LeftToRight,
    RightToLeft,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CompareRow {
    pub rel_path: String,
    pub status: CompareStatus,
    pub left_stamp: Option<FileStamp>,
    pub right_stamp: Option<FileStamp>,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TextDiff {
    pub binary_or_too_large: Option<String>,
    pub inserted_lines: usize,
    pub removed_lines: usize,
    pub final_newline_changed: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct DiffHunk {
    pub left_line: usize,
    pub right_line: usize,
    pub lines: Vec<(char, String)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CompareResult {
    pub left_root: String,
    pub right_root: String,
    pub left_stamp: FileStamp,
    pub right_stamp: FileStamp,
    pub is_folders: bool,
    pub verification: &'static str,
    pub rows: Vec<CompareRow>,
    pub warnings: Vec<String>,
    pub bytes_verified: u64,
    pub text_diff: Option<TextDiff>,
}

impl CompareResult {
    fn can_copy_between_roots(&self) -> Result<(), &'static str> {
        if self.left_stamp.directory != self.right_stamp.directory {
            return Err("Cannot copy between a file and a folder.");
        }
        if self.is_folders {
            let l = fold_name(&windows_path(&self.left_root));
            let r = fold_name(&windows_path(&self.right_root));
            let l = l.trim_end_matches('\\');
            let r = r.trim_end_matches('\\');
            if l == r || l.starts_with(&format!("{r}\\")) || r.starts_with(&format!("{l}\\")) {
                return Err("Cannot copy between a folder and its descendant or itself.");
            }
        }
        Ok(())
    }
}

fn same_identity(a: FileStamp, b: FileStamp) -> bool {
    a.volume == b.volume && a.id == b.id && a.created == b.created && a.directory == b.directory
}

fn is_ancestor_or_same(a: &str, b: &str) -> bool {
    let la = fold_name(&windows_path(a));
    let lb = fold_name(&windows_path(b));
    let la = la.trim_end_matches('\\');
    let lb = lb.trim_end_matches('\\');
    la == lb || la.starts_with(&format!("{lb}\\")) || lb.starts_with(&format!("{la}\\"))
}

#[derive(Default)]
struct TreeListing {
    entries: BTreeMap<String, (String, FileStamp)>,
    ambiguous: HashSet<String>,
    uncertain_prefixes: Vec<String>,
    warnings: Vec<String>,
    complete: bool,
}

fn walk_local_side(
    host: &dyn FileActions,
    root: &Path,
    recurse: bool,
    exclusions: &[String],
    cancel: &AtomicBool,
) -> TreeListing {
    let mut out = TreeListing {
        complete: true,
        ..Default::default()
    };
    let rules = match ffinder_folder_index::parse_exclusions(exclusions) {
        Ok(r) => r,
        Err(e) => {
            out.complete = false;
            out.warnings.push(format!("Invalid exclusions: {e}"));
            return out;
        }
    };
    let mut stack = vec![(root.to_path_buf(), String::new(), 0usize)];
    'outer: while let Some((dir, rel_dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            out.complete = false;
            out.uncertain_prefixes.push(rel_dir);
            out.warnings.push("Enumeration cancelled.".into());
            break;
        }
        if depth > 64 {
            out.complete = false;
            out.uncertain_prefixes.push(rel_dir);
            out.warnings.push("Depth limit (64) reached.".into());
            continue;
        }
        let dir_str = windows_path(&dir.to_string_lossy());
        let names = match host.list_verified_dir(&dir_str, None) {
            Ok(it) => it,
            Err(_) => {
                out.complete = false;
                out.uncertain_prefixes.push(rel_dir);
                out.warnings
                    .push("A subfolder could not be read; missing status is uncertain.".into());
                continue;
            }
        };
        let mut dir_names = HashMap::<String, String>::new();
        for file_name in names {
            if cancel.load(Ordering::Relaxed) {
                out.complete = false;
                out.uncertain_prefixes.push(rel_dir.clone());
                out.warnings.push("Enumeration cancelled.".into());
                break;
            }
            if out.entries.len() >= MAX_COMPARE_ENTRIES {
                out.complete = false;
                out.uncertain_prefixes.push(rel_dir.clone());
                for (_, rem_rel, _) in stack.drain(..) {
                    out.uncertain_prefixes.push(fold_name(&rem_rel));
                }
                out.warnings
                    .push("Comparison entry limit (100,000) reached.".into());
                break 'outer;
            }
            let path = dir.join(&file_name);
            let rel = if rel_dir.is_empty() {
                file_name.clone()
            } else {
                format!("{rel_dir}\\{file_name}")
            };
            let rel_key = fold_name(&rel);
            if ffinder_folder_index::path_matches_exclusions(root, &path, &rules) {
                out.complete = false;
                out.uncertain_prefixes.push(rel_key);
                out.warnings
                    .push("Excluded entries omitted; absence cannot be proved there.".into());
                continue;
            }
            let path_str = windows_path(&path.to_string_lossy());
            let stamp = match host.inspect(&path_str) {
                Ok(s) => s,
                Err(_) => {
                    out.complete = false;
                    out.uncertain_prefixes.push(rel_key.clone());
                    out.ambiguous.insert(rel_key);
                    out.warnings
                        .push("An item could not be inspected and is marked Unknown.".into());
                    continue;
                }
            };
            let name_key = fold_name(&file_name);
            if let Some(prev) = dir_names.insert(name_key, rel_key.clone()) {
                out.ambiguous.insert(prev.clone());
                out.ambiguous.insert(rel_key.clone());
                out.uncertain_prefixes.push(prev);
                out.uncertain_prefixes.push(rel_key.clone());
                out.warnings
                    .push("Case-colliding names detected and marked Unknown.".into());
                continue;
            }
            if stamp.directory {
                out.entries.insert(rel_key, (rel.clone(), stamp));
                if recurse {
                    stack.push((path, rel, depth + 1));
                }
            } else {
                out.entries.insert(rel_key, (rel, stamp));
            }
        }
    }
    out.warnings.sort();
    out.warnings.dedup();
    out
}

fn under_uncertain(rel_key: &str, prefixes: &[String]) -> bool {
    prefixes
        .iter()
        .any(|p| p.is_empty() || rel_key == p || rel_key.starts_with(&format!("{p}\\")))
}

/// Streams bytes from both verified handles up to the shared job cap.
/// Never claims equality from size and timestamp alone.
fn verify_file_bytes(
    host: &dyn FileActions,
    left_path: &str,
    left_expected: FileStamp,
    right_path: &str,
    right_expected: FileStamp,
    budget: &AtomicU64,
    cancel: &AtomicBool,
) -> CompareStatus {
    if cancel.load(Ordering::Relaxed) {
        return CompareStatus::Unknown;
    }
    let (mut lf, ls) = match host.open_verified_read(left_path, Some(left_expected)) {
        Ok(pair) => pair,
        Err(_) => return CompareStatus::Unknown,
    };
    let (mut rf, rs) = match host.open_verified_read(right_path, Some(right_expected)) {
        Ok(pair) => pair,
        Err(_) => return CompareStatus::Unknown,
    };
    if ls.modified != left_expected.modified || rs.modified != right_expected.modified {
        return CompareStatus::Unknown;
    }
    if ls.size != rs.size {
        return CompareStatus::Different;
    }
    let mut lb = vec![0u8; VERIFY_CHUNK_BYTES];
    let mut rb = vec![0u8; VERIFY_CHUNK_BYTES];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return CompareStatus::Unknown;
        }
        let ln = match lf.read(&mut lb) {
            Ok(n) => n,
            Err(_) => return CompareStatus::Unknown,
        };
        if ln == 0 {
            match rf.read(&mut rb[..1]) {
                Ok(0) => break,
                Ok(_) => return CompareStatus::Different,
                Err(_) => return CompareStatus::Unknown,
            }
        }
        let mut rn_total = 0;
        while rn_total < ln {
            match rf.read(&mut rb[rn_total..ln]) {
                Ok(0) => return CompareStatus::Different,
                Ok(extra) => rn_total += extra,
                Err(_) => return CompareStatus::Unknown,
            }
        }
        if lb[..ln] != rb[..rn_total] {
            return CompareStatus::Different;
        }
        if budget.fetch_add(ln as u64, Ordering::Relaxed) + ln as u64 > MAX_VERIFY_BYTES {
            return CompareStatus::Unknown;
        }
    }
    let Ok(l_after) = host.stamp_open(&lf) else {
        return CompareStatus::Unknown;
    };
    let Ok(r_after) = host.stamp_open(&rf) else {
        return CompareStatus::Unknown;
    };
    if !same_identity(ls, l_after)
        || ls.modified != l_after.modified
        || !same_identity(rs, r_after)
        || rs.modified != r_after.modified
    {
        return CompareStatus::Unknown;
    }
    CompareStatus::Equal
}

fn read_text_for_diff(
    host: &dyn FileActions,
    path: &str,
    expected: FileStamp,
) -> Result<(Vec<String>, bool), String> {
    if expected.size > MAX_DIFF_BYTES as u64 {
        return Err("File exceeds 2 MiB text diff limit; using summary fallback.".into());
    }
    let (file, before) = host.open_verified_read(path, Some(expected))?;
    if before.modified != expected.modified {
        return Err("File changed before text diff read.".into());
    }
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_DIFF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read file for text diff.".to_owned())?;
    let after = host.stamp_open(&file)?;
    if !same_identity(before, after) || before.modified != after.modified {
        return Err("File changed during text diff read.".into());
    }
    if bytes.len() > MAX_DIFF_BYTES {
        return Err("File exceeds 2 MiB text diff limit; using summary fallback.".into());
    }
    if bytes.contains(&0) {
        return Err("Binary file detected; using binary summary fallback.".into());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "Non-UTF-8 file; using binary summary fallback.".to_owned())?;
    let trailing_nl = text.ends_with('\n');
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if lines.len() > MAX_DIFF_LINES {
        return Err("File exceeds 20,000-line diff limit; using summary fallback.".into());
    }
    Ok((lines, trailing_nl))
}

/// Bounded Myers-like prefix/suffix + LCS line diff capped at `MAX_DIFF_STEPS`.
pub(super) fn compute_text_diff(
    left_lines: &[String],
    left_nl: bool,
    right_lines: &[String],
    right_nl: bool,
) -> TextDiff {
    let mut diff = TextDiff {
        final_newline_changed: left_nl != right_nl,
        ..Default::default()
    };
    let mut prefix = 0usize;
    while prefix < left_lines.len()
        && prefix < right_lines.len()
        && left_lines[prefix] == right_lines[prefix]
    {
        prefix += 1;
    }
    let mut l_end = left_lines.len();
    let mut r_end = right_lines.len();
    while l_end > prefix && r_end > prefix && left_lines[l_end - 1] == right_lines[r_end - 1] {
        l_end -= 1;
        r_end -= 1;
    }
    let a = &left_lines[prefix..l_end];
    let b = &right_lines[prefix..r_end];
    let work = a.len().saturating_mul(b.len());
    if work > MAX_DIFF_STEPS {
        diff.binary_or_too_large = Some(format!(
            "Diff exceeded {MAX_DIFF_STEPS} work steps; showing summary fallback."
        ));
        diff.removed_lines = a.len();
        diff.inserted_lines = b.len();
        return diff;
    }
    if a.is_empty() && b.is_empty() {
        return diff;
    }
    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut i = 0;
    let mut j = 0;
    let mut hunk_lines = Vec::new();
    while i < m || j < n {
        if i < m && j < n && a[i] == b[j] {
            hunk_lines.push((' ', a[i].clone()));
            i += 1;
            j += 1;
        } else if i < m && (j == n || dp[i + 1][j] >= dp[i][j + 1]) {
            diff.removed_lines += 1;
            hunk_lines.push(('-', a[i].clone()));
            i += 1;
        } else {
            diff.inserted_lines += 1;
            hunk_lines.push(('+', b[j].clone()));
            j += 1;
        }
    }
    if !hunk_lines.is_empty() {
        diff.hunks.push(DiffHunk {
            left_line: prefix + 1,
            right_line: prefix + 1,
            lines: hunk_lines,
        });
    }
    diff
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compare_paths(
    host: &dyn FileActions,
    left_root: &str,
    right_root: &str,
    verify_bytes: bool,
    recurse: bool,
    exclusions: &[String],
    cancel: &AtomicBool,
) -> Result<CompareResult, String> {
    let left_norm = windows_path(left_root);
    let right_norm = windows_path(right_root);
    let left_stamp = host.inspect(&left_norm)?;
    let right_stamp = host.inspect(&right_norm)?;
    if left_stamp.directory != right_stamp.directory {
        return Ok(CompareResult {
            left_root: left_norm,
            right_root: right_norm,
            left_stamp,
            right_stamp,
            is_folders: false,
            verification: "none",
            rows: vec![CompareRow {
                rel_path: ".".into(),
                status: CompareStatus::TypeConflict,
                left_stamp: Some(left_stamp),
                right_stamp: Some(right_stamp),
                detail: "One side is a file and the other is a folder.".into(),
            }],
            warnings: vec!["Mixed file and folder comparison cannot copy.".into()],
            bytes_verified: 0,
            text_diff: None,
        });
    }

    let budget = AtomicU64::new(0);
    if !left_stamp.directory {
        let mut text_diff = None;
        let status = if verify_bytes {
            verify_file_bytes(
                host,
                &left_norm,
                left_stamp,
                &right_norm,
                right_stamp,
                &budget,
                cancel,
            )
        } else if left_stamp.size != right_stamp.size {
            CompareStatus::Different
        } else {
            // Same size and timestamp are NEVER reported Equal without byte verification.
            CompareStatus::Unverified
        };
        if matches!(
            status,
            CompareStatus::Different | CompareStatus::Unverified | CompareStatus::Equal
        ) {
            text_diff = match (
                read_text_for_diff(host, &left_norm, left_stamp),
                read_text_for_diff(host, &right_norm, right_stamp),
            ) {
                (Ok((ll, ln)), Ok((rl, rn))) => Some(compute_text_diff(&ll, ln, &rl, rn)),
                (Err(msg), _) | (_, Err(msg)) => Some(TextDiff {
                    binary_or_too_large: Some(msg),
                    ..Default::default()
                }),
            };
        }
        let detail = match status {
            CompareStatus::Unverified => "Size matches; bytes have not been verified yet.".into(),
            CompareStatus::Equal => "Verified identical byte-for-byte.".into(),
            CompareStatus::Different => "Contents differ.".into(),
            _ => String::new(),
        };
        return Ok(CompareResult {
            left_root: left_norm,
            right_root: right_norm,
            left_stamp,
            right_stamp,
            is_folders: false,
            verification: if verify_bytes { "bytes" } else { "metadata" },
            rows: vec![CompareRow {
                rel_path: display_name_from_path(left_root),
                status,
                left_stamp: Some(left_stamp),
                right_stamp: Some(right_stamp),
                detail,
            }],
            warnings: Vec::new(),
            bytes_verified: budget.load(Ordering::Relaxed),
            text_diff,
        });
    }

    // Folder comparison via direct A2 local enumeration.
    let left_tree = walk_local_side(host, Path::new(&left_norm), recurse, exclusions, cancel);
    let right_tree = walk_local_side(host, Path::new(&right_norm), recurse, exclusions, cancel);
    let mut warnings = Vec::new();
    warnings.extend(left_tree.warnings.clone());
    warnings.extend(right_tree.warnings.clone());
    if is_ancestor_or_same(&left_norm, &right_norm) {
        warnings
            .push("Folders overlap (ancestor/descendant or identical); copying is blocked.".into());
    }
    let mut keys: Vec<String> = left_tree
        .entries
        .keys()
        .chain(right_tree.entries.keys())
        .cloned()
        .collect();
    keys.sort();
    keys.dedup();
    let mut rows = Vec::new();
    for key in keys {
        let l_item = left_tree.entries.get(&key);
        let r_item = right_tree.entries.get(&key);
        if left_tree.ambiguous.contains(&key) || right_tree.ambiguous.contains(&key) {
            rows.push(CompareRow {
                rel_path: l_item
                    .or(r_item)
                    .map(|(p, _)| p.clone())
                    .unwrap_or_else(|| key.clone()),
                status: CompareStatus::Unknown,
                left_stamp: l_item.map(|(_, s)| *s),
                right_stamp: r_item.map(|(_, s)| *s),
                detail: "Ambiguous or unreadable entry.".into(),
            });
            continue;
        }
        let both_uncertain = under_uncertain(&key, &left_tree.uncertain_prefixes)
            || under_uncertain(&key, &right_tree.uncertain_prefixes);
        match (l_item, r_item) {
            (Some((lp, ls)), Some((_, rs))) => {
                let status = if ls.directory != rs.directory {
                    CompareStatus::TypeConflict
                } else if both_uncertain {
                    CompareStatus::Unknown
                } else if ls.directory {
                    // Never mark matching directories Equal; check child rows instead.
                    CompareStatus::Unverified
                } else if verify_bytes {
                    let l_abs = format!("{}\\{lp}", left_norm.trim_end_matches('\\'));
                    let r_abs = format!("{}\\{lp}", right_norm.trim_end_matches('\\'));
                    verify_file_bytes(host, &l_abs, *ls, &r_abs, *rs, &budget, cancel)
                } else if ls.size != rs.size {
                    CompareStatus::Different
                } else {
                    CompareStatus::Unverified
                };
                rows.push(CompareRow {
                    rel_path: lp.clone(),
                    status,
                    left_stamp: Some(*ls),
                    right_stamp: Some(*rs),
                    detail: match status {
                        CompareStatus::Unverified if ls.directory => {
                            "Folder present on both sides; compare child rows for contents.".into()
                        }
                        CompareStatus::Unverified => {
                            "Same size; click Verify bytes to confirm.".into()
                        }
                        CompareStatus::Unknown => "Uncertain, stopped, or hit 4 GiB cap.".into(),
                        _ => String::new(),
                    },
                });
            }
            (Some((lp, ls)), None) => {
                let uncertain =
                    !right_tree.complete || under_uncertain(&key, &right_tree.uncertain_prefixes);
                rows.push(CompareRow {
                    rel_path: lp.clone(),
                    status: if uncertain {
                        CompareStatus::Unknown
                    } else {
                        CompareStatus::LeftOnly
                    },
                    left_stamp: Some(*ls),
                    right_stamp: None,
                    detail: if uncertain {
                        "Right side was incomplete; cannot prove absence.".into()
                    } else {
                        String::new()
                    },
                });
            }
            (None, Some((rp, rs))) => {
                let uncertain =
                    !left_tree.complete || under_uncertain(&key, &left_tree.uncertain_prefixes);
                rows.push(CompareRow {
                    rel_path: rp.clone(),
                    status: if uncertain {
                        CompareStatus::Unknown
                    } else {
                        CompareStatus::RightOnly
                    },
                    left_stamp: None,
                    right_stamp: Some(*rs),
                    detail: if uncertain {
                        "Left side was incomplete; cannot prove absence.".into()
                    } else {
                        String::new()
                    },
                });
            }
            (None, None) => {}
        }
    }
    for prefix in left_tree
        .uncertain_prefixes
        .iter()
        .chain(&right_tree.uncertain_prefixes)
    {
        if !prefix.is_empty() && !rows.iter().any(|r| fold_name(&r.rel_path) == *prefix) {
            rows.push(CompareRow {
                rel_path: prefix.clone(),
                status: CompareStatus::Unknown,
                left_stamp: None,
                right_stamp: None,
                detail: "Unreadable or excluded subtree.".into(),
            });
        }
    }
    warnings.sort();
    warnings.dedup();
    Ok(CompareResult {
        left_root: left_norm,
        right_root: right_norm,
        left_stamp,
        right_stamp,
        is_folders: true,
        verification: if verify_bytes { "bytes" } else { "metadata" },
        rows,
        warnings,
        bytes_verified: budget.load(Ordering::Relaxed),
        text_diff: None,
    })
}

/// Copies a single reviewed difference row without ever overwriting the target.
/// Rechecks both roots' identity and source/target state before invoking A4/A6.
pub(super) fn copy_difference_no_overwrite(
    host: &dyn FileActions,
    result: &CompareResult,
    row: &CompareRow,
    direction: CopyDirection,
    new_sibling_name: Option<&str>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    result.can_copy_between_roots()?;
    let (src_root, dst_root, src_root_stamp, dst_root_stamp, src_stamp) = match direction {
        CopyDirection::LeftToRight => (
            &result.left_root,
            &result.right_root,
            result.left_stamp,
            result.right_stamp,
            row.left_stamp,
        ),
        CopyDirection::RightToLeft => (
            &result.right_root,
            &result.left_root,
            result.right_stamp,
            result.left_stamp,
            row.right_stamp,
        ),
    };
    let cur_src_root = host.inspect(src_root)?;
    let cur_dst_root = host.inspect(dst_root)?;
    if !same_identity(cur_src_root, src_root_stamp) || !same_identity(cur_dst_root, dst_root_stamp)
    {
        return Err("A compared root changed or was swapped. Re-compare first.".into());
    }
    let expected_src = src_stamp.ok_or("No source file on the selected side.")?;
    if expected_src.directory {
        return Err("Folder rows are not copied individually here.".into());
    }
    let (src_path, default_dst) = if result.is_folders {
        (
            format!("{}\\{}", src_root.trim_end_matches('\\'), row.rel_path),
            format!("{}\\{}", dst_root.trim_end_matches('\\'), row.rel_path),
        )
    } else {
        (src_root.clone(), dst_root.clone())
    };
    let cur_src = host.inspect(&src_path)?;
    if !same_identity(cur_src, expected_src) || cur_src.modified != expected_src.modified {
        return Err("The source file changed after comparison. Re-compare first.".into());
    }
    let destination = match row.status {
        CompareStatus::LeftOnly if direction == CopyDirection::LeftToRight => default_dst,
        CompareStatus::RightOnly if direction == CopyDirection::RightToLeft => default_dst,
        CompareStatus::Different => {
            let name = new_sibling_name
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("Different files require a new sibling name (no overwrite).")?;
            validate_file_name(name)?;
            let parent = Path::new(&default_dst)
                .parent()
                .ok_or("Missing destination folder.")?;
            let cand = windows_path(&parent.join(name).to_string_lossy());
            if fold_name(&cand) == fold_name(&default_dst) {
                return Err(
                    "Choose a different sibling name to preserve the existing file.".into(),
                );
            }
            cand
        }
        _ => return Err("This row is not eligible for directional copy.".into()),
    };
    if host.inspect(&destination).is_ok() {
        return Err("Destination already exists. Overwrite is disabled.".into());
    }
    let input = ChangeInput {
        source: src_path,
        destination: destination.clone(),
        expected: Some(expected_src),
    };
    let plan = host.preview_changes(ChangeKind::Copy, &[input], &[], cancel)?;
    if plan.rows.len() != 1 || plan.rows.iter().any(|r| r.blocked.is_some()) {
        return Err("Copy review blocked this destination. Refresh comparison.".into());
    }
    let report = host.apply_changes(&plan, cancel)?;
    if report.rows.len() != 1 || report.rows.iter().any(|r| r.blocked.is_some()) || report.pending {
        return Err("Copy did not complete cleanly. Review recovery.".into());
    }
    Ok(destination)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Builds a safe UTF-8 JSON report containing relative paths, labels, time,
/// verification level, and omissions — excluding absolute root paths, raw OS
/// errors, and file contents.
pub(super) fn render_json_report(
    result: &CompareResult,
    left_label: &str,
    right_label: &str,
    generated_utc: &str,
) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "  \"left_label\": {},", json_escape(left_label));
    let _ = writeln!(out, "  \"right_label\": {},", json_escape(right_label));
    let _ = writeln!(out, "  \"generated_utc\": {},", json_escape(generated_utc));
    let _ = writeln!(
        out,
        "  \"verification\": {},",
        json_escape(result.verification)
    );
    let _ = writeln!(out, "  \"bytes_verified\": {},", result.bytes_verified);
    let _ = writeln!(out, "  \"warnings\": [");
    for (i, w) in result.warnings.iter().enumerate() {
        let comma = if i + 1 < result.warnings.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(out, "    {}{comma}", json_escape(w));
    }
    let _ = writeln!(out, "  ],");
    let _ = writeln!(out, "  \"rows\": [");
    for (i, row) in result.rows.iter().enumerate() {
        let comma = if i + 1 < result.rows.len() { "," } else { "" };
        let _ = writeln!(
            out,
            "    {{\"relative_path\": {}, \"status\": {}}}{comma}",
            json_escape(&row.rel_path),
            json_escape(row.status.label())
        );
    }
    let _ = writeln!(out, "  ]");
    let _ = write!(out, "}}");
    out
}

type CompareJob = (
    u64,
    Arc<AtomicBool>,
    Receiver<Result<CompareResult, String>>,
);
type CompareCopyJob = (
    u64,
    Arc<AtomicBool>,
    Receiver<Result<(String, Option<CompareResult>), String>>,
);

#[derive(Default)]
pub(super) struct CompareState {
    open: bool,
    generation: u64,
    left_path: String,
    right_path: String,
    left_label: String,
    right_label: String,
    recurse: bool,
    filter: Option<CompareStatus>,
    result: Option<CompareResult>,
    hunk_index: usize,
    sibling_name: String,
    report_path: String,
    job: Option<CompareJob>,
    copy_job: Option<CompareCopyJob>,
    copy_notice: Option<String>,
    issue: Option<String>,
}

impl CompareState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some((_, cancel, _)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel, _)) = self.copy_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.result = None;
        self.copy_notice = None;
    }

    pub(super) fn swap(&mut self) {
        std::mem::swap(&mut self.left_path, &mut self.right_path);
        std::mem::swap(&mut self.left_label, &mut self.right_label);
        self.invalidate();
    }
}

impl FFinderGuiApp {
    pub(super) fn open_compare(&mut self, left: Option<String>, right: Option<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Compare needs Windows file actions.".into());
            return;
        }
        self.compare.invalidate();
        self.compare.open = true;
        self.compare.left_label = "Left".into();
        self.compare.right_label = "Right".into();
        self.compare.recurse = true;
        self.compare.filter = None;
        self.compare.issue = None;
        self.compare.hunk_index = 0;
        if let Some(l) = left {
            self.compare.left_path = windows_path(&l);
        }
        if let Some(r) = right {
            self.compare.right_path = windows_path(&r);
        } else {
            let shelf = self.shelf.current_items();
            if self.compare.left_path.is_empty() && !shelf.is_empty() {
                self.compare.left_path = shelf[0].0.clone();
            }
            if self.compare.right_path.is_empty() && shelf.len() >= 2 {
                self.compare.right_path = shelf[1].0.clone();
            }
        }
    }

    pub(super) fn drive_compare(&mut self, ctx: &egui::Context) {
        if let Some((gen_id, _, rx)) = &self.compare.job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.compare.generation;
                    self.compare.job = None;
                    if matches {
                        match res {
                            Ok(r) => {
                                self.compare.result = Some(r);
                                self.compare.issue = None;
                                self.compare.hunk_index = 0;
                            }
                            Err(err) => self.compare.issue = Some(err),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.compare.job = None;
                    self.compare.issue = Some("Comparison stopped.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((gen_id, _, rx)) = &self.compare.copy_job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.compare.generation;
                    self.compare.copy_job = None;
                    if matches {
                        match res {
                            Ok((dest, refreshed)) => {
                                self.compare.copy_notice =
                                    Some(format!("Copied safely to {dest}."));
                                self.compare.issue = None;
                                if let Some(r) = refreshed {
                                    self.compare.result = Some(r);
                                }
                            }
                            Err(err) => self.compare.issue = Some(err),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.compare.copy_job = None;
                    self.compare.issue = Some("Copy operation stopped.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.compare.open {
            return;
        }
        let mut close = false;
        let mut run_compare: Option<bool> = None;
        let mut do_copy: Option<(CompareRow, CopyDirection)> = None;
        let mut export_report = false;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("compare_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 720.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Compare"), "Compare");
                close = ui.button("Close").clicked();
            });
            egui::ScrollArea::vertical()
                .id_salt("compare_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.compare.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.compare.copy_notice {
                        ui.label(notice);
                    }
                    let busy = self.compare.job.is_some() || self.compare.copy_job.is_some();
                    let mut edited_inputs = false;
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(&self.compare.left_label);
                            edited_inputs |= accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.compare.left_path)
                                        .id_salt("compare_left")
                                        .desired_width(220.0),
                                ),
                                "Left path",
                            )
                            .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(&self.compare.right_label);
                            edited_inputs |= accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.compare.right_path)
                                        .id_salt("compare_right")
                                        .desired_width(220.0),
                                ),
                                "Right path",
                            )
                            .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            edited_inputs |= ui
                                .checkbox(&mut self.compare.recurse, "Include subfolders")
                                .changed();
                            if ui.button("Swap").clicked() {
                                self.compare.swap();
                            }
                            if ui.button("Compare").clicked() {
                                run_compare = Some(false);
                            }
                            if ui.button("Verify bytes").clicked() {
                                run_compare = Some(true);
                            }
                        });
                    });
                    if edited_inputs {
                        self.compare.invalidate();
                    }
                    if busy {
                        ui.spinner();
                    }
                    if let Some(result) = &self.compare.result {
                        ui.separator();
                        ui.label(format!(
                            "{} item(s) · verification: {} · {} verified",
                            result.rows.len(),
                            result.verification,
                            size_text(result.bytes_verified)
                        ));
                        for w in &result.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .selectable_label(self.compare.filter.is_none(), "All")
                                .clicked()
                            {
                                self.compare.filter = None;
                            }
                            for st in [
                                CompareStatus::Different,
                                CompareStatus::Unverified,
                                CompareStatus::LeftOnly,
                                CompareStatus::RightOnly,
                                CompareStatus::Unknown,
                                CompareStatus::Equal,
                            ] {
                                if ui
                                    .selectable_label(self.compare.filter == Some(st), st.label())
                                    .clicked()
                                {
                                    self.compare.filter = Some(st);
                                }
                            }
                        });
                        if let Some(diff) = &result.text_diff {
                            ui.separator();
                            if let Some(fallback) = &diff.binary_or_too_large {
                                ui.weak(fallback);
                            } else {
                                ui.label(format!(
                                    "+{} / -{} lines{}",
                                    diff.inserted_lines,
                                    diff.removed_lines,
                                    if diff.final_newline_changed {
                                        " · final newline changed"
                                    } else {
                                        ""
                                    }
                                ));
                                if !diff.hunks.is_empty() {
                                    ui.horizontal(|ui| {
                                        if ui.button("Previous hunk").clicked() {
                                            self.compare.hunk_index =
                                                self.compare.hunk_index.saturating_sub(1);
                                        }
                                        if ui.button("Next hunk").clicked() {
                                            self.compare.hunk_index = (self.compare.hunk_index + 1)
                                                .min(diff.hunks.len() - 1);
                                        }
                                    });
                                    let hunk = &diff.hunks
                                        [self.compare.hunk_index.min(diff.hunks.len() - 1)];
                                    for (sig, line) in hunk.lines.iter().take(40) {
                                        ui.monospace(format!("{sig}{line}"));
                                    }
                                }
                            }
                        }
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.compare.sibling_name)
                                        .hint_text("New name for Different copy")
                                        .desired_width(180.0),
                                ),
                                "New sibling name",
                            );
                        });
                        for row in result
                            .rows
                            .iter()
                            .filter(|r| self.compare.filter.is_none_or(|f| r.status == f))
                            .take(200)
                        {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(theme::strong(&row.rel_path));
                                ui.weak(row.status.label());
                                if !row.detail.is_empty() {
                                    ui.weak(&row.detail);
                                }
                                if !busy
                                    && matches!(
                                        row.status,
                                        CompareStatus::LeftOnly | CompareStatus::Different
                                    )
                                    && !row.left_stamp.is_some_and(|s| s.directory)
                                    && result.can_copy_between_roots().is_ok()
                                    && ui.button("Copy L→R").clicked()
                                {
                                    do_copy = Some((row.clone(), CopyDirection::LeftToRight));
                                }
                                if !busy
                                    && matches!(
                                        row.status,
                                        CompareStatus::RightOnly | CompareStatus::Different
                                    )
                                    && !row.right_stamp.is_some_and(|s| s.directory)
                                    && result.can_copy_between_roots().is_ok()
                                    && ui.button("Copy R→L").clicked()
                                {
                                    do_copy = Some((row.clone(), CopyDirection::RightToLeft));
                                }
                            });
                        }
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.compare.report_path)
                                        .hint_text(r"C:\Reports\compare.json")
                                        .desired_width(200.0),
                                ),
                                "JSON report path",
                            );
                            if ui
                                .add_enabled(
                                    !self.compare.report_path.trim().is_empty(),
                                    egui::Button::new("Export JSON report"),
                                )
                                .clicked()
                            {
                                export_report = true;
                            }
                        });
                    }
                });
        });
        if close || modal.should_close() {
            self.compare.invalidate();
            self.compare.open = false;
            return;
        }
        if let Some(verify) = run_compare {
            let Some(host) = self.file_actions.clone() else {
                return;
            };
            let gen_id = self.compare.generation;
            let left = self.compare.left_path.clone();
            let right = self.compare.right_path.clone();
            let recurse = self.compare.recurse;
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            match std::thread::Builder::new()
                .name("compare".into())
                .spawn(move || {
                    let res = compare_paths(&*host, &left, &right, verify, recurse, &[], &flag);
                    let _ = tx.send(res);
                }) {
                Ok(_) => self.compare.job = Some((gen_id, cancel, rx)),
                Err(_) => self.compare.issue = Some("Could not start comparison worker.".into()),
            }
        }
        if let Some((row, direction)) = do_copy
            && let Some(host) = self.file_actions.clone()
            && let Some(result) = self.compare.result.clone()
        {
            let gen_id = self.compare.generation;
            let sib = self.compare.sibling_name.clone();
            let recurse = self.compare.recurse;
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            match std::thread::Builder::new()
                .name("compare-copy".into())
                .spawn(move || {
                    let res = copy_difference_no_overwrite(
                        &*host,
                        &result,
                        &row,
                        direction,
                        (!sib.trim().is_empty()).then_some(sib.as_str()),
                        &flag,
                    )
                    .map(|dest| {
                        let refreshed = compare_paths(
                            &*host,
                            &result.left_root,
                            &result.right_root,
                            result.verification == "bytes",
                            recurse,
                            &[],
                            &flag,
                        )
                        .ok();
                        (dest, refreshed)
                    });
                    let _ = tx.send(res);
                }) {
                Ok(_) => self.compare.copy_job = Some((gen_id, cancel, rx)),
                Err(_) => self.compare.issue = Some("Could not start copy worker.".into()),
            }
        }
        if export_report
            && let Some(host) = self.file_actions.clone()
            && let Some(result) = &self.compare.result
        {
            let stamp = chrono::Utc::now().to_rfc3339();
            let json = render_json_report(
                result,
                &self.compare.left_label,
                &self.compare.right_label,
                &stamp,
            );
            match host.write_new_report(self.compare.report_path.trim(), json.as_bytes()) {
                Ok(()) => {
                    self.compare.copy_notice = Some("JSON report exported.".into());
                    self.compare.issue = None;
                }
                Err(err) => self.compare.issue = Some(err),
            }
        }
        let _ = icon::COPY;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeCompareHost {
        files: Mutex<HashMap<String, (FileStamp, Vec<u8>)>>,
        handles: Mutex<HashMap<usize, FileStamp>>,
        reports: Mutex<HashMap<String, Vec<u8>>>,
        deny: Mutex<HashSet<String>>,
    }

    impl FakeCompareHost {
        fn new() -> Self {
            Self {
                files: Mutex::new(HashMap::new()),
                handles: Mutex::new(HashMap::new()),
                reports: Mutex::new(HashMap::new()),
                deny: Mutex::new(HashSet::new()),
            }
        }
        fn put(&self, path: &str, id: u8, bytes: &[u8]) -> FileStamp {
            let s = FileStamp {
                volume: 1,
                id: [id; 16],
                created: 100,
                modified: 200,
                size: bytes.len() as u64,
                directory: false,
            };
            self.files
                .lock()
                .unwrap()
                .insert(windows_path(path), (s, bytes.to_vec()));
            s
        }
        fn put_dir(&self, path: &str, id: u8) -> FileStamp {
            let s = FileStamp {
                volume: 1,
                id: [id; 16],
                created: 100,
                modified: 200,
                size: 0,
                directory: true,
            };
            self.files
                .lock()
                .unwrap()
                .insert(windows_path(path), (s, Vec::new()));
            s
        }
    }

    impl FileActions for FakeCompareHost {
        fn copy(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn drag(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn seen(&self, _: &str) -> Result<crate::Seen, String> {
            Ok(None)
        }
        fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
            Ok(())
        }
        fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
            Err("none".into())
        }
        fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
            None
        }
        fn inspect(&self, path: &str) -> Result<FileStamp, String> {
            let p = windows_path(path);
            if self.deny.lock().unwrap().contains(&fold_name(&p)) {
                return Err("Access denied".into());
            }
            self.files
                .lock()
                .unwrap()
                .iter()
                .find(|(k, _)| fold_name(k) == fold_name(&p))
                .map(|(_, (s, _))| *s)
                .ok_or_else(|| "missing".into())
        }
        fn open_verified_read(
            &self,
            path: &str,
            _: Option<FileStamp>,
        ) -> Result<(std::fs::File, FileStamp), String> {
            let p = windows_path(path);
            let data = self
                .files
                .lock()
                .unwrap()
                .iter()
                .find(|(k, _)| fold_name(k) == fold_name(&p))
                .map(|(_, (s, b))| (*s, b.clone()))
                .ok_or_else(|| "missing".to_owned())?;
            let mut tmp = tempfile::tempfile().unwrap();
            use std::io::{Seek, Write};
            use std::os::windows::io::AsRawHandle;
            tmp.write_all(&data.1).unwrap();
            tmp.rewind().unwrap();
            self.handles
                .lock()
                .unwrap()
                .insert(tmp.as_raw_handle() as usize, data.0);
            Ok((tmp, data.0))
        }
        fn stamp_open(&self, file: &std::fs::File) -> Result<FileStamp, String> {
            use std::os::windows::io::AsRawHandle;
            self.handles
                .lock()
                .unwrap()
                .get(&(file.as_raw_handle() as usize))
                .copied()
                .ok_or_else(|| "changed".into())
        }
        fn preview_changes(
            &self,
            kind: ChangeKind,
            inputs: &[ChangeInput],
            _: &[RootExclusions],
            _: &AtomicBool,
        ) -> Result<ChangePlan, String> {
            Ok(ChangePlan {
                id: 1,
                kind,
                snapshot: Vec::new(),
                rows: inputs
                    .iter()
                    .map(|i| ChangeRow {
                        source: i.source.clone(),
                        destination: i.destination.clone(),
                        stamp: i.expected,
                        blocked: None,
                    })
                    .collect(),
                excluded: Vec::new(),
                excluded_count: 0,
                exclusion_warnings: Vec::new(),
            })
        }
        fn apply_changes(&self, plan: &ChangePlan, _: &AtomicBool) -> Result<ChangeReport, String> {
            let mut map = self.files.lock().unwrap();
            for row in &plan.rows {
                let bytes = map
                    .iter()
                    .find(|(k, _)| fold_name(k) == fold_name(&row.source))
                    .map(|(_, (_, b))| b.clone())
                    .ok_or("missing source")?;
                if map
                    .keys()
                    .any(|k| fold_name(k) == fold_name(&row.destination))
                {
                    return Err("Destination already exists.".into());
                }
                map.insert(
                    row.destination.clone(),
                    (
                        FileStamp {
                            volume: 1,
                            id: [99; 16],
                            created: 300,
                            modified: 300,
                            size: bytes.len() as u64,
                            directory: false,
                        },
                        bytes,
                    ),
                );
            }
            Ok(ChangeReport {
                pending: false,
                message: String::new(),
                rows: plan.rows.clone(),
            })
        }
        fn write_new_report(&self, destination: &str, bytes: &[u8]) -> Result<(), String> {
            let mut reports = self.reports.lock().unwrap();
            if reports.contains_key(destination) {
                return Err("Destination already exists.".into());
            }
            reports.insert(destination.into(), bytes.to_vec());
            Ok(())
        }
    }

    #[test]
    fn same_size_and_time_are_not_verified_equal() {
        let host = FakeCompareHost::new();
        host.put(r"C:\cmp\a.txt", 1, b"hello\n");
        host.put(r"C:\cmp\b.txt", 2, b"hellX\n");
        host.put(r"C:\cmp\c.txt", 3, b"hello\n");
        let cancel = AtomicBool::new(false);
        // Without byte verification: same size+time => Unverified, NOT Equal.
        let meta_res = compare_paths(
            &host,
            r"C:\cmp\a.txt",
            r"C:\cmp\b.txt",
            false,
            false,
            &[],
            &cancel,
        )
        .unwrap();
        assert_eq!(meta_res.rows[0].status, CompareStatus::Unverified);
        // With byte verification: detects final byte difference.
        let diff_res = compare_paths(
            &host,
            r"C:\cmp\a.txt",
            r"C:\cmp\b.txt",
            true,
            false,
            &[],
            &cancel,
        )
        .unwrap();
        assert_eq!(diff_res.rows[0].status, CompareStatus::Different);
        // Matching pair verifies Equal.
        let eq_res = compare_paths(
            &host,
            r"C:\cmp\a.txt",
            r"C:\cmp\c.txt",
            true,
            false,
            &[],
            &cancel,
        )
        .unwrap();
        assert_eq!(eq_res.rows[0].status, CompareStatus::Equal);
        // Final newline change counted properly in text diff.
        let d = compute_text_diff(&["one".into()], true, &["one".into()], false);
        assert!(d.final_newline_changed);
        // Mixed kinds cannot copy.
        host.put_dir(r"C:\cmp\dir", 4);
        let mixed = compare_paths(
            &host,
            r"C:\cmp\a.txt",
            r"C:\cmp\dir",
            false,
            false,
            &[],
            &cancel,
        )
        .unwrap();
        assert_eq!(mixed.rows[0].status, CompareStatus::TypeConflict);
        assert!(mixed.can_copy_between_roots().is_err());
        // Denied child in folder comparison is Unknown, never Missing.
        let left_dir = tempfile::tempdir().unwrap();
        let right_dir = tempfile::tempdir().unwrap();
        std::fs::write(left_dir.path().join("only_left.txt"), b"x").unwrap();
        std::fs::write(right_dir.path().join("denied.txt"), b"y").unwrap();
        let l_str = windows_path(&left_dir.path().to_string_lossy());
        let r_str = windows_path(&right_dir.path().to_string_lossy());
        host.put_dir(&l_str, 10);
        host.put_dir(&r_str, 11);
        host.put(&format!("{l_str}\\only_left.txt"), 12, b"x");
        host.deny
            .lock()
            .unwrap()
            .insert(fold_name(&format!("{r_str}\\denied.txt")));
        let folder_res = compare_paths(&host, &l_str, &r_str, false, true, &[], &cancel).unwrap();
        assert!(
            folder_res
                .rows
                .iter()
                .all(|r| r.status != CompareStatus::LeftOnly),
            "incomplete right side must never claim LeftOnly: {:?}",
            folder_res.rows
        );
        // JSON report escapes Unicode/quotes/control chars and excludes absolute root paths.
        let json = render_json_report(&folder_res, "L\"1\n", "R\\2\u{01}", "2026-12-30T00:00:00Z");
        assert!(!json.contains(&l_str), "must omit absolute root path");
        assert!(!json.contains(&r_str), "must omit absolute root path");
        assert!(json.contains("\\\"1\\n"));
        assert!(json.contains("\\u0001"));
        host.write_new_report(r"C:\out\r.json", json.as_bytes())
            .unwrap();
        assert!(
            host.write_new_report(r"C:\out\r.json", b"overwrite")
                .is_err()
        );
    }

    #[test]
    fn copy_rechecks_both_sides_after_swap() {
        let host = FakeCompareHost::new();
        host.put(r"C:\l\a.txt", 1, b"left");
        host.put(r"C:\r\a.txt", 2, b"right");
        let cancel = AtomicBool::new(false);
        let cmp = compare_paths(
            &host,
            r"C:\l\a.txt",
            r"C:\r\a.txt",
            true,
            false,
            &[],
            &cancel,
        )
        .unwrap();
        assert_eq!(cmp.rows[0].status, CompareStatus::Different);
        // Refuses overwrite without a distinct sibling name.
        assert!(
            copy_difference_no_overwrite(
                &host,
                &cmp,
                &cmp.rows[0],
                CopyDirection::LeftToRight,
                None,
                &cancel,
            )
            .is_err()
        );
        assert!(
            copy_difference_no_overwrite(
                &host,
                &cmp,
                &cmp.rows[0],
                CopyDirection::LeftToRight,
                Some("a.txt"),
                &cancel,
            )
            .is_err()
        );
        // Valid sibling copy succeeds cleanly without altering original.
        let created = copy_difference_no_overwrite(
            &host,
            &cmp,
            &cmp.rows[0],
            CopyDirection::LeftToRight,
            Some("a-from-left.txt"),
            &cancel,
        )
        .unwrap();
        assert_eq!(created, r"C:\r\a-from-left.txt");
        // Second copy to the same sibling fails (no overwrite).
        assert!(
            copy_difference_no_overwrite(
                &host,
                &cmp,
                &cmp.rows[0],
                CopyDirection::LeftToRight,
                Some("a-from-left.txt"),
                &cancel,
            )
            .is_err()
        );
        // After source changes, stale comparison cannot copy.
        host.put(r"C:\l\a.txt", 55, b"replaced");
        assert!(
            copy_difference_no_overwrite(
                &host,
                &cmp,
                &cmp.rows[0],
                CopyDirection::LeftToRight,
                Some("a-again.txt"),
                &cancel,
            )
            .is_err()
        );
        // Ancestor-descendant folder pair cannot copy.
        let ldir = host.put_dir(r"C:\root", 20);
        let rdir = host.put_dir(r"C:\root\sub", 21);
        let overlap = CompareResult {
            left_root: r"C:\root".into(),
            right_root: r"C:\root\sub".into(),
            left_stamp: ldir,
            right_stamp: rdir,
            is_folders: true,
            verification: "metadata",
            rows: Vec::new(),
            warnings: Vec::new(),
            bytes_verified: 0,
            text_diff: None,
        };
        assert!(overlap.can_copy_between_roots().is_err());
    }

    #[test]
    fn compare_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(FakeCompareHost::new()));
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 360.0),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            app.open_compare(Some(r"C:\a.txt".into()), Some(r"C:\b.txt".into()));
            let mut nodes = std::collections::BTreeMap::new();
            for _ in 0..3 {
                if let Some(update) = ctx
                    .run(input.clone(), |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                {
                    for (id, node) in update.nodes {
                        nodes.insert(id, node);
                    }
                }
            }
            for label in ["Compare", "Close", "Left path", "Right path"] {
                let bounds = nodes
                    .values()
                    .find(|n| {
                        (n.label() == Some(label) || n.value() == Some(label))
                            && n.bounds().is_some()
                    })
                    .unwrap_or_else(|| panic!("missing {label} at scale {scale}"))
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.x1 <= 480.0
                        && bounds.y0 >= 0.0
                        && bounds.y1 <= 360.0,
                    "{label}: {bounds:?} at scale {scale}"
                );
            }
        }
    }
}
