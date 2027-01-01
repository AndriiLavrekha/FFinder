//! Opt-in notice about new GitHub releases, governed by ADR 0007.

use super::{AllowOverwrite, AtomicFile, Command, FFinderGuiApp, Write, egui, fs, theme};
use semver::Version;
use std::cmp::Ordering;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const REPOSITORY: &str = "https://github.com/AndriiLavrekha/FFinder";
const HEADER: &str = "FFINDER-UPDATES\t1";
const DAY: u64 = 86_400;
/// The network is often not ready when FFinder starts with Windows.
const START_TRIES: u8 = 5;
const RETRY: u64 = 60;

/// Installs a release. The host provides it only when it can update itself.
pub trait UpdateInstaller: Send + Sync {
    /// Downloads the release and checks its signature. Blocks.
    fn prepare(&self, version: &Version) -> Result<(), String>;
    /// Starts the installation, which continues once this process exits.
    fn launch(&self, version: &Version, show: bool) -> Result<(), String>;
    /// The outcome of the last installation, reported once.
    fn take_result(&self) -> Option<String>;
}

struct Preparing {
    version: Version,
    manual: bool,
    done: Receiver<Result<(), String>>,
}

/// The user's choice and the last answer. No permission unless `enabled` is set.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Saved {
    enabled: Option<bool>,
    last_check: u64,
    skipped: Option<Version>,
    available: Option<Version>,
    install: bool,
    /// Installed automatically at most once, so a failing update cannot loop.
    attempted: Option<Version>,
    /// Announced once, also across restarts.
    announced: Option<Version>,
}

impl Saved {
    fn to_text(&self) -> String {
        let mut text = format!("{HEADER}\nlast_check\t{}\n", self.last_check);
        if let Some(enabled) = self.enabled {
            text += &format!("enabled\t{enabled}\n");
        }
        if self.install {
            text += "install\ttrue\n";
        }
        for (name, version) in [
            ("skipped", &self.skipped),
            ("available", &self.available),
            ("attempted", &self.attempted),
            ("announced", &self.announced),
        ] {
            if let Some(version) = version {
                text += &format!("{name}\t{version}\n");
            }
        }
        text
    }

    fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return None;
        }
        let mut saved = Self::default();
        for line in lines {
            match line.split_once('\t')? {
                ("enabled", value) => saved.enabled = Some(value.parse().ok()?),
                ("last_check", value) => saved.last_check = value.parse().ok()?,
                ("skipped", value) => saved.skipped = Some(Version::parse(value).ok()?),
                ("available", value) => saved.available = Some(Version::parse(value).ok()?),
                ("install", value) => saved.install = value.parse().ok()?,
                ("attempted", value) => saved.attempted = Some(Version::parse(value).ok()?),
                ("announced", value) => saved.announced = Some(Version::parse(value).ok()?),
                _ => return None,
            }
        }
        Some(saved)
    }

    fn newer_than(&self, current: &Version) -> Option<&Version> {
        self.available
            .as_ref()
            .filter(|version| version.cmp_precedence(current) == Ordering::Greater)
    }
}

pub(super) struct Updates {
    /// Missing in development builds, which never check.
    current: Option<Version>,
    path: Option<PathBuf>,
    repository: String,
    saved: Saved,
    pending: Option<Receiver<Result<Option<Version>, String>>>,
    notice: Option<String>,
    installer: Option<Arc<dyn UpdateInstaller>>,
    preparing: Option<Preparing>,
    /// Checked and waiting for the window to close.
    ready: Option<Version>,
    /// Not downloaded again automatically until the next check.
    tried: Option<Version>,
    result: Option<String>,
    exit: bool,
    /// Tries left for the check at this start.
    start_tries: u8,
}

impl Updates {
    pub(super) fn disabled() -> Self {
        Self::new(None, None, REPOSITORY.into())
    }

    pub(super) fn load() -> Self {
        let path = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .map(|root| root.join("FFinder").join("updates.txt"));
        let current = option_env!("FFINDER_VERSION").and_then(|text| Version::parse(text).ok());
        Self::new(current, path, REPOSITORY.into())
    }

