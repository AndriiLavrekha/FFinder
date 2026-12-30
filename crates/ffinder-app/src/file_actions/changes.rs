//! Preflight snapshots, explicit recovery and no-replace application.
//! No lock or OS handle is held while a user reviews a plan.
use super::{
    TrustedStore,
    checked::{self, Item},
    copy,
    recovery::{self, Entry, Record, Step},
};
use ffinder_folder_index::{FolderRule, parse_exclusions, path_matches_exclusions};
use ffinder_gui::{
    ChangeInput, ChangeKind, ChangePlan, ChangeReport, ChangeRow, FileStamp, RootExclusions,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_READ, FILE_WRITE_ATTRIBUTES};

const CHANGED: &str = "An item, parent folder or review changed. Preview again.";
const OCCUPIED: &str = "The destination is occupied. Choose another name.";
const TOO_LONG: &str = "The folder path is too long for a temporary name.";
const LIMIT: &str = "Choose up to 1,000 items, 10,000 expanded entries and 64 directory levels.";

fn running(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Cancelled.".into())
    } else {
        Ok(())
    }
}

fn parent(path: &Path) -> Result<&Path, String> {
    path.parent().ok_or("Missing parent.".into())
}
fn directory(pins: &[File]) -> Result<FileStamp, String> {
    let s = checked::stamp(pins.last().ok_or("Missing parent.")?)?;
    // A sibling may be created while we hold a directory open.
    Ok(FileStamp {
        size: 0,
        modified: 0,
        ..s
    })
}
fn verify(pins: &[File], expected: FileStamp) -> Result<(), String> {
    if checked::same_object(directory(pins)?, expected) {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}
fn key(stamp: FileStamp) -> (u64, [u8; 16]) {
    (stamp.volume, stamp.id)
}
fn row(e: &Entry) -> ChangeRow {
    ChangeRow {
        source: e.source.clone(),
        destination: e.destination.clone(),
        stamp: Some(e.stamp),
        blocked: None,
    }
}

fn checked_input(
    input: &ChangeInput,
    kind: ChangeKind,
    root: bool,
) -> Result<(Entry, Item), String> {
    let from = Path::new(&input.source);
    let to = Path::new(&input.destination);
    checked::user_path(to, false)?;
    let copying = kind == ChangeKind::Copy;
    let item = checked::item(
        from,
        if copying { FILE_GENERIC_READ } else { DELETE },
        false,
    )?;
    if input.expected.is_some_and(|s| s != item.stamp) {
        return Err(CHANGED.into());
    }
    if item.stamp.directory {
        if copying {
            copy::check_directory_streams(&item.file)?;
        }
        if !copying {
            return Err("Only files can be moved or renamed. Copy the folder instead.".into());
        }
    } else {
        checked::unique(&item.file)?;
        if copying {
            copy::check_streams(&item.file)?;
            let temporary = parent(to)?.join(format!(".ffinder-{:032x}.tmp", 0));
            checked::path_text(&temporary).map_err(|_| TOO_LONG)?;
        }
    }
    let from_parent = directory(&item.parents)?;
    let to_parent = if root {
        let pins = checked::pin_directory(parent(to)?)?;
        let target = directory(&pins)?;
        if !copying && target.volume != item.stamp.volume {
            return Err("Choose Copy to for a different volume.".into());
        }
        if kind == ChangeKind::Rename && parent(from)? != parent(to)? {
            return Err("Rename cannot change the folder.".into());
        }
        if copying && checked::occupant(to)?.is_some() {
            return Err(OCCUPIED.into());
        }
        Some(target)
    } else {
        None
    };
    if from == to {
        return Err("The name is unchanged.".into());
    }
    Ok((
        Entry {
            source: input.source.clone(),
            destination: input.destination.clone(),
            stamp: item.stamp,
            from_parent,
            to_parent,
        },
        item,
    ))
}

fn compile_exclusions(
    exclusions: &[RootExclusions],
) -> Result<Vec<(String, Vec<FolderRule>)>, String> {
    exclusions
        .iter()
        .map(|group| {
            let rules = parse_exclusions(&group.rules).map_err(|msg| msg.to_owned())?;
            Ok((group.root_path.clone(), rules))
        })
        .collect()
}

fn is_copy_excluded(candidate: &Path, compiled: &[(String, Vec<FolderRule>)]) -> bool {
    compiled
        .iter()
        .any(|(root, rules)| path_matches_exclusions(Path::new(root), candidate, rules))
}

fn expand(
    rec: &mut Record,
    input: &ChangeInput,
    depth: usize,
    compiled: &[(String, Vec<FolderRule>)],
    cancel: &AtomicBool,
) -> Result<(), String> {
    running(cancel)?;
    if depth > 64 || rec.entries.len() >= 10000 {
        return Err(LIMIT.into());
    }
    let (entry, item) = checked_input(input, rec.kind, depth == 0)?;
    rec.entries.push(entry);
    if item.stamp.directory {
        let mut children = Vec::new();
        for child in fs::read_dir(&input.source).map_err(|e| e.to_string())? {
            running(cancel)?;
            let child = child.map_err(|e| e.to_string())?;
            let child_path = child.path();
            if rec.kind == ChangeKind::Copy && is_copy_excluded(&child_path, compiled) {
                rec.excluded_count = rec.excluded_count.saturating_add(1);
                if rec.excluded.len() < 1000 {
                    let display = child_path.to_string_lossy();
                    if display.len() <= 3 * 259 && !display.chars().any(char::is_control) {
                        rec.excluded.push(display.into_owned());
                    }
                }
                continue;
            }
            if children.len() + rec.entries.len() >= 10000 {
                return Err(LIMIT.into());
            }
            let destination = Path::new(&input.destination).join(child.file_name());
            children.push(ChangeInput {
                source: checked::path_text(&child_path)?.into(),
                destination: checked::path_text(&destination)?.into(),
                expected: None,
            });
        }
        children.sort_by(|a, b| a.source.cmp(&b.source));
        for child in children {
            expand(rec, &child, depth + 1, compiled, cancel)?;
        }
        if checked::stamp(&item.file)? != item.stamp {
            return Err(CHANGED.into());
        }
    }
    Ok(())
}

fn independent(inputs: &[ChangeInput]) -> Result<(), String> {
    if inputs.is_empty() || inputs.len() > 1000 {
        return Err(LIMIT.into());
    }
    let mut roots = HashSet::new();
    for input in inputs {
        checked::user_path(Path::new(&input.source), false)?;
        checked::user_path(Path::new(&input.destination), false)?;
        if !roots.insert(checked::fold(&input.source)) {
            return Err("A source occurs twice.".into());
        }
    }
    for input in inputs {
        for path in [&input.source, &input.destination] {
            if Path::new(path)
                .ancestors()
                .skip(1)
                .any(|p| roots.contains(&checked::fold(&p.to_string_lossy())))
            {
                return Err(
                    "Overlapping selections and destinations inside a source are unsafe.".into(),
                );
            }
        }
    }
    Ok(())
}

fn distinct(rec: &Record) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut outputs = HashSet::new();
    for e in &rec.entries {
        if !ids.insert(key(e.stamp)) {
            return Err("Select each file only once.".into());
        }
        if !outputs.insert(checked::fold(&e.destination)) {
            return Err("Two outputs have the same name.".into());
        }
    }
    Ok(())
}

