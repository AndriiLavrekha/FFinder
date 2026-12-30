//! Optional compact launcher surface driven by the existing global hotkey
//! (ADR 0017). Keeps `profile.ffprofile` (0.7.0) untouched by storing shortcut
//! mode separately in `FFLNC\0\x01`. Reserves leading `=` locally before IPC,
//! app lookup, or recents, and tracks selection strictly by stable identity so
//! late replies can never change what Enter activates.

pub(super) mod expressions;

use super::*;
use ffinder_user_profile::launcher::ShortcutMode;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

pub(super) const MAX_ROWS_PER_GROUP: usize = 8;

/// Closed internal list of permitted Windows Settings destinations.
const APPROVED_SETTINGS: &[(&str, &str)] = &[
    ("Display settings", "ms-settings:display"),
    ("Storage settings", "ms-settings:storagesense"),
    ("Installed apps", "ms-settings:appsfeatures"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("Privacy & security", "ms-settings:privacy"),
];

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(super) enum LauncherItemId {
    File(String),
    Recent(String),
    App {
        shortcut_path: String,
        target_exe: String,
    },
    Setting(&'static str),
    Command(&'static str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LauncherRow {
    pub id: LauncherItemId,
    pub label: String,
    pub subtitle: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum LauncherSource {
    Files,
    Apps,
}

#[derive(Default)]
pub(super) struct LauncherState {
    open: bool,
    was_hidden_before_open: bool,
    mode: ShortcutMode,
    mode_loaded: bool,
    mode_warning: Option<String>,
    query: String,
    last_eval_query: String,
    expr_result: Option<Result<expressions::ExpressionResult, &'static str>>,
    /// Distinct monotonic request ID per source (one outstanding per source).
    req_ids: HashMap<LauncherSource, u64>,
    file_rows: Vec<LauncherRow>,
    recent_rows: Vec<LauncherRow>,
    app_rows: Vec<LauncherRow>,
    selected_id: Option<LauncherItemId>,
    pending_files: Option<(u64, Receiver<Vec<LauncherRow>>)>,
    queued_file_query: Option<String>,
    pending_apps: Option<(u64, Receiver<Vec<LaunchAppEntry>>)>,
    cached_apps: Option<Vec<LaunchAppEntry>>,
    focus_requested: bool,
    issue: Option<String>,
}

impl LauncherState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub(super) fn mode(&self) -> ShortcutMode {
        self.mode
    }

    pub(super) fn mode_warning(&self) -> Option<&str> {
        self.mode_warning.as_deref()
    }

    /// Starts a new request ID for `source`, superseding any older in-flight reply.
    fn next_req_id(&mut self, source: LauncherSource) -> u64 {
        let entry = self.req_ids.entry(source).or_insert(0);
        *entry = entry.wrapping_add(1);
        *entry
    }

    /// Applies results for `source` ONLY if `req_id` matches the latest request.
    /// Keeps `selected_id` bound to stable identity; disarms Enter if that
    /// identity disappeared from the visible set.
    fn apply_source_results(
        &mut self,
        source: LauncherSource,
        req_id: u64,
        mut rows: Vec<LauncherRow>,
    ) -> bool {
        if self.req_ids.get(&source).copied() != Some(req_id) {
            return false;
        }
        rows.truncate(MAX_ROWS_PER_GROUP);
        match source {
            LauncherSource::Files => self.file_rows = rows,
            LauncherSource::Apps => self.app_rows = rows,
        }
        if let Some(sel) = &self.selected_id
            && !self.contains_id(sel)
        {
            self.selected_id = None;
        }
        true
    }

    fn contains_id(&self, id: &LauncherItemId) -> bool {
        self.file_rows.iter().any(|r| &r.id == id)
            || self.recent_rows.iter().any(|r| &r.id == id)
            || self.app_rows.iter().any(|r| &r.id == id)
            || self.setting_rows().iter().any(|r| &r.id == id)
            || self.command_rows().iter().any(|r| &r.id == id)
    }

    fn set_query(&mut self, next: String) {
        if self.query != next {
            self.query = next;
            // Disarm Enter whenever the query changes until the user re-selects or confirms.
            self.selected_id = None;
            self.file_rows.clear();
            self.queued_file_query = None;
            self.req_ids
                .entry(LauncherSource::Files)
                .and_modify(|v| *v = v.wrapping_add(1));
        }
    }

    fn clear_transient(&mut self) {
        self.query.clear();
        self.last_eval_query.clear();
        self.expr_result = None;
        self.file_rows.clear();
        self.recent_rows.clear();
        self.app_rows.clear();
        self.selected_id = None;
        self.pending_files = None;
        self.queued_file_query = None;
        self.pending_apps = None;
        self.focus_requested = false;
        self.issue = None;
    }

    fn command_rows(&self) -> Vec<LauncherRow> {
        let q = self.query.trim().to_lowercase();
        if q.starts_with('=') {
            return Vec::new();
        }
        [
            ("shelf", "Open file shelf"),
            ("tags", "Manage local tags"),
            ("compare", "Compare files or folders"),
            ("cleanup", "Cleanup suggestions"),
            ("similar", "Similar photos"),
            ("archives", "Inspect archive"),
            ("convert", "Convert images / PDF"),
            ("space", "Disk space"),
        ]
        .into_iter()
        .filter(|(_, label)| q.is_empty() || label.to_lowercase().contains(&q))
        .take(MAX_ROWS_PER_GROUP)
        .map(|(id, label)| LauncherRow {
            id: LauncherItemId::Command(id),
            label: label.to_owned(),
            subtitle: "FFinder tool".to_owned(),
        })
        .collect()
    }

    fn setting_rows(&self) -> Vec<LauncherRow> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() || q.starts_with('=') {
            return Vec::new();
        }
        APPROVED_SETTINGS
            .iter()
            .filter(|(label, _)| label.to_lowercase().contains(&q))
            .take(MAX_ROWS_PER_GROUP)
            .map(|(label, uri)| LauncherRow {
                id: LauncherItemId::Setting(uri),
                label: (*label).to_owned(),
                subtitle: "Windows Settings".to_owned(),
            })
            .collect()
    }
}

impl FFinderGuiApp {
    pub fn shortcut_mode(&mut self) -> ShortcutMode {
        if !self.launcher.mode_loaded
            && let Some(host) = &self.file_actions
        {
            self.launcher.mode_loaded = true;
            match host.launcher_mode() {
                Ok((mode, warn)) => {
                    self.launcher.mode = mode;
                    self.launcher.mode_warning = warn.map(str::to_owned);
                }
                Err(_) => {
                    self.launcher.mode = ShortcutMode::FullSearch;
                    self.launcher.mode_warning =
                        Some("Could not read launcher mode; defaulting to Full search.".into());
                }
            }
        }
        self.launcher.mode
    }

    pub(super) fn set_launcher_mode(&mut self, mode: ShortcutMode) {
        self.launcher.mode = mode;
        self.launcher.mode_loaded = true;
        if let Some(host) = &self.file_actions {
            match host.set_launcher_mode(mode) {
                Ok(()) => self.launcher.mode_warning = None,
                Err(e) => self.launcher.mode_warning = Some(e),
            }
        }
    }

    pub fn has_active_confirmation(&self) -> bool {
        self.recycle.is_some()
            || self.changes.is_open()
            || self.locks.is_some()
            || self.cleanup.is_open()
            || self.similar.is_open()
            || self.archives.is_open()
            || self.conversion.is_open()
    }

    pub fn is_launcher_open(&self) -> bool {
        self.launcher.open
    }

    /// Reloads recent-file consent read-only from `profile.ffprofile` so
    /// revocation in another window immediately clears launcher recents.
    fn reload_recent_consent(&mut self) -> bool {
        let path = self.state.profile_path.trim();
        if !path.is_empty() {
            match std::fs::read_to_string(path) {
                Ok(text) => match ffinder_user_profile::UserProfile::from_project_text(&text) {
                    Ok(profile) => {
                        self.state.recent = recent::Recent::from_profile(&profile);
                    }
                    Err(_) => {
                        self.state.recent = recent::Recent::default();
                    }
                },
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    self.state.recent = recent::Recent::default();
                }
                Err(_) => {
                    self.state.recent = recent::Recent::default();
                }
            }
        }
        if !self.state.recent.is_enabled() {
            self.launcher.recent_rows.clear();
            return false;
        }
        true
    }

    pub fn open_launcher(&mut self, was_hidden: bool) {
        self.launcher.clear_transient();
        self.launcher.was_hidden_before_open = was_hidden;
        self.launcher.open = true;
        self.launcher.focus_requested = true;
        // Recheck recent-file consent on disk on every show.
        let _ = self.reload_recent_consent();
        self.refresh_launcher_recents();
        if self.launcher.cached_apps.is_none()
            && let Some(host) = self.file_actions.clone()
        {
            let id = self.launcher.next_req_id(LauncherSource::Apps);
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("launcher-apps".into())
                .spawn(move || {
                    let _ = tx.send(host.list_launch_apps());
                })
                .is_ok()
            {
                self.launcher.pending_apps = Some((id, rx));
            }
        }
    }

    pub fn close_launcher_and_restore(&mut self, ctx: &egui::Context) {
        let hide = self.launcher.was_hidden_before_open;
        self.launcher.clear_transient();
        self.launcher.open = false;
        self.launcher.was_hidden_before_open = false;
        if hide {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.on_hud_hidden();
        }
    }

    /// Closes the compact launcher without hiding the full search window.
    pub fn dismiss_launcher_for_full_search(&mut self) {
        self.launcher.clear_transient();
        self.launcher.open = false;
        self.launcher.was_hidden_before_open = false;
    }

    fn schedule_launcher_file_search(&mut self) {
        let q = self.launcher.query.trim().to_owned();
        if q.is_empty()
            || expressions::is_expression_input(&self.launcher.query)
            || !matches!(
                ffinder_query_engine::split_client_query(&q),
                ffinder_query_engine::ClientQuerySplit::Ordinary
            )
        {
            self.launcher.file_rows.clear();
            self.launcher.queued_file_query = None;
            let _ = self.launcher.next_req_id(LauncherSource::Files);
            return;
        }
        if self.launcher.pending_files.is_some() {
            // Keep strictly one outstanding request per source; invalidate any older reply.
            let _ = self.launcher.next_req_id(LauncherSource::Files);
            self.launcher.queued_file_query = Some(q);
            return;
        }
        self.spawn_launcher_file_search(q);
    }

    fn spawn_launcher_file_search(&mut self, query: String) {
        if query.is_empty()
            || expressions::is_expression_input(&query)
            || !matches!(
                ffinder_query_engine::split_client_query(&query),
                ffinder_query_engine::ClientQuerySplit::Ordinary
            )
        {
            return;
        }
        let req_id = self.launcher.next_req_id(LauncherSource::Files);
        let factory = Arc::clone(&self.client_factory);
        let (tx, rx) = mpsc::sync_channel(1);
        let request = IpcRequest::Search(SearchRequest {
            query,
            page: PageSpec {
                offset: 0,
                limit: MAX_ROWS_PER_GROUP,
            },
            cancellation_id: None,
            sort: Some(SortOrder {
                field: GuiSortColumn::Relevance,
                descending: false,
            }),
            // Never leak recent-file ranking into launcher queries.
            preferred: Vec::new(),
        });
        if std::thread::Builder::new()
            .name("launcher-files".into())
            .spawn(move || {
                let mut client = factory();
                let mut out = Vec::new();
                if negotiate(client.as_mut()).is_ok()
                    && let Ok(IpcResponse::Search { rows, .. }) = client.send(request)
                {
                    for row in rows.iter().take(MAX_ROWS_PER_GROUP) {
                        let gui_row = row_to_gui_result(row);
                        out.push(LauncherRow {
                            id: LauncherItemId::File(gui_row.path.clone()),
                            label: crate::archives::escape_member_display(&gui_row.name),
                            subtitle: crate::archives::escape_member_display(&gui_row.path),
                        });
                    }
                }
                let _ = tx.send(out);
            })
            .is_ok()
        {
            self.launcher.pending_files = Some((req_id, rx));
        }
    }

    fn refresh_launcher_recents(&mut self) {
        self.launcher.recent_rows.clear();
        if !self.state.recent.is_enabled() {
            return;
        }
        let q = self.launcher.query.trim().to_lowercase();
        if q.starts_with('=') {
            return;
        }
        for path in self.state.recent.preferred() {
            if self.launcher.recent_rows.len() >= MAX_ROWS_PER_GROUP {
                break;
            }
            let name = display_name_from_path(&path);
            if q.is_empty() || name.to_lowercase().contains(&q) || path.to_lowercase().contains(&q)
            {
                self.launcher.recent_rows.push(LauncherRow {
                    id: LauncherItemId::Recent(path.clone()),
                    label: crate::archives::escape_member_display(&name),
                    subtitle: crate::archives::escape_member_display(&path),
                });
            }
        }
    }

    fn filter_cached_apps(&mut self) {
        self.launcher.app_rows.clear();
        let q = self.launcher.query.trim().to_lowercase();
        if q.is_empty() || q.starts_with('=') {
            return;
        }
        let rows: Vec<LauncherRow> = {
            let Some(apps) = &self.launcher.cached_apps else {
                return;
            };
            apps.iter()
                .filter(|a| a.display_name.to_lowercase().contains(&q))
                .take(MAX_ROWS_PER_GROUP)
                .map(|a| LauncherRow {
                    id: LauncherItemId::App {
                        shortcut_path: a.shortcut_path.clone(),
                        target_exe: a.target_exe.clone(),
                    },
                    label: crate::archives::escape_member_display(&a.display_name),
                    subtitle: crate::archives::escape_member_display(&a.target_exe),
                })
                .collect()
        };
        let id = self.launcher.next_req_id(LauncherSource::Apps);
        self.launcher
            .apply_source_results(LauncherSource::Apps, id, rows);
    }

    pub(super) fn drive_launcher(&mut self, ctx: &egui::Context) {
        if let Some((req_id, rx)) = &self.launcher.pending_files {
            match rx.try_recv() {
                Ok(rows) => {
                    let req_id = *req_id;
                    self.launcher.pending_files = None;
                    self.launcher
                        .apply_source_results(LauncherSource::Files, req_id, rows);
                    if self.launcher.open
                        && let Some(queued) = self.launcher.queued_file_query.take()
                    {
                        self.spawn_launcher_file_search(queued);
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.launcher.pending_files = None;
                    if self.launcher.open
                        && let Some(queued) = self.launcher.queued_file_query.take()
                    {
                        self.spawn_launcher_file_search(queued);
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((req_id, rx)) = &self.launcher.pending_apps {
            match rx.try_recv() {
                Ok(apps) => {
                    let matches =
                        self.launcher.req_ids.get(&LauncherSource::Apps).copied() == Some(*req_id);
                    self.launcher.pending_apps = None;
                    if matches {
                        self.launcher.cached_apps = Some(apps);
                        self.filter_cached_apps();
                    }
                }
                Err(TryRecvError::Disconnected) => self.launcher.pending_apps = None,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.launcher.open {
            return;
        }
        // Recheck recent consent live every frame so revocation clears immediately.
        if !self.state.recent.is_enabled() && !self.launcher.recent_rows.is_empty() {
            self.launcher.recent_rows.clear();
        }
        let mut close = false;
        let mut open_full_query: Option<String> = None;
        let mut activate_id: Option<LauncherItemId> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("compact_launcher")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 560.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Quick launcher"), "Quick launcher");
                if ui.button("Full search").clicked() {
                    // Never forward a leading-`=` calculation into IPC or a search tab.
                    open_full_query =
                        Some(if expressions::is_expression_input(&self.launcher.query) {
                            String::new()
                        } else {
                            self.launcher.query.clone()
                        });
                }
                close = ui.button("Close").clicked();
            });
            let mut draft = self.launcher.query.clone();
            let field = accessible(
                ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .hint_text("Search files, apps, tools, or = (12 + 8) * 3")
                        .desired_width(f32::INFINITY),
                ),
                "Launcher query",
            );
            if std::mem::take(&mut self.launcher.focus_requested) {
                field.request_focus();
            }
            if field.changed() {
                self.launcher.set_query(draft);
                self.launcher.issue = None;
                self.refresh_launcher_recents();
                self.filter_cached_apps();
                self.schedule_launcher_file_search();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            // Reserve leading `=` strictly locally before IPC, apps, or recents.
            if expressions::is_expression_input(&self.launcher.query) {
                if self.launcher.last_eval_query != self.launcher.query {
                    self.launcher.last_eval_query = self.launcher.query.clone();
                    self.launcher.expr_result =
                        Some(expressions::evaluate_expression(&self.launcher.query));
                }
                ui.separator();
                match &self.launcher.expr_result {
                    Some(Ok(res)) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&res.display);
                            if ui.button("Copy result").clicked() {
                                ctx.copy_text(res.display.clone());
                            }
                        });
                        ui.weak("Evaluated locally; never sent or saved to history.");
                    }
                    Some(Err(err)) => {
                        ui.colored_label(ui.visuals().warn_fg_color, *err);
                        ui.weak("Invalid expression stays local.");
                    }
                    None => {}
                }
                return;
            }
            // Check B1 local clauses (`tag:`, `content:`) -> send to full window for review.
            if matches!(
                ffinder_query_engine::split_client_query(&self.launcher.query),
                ffinder_query_engine::ClientQuerySplit::Local(_)
            ) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Tag and content clauses open in Full search for review.",
                );
                if ui.button("Open in Full search").clicked() {
                    open_full_query = Some(self.launcher.query.clone());
                }
                return;
            }
            if let Some(issue) = &self.launcher.issue {
                ui.colored_label(ui.visuals().error_fg_color, issue);
            }
            let mut visible_ids: Vec<LauncherItemId> = Vec::new();
            egui::ScrollArea::vertical()
                .id_salt("launcher_rows")
                .max_height((screen.height() - 150.0).max(80.0))
                .show(ui, |ui| {
                    let groups = [
                        ("Files & folders", self.launcher.file_rows.clone()),
                        ("Recent files", self.launcher.recent_rows.clone()),
                        ("Apps", self.launcher.app_rows.clone()),
                        ("Settings", self.launcher.setting_rows()),
                        ("Commands", self.launcher.command_rows()),
                    ];
                    for (heading, rows) in groups {
                        if rows.is_empty() {
                            continue;
                        }
                        ui.weak(heading);
                        for row in rows {
                            visible_ids.push(row.id.clone());
                            let selected = self.launcher.selected_id.as_ref() == Some(&row.id);
                            let resp = ui.selectable_label(selected, &row.label);
                            if resp.clicked() {
                                self.launcher.selected_id = Some(row.id.clone());
                                activate_id = Some(row.id);
                            }
                        }
                    }
                });
            if !visible_ids.is_empty() {
                let (down, up) = ctx.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::ArrowUp),
                    )
                });
                if down || up {
                    let cur = self
                        .launcher
                        .selected_id
                        .as_ref()
                        .and_then(|sel| visible_ids.iter().position(|id| id == sel));
                    let next = match (cur, down) {
                        (None, true) => 0,
                        (None, false) => visible_ids.len() - 1,
                        (Some(idx), true) => (idx + 1) % visible_ids.len(),
                        (Some(idx), false) => (idx + visible_ids.len() - 1) % visible_ids.len(),
                    };
                    self.launcher.selected_id = Some(visible_ids[next].clone());
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(sel) = self.launcher.selected_id.clone()
                && self.launcher.contains_id(&sel)
            {
                activate_id = Some(sel);
            }
        });
        if close || modal.should_close() {
            self.close_launcher_and_restore(ctx);
            return;
        }
        if let Some(q) = open_full_query {
            self.dismiss_launcher_for_full_search();
            self.open_query_in_tab(q);
            return;
        }
        if let Some(id) = activate_id {
            let is_recent = matches!(id, LauncherItemId::Recent(_));
            match id {
                LauncherItemId::Command(cmd) => {
                    self.dismiss_launcher_for_full_search();
                    match cmd {
                        "shelf" => self.open_shelf(vec![]),
                        "tags" => self.open_tags(vec![]),
                        "compare" => self.open_compare(None, None),
                        "cleanup" => self.open_cleanup(None),
                        "similar" => self.open_similar(None),
                        "archives" => self.open_archives(vec![]),
                        "convert" => self.open_conversion(vec![]),
                        "space" => self.open_space(None),
                        _ => {}
                    }
                }
                LauncherItemId::Setting(uri) => {
                    if let Some(host) = &self.file_actions {
                        match host.open_approved_setting(uri) {
                            Ok(()) => self.close_launcher_and_restore(ctx),
                            Err(err) => self.launcher.issue = Some(err),
                        }
                    }
                }
                LauncherItemId::App {
                    shortcut_path,
                    target_exe,
                } => {
                    if let Some(host) = &self.file_actions {
                        match host.launch_trusted_app(&shortcut_path, &target_exe) {
                            Ok(()) => self.close_launcher_and_restore(ctx),
                            Err(err) => self.launcher.issue = Some(err),
                        }
                    }
                }
                LauncherItemId::Recent(path) | LauncherItemId::File(path) => {
                    if is_recent && !self.reload_recent_consent() {
                        self.launcher.issue = Some("Recent files were disabled.".into());
                        return;
                    }
                    let mut shell = PlatformGuiShell { ctx };
                    let can_open = self
                        .file_actions
                        .as_ref()
                        .is_some_and(|h| h.can_open_directly(&path));
                    let res = if can_open {
                        shell.open_file(&path)
                    } else {
                        shell.open_containing_folder(&path)
                    };
                    match res {
                        Ok(()) => self.close_launcher_and_restore(ctx),
                        Err(err) => self.launcher.issue = Some(err),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_mode_defaults_to_full_search() {
        // Fresh state defaults to FullSearch without modifying profile.ffprofile.
        let mut state = LauncherState::default();
        assert_eq!(state.mode(), ShortcutMode::FullSearch);
        assert!(!state.is_open());

        // Round-trip a real 0.7.0 FFINDER-USER-PROFILE v2 document untouched.
        let mut profile = ffinder_user_profile::UserProfile::new(
            ffinder_user_profile::UserProfileSettings::history_disabled(),
        );
        profile.set_gui_preferences(
            ffinder_user_profile::GuiPreferences::default().with_shortcut("Ctrl+Alt+F"),
        );
        let text = profile.to_project_text();
        let loaded = ffinder_user_profile::UserProfile::from_project_text(&text).unwrap();
        assert_eq!(loaded.gui_preferences().shortcut(), Some("Ctrl+Alt+F"));
        state.mode = ShortcutMode::CompactLauncher;
        let encoded_mode = state.mode.encode();
        assert_eq!(
            ShortcutMode::decode(&encoded_mode).unwrap(),
            ShortcutMode::CompactLauncher
        );
        // Re-reading the unchanged 0.7.0 profile still succeeds identically.
        assert_eq!(
            ffinder_user_profile::UserProfile::from_project_text(&text)
                .unwrap()
                .gui_preferences()
                .shortcut(),
            Some("Ctrl+Alt+F")
        );
        assert!(ShortcutMode::decode(b"FFLNC\0\x99\x01").is_err());
        assert!(ShortcutMode::decode(b"corrupt").is_err());
    }

    #[test]
    fn late_results_cannot_change_activation() {
        let mut state = LauncherState::default();
        let req1 = state.next_req_id(LauncherSource::Files);
        let req2 = state.next_req_id(LauncherSource::Files);
        let cmd_id = LauncherItemId::Command("compare");
        state.selected_id = Some(cmd_id.clone());

        // Late reply for req1 is discarded.
        let applied_old = state.apply_source_results(
            LauncherSource::Files,
            req1,
            vec![LauncherRow {
                id: LauncherItemId::File(r"C:\old.txt".into()),
                label: "old.txt".into(),
                subtitle: String::new(),
            }],
        );
        assert!(!applied_old);
        assert!(state.file_rows.is_empty());
        assert_eq!(state.selected_id.as_ref(), Some(&cmd_id));

        // Current reply for req2 applies, keeping stable command selection intact.
        let applied_new = state.apply_source_results(
            LauncherSource::Files,
            req2,
            vec![LauncherRow {
                id: LauncherItemId::File(r"C:\new.txt".into()),
                label: "new.txt".into(),
                subtitle: String::new(),
            }],
        );
        assert!(applied_new);
        assert_eq!(state.selected_id.as_ref(), Some(&cmd_id));

        // Selecting a file that vanishes on a subsequent reply disarms Enter.
        let file_id = LauncherItemId::File(r"C:\new.txt".into());
        state.selected_id = Some(file_id);
        let req3 = state.next_req_id(LauncherSource::Files);
        state.apply_source_results(LauncherSource::Files, req3, vec![]);
        assert_eq!(state.selected_id, None);

        // Changing query also disarms Enter.
        state.selected_id = Some(cmd_id);
        state.set_query("hello".into());
        assert_eq!(state.selected_id, None);
    }

    #[test]
    fn open_full_search_reuses_identical_tab_or_creates_new() {
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        );
        app.state.search_text = "alpha".into();
        app.open_query_in_tab("beta".into());
        assert_eq!(app.state.search_text, "beta");
        app.open_query_in_tab("alpha".into());
        assert_eq!(app.state.search_text, "alpha");
        app.open_query_in_tab("alpha".into());
        assert_eq!(app.state.search_text, "alpha");
        // Launcher dismissal for full search clears transient state without hiding HUD.
        app.open_launcher(true);
        app.dismiss_launcher_for_full_search();
        assert!(!app.is_launcher_open());
        assert!(!app.is_hud_hidden());
    }

    #[test]
    fn launcher_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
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
            app.open_launcher(false);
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
            for label in ["Quick launcher", "Close", "Launcher query"] {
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