    fn new(current: Option<Version>, path: Option<PathBuf>, repository: String) -> Self {
        let mut updates = Self {
            current,
            path,
            repository,
            saved: Saved::default(),
            pending: None,
            notice: None,
            installer: None,
            preparing: None,
            ready: None,
            tried: None,
            result: None,
            exit: false,
            start_tries: START_TRIES,
        };
        updates.reload();
        updates
    }

    fn reload(&mut self) {
        self.saved = self
            .path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| Saved::from_text(&text))
            .unwrap_or_default();
    }

    /// Applies a change on top of what other windows have saved.
    fn change(&mut self, edit: impl FnOnce(&mut Saved)) -> bool {
        self.reload();
        edit(&mut self.saved);
        let saved = self.path.as_ref().is_some_and(|path| {
            path.parent()
                .is_some_and(|parent| fs::create_dir_all(parent).is_ok())
                && AtomicFile::new(path, AllowOverwrite)
                    .write(|file| file.write_all(self.saved.to_text().as_bytes()))
                    .is_ok()
        });
        self.notice = (!saved).then(|| "Could not save update settings.".into());
        saved
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.pending = None;
        self.change(|saved| {
            saved.enabled = Some(enabled);
            saved.available = None;
            saved.install &= enabled;
        });
    }

    fn set_install(&mut self, install: bool) {
        self.change(|saved| saved.install = install && saved.enabled == Some(true));
    }

    fn prepare(&mut self, version: Version, manual: bool, ctx: &egui::Context) {
        let Some(installer) = self.installer.clone() else {
            return;
        };
        let (sender, done) = mpsc::channel();
        let (target, ctx) = (version.clone(), ctx.clone());
        self.notice = None;
        self.ready = None;
        self.tried = Some(version.clone());
        self.preparing = Some(Preparing {
            version,
            manual,
            done,
        });
        std::thread::spawn(move || {
            let _ = sender.send(installer.prepare(&target));
            ctx.request_repaint();
        });
    }

    fn launch(&mut self, version: &Version, show: bool) {
        let Some(installer) = self.installer.clone() else {
            return;
        };
        if !self.change(|saved| saved.attempted = Some(version.clone())) {
            return;
        }
        match installer.launch(version, show) {
            Ok(()) => self.exit = true,
            Err(error) => {
                // Nothing was installed, so a later start tries again.
                self.change(|saved| saved.attempted = None);
                self.notice = Some(error);
            }
        }
    }

    fn drive_install(&mut self, hidden: bool, ctx: &egui::Context) {
        if let Some(preparing) = &self.preparing {
            let result = match preparing.done.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("The download stopped early.".into()),
            };
            let (version, manual) = (preparing.version.clone(), preparing.manual);
            self.preparing = None;
            match result {
                Ok(()) if manual => self.launch(&version, true),
                Ok(()) => self.ready = Some(version),
                Err(error) => self.notice = Some(error),
            }
            return;
        }
        if self.exit || self.installer.is_none() || !self.saved.install {
            self.ready = None;
            return;
        }
        if let Some(version) = self.ready.clone() {
            if hidden {
                self.ready = None;
                // Another window may have turned this off or skipped it.
                self.reload();
                if self.saved.install && self.newer() == Some(&version) {
                    self.launch(&version, false);
                }
            }
            return;
        }
        if let Some(version) = self.newer().cloned()
            && self.tried.as_ref() != Some(&version)
            && self.saved.attempted.as_ref() != Some(&version)
        {
            self.prepare(version, false, ctx);
        }
    }

    /// A new version to announce outside the window. `seen` means the user is
    /// already looking at FFinder. Otherwise it waits until `can_show`.
    fn announce(&mut self, seen: bool, can_show: impl FnOnce() -> bool) -> Option<Version> {
        let version = self.newer()?.clone();
        if self.saved.announced.as_ref() == Some(&version) || self.exit {
            return None;
        }
        // Automatic installation needs no attention unless it fails.
        let failed = self.saved.attempted.as_ref() == Some(&version)
            || (self.tried.as_ref() == Some(&version)
                && self.preparing.is_none()
                && self.ready.is_none());
        if self.saved.install && self.installer.is_some() && !failed {
            return None;
        }
        if !seen && !can_show() {
            return None;
        }
        let mut repeated = false;
        let saved = self.change(|saved| {
            repeated = saved.announced.as_ref() == Some(&version);
            saved.announced = Some(version.clone());
        });
        // Another window may have announced or skipped it.
        (saved && !seen && !repeated && self.newer() == Some(&version)).then_some(version)
    }

    fn dismiss(&mut self) {
        self.change(|saved| saved.available = None);
    }

    fn skip(&mut self) {
        self.change(|saved| saved.skipped = saved.available.take());
    }

    fn is_due(&self, now: u64) -> bool {
        let wait = match self.start_tries {
            START_TRIES => 0,
            0 => DAY,
            _ => RETRY,
        };
        self.saved.enabled == Some(true)
            && now
                .checked_sub(self.saved.last_check)
                .is_none_or(|elapsed| elapsed >= wait)
    }

    pub(super) fn check_if_due(&mut self, now: u64, ctx: &egui::Context) {
        if self.pending.is_some() || self.current.is_none() || !self.is_due(now) {
            return;
        }
        // Another window may have checked or opted out since this one loaded.
        self.reload();
        if self.is_due(now) {
            self.start(now, false, ctx);
        }
    }

    fn check_now(&mut self, now: u64, ctx: &egui::Context) {
        if self.pending.is_none() && self.current.is_some() {
            self.start(now, true, ctx);
        }
    }

    fn start(&mut self, now: u64, include_skipped: bool, ctx: &egui::Context) {
        // Record the attempt first, so a failure cannot repeat it in a loop.
        if !self.change(|saved| {
            saved.last_check = now;
            if include_skipped {
                saved.skipped = None;
            }
        }) {
            return;
        }
        self.start_tries = self.start_tries.saturating_sub(1);
        let (sender, receiver) = mpsc::channel();
        let (repository, ctx) = (self.repository.clone(), ctx.clone());
        self.pending = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(latest_release(&repository));
            ctx.request_repaint();
        });
    }

    pub(super) fn receive(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        let answer = match pending.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The update check stopped early.".into()),
        };
        self.pending = None;
        self.tried = None;
        match answer {
            Ok(latest) => {
                self.start_tries = 0;
                let saved = self.change(|saved| {
                    saved.available =
                        latest.filter(|version| saved.skipped.as_ref() != Some(version));
                });
                if saved && self.newer().is_none() {
                    self.notice = Some("No new version to show.".into());
                }
            }
            Err(error) => self.notice = Some(error),
        }
    }

    fn newer(&self) -> Option<&Version> {
        self.saved.newer_than(self.current.as_ref()?)
    }

    pub(super) fn render_notice(&mut self, ui: &mut egui::Ui) {
        if let Some(result) = &self.result {
            let mut close = false;
            theme::callout(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::strong(result.as_str()));
                    close = ui.button("OK").clicked();
                });
            });
            if close {
                self.result = None;
            }
        }
        let Some(current) = &self.current else {
            return;
        };
        if let Some(version) = self.newer() {
            let text = format!("FFinder {version} is available. You have {current}.");
            theme::callout(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::strong(text));
                    if self.preparing.is_some() || self.exit {
                        ui.spinner();
                        ui.label("Downloading and checking the update…");
                        return;
                    }
                    if self.installer.is_some()
                        && ui
                            .button("Install and restart")
                            .on_hover_text("Search is unavailable for a moment.")
                            .clicked()
                        && let Some(version) = self.newer().cloned()
                    {
                        self.prepare(version, true, ui.ctx());
                    }
                    if ui.button("View release").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                            "{REPOSITORY}/releases/latest"
                        )));
                    }
                    if ui.button("Skip this version").clicked() {
                        self.skip();
                    }
                    if ui.button("Later").clicked() {
                        self.dismiss();
                    }
                });
                if let Some(notice) = &self.notice {
                    ui.label(notice);
                }
            });
        } else if self.saved.enabled.is_none() {
            theme::callout(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::strong(
                        "Check GitHub for new versions at every start and once a day?",
                    ));
                    if ui.button("Yes, check").clicked() {
                        self.set_enabled(true);
                    }
                    if ui.button("No thanks").clicked() {
                        self.set_enabled(false);
                    }
                });
                theme::muted(ui, DISCLOSURE);
                self.render_result(ui);
            });
        }
    }

    fn render_result(&self, ui: &mut egui::Ui) {
        if self.pending.is_some() {
            ui.label("Checking GitHub…");
        } else if let Some(notice) = &self.notice {
            ui.label(notice);
        }
    }

    pub(super) fn render_settings(&mut self, ui: &mut egui::Ui) {
        let Some(current) = &self.current else {
            ui.label("This is a development build. Update checks are unavailable.");
            return;
        };
        ui.label(format!("Installed version {current}"));
        let mut enabled = self.saved.enabled == Some(true);
        if ui
            .checkbox(
                &mut enabled,
                "Check GitHub for new versions at every start and once a day",
            )
            .changed()
        {
            self.set_enabled(enabled);
        }
        theme::muted(ui, DISCLOSURE);
        if self.installer.is_some() {
            let mut install = self.saved.install;
            if ui
                .add_enabled(
                    enabled,
                    egui::Checkbox::new(&mut install, "Install updates automatically"),
                )
                .changed()
            {
                self.set_install(install);
            }
            ui.label("Signed updates install after you close the window. FFinder then restarts in the tray.");
        } else {
            ui.label(
                "This copy cannot install updates itself. Download them from the release page.",
            );
        }
        if ui
            .add_enabled(self.pending.is_none(), egui::Button::new("Check now"))
            .clicked()
        {
            self.check_now(unix_time(), ui.ctx());
        }
        self.render_result(ui);
        if let Some(version) = self.newer() {
            ui.label(theme::strong(format!(
                "FFinder {version} is available. Open Search to see your options."
            )));
        }
    }
}