struct Held {
    item: Item,
    target: Vec<File>,
    current: String,
    /// The object as it is now, with the reviewed creation time.
    stamp: FileStamp,
    /// Renamed, but not yet checked at its new name.
    unverified: bool,
}

/// Recovery keeps the reason per entry, so one file cannot strand the rest.
type Located = Result<Held, String>;

/// Finds one entry's file by identity. Only recovery accepts changed
/// contents: a rename never alters them, so it is still the same object.
fn hold(rec: &Record, i: usize, recovery: bool) -> Located {
    let e = &rec.entries[i];
    let matches = |a: FileStamp| {
        if recovery {
            key(a) == key(e.stamp) && a.directory == e.stamp.directory
        } else {
            a == e.stamp
        }
    };
    let from = Path::new(&e.source);
    let to = Path::new(&e.destination);
    let stage = rec.stage(i);
    let old = checked::pin_directory(parent(from)?)?;
    let target = checked::pin_directory(parent(to)?)?;
    verify(&old, e.from_parent)?;
    verify(&target, e.to_parent.ok_or(CHANGED)?)?;
    if e.stamp.volume != e.from_parent.volume || e.stamp.volume != directory(&target)?.volume {
        return Err(CHANGED.into());
    }
    let mut current = None;
    let mut unreadable = None;
    for path in [from, stage.as_path(), to] {
        // A temporary name that is too long was never used.
        if path == stage && checked::path_text(path).is_err() {
            continue;
        }
        let (actual, name) = match checked::occupant(path) {
            Ok(Some(found)) => found,
            Ok(None) => continue,
            Err(reason) => {
                unreadable = Some(reason);
                continue;
            }
        };
        if matches(actual) {
            if name != e.source && name != e.destination && Path::new(&name) != stage {
                return Err(CHANGED.into());
            }
            if current.replace(name.clone()).is_some_and(|s| s != name) {
                return Err("Ambiguous names in recovery.".into());
            }
        }
    }
    // Whatever is at an unrelated name does not concern recovery.
    if !recovery && let Some(reason) = unreadable {
        return Err(reason);
    }
    let current = current.ok_or(CHANGED)?;
    if !recovery && current != e.source {
        return Err(CHANGED.into());
    }
    let item = checked::item(Path::new(&current), DELETE | FILE_WRITE_ATTRIBUTES, true)?;
    if !matches(item.stamp) || item.stamp.directory {
        return Err(CHANGED.into());
    }
    checked::unique(&item.file)?;
    let stamp = FileStamp {
        created: e.stamp.created,
        ..item.stamp
    };
    Ok(Held {
        item,
        target,
        current,
        stamp,
        unverified: false,
    })
}

/// The file at a goal name, if that name is taken.
fn at_goal(e: &Entry, restore: bool) -> Result<Option<(u64, [u8; 16])>, String> {
    Ok(checked::occupant(Path::new(goal(e, restore)))?.map(|(stamp, _)| key(stamp)))
}

/// Files standing on a name another file wants. They move aside first.
fn in_the_way(
    rec: &Record,
    held: &[Located],
    restore: bool,
) -> Result<HashSet<(u64, [u8; 16])>, String> {
    let mut found = HashSet::new();
    for (e, h) in rec.entries.iter().zip(held) {
        let Ok(h) = h else { continue };
        if h.current != *goal(e, restore)
            && let Some(id) = at_goal(e, restore)?
        {
            found.insert(id);
        }
    }
    Ok(found)
}

