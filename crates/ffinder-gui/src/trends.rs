//! Independent, opt-in folder measurements. A worker owns the history and
//! reads metadata from the index. No file contents or search history enter it.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::sync::Mutex;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant, SystemTime};

const DAY: u32 = 86_400;
const LIMIT: usize = 256;
const MAX_PATH: usize = 1024;
const MAX_DISK_BYTES: u64 = 10 * 1024 * 1024;
const HEADER: &str = "FFINDER-FOLDER-SIZES\t1";

#[cfg(windows)]
fn local_profile(home: &Path, local: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(home.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        && home.is_absolute()
        && local
            .as_os_str()
            .eq_ignore_ascii_case(home.join("AppData").join("Local").as_os_str())
}

/// Never derive consent or the sizes file from the editable profile field,
/// a command line or the process's LOCALAPPDATA override.
#[cfg(windows)]
pub(super) fn trusted_path() -> Option<std::path::PathBuf> {
    use ffinder_winfs_usn::{DriveRoot, DriveType, classify_drive_root};
    let (home, local) = (dirs::home_dir()?, dirs::data_local_dir()?);
    if !local_profile(&home, &local) {
        return None;
    }
    let drive = DriveRoot::new(home.to_str()?.get(..3)?).ok()?;
    if classify_drive_root(&drive).ok()? != DriveType::Fixed {
        return None;
    }
    Some(default_profile_path(local).ok()?.with_extension("sizes"))
}

#[cfg(not(windows))]
pub(super) fn trusted_path() -> Option<std::path::PathBuf> {
    None
}

/// Check the ancestors before descending, including the final file and
/// the stable lock file. Reject junctions, links and cloud placeholders.
fn check_path(path: &Path) -> io::Result<()> {
    let ancestors: Vec<_> = path.ancestors().collect();
    for candidate in ancestors.into_iter().rev() {
        let info = match fs::symlink_metadata(candidate) {
            Ok(info) => info,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt;
            info.file_attributes() & 0x400 != 0 || preview::is_online_only(&info)
        };
        #[cfg(not(windows))]
        let redirected = info.is_symlink();
        if redirected
            || (candidate == path && !info.is_file())
            || (candidate != path && !info.is_dir())
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

/// The sizes file is atomically replaced. Serialize its short read/update
/// transactions on a separate stable handle, never across a service query.
fn write_guard(path: &Path) -> io::Result<fs::File> {
    let lock = path.with_extension("sizes.lock");
    check_path(&lock)?;
    if let Some(parent) = lock.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock)?;
    fs2::FileExt::lock_exclusive(&file)?;
    check_path(path)?;
    Ok(file)
}

struct Snapshot {
    at: u32,
    // Indexed size and whether coverage was partial.
    folders: BTreeMap<String, (u64, bool)>,
}

#[derive(Debug, PartialEq)]
enum Change {
    Bytes(i128, bool),
    NotMeasured,
    NoBaseline,
}

fn compare(first: &Snapshot, last: &Snapshot) -> Vec<(String, Change)> {
    let paths: BTreeSet<_> = first.folders.keys().chain(last.folders.keys()).collect();
    let mut changes: Vec<_> = paths
        .into_iter()
        .map(|path| {
            let change = match (first.folders.get(path), last.folders.get(path)) {
                (Some((before, a)), Some((after, b))) => {
                    Change::Bytes(i128::from(*after) - i128::from(*before), *a || *b)
                }
                (_, None) => Change::NotMeasured,
                _ => Change::NoBaseline,
            };
            (path.clone(), change)
        })
        .collect();
    changes.sort_by_key(|(_, change)| {
        std::cmp::Reverse(match change {
            Change::Bytes(delta, _) => Some(*delta),
            _ => None,
        })
    });
    changes
}

#[derive(Default)]
struct History {
    enabled: bool,
    revision: u128,
    samples: Vec<Snapshot>,
}

impl History {
    fn reset(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.samples.clear();
    }

    fn expire(&mut self, now: u32) {
        self.samples
            .retain(|sample| sample.at <= now && now - sample.at <= 30 * DAY);
    }

    fn record(&mut self, sample: Snapshot) {
        if !self.enabled {
            return;
        }
        self.expire(sample.at);
        // Keep the first measurement per UTC day and the most recent one.
        if let [.., previous, latest] = self.samples.as_slice()
            && previous.at / DAY == latest.at / DAY
        {
            self.samples.pop();
        }
        if self.samples.last().is_some_and(|last| last.at == sample.at) {
            self.samples.pop();
        }
        self.samples.push(sample);
    }

    fn load(path: &Path) -> io::Result<Self> {
        check_path(path)?;
        let file = match fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        let invalid = io::ErrorKind::InvalidData;
        let mut text = String::new();
        file.take(MAX_DISK_BYTES + 1).read_to_string(&mut text)?;
        let mut lines = text.lines();
        if text.len() as u64 > MAX_DISK_BYTES || lines.next() != Some(HEADER) {
            return Err(invalid.into());
        }
        let mut history = Self {
            enabled: true,
            revision: 0,
            samples: Vec::new(),
        };
        if let Some(revision) = lines
            .clone()
            .next()
            .and_then(|line| line.strip_prefix("revision\t"))
        {
            history.revision = revision.parse().map_err(|_| invalid)?;
            lines.next();
        }
        for line in lines {
            if let Some(at) = line.strip_prefix("at\t") {
                if history.samples.len() >= 32 {
                    return Err(invalid.into());
                }
                history.samples.push(Snapshot {
                    at: at.parse().map_err(|_| invalid)?,
                    folders: BTreeMap::new(),
                });
            } else {
                let mut fields = line.split('\t');
                let path = fields.next().ok_or(invalid)?;
                let bytes = fields.next().ok_or(invalid)?.parse().map_err(|_| invalid)?;
                let partial = fields.next().ok_or(invalid)?.parse().map_err(|_| invalid)?;
                let sample = history.samples.last_mut().ok_or(invalid)?;
                if fields.next().is_some() || path.len() > MAX_PATH || sample.folders.len() >= LIMIT
                {
                    return Err(invalid.into());
                }
                sample.folders.insert(path.to_owned(), (bytes, partial));
            }
        }
        Ok(history)
    }

    fn save(&mut self, path: &Path) -> io::Result<()> {
        if !self.enabled {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Distinguish even a clear of an already empty history, and a
        // disable followed by a fresh opt-in while an IPC request is out.
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        self.revision = self
            .revision
            .saturating_add(1)
            .max((stamp << 32) | u128::from(std::process::id()));
        AtomicFile::new(path, AllowOverwrite)
            .write(|file| -> io::Result<()> {
                let mut out = io::BufWriter::new(file);
                writeln!(out, "{HEADER}")?;
                writeln!(out, "revision\t{}", self.revision)?;
                for sample in &self.samples {
                    writeln!(out, "at\t{}", sample.at)?;
                    for (path, (bytes, partial)) in &sample.folders {
                        writeln!(out, "{path}\t{bytes}\t{partial}")?;
                    }
                }
                out.flush()
            })
            .map_err(io::Error::other)
    }
}

fn measure(client: &mut impl GuiIpcClient, at: u32) -> Option<Snapshot> {
    negotiate(client).ok()?;
    let IpcResponse::FolderRoots { roots } = client.send(IpcRequest::FolderRoots).ok()? else {
        return None;
    };
    let request = SearchRequest {
        query: "type:folder".into(),
        page: PageSpec {
            offset: 0,
            limit: LIMIT,
        },
        cancellation_id: None,
        sort: Some(SortOrder {
            field: GuiSortColumn::Size,
            descending: true,
        }),
        preferred: Vec::new(),
    };
    let IpcResponse::Search { rows, .. } = client.send(IpcRequest::Search(request)).ok()? else {
        return None;
    };
    let folders: BTreeMap<_, _> = rows
        .iter()
        .take(LIMIT)
        .filter_map(|row| {
            let path = row.path();
            if path.len() > MAX_PATH || path.contains(['\t', '\n', '\r']) {
                return None;
            }
            let root = roots
                .iter()
                .filter(|root| space::is_inside(path, &root.path))
                .max_by_key(|root| root.path.len())?;
            if root.freshness == FolderRootFreshness::Offline {
                return None;
            }
            Some((
                path.to_owned(),
                (row.metadata()?.size_bytes, space::incomplete(root)),
            ))
        })
        .collect();
    (!folders.is_empty()).then_some(Snapshot { at, folders })
}

#[derive(Clone, Copy)]
enum Command {
    Status,
    Measure,
    Clear,
    Set(bool),
}

#[derive(Default)]
struct Report {
    enabled: bool,
    dates: Option<(u32, u32)>,
    changes: Vec<(String, Change)>,
    issue: Option<&'static str>,
}

fn run(path: &Path, client: &mut impl GuiIpcClient, command: Command) -> io::Result<Report> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as u32;
    let mut history = if matches!(command, Command::Set(_) | Command::Clear) {
        let _guard = write_guard(path)?;
        let mut current = if matches!(command, Command::Set(false)) {
            // Also permits explicit removal of an unreadable history.
            History::default()
        } else {
            History::load(path)?
        };
        match command {
            Command::Set(true) if current.enabled => return Ok(report(current, None)),
            Command::Set(enabled) => current.reset(enabled),
            Command::Clear => current.reset(current.enabled),
            _ => unreachable!(),
        }
        current.save(path)?;
        current
    } else {
        History::load(path)?
    };
    if !history.enabled || matches!(command, Command::Clear | Command::Status) {
        history.expire(now);
        return Ok(report(history, None));
    }
    let sample = measure(client, now);
    let _guard = write_guard(path)?;
    let mut current = History::load(path)?;
    if !current.enabled || current.revision != history.revision {
        return Ok(report(current, None));
    }
    current.expire(now);
    let issue = if let Some(sample) = sample {
        current.record(sample);
        None
    } else {
        Some("No folder sizes available. Check index status or try again later.")
    };
    current.save(path)?;
    drop(_guard);
    Ok(report(current, issue))
}

fn report(history: History, issue: Option<&'static str>) -> Report {
    let mut report = Report {
        enabled: history.enabled,
        issue,
        ..Default::default()
    };
    if let [first, .., last] = history.samples.as_slice() {
        report.dates = Some((first.at, last.at));
        report.changes = compare(first, last);
    }
    report
}

type Latest = Arc<Mutex<Option<(u64, io::Result<Report>)>>>;

pub(super) struct Trends {
    commands: SyncSender<(u64, Command)>,
    sequence: u64,
    checked: Instant,
    // Replace the previous report even when the panel hasn't opened for days.
    latest: Latest,
    report: Report,
    pending: bool,
}

impl Trends {
    pub fn new(
        mut client: impl GuiIpcClient + Send + 'static,
        path: std::path::PathBuf,
        periodic: bool,
    ) -> Self {
        let (commands, requests) = mpsc::sync_channel(2);
        let latest = Arc::new(Mutex::new(None));
        let sender = Arc::clone(&latest);
        std::thread::spawn(move || {
            let mut sequence = 0;
            let mut command = if periodic {
                Command::Measure
            } else {
                Command::Status
            };
            let mut measured = Instant::now();
            loop {
                let report = run(&path, &mut client, command);
                if matches!(command, Command::Measure | Command::Set(_) | Command::Clear) {
                    measured = Instant::now();
                }
                *sender.lock().unwrap_or_else(|e| e.into_inner()) = Some((sequence, report));
                (sequence, command) = if periodic {
                    let remaining = Duration::from_secs(3600).saturating_sub(measured.elapsed());
                    match requests.recv_timeout(remaining) {
                        Ok(next) => next,
                        Err(mpsc::RecvTimeoutError::Timeout) => (sequence, Command::Measure),
                        Err(_) => break,
                    }
                } else {
                    let Ok(next) = requests.recv() else {
                        break;
                    };
                    next
                };
            }
        });
        Self {
            commands,
            sequence: 0,
            checked: Instant::now(),
            latest,
            report: Report::default(),
            pending: true,
        }
    }

    fn send(&mut self, command: Command) {
        let next = self.sequence.wrapping_add(1);
        if self.commands.try_send((next, command)).is_ok() {
            self.sequence = next;
            self.pending = !matches!(command, Command::Status);
            self.checked = Instant::now();
        }
    }

    fn poll(&mut self, ui: &mut egui::Ui) {
        if let Ok(mut latest) = self.latest.try_lock()
            && let Some((id, result)) = latest.take()
            && id == self.sequence
        {
            self.pending = false;
            match result {
                Ok(report) => self.report = report,
                Err(_) => {
                    self.report = Report {
                        issue: Some(
                            "Could not read or save folder sizes. Check this account’s local settings folder.",
                        ),
                        ..Default::default()
                    };
                }
            }
        }
        if self.pending {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            ui.weak("Checking folder sizes…");
        } else {
            // Another window may have changed consent or cleared measurements.
            if self.checked.elapsed() >= Duration::from_secs(3) {
                self.send(Command::Status);
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else {
                ui.ctx().request_repaint_after(
                    Duration::from_secs(3).saturating_sub(self.checked.elapsed()),
                );
            }
        }
        if let Some(issue) = self.report.issue {
            ui.colored_label(ui.visuals().warn_fg_color, issue);
        }
    }

    pub fn settings(&mut self, ui: &mut egui::Ui) {
        self.poll(ui);
        ui.add_enabled_ui(!self.pending, |ui| {
            let mut enabled = self.report.enabled;
            if ui.checkbox(&mut enabled, "Keep folder sizes for 30 days").changed() {
                self.send(Command::Set(enabled));
            }
            theme::muted(ui, "While FFinder runs, it checks up to 256 of the largest indexed folders hourly. Paths and sizes stay on this PC. Turning this off clears them.");
            if self.report.enabled && ui.button("Clear folder sizes").clicked() {
                self.send(Command::Clear);
            } else if !self.report.enabled && self.report.issue.is_some() && ui.button("Remove unreadable history").clicked() {
                self.send(Command::Set(false));
            }
        });
    }

    pub fn growth(&mut self, ui: &mut egui::Ui) {
        self.poll(ui);
        if !self.report.enabled {
            ui.label("Turn on Folder sizes in Settings to compare measurements.");
            return;
        }
        if ui
            .add_enabled(!self.pending, egui::Button::new("Measure now"))
            .clicked()
        {
            self.send(Command::Measure);
        }
        let Some((first, last)) = self.report.dates else {
            theme::muted(ui, "Two measurements are needed to compare folder sizes.");
            return;
        };
        ui.label(format!("{} → {}", time_text(first), time_text(last)));
        theme::muted(
            ui,
            "Largest indexed folders only. Folders include their children. Unavailable measurements do not imply deletion.",
        );
        egui::ScrollArea::vertical()
            .id_salt("growth")
            .max_height(180.0)
            .show(ui, |ui| {
                for (path, change) in &self.report.changes {
                    let amount = match change {
                        Change::Bytes(delta, partial) => {
                            let sign = if *delta > 0 {
                                "+"
                            } else if *delta < 0 {
                                "−"
                            } else {
                                ""
                            };
                            let note = if *partial { " (partial)" } else { "" };
                            format!("{sign}{}{note}", size_text(delta.unsigned_abs() as u64))
                        }
                        Change::NotMeasured => "Not in latest measurement".to_owned(),
                        Change::NoBaseline => "No baseline".to_owned(),
                    };
                    ui.horizontal(|ui| {
                        ui.strong(amount);
                        let path = windows_path(path);
                        ui.add(egui::Label::new(&path).truncate())
                            .on_hover_text(path);
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn only_a_local_unredirected_profile_can_hold_folder_sizes() {
        let home = Path::new(r"C:\Users\example");
        let local = home.join("AppData").join("Local");
        assert!(local_profile(home, &local));
        assert!(!local_profile(home, Path::new(r"D:\Local")));
        assert!(!local_profile(
            Path::new(r"\\server\profile"),
            Path::new(r"\\server\profile\AppData\Local")
        ));
        assert!(!local_profile(
            Path::new(r"\\?\C:\profile"),
            Path::new(r"\\?\C:\profile\AppData\Local")
        ));
    }

    #[test]
    fn history_and_lock_paths_must_be_regular_files() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("profile.sizes");
        fs::create_dir(&file).unwrap();
        assert!(check_path(&file).is_err());
        assert!(check_path(&file.join("missing")).is_ok());
    }

    #[test]
    fn standalone_does_not_send_an_automatic_measurement() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profile.sizes");
        let mut history = History::default();
        history.reset(true);
        history.save(&path).unwrap();
        let (started, waiting) = mpsc::channel();
        let (_release, blocked) = mpsc::channel();
        let trends = Trends::new(
            SlowSearch {
                started,
                release: blocked,
            },
            path,
            false,
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while trends.latest.lock().unwrap().is_none() {
            assert!(waiting.try_recv().is_err());
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(waiting.try_recv().is_err());
    }

    struct SlowSearch {
        started: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }

    impl GuiIpcClient for SlowSearch {
        fn send(&mut self, request: IpcRequest) -> ServiceReply {
            use ffinder_core_model::{ItemId, ItemKind};
            use ffinder_query_engine::SearchResultRow;
            Ok(match request {
                IpcRequest::Negotiate { .. } => IpcResponse::Negotiated {
                    version: CURRENT_PROTOCOL_VERSION,
                },
                IpcRequest::FolderRoots => IpcResponse::FolderRoots {
                    roots: vec![FolderRootStatus::fresh("c", "C:/")],
                },
                IpcRequest::Search(_) => {
                    self.started.send(()).unwrap();
                    self.release.recv_timeout(Duration::from_secs(5)).unwrap();
                    IpcResponse::Search {
                        generation: SnapshotGeneration::new(1),
                        rows: vec![
                            SearchResultRow::new(ItemId::new(1), "C:/old").with_metadata(
                                ItemKind::Directory,
                                50,
                                1,
                            ),
                        ],
                        next_offset: None,
                        corrected: None,
                    }
                }
                _ => unreachable!(),
            })
        }
    }

    fn interrupted(action: Command, expected_enabled: bool) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.sizes");
        let mut initial = History::default();
        initial.reset(true);
        initial.save(&path).unwrap();
        let (started, waiting) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let other = path.clone();
        let worker = std::thread::spawn(move || {
            run(
                &other,
                &mut SlowSearch {
                    started,
                    release: blocked,
                },
                Command::Measure,
            )
            .unwrap()
        });
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut client = StartupErrorClient {
            error: GuiServiceError::transport("offline"),
        };
        run(&path, &mut client, action).unwrap();
        release.send(()).unwrap();
        let late = worker.join().unwrap();
        assert_eq!(late.enabled, expected_enabled);
        let saved = History::load(&path).unwrap();
        assert_eq!(saved.enabled, expected_enabled);
        assert!(saved.samples.is_empty());
    }

    #[test]
    fn another_window_disabling_during_measurement_wins() {
        interrupted(Command::Set(false), false);
    }

    #[test]
    fn another_window_clearing_during_measurement_wins_even_with_empty_baseline() {
        interrupted(Command::Clear, true);
    }

    fn sample(at: u32, folders: &[(&str, u64, bool)]) -> Snapshot {
        Snapshot {
            at,
            folders: folders
                .iter()
                .map(|(path, bytes, partial)| (path.to_string(), (*bytes, *partial)))
                .collect(),
        }
    }

    #[test]
    fn growth_ranks_comparable_paths_and_distinguishes_absence_from_zero() {
        let then = sample(
            10,
            &[
                ("same", 0, false),
                ("gone", 15, false),
                ("small", 9, false),
                ("big", 10, false),
                ("partial", 1, true),
            ],
        );
        let now = sample(
            20,
            &[
                ("big", 20, false),
                ("new", 60, false),
                ("same", 0, false),
                ("small", 4, false),
                ("partial", 30, false),
            ],
        );
        let changes = compare(&then, &now);
        assert_eq!(
            changes,
            [
                ("partial".into(), Change::Bytes(29, true)),
                ("big".into(), Change::Bytes(10, false)),
                ("same".into(), Change::Bytes(0, false)),
                ("small".into(), Change::Bytes(-5, false)),
                ("gone".into(), Change::NotMeasured),
                ("new".into(), Change::NoBaseline),
            ]
        );
    }

    #[test]
    fn folder_consent_and_clearing_are_independent_of_existing_settings() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("folder-sizes");
        let profile = temp.path().join("profile.ffprofile");
        fs::write(&profile, "filter\tReports\text:pdf\n").unwrap();
        let mut history = History::load(&file).unwrap();
        assert!(!history.enabled);
        history.record(sample(1, &[("C:/before", 20, false)]));
        history.save(&file).unwrap();
        assert!(!file.exists());
        history.reset(true);
        history.record(sample(2, &[("C:/after", 42, false)]));
        history.save(&file).unwrap();
        let mut history = History::load(&file).unwrap();
        assert_eq!(history.samples.len(), 1);
        assert_eq!(history.samples[0].folders["C:/after"], (42, false));
        history.reset(true);
        history.save(&file).unwrap();
        assert!(History::load(&file).unwrap().samples.is_empty());
        assert!(!fs::read_to_string(&file).unwrap().contains("after"));
        history.reset(false);
        history.save(&file).unwrap();
        assert!(!file.exists());
        assert_eq!(
            fs::read_to_string(profile).unwrap(),
            "filter\tReports\text:pdf\n"
        );
    }

    #[test]
    fn only_a_month_of_daily_baselines_and_the_latest_are_kept() {
        let mut history = History::default();
        history.reset(true);
        for at in (0..=45 * DAY).step_by(3600) {
            history.record(sample(at, &[("C:/", at.into(), false)]));
        }
        assert!(history.samples.len() <= 32);
        assert_eq!(history.samples.first().unwrap().at, 15 * DAY);
        assert_eq!(history.samples.last().unwrap().at, 45 * DAY);
        history.expire(76 * DAY);
        assert!(history.samples.is_empty());
    }

    #[test]
    fn corrupt_or_oversize_history_never_implies_consent() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("bad");
        fs::write(&path, "history_enabled\ttrue\n").unwrap();
        assert!(History::load(&path).is_err());
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_DISK_BYTES + 1)
            .unwrap();
        assert!(History::load(&path).is_err());
    }
}