const DISCLOSURE: &str = "FFinder sends no file names, searches or identifiers. GitHub can see your IP address. Nothing is downloaded unless you choose to install.";

impl FFinderGuiApp {
    pub(super) fn drive_updates(&mut self, ctx: &egui::Context) {
        self.updates.receive();
        self.updates.check_if_due(unix_time(), ctx);
        if !self.file_operation_active() {
            self.updates.drive_install(self.hud_hidden, ctx);
        }
    }

    /// Lets this copy install releases. Reports the last installation.
    pub fn enable_updates(&mut self, installer: Arc<dyn UpdateInstaller>) {
        self.updates.result = installer.take_result();
        self.updates.installer = Some(installer);
    }

    /// A new version that the host should announce, once per version.
    pub fn take_update_announcement(
        &mut self,
        ctx: &egui::Context,
        can_show: impl FnOnce() -> bool,
    ) -> Option<String> {
        let focused = ctx.input(|input| input.viewport().focused) == Some(true);
        self.updates
            .announce(focused && !self.hud_hidden, can_show)
            .map(|version| version.to_string())
    }

    /// True once, when the host must exit so an update can continue.
    pub fn take_update_exit(&mut self) -> bool {
        std::mem::take(&mut self.updates.exit)
    }
}

fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Asks where the latest-release link points, without following it.
fn latest_release(repository: &str) -> Result<Option<Version>, String> {
    // Only the local test server uses plain HTTP.
    let local = cfg!(test) && repository.starts_with("http://127.0.0.1:");
    let protocol = if local { "=http" } else { "=https" };
    let output = system_command("curl.exe")?
        // Must come first: ignores the user's curl configuration.
        .arg("--disable")
        .args(["--silent", "--head", "--max-time", "15"])
        .args(["--proto", protocol])
        .args(["--user-agent", "FFinder", "--output", "NUL"])
        .args(["--write-out", "%{http_code} %{redirect_url}"])
        .arg(format!("{repository}/releases/latest"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not start the update check: {error}"))?;
    if !output.status.success() {
        return Err("Could not reach GitHub.".into());
    }
    parse_answer(repository, &String::from_utf8_lossy(&output.stdout))
}

/// A program from the Windows system folder, without a console window.
#[cfg(windows)]
pub fn system_command(name: &str) -> Result<Command, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(super::windows_directory()?.join("System32").join(name));
    command.creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

#[cfg(not(windows))]
pub fn system_command(_name: &str) -> Result<Command, String> {
    Err("Update checks are only implemented for Windows.".into())
}

/// `None` means the repository has no published release.
fn parse_answer(repository: &str, answer: &str) -> Result<Option<Version>, String> {
    let unexpected = || "GitHub returned an unexpected answer.".to_owned();
    match answer.split_once(' ') {
        Some(("404", _)) => Err("No public releases were found.".into()),
        Some(("302", target)) => {
            let rest = target
                .strip_prefix(repository)
                .and_then(|rest| rest.strip_prefix("/releases"))
                .ok_or_else(unexpected)?;
            if rest.is_empty() {
                return Ok(None);
            }
            let tag = rest.strip_prefix("/tag/").ok_or_else(unexpected)?;
            Version::parse(tag.strip_prefix('v').unwrap_or(tag))
                .map(Some)
                .map_err(|_| unexpected())
        }
        _ => Err(unexpected()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use std::io::Read;
    use std::net::TcpListener;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const NOW: u64 = 1_800_000_000;

    /// Answers every request like GitHub's latest-release link.
    fn github(tag: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let repository = format!("http://{}/owner/app", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (seen, base) = (Arc::clone(&requests), repository.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut text = Vec::new();
                while !text.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    if stream.read(&mut byte).unwrap() == 0 {
                        break;
                    }
                    text.push(byte[0]);
                }
                seen.lock().unwrap().push(String::from_utf8(text).unwrap());
                write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {base}/releases/tag/{tag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        (repository, requests)
    }

    fn updates(repository: &str, directory: &Path) -> Updates {
        Updates::new(
            Version::parse("1.0.0").ok(),
            Some(directory.join("updates.txt")),
            repository.into(),
        )
    }

    fn finish(updates: &mut Updates) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while updates.pending.is_some() {
            assert!(Instant::now() < deadline, "check did not finish");
            updates.receive();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn labels(updates: &mut Updates) -> Vec<String> {
        labels_of(|ui| updates.render_notice(ui))
    }

    fn labels_of(mut render: impl FnMut(&mut egui::Ui)) -> Vec<String> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| render(ui));
        });
        let tree = output.platform_output.accesskit_update.unwrap();
        let mut labels: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.role(), Role::Button | Role::CheckBox))
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        labels.sort();
        labels
    }

    #[test]
    fn nothing_is_requested_until_the_user_agrees_and_then_at_each_start_and_once_a_day() {
        let directory = tempfile::tempdir().unwrap();
        let (repository, requests) = github("v1.1.0");
        let ctx = egui::Context::default();
        let mut app = updates(&repository, directory.path());
        app.check_if_due(NOW, &ctx);
        assert!(app.pending.is_none());
        assert_eq!(labels(&mut app), ["No thanks", "Yes, check"]);

        app.set_enabled(true);
        app.check_if_due(NOW, &ctx);
        finish(&mut app);
        assert_eq!(
            labels(&mut app),
            ["Later", "Skip this version", "View release"]
        );
        app.check_if_due(NOW + DAY - 1, &ctx);
        assert!(app.pending.is_none());
        assert_eq!(
            labels_of(|ui| app.render_settings(ui)),
            [
                "Check GitHub for new versions at every start and once a day",
                "Check now"
            ]
        );

        // A restart keeps both the choice and the notice, and checks once more.
        let mut app = updates(&repository, directory.path());
        assert_eq!(app.saved.available, Version::parse("1.1.0").ok());
        app.check_if_due(NOW + 1, &ctx);
        finish(&mut app);
        app.check_if_due(NOW + DAY, &ctx);
        assert!(app.pending.is_none());

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let request = requests[0].to_lowercase();
        assert!(request.starts_with("head /owner/app/releases/latest http/1.1\r\n"));
        assert!(!request.contains("1.0.0"), "{request}");
        assert!(!request.contains("cookie"), "{request}");
    }

    #[test]
    fn a_failed_check_at_start_is_repeated_a_few_times() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        // Nothing answers, as before the network is ready.
        let mut app = updates("http://127.0.0.1:9", directory.path());
        app.set_enabled(true);
        for attempt in 0..5 {
            let now = NOW + attempt * 60;
            app.check_if_due(now, &ctx);
            assert!(app.pending.is_some(), "attempt {attempt}");
            finish(&mut app);
            app.check_if_due(now + 59, &ctx);
            assert!(app.pending.is_none());
        }
        app.check_if_due(NOW + 4 * 60 + DAY - 1, &ctx);
        assert!(app.pending.is_none());
        app.check_if_due(NOW + 4 * 60 + DAY, &ctx);
        assert!(app.pending.is_some());
    }

    #[test]
    fn later_returns_with_the_next_check_but_a_skipped_version_does_not() {
        let directory = tempfile::tempdir().unwrap();
        let (repository, _) = github("1.1.0");
        let ctx = egui::Context::default();
        let mut app = updates(&repository, directory.path());
        app.set_enabled(true);
        app.check_if_due(NOW, &ctx);
        finish(&mut app);
        app.dismiss();
        assert!(labels(&mut app).is_empty());

        app.check_if_due(NOW + DAY, &ctx);
        finish(&mut app);
        assert!(app.saved.available.is_some());
        app.skip();
        app.check_if_due(NOW + 2 * DAY, &ctx);
        finish(&mut app);
        assert!(app.saved.available.is_none());

        app.check_now(NOW + 2 * DAY, &ctx);
        finish(&mut app);
        assert!(app.saved.available.is_some());
    }

    #[test]
    fn turning_checks_off_in_one_window_stops_another() {
        let directory = tempfile::tempdir().unwrap();
        let (repository, requests) = github("1.1.0");
        let ctx = egui::Context::default();
        let mut first = updates(&repository, directory.path());
        first.set_enabled(true);
        let mut second = updates(&repository, directory.path());
        first.set_enabled(false);
        second.check_if_due(NOW, &ctx);
        assert!(second.pending.is_none());
        assert_eq!(second.saved.enabled, Some(false));

        // Switching off and on does not reset the daily limit.
        first.start_tries = 0;
        first.change(|saved| saved.last_check = NOW);
        first.set_enabled(false);
        first.set_enabled(true);
        first.check_if_due(NOW + 1, &ctx);
        assert!(first.pending.is_none());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn an_attempt_that_cannot_be_recorded_is_not_made() {
        let directory = tempfile::tempdir().unwrap();
        let (repository, requests) = github("1.1.0");
        let ctx = egui::Context::default();
        let mut app = updates(&repository, directory.path());
        // A directory in place of the file makes the save fail.
        fs::create_dir(directory.path().join("updates.txt")).unwrap();
        app.check_now(NOW, &ctx);
        assert!(app.pending.is_none());
        assert!(app.notice.as_deref().unwrap().contains("save"));
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn a_build_without_a_release_version_never_asks_or_checks() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = updates("http://127.0.0.1:9", directory.path());
        app.set_enabled(true);
        app.current = None;
        app.check_if_due(NOW, &ctx);
        app.check_now(NOW, &ctx);
        assert!(app.pending.is_none());
        app.saved.enabled = None;
        assert!(labels(&mut app).is_empty());
    }

    #[test]
    #[ignore = "contacts github.com"]
    fn the_live_github_link_is_understood() {
        let latest = latest_release("https://github.com/BurntSushi/ripgrep").unwrap();
        assert!(latest.unwrap() >= Version::new(14, 0, 0));
    }

    #[test]
    fn only_versions_from_this_repository_are_accepted() {
        let base = "https://github.com/owner/app";
        let parse = |answer: &str| parse_answer(base, answer);
        assert_eq!(
            parse("302 https://github.com/owner/app/releases/tag/v2.0.0-preview.1"),
            Ok(Version::parse("2.0.0-preview.1").ok())
        );
        assert_eq!(parse("302 https://github.com/owner/app/releases"), Ok(None));
        for answer in [
            "404 ",
            "200 ",
            "",
            "302 https://example.com/owner/app/releases/tag/v2.0.0",
            "302 https://github.com/owner/app-evil/releases/tag/v2.0.0",
            "302 https://github.com/owner/app/releases/tag/newest",
            "302 https://github.com/owner/app/releases/tag/v2.0.0/../x",
        ] {
            assert!(parse(answer).is_err(), "{answer}");
        }
    }

    #[derive(Default)]
    struct FakeInstaller {
        fail: bool,
        refuse_launch: bool,
        calls: Mutex<Vec<String>>,
    }

    impl UpdateInstaller for FakeInstaller {
        fn prepare(&self, version: &Version) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("prepare {version}"));
            if self.fail {
                Err("bad signature".into())
            } else {
                Ok(())
            }
        }
        fn launch(&self, version: &Version, show: bool) -> Result<(), String> {
            let call = format!("launch {version} show={show}");
            self.calls.lock().unwrap().push(call);
            if self.refuse_launch {
                Err("busy".into())
            } else {
                Ok(())
            }
        }
        fn take_result(&self) -> Option<String> {
            None
        }
    }

    fn installable(directory: &Path, fail: bool) -> (Updates, Arc<FakeInstaller>) {
        let mut app = updates("http://127.0.0.1:9", directory);
        app.set_enabled(true);
        app.change(|saved| saved.available = Version::parse("1.1.0").ok());
        let installer = Arc::new(FakeInstaller {
            fail,
            ..Default::default()
        });
        app.installer = Some(Arc::clone(&installer) as _);
        (app, installer)
    }

    fn drive(app: &mut Updates, hidden: bool) {
        let ctx = egui::Context::default();
        for _ in 0..40 {
            app.drive_install(hidden, &ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn an_active_change_defers_window_close_and_installation() {
        let directory = tempfile::tempdir().unwrap();
        let (mut updates, installer) = installable(directory.path(), false);
        updates.set_install(true);
        updates.ready = Version::parse("1.1.0").ok();
        let mut app = crate::FFinderGuiApp::with_state(
            crate::StartupErrorClient {
                error: crate::GuiServiceError::transport("offline"),
            },
            crate::FFinderGuiState::new(),
        );
        app.updates = updates;
        app.hud_hidden = true;
        let (_sender, receiver) = std::sync::mpsc::channel();
        app.recycle = Some(crate::actions::Recycle::Working(receiver, Vec::new()));

        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let ctx = egui::Context::default();
        let output = ctx.run(input, |ctx| {
            app.guard_close(ctx);
            app.drive_updates(ctx);
        });
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert!(installer.calls.lock().unwrap().is_empty());

        app.recycle = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.drive_updates(ctx));
        assert_eq!(
            *installer.calls.lock().unwrap(),
            ["launch 1.1.0 show=false"]
        );
    }

    #[test]
    fn nothing_is_installed_without_the_second_opt_in() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, installer) = installable(directory.path(), false);
        drive(&mut app, true);
        assert!(installer.calls.lock().unwrap().is_empty());
        assert!(labels(&mut app).contains(&"Install and restart".to_owned()));

        app.prepare(Version::new(1, 1, 0), true, &egui::Context::default());
        drive(&mut app, false);
        assert_eq!(
            *installer.calls.lock().unwrap(),
            ["prepare 1.1.0", "launch 1.1.0 show=true"]
        );
        assert!(app.exit);
    }

    #[test]
    fn automatic_installation_waits_for_the_window_to_close_and_runs_once() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, installer) = installable(directory.path(), false);
        app.set_install(true);
        drive(&mut app, false);
        assert_eq!(*installer.calls.lock().unwrap(), ["prepare 1.1.0"]);
        assert!(!app.exit);
        drive(&mut app, true);
        assert_eq!(installer.calls.lock().unwrap().len(), 2);
        assert!(app.exit);

        // The old version starts again after a failed installation.
        let mut app = updates("http://127.0.0.1:9", directory.path());
        app.installer = Some(Arc::clone(&installer) as _);
        assert!(app.saved.install && app.newer().is_some());
        drive(&mut app, true);
        assert_eq!(installer.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_refused_launch_is_deferred_to_the_next_start() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = installable(directory.path(), false);
        app.set_install(true);
        let installer = Arc::new(FakeInstaller {
            refuse_launch: true,
            ..Default::default()
        });
        app.installer = Some(Arc::clone(&installer) as _);
        drive(&mut app, true);
        assert_eq!(installer.calls.lock().unwrap().len(), 2);
        assert_eq!(app.notice.as_deref(), Some("busy"));
        assert!(!app.exit);

        let mut next = updates("http://127.0.0.1:9", directory.path());
        next.installer = Some(Arc::clone(&installer) as _);
        drive(&mut next, true);
        assert_eq!(installer.calls.lock().unwrap().len(), 4);
    }

    #[test]
    fn a_rejected_download_is_not_installed_or_retried_in_a_loop() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, installer) = installable(directory.path(), true);
        app.set_install(true);
        drive(&mut app, true);
        assert_eq!(*installer.calls.lock().unwrap(), ["prepare 1.1.0"]);
        assert_eq!(app.notice.as_deref(), Some("bad signature"));
        assert!(!app.exit);
    }

    #[test]
    fn turning_installation_off_cancels_a_waiting_update() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, installer) = installable(directory.path(), false);
        app.set_install(true);
        drive(&mut app, false);
        let mut other = updates("http://127.0.0.1:9", directory.path());
        other.set_enabled(false);
        assert!(!other.saved.install);
        drive(&mut app, true);
        assert_eq!(*installer.calls.lock().unwrap(), ["prepare 1.1.0"]);
        assert!(!app.exit);
    }

    #[test]
    fn each_new_version_is_announced_once_unless_the_user_already_saw_it() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = installable(directory.path(), false);
        assert_eq!(app.announce(false, || false), None);
        assert_eq!(app.announce(false, || true), Some(Version::new(1, 1, 0)));
        assert_eq!(app.announce(false, || true), None);
        let mut restarted = updates("http://127.0.0.1:9", directory.path());
        assert_eq!(restarted.announce(false, || true), None);

        restarted.change(|saved| saved.available = Some(Version::new(1, 2, 0)));
        assert_eq!(restarted.announce(true, || true), None);
        assert_eq!(restarted.announce(false, || true), None);
        // This window still holds the old answer.
        assert_eq!(app.announce(false, || true), None);

        app.change(|saved| saved.available = Some(Version::new(1, 3, 0)));
        restarted.skip();
        app.saved.available = Some(Version::new(1, 3, 0));
        assert_eq!(app.announce(false, || true), None);
    }

    #[test]
    fn automatic_installation_is_announced_only_after_it_fails() {
        for fail in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let (mut app, _) = installable(directory.path(), fail);
            app.set_install(true);
            assert_eq!(app.announce(false, || true), None);
            drive(&mut app, false);
            assert_eq!(app.announce(false, || true).is_some(), fail);
        }
    }

    #[test]
    fn older_equal_and_rebuilt_versions_are_not_updates() {
        let mut saved = Saved::default();
        let current = Version::parse("1.0.0").unwrap();
        for (latest, newer) in [
            ("0.9.9", false),
            ("1.0.0-preview.9", false),
            ("1.0.0", false),
            ("1.0.0+rebuild", false),
            ("1.0.1", true),
            ("1.10.0", true),
        ] {
            saved.available = Version::parse(latest).ok();
            assert_eq!(saved.newer_than(&current).is_some(), newer, "{latest}");
        }
    }

    #[test]
    fn saved_choices_round_trip_and_damage_means_no_permission() {
        let saved = Saved {
            enabled: Some(true),
            last_check: NOW,
            skipped: Version::parse("1.1.0").ok(),
            available: Version::parse("1.2.0-preview.1").ok(),
            install: true,
            attempted: Version::parse("1.0.1").ok(),
            announced: Version::parse("1.2.0-preview.1").ok(),
        };
        assert_eq!(Saved::from_text(&saved.to_text()), Some(saved.clone()));
        assert_eq!(Saved::from_text(""), None);
        assert_eq!(Saved::from_text("enabled\ttrue\n"), None);
        let damaged = saved.to_text().replace("true", "maybe");
        assert_eq!(Saved::from_text(&damaged), None);
    }
}