fn locate(rec: &Record, review: ChangeKind, cancel: &AtomicBool) -> Result<Vec<Located>, String> {
    distinct(rec)?;
    let recovery = matches!(review, ChangeKind::Finish | ChangeKind::Restore);
    let restore = review == ChangeKind::Restore;
    let mut result = Vec::new();
    for i in 0..rec.entries.len() {
        running(cancel)?;
        let held = hold(rec, i, recovery);
        if !recovery && let Err(reason) = &held {
            return Err(reason.clone());
        }
        result.push(held);
    }
    // A taken goal is free only if its occupant is about to move. Blocking
    // one entry can block those waiting for its name.
    loop {
        running(cancel)?;
        let leaving: HashSet<_> = rec
            .entries
            .iter()
            .zip(&result)
            .filter_map(|(e, h)| {
                h.as_ref()
                    .ok()
                    .filter(|h| h.current != *goal(e, restore))
                    .map(|h| key(h.stamp))
            })
            .collect();
        let aside = in_the_way(rec, &result, restore).unwrap_or_default();
        let mut changed = false;
        for (i, (e, held)) in rec.entries.iter().zip(&mut result).enumerate() {
            let Ok(h) = held else { continue };
            if h.current == *goal(e, restore) {
                continue;
            }
            let free = match at_goal(e, restore) {
                Ok(None) => true,
                Ok(Some(id)) => leaving.contains(&id),
                Err(_) => false,
            };
            let stage = rec.stage(i);
            let too_long = aside.contains(&key(h.stamp))
                && Path::new(&h.current) != stage
                && checked::path_text(&stage).is_err();
            if !free || too_long {
                let reason = if too_long {
                    TOO_LONG.into()
                } else {
                    format!("{OCCUPIED} {}", goal(e, restore))
                };
                if !recovery {
                    return Err(reason);
                }
                *held = Err(reason);
                changed = true;
            }
        }
        if !changed {
            return Ok(result);
        }
    }
}

fn goal(e: &Entry, restore: bool) -> &String {
    if restore { &e.source } else { &e.destination }
}

fn inverse(store: &TrustedStore, id: u128) -> Result<Record, String> {
    let mut old = recovery::undo(store)?;
    old.inverse_of = old.id;
    old.id = id;
    old.kind = ChangeKind::Undo;
    old.step = Step::Prepared;
    old.index = 0;
    for e in &mut old.entries {
        std::mem::swap(&mut e.source, &mut e.destination);
        std::mem::swap(&mut e.from_parent, e.to_parent.as_mut().ok_or(CHANGED)?);
    }
    Ok(old)
}

fn new_batch(
    id: u128,
    kind: ChangeKind,
    inputs: &[ChangeInput],
    exclusions: &[RootExclusions],
    cancel: &AtomicBool,
) -> Result<(Record, Vec<ChangeRow>), String> {
    independent(inputs)?;
    let compiled = if kind == ChangeKind::Copy {
        compile_exclusions(exclusions)?
    } else {
        Vec::new()
    };
    let mut rec = Record::new(id, kind);
    if kind == ChangeKind::Copy {
        rec.exclusions = exclusions.to_vec();
    }
    let mut rows = Vec::new();
    for input in inputs {
        running(cancel)?;
        let first = rec.entries.len();
        match expand(&mut rec, input, 0, &compiled, cancel) {
            Ok(()) => rows.extend(rec.entries[first..].iter().map(row)),
            Err(reason) => {
                running(cancel)?;
                rec.entries.truncate(first);
                rows.push(ChangeRow {
                    source: input.source.clone(),
                    destination: input.destination.clone(),
                    stamp: input.expected,
                    blocked: Some(reason),
                });
            }
        }
    }
    if rows.len() > 10000 {
        return Err(LIMIT.into());
    }
    // An excluded or blocked participant still occupies its name. Recompute
    // the dependency chain until no further rows are removed.
    if kind != ChangeKind::Copy {
        let mut occupied = HashMap::new();
        for (index, r) in rows.iter_mut().enumerate() {
            if r.blocked.is_some() {
                continue;
            }
            let path = Path::new(&r.destination);
            let _pins = checked::pin_directory(parent(path)?)?;
            if let Some((s, _)) = checked::occupant(path)? {
                occupied.insert(index, key(s));
            }
        }
        loop {
            let ready: HashSet<_> = rows
                .iter()
                .filter(|r| r.blocked.is_none())
                .filter_map(|r| r.stamp.map(key))
                .collect();
            let mut changed = false;
            for (&i, id) in &occupied {
                if rows[i].blocked.is_none() && !ready.contains(id) {
                    rows[i].blocked = Some(OCCUPIED.into());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    distinct(&rec)?;
    rec.excluded.sort();
    Ok((rec, rows))
}

fn reviewed(rec: &Record, held: &[Located], restore: bool) -> Vec<ChangeRow> {
    rec.entries
        .iter()
        .zip(held)
        .map(|(e, h)| {
            let found = ChangeRow {
                destination: goal(e, restore).clone(),
                ..row(e)
            };
            match h {
                Ok(h) => ChangeRow {
                    source: h.current.clone(),
                    stamp: Some(h.stamp),
                    ..found
                },
                Err(reason) => ChangeRow {
                    blocked: Some(reason.clone()),
                    ..found
                },
            }
        })
        .collect()
}

/// Every file change is done and only the records remain, so the files no
/// longer matter.
fn finished(rec: &Record, restore: bool) -> Result<Vec<ChangeRow>, String> {
    if restore != rec.restoring {
        return Err(
            "File changes finished. Complete the original recovery choice to update the record."
                .into(),
        );
    }
    Ok(rec
        .entries
        .iter()
        .map(|e| ChangeRow {
            destination: goal(e, restore).clone(),
            ..row(e)
        })
        .collect())
}

#[cfg(test)]
pub(super) fn preview(
    store: &TrustedStore,
    kind: ChangeKind,
    inputs: &[ChangeInput],
    cancel: &AtomicBool,
) -> Result<ChangePlan, String> {
    preview_with_exclusions(store, kind, inputs, &[], cancel)
}

pub(super) fn preview_with_exclusions(
    store: &TrustedStore,
    kind: ChangeKind,
    inputs: &[ChangeInput],
    exclusions: &[RootExclusions],
    cancel: &AtomicBool,
) -> Result<ChangePlan, String> {
    running(cancel)?;
    let id = recovery::id()?;
    let (rec, rows) = match kind {
        ChangeKind::Rename | ChangeKind::Move | ChangeKind::Copy => {
            drop(recovery::lock_clear(store)?);
            let (rec, rows) = new_batch(id, kind, inputs, exclusions, cancel)?;
            if rows.iter().any(|r| r.blocked.is_some()) {
                return Ok(ChangePlan {
                    id,
                    kind,
                    rows,
                    snapshot: vec![],
                    excluded: rec.excluded,
                    excluded_count: rec.excluded_count,
                    exclusion_warnings: Vec::new(),
                });
            }
            if kind != ChangeKind::Copy {
                locate(&rec, kind, cancel)?;
            }
            (rec, rows)
        }
        _ => {
            let rec = {
                let _guard = store.lock(recovery::LOCK)?;
                if kind == ChangeKind::Undo {
                    recovery::ensure_clear(store)?;
                    inverse(store, id)?
                } else {
                    recovery::pending(store)?
                }
            };
            let restore = kind == ChangeKind::Restore;
            let rows = if rec.step == Step::Transfer {
                finished(&rec, restore)?
            } else {
                reviewed(&rec, &locate(&rec, kind, cancel)?, restore)
            };
            (rec, rows)
        }
    };
    let snapshot = recovery::protect(&rec.encode()?, true)?;
    Ok(ChangePlan {
        id: rec.id,
        kind,
        rows,
        snapshot,
        excluded: rec.excluded,
        excluded_count: rec.excluded_count,
        exclusion_warnings: Vec::new(),
    })
}

pub(super) fn apply(
    store: &TrustedStore,
    plan: &ChangePlan,
    cancel: &AtomicBool,
) -> Result<ChangeReport, String> {
    running(cancel)?;
    let _guard = store.lock(recovery::LOCK)?;
    // Recovery may leave some files for later.
    let partial = matches!(plan.kind, ChangeKind::Finish | ChangeKind::Restore);
    if plan.rows.iter().all(|r| r.blocked.is_some())
        || !partial && plan.rows.iter().any(|r| r.blocked.is_some())
    {
        return Err("Review the ready files again.".into());
    }
    let mut rec = Record::decode(&recovery::protect(&plan.snapshot, false)?)?;
    if rec.id != plan.id {
        return Err(CHANGED.into());
    }
    match plan.kind {
        ChangeKind::Finish | ChangeKind::Restore => {
            if rec != recovery::pending(store)? {
                return Err(CHANGED.into());
            }
        }
        _ => {
            recovery::ensure_clear(store)?;
            if plan.kind != rec.kind || rec.step != Step::Prepared {
                return Err(CHANGED.into());
            }
            if plan.kind == ChangeKind::Undo && rec != inverse(store, rec.id)? {
                return Err(CHANGED.into());
            }
        }
    }
    if rec.kind == ChangeKind::Copy {
        let inputs: Vec<_> = rec
            .entries
            .iter()
            .filter(|e| e.to_parent.is_some())
            .map(|e| ChangeInput {
                source: e.source.clone(),
                destination: e.destination.clone(),
                expected: Some(e.stamp),
            })
            .collect();
        let (live, rows) = new_batch(rec.id, rec.kind, &inputs, &rec.exclusions, cancel)?;
        if live.entries != rec.entries || live.exclusions != rec.exclusions || rows != plan.rows {
            return Err(CHANGED.into());
        }
        return Ok(copy_batch(&rec, cancel));
    }
    let restore = plan.kind == ChangeKind::Restore;
    if rec.step == Step::Transfer {
        let rows = finished(&rec, restore)?;
        if rows != plan.rows {
            return Err(CHANGED.into());
        }
        recovery::complete(store, &mut rec)?;
        return Ok(ChangeReport {
            message: format!("Verified {} files.", rows.len()),
            rows,
            pending: false,
        });
    }
    let mut held = locate(&rec, plan.kind, cancel)?;
    if reviewed(&rec, &held, restore) != plan.rows {
        return Err(CHANGED.into());
    }
    running(cancel)?;
    for (e, h) in rec.entries.iter_mut().zip(&held) {
        if let Ok(h) = h {
            e.stamp = h.stamp;
        }
    }
    rec.restoring = restore;
    recovery::checkpoint(store, &mut rec, Step::Prepared, 0)?;
    let result = run(store, &mut rec, &mut held, cancel);
    let pending = result.is_err();
    let rows = rec
        .entries
        .iter()
        .zip(held)
        .map(|(e, h)| ChangeRow {
            destination: goal(e, restore).clone(),
            blocked: match h {
                Ok(h) => (pending && (h.unverified || h.current != *goal(e, restore)))
                    .then(|| format!("Recovery needed. Last observed at {}", h.current)),
                Err(reason) => Some(reason),
            },
            ..row(e)
        })
        .collect();
    let message = match result {
        Ok(()) => format!("Verified {} files.", rec.entries.len()),
        Err(reason) => format!("{reason} Review recovery before making further changes."),
    };
    Ok(ChangeReport {
        rows,
        pending,
        message,
    })
}

/// Only files standing on a wanted name move aside: swaps, cycles, chains and
/// case changes. The rest are renamed once.
fn run(
    store: &TrustedStore,
    rec: &mut Record,
    held: &mut [Located],
    cancel: &AtomicBool,
) -> Result<(), String> {
    let restoring = rec.restoring;
    for (e, h) in rec.entries.iter().zip(held.iter()) {
        // A stopped run can leave a moved file with a tunneled creation time.
        if let Ok(h) = h {
            checked::keep_created(&h.item.file, e.stamp)?;
        }
    }
    let aside = in_the_way(rec, held, restoring)?;
    for staging in [true, false] {
        for (i, held) in held.iter_mut().enumerate() {
            let Ok(h) = held else { continue };
            running(cancel)?;
            let entry = &rec.entries[i];
            let stage = rec.stage(i);
            let goal = goal(entry, restoring);
            if &h.current == goal
                || staging && (Path::new(&h.current) == stage || !aside.contains(&key(entry.stamp)))
            {
                continue;
            }
            let (intent, done, destination) = if staging {
                (Step::StageIntent, Step::StageDone, stage)
            } else {
                (Step::FinalIntent, Step::FinalDone, goal.into())
            };
            recovery::checkpoint(store, rec, intent, i)?;
            #[cfg(test)]
            recovery::interrupt()?;
            running(cancel)?;
            let entry = &rec.entries[i];
            let pins = checked::pin_directory(parent(&destination)?)?;
            verify(
                &pins,
                if staging || restoring {
                    entry.from_parent
                } else {
                    entry.to_parent.ok_or(CHANGED)?
                },
            )?;
            verify(&h.target, entry.to_parent.ok_or(CHANGED)?)?;
            checked::exact(&h.item.file, Path::new(&h.current))?;
            checked::unique(&h.item.file)?;
            if checked::stamp(&h.item.file)? != entry.stamp {
                return Err(CHANGED.into());
            }
            checked::publish(&h.item.file, &destination, false)?;
            h.current = checked::path_text(&destination)?.into();
            h.unverified = true;
            #[cfg(test)]
            recovery::interrupt()?;
            checked::keep_created(&h.item.file, entry.stamp)?;
            checked::exact(&h.item.file, &destination)?;
            if checked::stamp(&h.item.file)? != entry.stamp {
                return Err(CHANGED.into());
            }
            h.unverified = false;
            recovery::checkpoint(store, rec, done, i)?;
            #[cfg(test)]
            recovery::interrupt()?;
        }
    }
    let left = held.iter().filter(|h| h.is_err()).count();
    if left > 0 {
        // The whole record stays: temporary names depend on the entry order.
        return Err(format!(
            "{left} files could not be verified and were left as they are."
        ));
    }
    recovery::complete(store, rec)
}

fn copy_batch(rec: &Record, cancel: &AtomicBool) -> ChangeReport {
    let mut created = HashMap::<String, FileStamp>::new();
    let mut rows: Vec<_> = rec
        .entries
        .iter()
        .map(|e| ChangeRow {
            blocked: Some("Not attempted.".into()),
            ..row(e)
        })
        .collect();
    let mut completed = 0;
    let mut message = String::new();
    for (i, e) in rec.entries.iter().enumerate() {
        let result = (|| -> Result<(), String> {
            running(cancel)?;
            let target = Path::new(&e.destination);
            let dir = parent(target)?;
            let pins = checked::pin_directory(dir)?;
            let expected = e
                .to_parent
                .or_else(|| created.get(dir.to_str()?).copied())
                .ok_or(CHANGED)?;
            verify(&pins, expected)?;
            if checked::occupant(target)?.is_some() {
                return Err(OCCUPIED.into());
            }
            let mut item = checked::item(Path::new(&e.source), FILE_GENERIC_READ, false)?;
            verify(&item.parents, e.from_parent)?;
            if item.stamp != e.stamp {
                return Err(CHANGED.into());
            }
            running(cancel)?;
            if item.stamp.directory {
                let file = checked::create_directory(pins.last().ok_or(CHANGED)?, target)?;
                created.insert(e.destination.clone(), checked::stamp(&file)?);
            } else {
                checked::unique(&item.file)?;
                copy::copy_file(&mut item.file, item.stamp, target, cancel)?;
            }
            Ok(())
        })();
        if let Err(reason) = result {
            rows[i].blocked = Some(reason.clone());
            message = reason;
            break;
        }
        rows[i].blocked = None;
        completed += 1;
    }
    ChangeReport {
        message: format!("Copied {completed} of {} entries. {message}", rows.len()),
        rows,
        pending: false,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{fs, path::Path};
    static NEVER: AtomicBool = AtomicBool::new(false);
    pub(crate) const RUN: &AtomicBool = &NEVER;
    pub(crate) fn pair(dir: &Path, a: &str, b: &str) -> ChangeInput {
        ChangeInput {
            source: dir.join(a).to_str().unwrap().into(),
            destination: dir.join(b).to_str().unwrap().into(),
            expected: None,
        }
    }

    /// Distinct, old creation times. Without them NTFS name tunneling is
    /// invisible whenever two fixtures were created within one clock tick.
    pub(crate) fn born(path: &Path, n: u64) {
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000 + n);
        fs::OpenOptions::new()
            .access_mode(windows_sys::Win32::Storage::FileSystem::FILE_WRITE_ATTRIBUTES)
            .open(path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_created(at))
            .unwrap();
    }
    pub(crate) fn birth(path: &Path) -> std::time::SystemTime {
        fs::metadata(path).unwrap().created().unwrap()
    }

    #[test]
    fn occupied_destination_is_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        let files = [pair(dir, "A", "B"), pair(dir, "C", "D")];
        fs::write(&files[0].source, b"first").unwrap();
        fs::write(&files[1].source, b"second").unwrap();
        let plan = preview(&store, ChangeKind::Rename, &files, RUN).unwrap();
        assert!(plan.rows.iter().all(|r| r.blocked.is_none()), "{plan:?}");
        fs::write(&files[1].destination, b"other").unwrap();
        assert!(apply(&store, &plan, RUN).is_err());
        assert_eq!(fs::read(&files[0].source).unwrap(), b"first");
        assert_eq!(fs::read(&files[1].source).unwrap(), b"second");
        assert_eq!(fs::read(&files[1].destination).unwrap(), b"other");
        assert!(!Path::new(&files[0].destination).exists());
    }
    #[test]
    fn copy_never_leaves_a_partial_final_file() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        let files = [pair(dir, "A", "B")];
        fs::write(&files[0].source, vec![4; 512 * 1024]).unwrap();
        let plan = preview(&store, ChangeKind::Copy, &files, RUN).unwrap();
        assert!(apply(&store, &plan, &AtomicBool::new(true)).is_err());
        assert!(!dir.join("B").exists());
        assert!(apply(&store, &plan, RUN).unwrap().rows[0].blocked.is_none());
        assert_eq!(fs::read(dir.join("B")).unwrap(), vec![4; 512 * 1024]);
    }

    #[test]
    fn cancelling_during_a_copy_removes_the_staged_file() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        let files = [pair(dir, "A", "B")];
        let contents = vec![4; 64 * 1024 * 1024];
        fs::write(&files[0].source, &contents).unwrap();
        let plan = preview(&store, ChangeKind::Copy, &files, RUN).unwrap();
        let (cancel, finished) = (AtomicBool::new(false), AtomicBool::new(false));
        let report = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !finished.load(Ordering::Relaxed) {
                    let staged = fs::read_dir(dir).unwrap().any(|e| {
                        e.unwrap()
                            .file_name()
                            .to_string_lossy()
                            .starts_with(".ffinder-")
                    });
                    if staged {
                        cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            });
            let report = apply(&store, &plan, &cancel);
            finished.store(true, Ordering::Relaxed);
            report.unwrap()
        });
        assert_eq!(report.rows[0].blocked.as_deref(), Some("Copy stopped."));
        // Only the source and the private store remain.
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        assert_eq!(fs::read(&files[0].source).unwrap(), contents);
    }

    #[test]
    fn a_deep_folder_needs_no_temporary_name_for_a_plain_rename() {
        let root = tempfile::tempdir().unwrap();
        let used = root.path().as_os_str().len() + 1;
        let deep = root.path().join("d".repeat(230 - used));
        fs::create_dir(&deep).unwrap();
        let store = TrustedStore::at(&root.path().join("private")).unwrap();
        for name in ["A", "C"] {
            fs::write(deep.join(name), name).unwrap();
        }
        let plan = preview(&store, ChangeKind::Rename, &[pair(&deep, "A", "B")], RUN).unwrap();
        assert!(!apply(&store, &plan, RUN).unwrap().pending);
        let swap = [pair(&deep, "B", "C"), pair(&deep, "C", "B")];
        let refused = preview(&store, ChangeKind::Rename, &swap, RUN).unwrap_err();
        assert_eq!(refused, TOO_LONG);
    }

    #[test]
    fn names_ntfs_keeps_apart_stay_apart() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        for name in ["straße", "strasse"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let files = [pair(dir, "straße", "one"), pair(dir, "strasse", "two")];
        let plan = preview(&store, ChangeKind::Rename, &files, RUN).unwrap();
        assert!(!apply(&store, &plan, RUN).unwrap().pending);
        assert_eq!(fs::read_to_string(dir.join("two")).unwrap(), "strasse");
    }

    #[test]
    fn a_copy_too_deep_for_its_temporary_name_is_blocked_at_review() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::write(dir.join("A"), b"1").unwrap();
        let used = dir.as_os_str().len() + 1;
        let deep = dir.join("d".repeat(230 - used));
        fs::create_dir(&deep).unwrap();
        let files = [ChangeInput {
            source: dir.join("A").to_str().unwrap().into(),
            destination: deep.join("A").to_str().unwrap().into(),
            expected: None,
        }];
        let copy = preview(&store, ChangeKind::Copy, &files, RUN).unwrap();
        assert_eq!(copy.rows[0].blocked.as_deref(), Some(TOO_LONG));
        // A plain move needs no temporary name.
        let plan = preview(&store, ChangeKind::Move, &files, RUN).unwrap();
        assert!(!apply(&store, &plan, RUN).unwrap().pending);
    }

    #[test]
    fn case_change_swap_and_cycle_recover() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        for (n, name) in ["A", "B", "C", "mixed"].into_iter().enumerate() {
            fs::write(dir.join(name), name).unwrap();
            born(&dir.join(name), n as u64);
        }
        let dates = || ["A", "B", "C", "mixed"].map(|name| birth(&dir.join(name)));
        let original = dates();
        let files = [
            pair(dir, "A", "B"),
            pair(dir, "B", "C"),
            pair(dir, "C", "A"),
            pair(dir, "mixed", "MIXED"),
        ];
        let plan = preview(&store, ChangeKind::Rename, &files, RUN).unwrap();
        let report = apply(&store, &plan, RUN).unwrap();
        assert!(!report.pending, "{report:?}");
        assert_eq!(fs::read(dir.join("A")).unwrap(), b"C");
        // Each creation date follows its content.
        assert_eq!(
            dates(),
            [original[2], original[0], original[1], original[3]]
        );
        assert!(
            fs::read_dir(dir)
                .unwrap()
                .any(|e| e.unwrap().file_name() == "MIXED")
        );
        drop(store);
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        let undo = preview(&store, ChangeKind::Undo, &[], RUN).unwrap();
        recovery::FAIL_AT.set(2);
        assert!(apply(&store, &undo, RUN).unwrap().pending);
        let finish = preview(&store, ChangeKind::Finish, &[], RUN).unwrap();
        assert!(!apply(&store, &finish, RUN).unwrap().pending);
        assert!(!recovery::status(&store).unwrap().undo);
        for name in ["A", "B", "C", "mixed"] {
            assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes())
        }
        assert_eq!(dates(), original);
    }

    #[test]
    fn copy_manifest_includes_empty_folders_and_rejects_late_children() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::create_dir_all(dir.join(r"A\inner\empty")).unwrap();
        fs::write(dir.join(r"A\inner\data"), b"contents").unwrap();
        let inputs = [pair(dir, "A", "B")];
        let plan = preview(&store, ChangeKind::Copy, &inputs, RUN).unwrap();
        assert_eq!(plan.rows.len(), 4, "{:?}", plan.rows);
        fs::write(dir.join(r"A\new"), b"more").unwrap();
        assert!(apply(&store, &plan, RUN).is_err());
        assert!(!dir.join("B").exists());
        let plan = preview(&store, ChangeKind::Copy, &inputs, RUN).unwrap();
        let report = apply(&store, &plan, RUN).unwrap();
        assert!(
            report.rows.iter().all(|r| r.blocked.is_none()),
            "{report:?}"
        );
        assert!(dir.join(r"B\inner\empty").is_dir());
        assert_eq!(fs::read(dir.join(r"B\inner\data")).unwrap(), b"contents");
        assert!(preview(&store, ChangeKind::Copy, &[pair(dir, "A", r"A\child")], RUN).is_err());
    }

    #[test]
    fn move_rechecks_parent_and_can_restore_after_a_second_interruption() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::write(dir.join("A"), b"original").unwrap();
        fs::create_dir(dir.join("out")).unwrap();
        let inputs = [pair(dir, "A", r"out\A")];
        let plan = preview(&store, ChangeKind::Move, &inputs, RUN).unwrap();
        fs::rename(dir.join("out"), dir.join("other")).unwrap();
        fs::create_dir(dir.join("out")).unwrap();
        assert!(apply(&store, &plan, RUN).is_err());
        let plan = preview(&store, ChangeKind::Move, &inputs, RUN).unwrap();
        recovery::FAIL_AT.set(2);
        assert!(apply(&store, &plan, RUN).unwrap().pending);
        let restore = preview(&store, ChangeKind::Restore, &[], RUN).unwrap();
        recovery::FAIL_AT.set(2);
        assert!(apply(&store, &restore, RUN).unwrap().pending);
        let restore = preview(&store, ChangeKind::Restore, &[], RUN).unwrap();
        assert!(!apply(&store, &restore, RUN).unwrap().pending);
        assert!(!recovery::status(&store).unwrap().undo);
        assert_eq!(fs::read(dir.join("A")).unwrap(), b"original");
    }

    #[test]
    fn hard_links_skipped_dependencies_and_changed_reviews_are_blocked() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        for name in ["A", "B", "C"] {
            fs::write(dir.join(name), name).unwrap()
        }
        let chain = [pair(dir, "A", "B"), pair(dir, "B", "C")];
        let plan = preview(&store, ChangeKind::Rename, &chain, RUN).unwrap();
        assert!(plan.rows.iter().all(|r| r.blocked.is_some()));
        let inputs = [pair(dir, "A", "D")];
        let mut plan = preview(&store, ChangeKind::Rename, &inputs, RUN).unwrap();
        plan.rows[0].destination = dir.join("E").display().to_string();
        assert!(apply(&store, &plan, RUN).is_err());
        fs::hard_link(dir.join("A"), dir.join("link")).unwrap();
        assert!(
            preview(&store, ChangeKind::Rename, &inputs, RUN)
                .unwrap()
                .rows[0]
                .blocked
                .is_some()
        );
        assert_eq!(fs::read(dir.join("A")).unwrap(), b"A");
    }

    #[test]
    fn stale_confirmation_never_undoes_a_replacement() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::write(dir.join("A"), b"1").unwrap();
        let plan = preview(&store, ChangeKind::Rename, &[pair(dir, "A", "B")], RUN).unwrap();
        assert!(!apply(&store, &plan, RUN).unwrap().pending);
        let undo = preview(&store, ChangeKind::Undo, &[], RUN).unwrap();
        fs::rename(dir.join("B"), dir.join("old")).unwrap();
        fs::write(dir.join("B"), b"2").unwrap();
        assert!(apply(&store, &undo, RUN).is_err());
        assert_eq!(fs::read(dir.join("B")).unwrap(), b"2");
        assert!(recovery::status(&store).unwrap().undo);
    }

    #[test]
    fn copy_folder_skips_excluded_subtrees_and_reports_them() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        fs::create_dir_all(dir.join(r"src\skip_dir")).unwrap();
        fs::create_dir_all(dir.join(r"src\build\cache")).unwrap();
        fs::write(dir.join(r"src\keep.txt"), b"keep").unwrap();
        fs::write(dir.join(r"src\NOTES.TMP"), b"temp").unwrap();
        fs::write(dir.join(r"src\skip_dir\secret.txt"), b"secret").unwrap();
        let exclusions = [ffinder_gui::RootExclusions {
            root_path: dir.join("src").to_str().unwrap().into(),
            rules: vec!["skip_dir".into(), "*.tmp".into(), "build/cache".into()],
        }];
        let plan = preview_with_exclusions(
            &store,
            ChangeKind::Copy,
            &[pair(dir, "src", "dst")],
            &exclusions,
            RUN,
        )
        .unwrap();
        // Copies: src (dst), src\build (dst\build), src\keep.txt (dst\keep.txt).
        assert_eq!(plan.rows.len(), 3, "{:?}", plan.rows);
        assert_eq!(plan.excluded_count, 3, "{:?}", plan.excluded);
        assert!(plan.excluded.iter().any(|p| p.ends_with("NOTES.TMP")));
        assert!(plan.excluded.iter().any(|p| p.ends_with("skip_dir")));
        assert!(plan.excluded.iter().any(|p| p.ends_with(r"build\cache")));
        // Adding a file inside the excluded subtree does not alter src and must not block apply.
        fs::write(dir.join(r"src\skip_dir\later.txt"), b"later").unwrap();
        let report = apply(&store, &plan, RUN).unwrap();
        assert!(
            report.rows.iter().all(|r| r.blocked.is_none()),
            "{report:?}"
        );
        assert_eq!(fs::read(dir.join(r"dst\keep.txt")).unwrap(), b"keep");
        assert!(!dir.join(r"dst\NOTES.TMP").exists());
        assert!(!dir.join(r"dst\skip_dir").exists());
        assert!(!dir.join(r"dst\build\cache").exists());
        // A direct sibling change under src alters src's directory mtime, requiring re-preview.
        fs::write(dir.join(r"src\later.tmp"), b"later-tmp").unwrap();
        let err = apply(&store, &plan, RUN).unwrap_err();
        assert!(err.contains("Preview again"), "{err}");
        let plan2 = preview_with_exclusions(
            &store,
            ChangeKind::Copy,
            &[pair(dir, "src", "dst2")],
            &exclusions,
            RUN,
        )
        .unwrap();
        assert_eq!(plan2.excluded_count, 4, "{:?}", plan2.excluded);
        let report2 = apply(&store, &plan2, RUN).unwrap();
        assert!(report2.rows.iter().all(|r| r.blocked.is_none()));
        assert!(!dir.join(r"dst2\later.tmp").exists());
    }

    #[test]
    fn parent_swapped_for_junction_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let store = TrustedStore::at(&dir.join("private")).unwrap();
        let real_dest = dir.join("real_dest");
        let moved_dest = dir.join("moved_dest");
        let other = dir.join("other");
        fs::create_dir(&real_dest).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(dir.join("A"), b"source").unwrap();
        let input = ChangeInput {
            source: dir.join("A").to_str().unwrap().into(),
            destination: real_dest.join("A").to_str().unwrap().into(),
            expected: None,
        };
        let plan = preview(&store, ChangeKind::Move, &[input], RUN).unwrap();
        fs::rename(&real_dest, &moved_dest).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&real_dest, &other])
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(apply(&store, &plan, RUN).is_err());
        assert_eq!(fs::read(dir.join("A")).unwrap(), b"source");
        assert!(!other.join("A").exists());
    }
}
