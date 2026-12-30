use super::*;
use rules::{Case, Date, Rules};

const PAGE: usize = 20;
const COPY_POLICY: &str = "Copies verified bytes only. New files inherit destination permissions and get new timestamps. Encrypted files and extra streams, including download origin markings, are blocked.";

fn title(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Rename => "Rename",
        ChangeKind::Copy => "Copy to",
        ChangeKind::Move => "Move to",
        ChangeKind::Undo => "Undo last rename",
        ChangeKind::Finish => "Finish changes",
        ChangeKind::Restore => "Restore originals",
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, limit: usize) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        crate::accessible(
            ui.add(
                egui::TextEdit::singleline(value)
                    // Labels above come and go. The id must not move with them.
                    .id_salt(label)
                    .char_limit(limit)
                    .desired_width(ui.available_width().max(80.0)),
            ),
            label,
        )
        .changed()
    })
    .inner
}

fn rules_editor(ui: &mut egui::Ui, r: &mut Rules) {
    ui.checkbox(&mut r.extension, "Include the last extension");
    ui.label("By default, archive.tar.gz keeps .gz and .env is one stem. Uppercase turns straße into STRASSE.");
    field(ui, "Find", &mut r.find, 129);
    field(ui, "Replace with", &mut r.replace, 256);
    ui.checkbox(&mut r.regex, "Regular expression");
    if r.regex {
        ui.label("Use $1 for a capture, $0 for the match and $$ for a dollar sign. Up to 128 bytes and 128 nonempty matches per name.");
    }
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut r.case, Case::Keep, "Keep case");
        ui.selectable_value(&mut r.case, Case::Lower, "Lowercase");
        ui.selectable_value(&mut r.case, Case::Upper, "Uppercase");
        ui.checkbox(&mut r.trim, "Trim spaces");
    });
    field(ui, "Remove characters", &mut r.remove, 256);
    field(ui, "Prefix", &mut r.prefix, 256);
    field(ui, "Suffix", &mut r.suffix, 256);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut r.number, "Append number");
        if r.number {
            ui.label("Start");
            crate::accessible(ui.add(egui::DragValue::new(&mut r.start)), "Start number");
            ui.label("Digits");
            crate::accessible(
                ui.add(egui::DragValue::new(&mut r.width).range(1..=20)),
                "Minimum digits",
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Prepend local YYYY-MM-DD");
        ui.selectable_value(&mut r.date, Date::None, "None");
        ui.selectable_value(&mut r.date, Date::Created, "Created");
        ui.selectable_value(&mut r.date, Date::Modified, "Modified");
    });
    if ui.button("Reset rules").clicked() {
        *r = Rules::default();
    }
}

fn pages(ui: &mut egui::Ui, page: &mut usize, total: usize) -> std::ops::Range<usize> {
    let count = total.div_ceil(PAGE);
    *page = (*page).min(count.saturating_sub(1));
    if count > 1 {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(*page > 0, egui::Button::new("Previous"))
                .clicked()
            {
                *page -= 1;
            }
            ui.label(format!("Page {} of {count}", *page + 1));
            if ui
                .add_enabled(*page + 1 < count, egui::Button::new("Next"))
                .clicked()
            {
                *page += 1;
            }
            crate::accessible(
                ui.add(
                    egui::DragValue::new(page)
                        .range(0..=count - 1)
                        .custom_formatter(|n, _| format!("{}", n as usize + 1))
                        .custom_parser(|s| Some(s.parse::<f64>().ok()? - 1.0)),
                ),
                "Page number",
            );
        });
    }
    let start = *page * PAGE;
    start..total.min(start + PAGE)
}

fn lock_button(ui: &mut egui::Ui, path: &str, stamp: Option<FileStamp>, action: &mut Action) {
    if !stamp.is_some_and(|s| s.directory) && ui.button("What’s using this file?").clicked() {
        *action = Action::Locks(path.into(), stamp);
    }
}

impl Session {
    pub(super) fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        let screen = ctx.screen_rect().size();
        let popup = egui::Modal::new(egui::Id::new("review_file_changes")).show(ctx, |ui| {
            ui.set_width((screen.x - 52.0).clamp(170.0, 720.0));
            let (heading, count) = match &self.stage {
                Stage::Review(plan) => ("Review", plan.rows.len()),
                Stage::Result(report) => ("Results", report.rows.len()),
                Stage::Recovery(_) | Stage::Acknowledge(_) | Stage::Message(_) => ("Recovery", 0),
                Stage::Edit => (title(self.draft.kind), self.draft.items.len()),
            };
            ui.horizontal_wrapped(|ui| {
                ui.heading(heading);
                if count > 0 {
                    ui.label(format!("{} · {count} items", self.draft.origin));
                }
                if matches!(self.stage, Stage::Review(_) | Stage::Result(_)) {
                    ui.label(title(self.draft.kind));
                }
            });
            let running = self.job.as_ref().map(|j| j.task);
            let close = match running {
                Some(Task::Apply) => "Stop safely",
                Some(Task::Export) => "Please wait",
                _ if matches!(self.stage, Stage::Result(_) | Stage::Message(_)) => "Close",
                _ => "Cancel",
            };
            let cancel = ui.add_enabled(running != Some(Task::Export), egui::Button::new(close));
            if std::mem::take(&mut self.focus_cancel) {
                cancel.request_focus();
            }
            if cancel.clicked() {
                action = Action::Close;
            }
            ui.separator();
            let id = std::mem::discriminant(&self.stage);
            let tallest = (screen.y - 125.0).clamp(42.0, 660.0);
            egui::ScrollArea::vertical()
                .id_salt(("change_content", id))
                .max_height(tallest)
                // The dialog is sized by its last frame, often just a spinner.
                .min_scrolled_height(tallest)
                .auto_shrink([false, true])
                .show(ui, |ui| self.content(ui, &mut action));
        });
        // Escape cancels. A stray click beside the dialog must not.
        if popup.should_close() && !popup.backdrop_response.clicked() {
            Action::Close
        } else {
            action
        }
    }

    fn content(&mut self, ui: &mut egui::Ui, action: &mut Action) {
        if let Some(job) = self.job.as_ref().filter(|j| j.task != Task::Names) {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(job.task.label());
            });
            if job.cancel.load(Ordering::Relaxed) {
                ui.label("Waiting for the current step. Completed changes will be reported.");
            }
            return;
        }
        // Scopes keep later widget ids, and so keyboard focus, in place
        // while their contents come and go.
        ui.scope(|ui| {
            if let Some(issue) = &self.issue {
                ui.label(issue);
            }
        });
        match &self.stage {
            Stage::Edit => self.editor(ui, action),
            Stage::Review(plan) => review(
                ui,
                plan,
                &self.draft,
                self.preview.as_ref(),
                &mut self.page,
                &mut self.ack_exclusion_warnings,
                action,
            ),
            Stage::Result(report) => {
                ui.label(&report.message);
                if report.pending {
                    ui.label("Some files may still have temporary names. Review recovery before any new changes.");
                    if ui.button("Review recovery").clicked() {
                        *action = Action::Recover;
                    }
                }
                let retry = !report.pending && !self.draft.items.is_empty();
                rows(
                    ui,
                    &report.rows,
                    self.preview.as_ref(),
                    &mut self.page,
                    true,
                    retry,
                    action,
                );
            }
            Stage::Recovery(status) => {
                if !status.pending {
                    ui.label("No interrupted file changes found.");
                    return;
                }
                ui.label("A previous change stopped or its record cannot be read. Review current paths before finishing or returning files to their original names.");
                if ui.button("Review finish").clicked() {
                    *action = Action::Review(ChangeKind::Finish);
                }
                if ui.button("Review restore").clicked() {
                    *action = Action::Review(ChangeKind::Restore);
                }
                if let Some(id) = status.pending_id
                    && ui.button("Export and acknowledge…").clicked()
                {
                    *action = Action::Explain(id);
                }
            }
            Stage::Acknowledge(_) => {
                ui.label("Export the local record and clear it from recovery? The export can contain private paths. No files will be restored or moved. Temporary names can remain. You will need to resolve them manually.");
                if confirm(ui, "Export and acknowledge") {
                    *action = Action::Acknowledge;
                }
            }
            Stage::Message(path) => {
                ui.label("Saved the recovery record. User files were left in place.");
                ui.add(egui::Label::new(path).wrap());
            }
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui, action: &mut Action) {
        let d = &mut self.draft;
        if d.items.is_empty() {
            if d.kind == ChangeKind::Undo && ui.button("Review undo again").clicked() {
                *action = Action::Review(ChangeKind::Undo);
            }
            if ui.button("Review recovery").clicked() {
                *action = Action::Recover;
            }
            return;
        }
        let mut changed = false;
        if d.kind == ChangeKind::Rename {
            let before = d.rules.clone();
            egui::CollapsingHeader::new("Rename rules")
                .default_open(d.items.len() > 1)
                .show(ui, |ui| rules_editor(ui, &mut d.rules));
            changed |= before != d.rules;
            ui.label("Use a final name to override all rules for one file. Skipped rows keep their numbers.");
        } else {
            changed |= field(ui, "Destination folder", &mut d.folder, 260);
            if d.kind == ChangeKind::Copy {
                ui.label("Review scans included folders and their contents, including empty folders. Up to 10,000 entries and 64 levels. Excluded or inaccessible items can block the copy. Existing folders are never merged.");
            } else {
                ui.label("Move supports individual files on the same volume. For folders or another volume, review a copy and keep the originals.");
                if ui.button("Switch to Copy to").clicked() {
                    *action = Action::CopyInstead;
                }
            }
        }
        ui.scope(|ui| {
            if self.job.is_some() || self.next_preview.is_some() {
                ui.label("Updating names…");
            }
            if let Some(preview) = &self.preview {
                ui.label(format!(
                    "{} to check · {} skipped · {} errors",
                    preview.inputs.len(),
                    preview.skipped.len(),
                    preview.errors
                ));
                if preview.errors > 0 {
                    ui.label("Fix or uncheck blocked items before review.");
                }
                if ui
                    .add_enabled(
                        !preview.inputs.is_empty() && preview.errors == 0,
                        egui::Button::new("Review changes"),
                    )
                    .clicked()
                {
                    *action = Action::Review(d.kind);
                }
            }
        });
        if ui.button("Recheck originals").clicked() {
            *action = Action::Inspect;
        }
        let total = d.items.len();
        let mut swap = None;
        for i in pages(ui, &mut self.page, total) {
            let item = &mut d.items[i];
            ui.separator();
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui
                        .checkbox(&mut item.included, format!("Include {}", i + 1))
                        .changed();
                    if total > 1 {
                        if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                            swap = Some((i, i - 1));
                        }
                        if ui
                            .add_enabled(i + 1 < total, egui::Button::new("Down"))
                            .clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                    }
                });
                ui.add(egui::Label::new(&item.source).wrap());
                let row = self
                    .preview
                    .as_ref()
                    .and_then(|preview| preview.rows.get(i));
                if let Some(row) = row {
                    if !row.destination.is_empty() {
                        ui.add(egui::Label::new(format!("→ {}", row.destination)).wrap());
                    }
                    if let Some(reason) = &row.blocked {
                        ui.label(reason);
                        if item.included && item.issue.is_some() {
                            lock_button(ui, &item.source, item.expected, action);
                        }
                    }
                }
                if item.included {
                    let mut name = item.alias.clone().unwrap_or_default();
                    if field(ui, "Final name", &mut name, 256) {
                        changed = true;
                        item.alias = (!name.is_empty()).then_some(name);
                    }
                }
            });
        }
        if let Some((a, b)) = swap {
            d.items.swap(a, b);
            changed = true;
        }
        if changed {
            *action = Action::Changed;
        }
    }
}

fn confirm(ui: &mut egui::Ui, label: &str) -> bool {
    let response = ui.button(label);
    response.clicked() && !response.double_clicked() && !response.triple_clicked()
}

fn review(
    ui: &mut egui::Ui,
    plan: &ChangePlan,
    draft: &Draft,
    preview: Option<&Preview>,
    page: &mut usize,
    ack_exclusion_warnings: &mut bool,
    action: &mut Action,
) {
    let blocked = plan
        .rows
        .iter()
        .filter(|row| row.blocked.is_some() || row.stamp.is_none())
        .count();
    let bytes: u128 = plan
        .rows
        .iter()
        .filter_map(|row| row.stamp)
        .filter(|s| !s.directory)
        .map(|s| s.size as u128)
        .sum();
    ui.label(format!(
        "{} ready · {blocked} blocked · {} skipped · {} excluded · {bytes} known bytes",
        plan.rows.len() - blocked,
        preview.map_or(0, |p| p.skipped.len()),
        plan.excluded_count,
    ));
    ui.label(match plan.kind {
        ChangeKind::Rename=>"A completed rename replaces the last undo. Windows protects the local recovery and undo records, which include file paths.",
        ChangeKind::Move=>"Moves have recovery only. No undo. Windows protects the local recovery record, which includes file paths.",
        ChangeKind::Copy=>COPY_POLICY,
        ChangeKind::Undo=>"A successful undo clears the last rename record.",
        ChangeKind::Finish=>"Finish the interrupted change. A completed rename replaces the last undo. A completed undo clears it.",
        ChangeKind::Restore=>"Return the verified files to their original locations.",
    });
    ui.label("No overwrite. A failure or cancellation can leave completed changes in place.");
    if blocked > 0 {
        ui.label(if recovering(plan.kind) {
            "Ready files will be recovered. Blocked files stay as they are, and the record stays until every file is verified or you export it."
        } else {
            "Review the conflicts below. Nothing will change until all remaining items pass."
        });
    }
    if !plan.exclusion_warnings.is_empty() {
        for warning in &plan.exclusion_warnings {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        ui.checkbox(
            ack_exclusion_warnings,
            "Copy anyway without verifying those index exclusions",
        );
    }
    if plan.excluded_count > 0 {
        ui.label(format!(
            "Skipped {} item(s) matching index exclusions.",
            plan.excluded_count
        ));
        egui::CollapsingHeader::new("Excluded items")
            .id_salt(("excluded_items", plan.id))
            .default_open(false)
            .show(ui, |ui| {
                for path in plan.excluded.iter().take(50) {
                    ui.add(egui::Label::new(path).wrap());
                }
                if plan.excluded_count > plan.excluded.len().min(50) {
                    ui.weak(format!(
                        "and {} more excluded items",
                        plan.excluded_count - plan.excluded.len().min(50)
                    ));
                }
            });
    }
    if !draft.items.is_empty() {
        if ui.button("Edit selection and names").clicked() {
            *action = Action::Back;
        }
        if plan.kind == ChangeKind::Move && ui.button("Review a copy instead").clicked() {
            *action = Action::CopyInstead;
        }
    } else if ui.button("Review recovery").clicked() {
        *action = Action::Recover;
    }
    rows(ui, &plan.rows, preview, page, false, false, action);
    let warnings_ok = plan.exclusion_warnings.is_empty() || *ack_exclusion_warnings;
    if can_apply(plan)
        && warnings_ok
        && confirm(
            ui,
            match plan.kind {
                ChangeKind::Rename => "Rename files",
                ChangeKind::Copy => "Copy items",
                ChangeKind::Move => "Move files",
                kind => title(kind),
            },
        )
    {
        *action = Action::Apply;
    }
}

fn rows(
    ui: &mut egui::Ui,
    rows: &[ChangeRow],
    preview: Option<&Preview>,
    page: &mut usize,
    done: bool,
    retry: bool,
    action: &mut Action,
) {
    let skipped = preview.map_or(&[][..], |preview| &preview.skipped[..]);
    let range = pages(ui, page, rows.len() + skipped.len());
    for i in range {
        let row = if i < rows.len() {
            &rows[i]
        } else {
            &skipped[i - rows.len()]
        };
        ui.separator();
        ui.add(egui::Label::new(&row.source).wrap());
        if !row.destination.is_empty() {
            ui.add(egui::Label::new(format!("→ {}", row.destination)).wrap());
        }
        if let Some(reason) = &row.blocked {
            ui.label(reason);
            if i < rows.len() {
                lock_button(ui, &row.source, row.stamp, action);
                if retry && row.stamp.is_some() && ui.button("New preview for this item").clicked()
                {
                    *action = Action::Retry(row.clone());
                }
            }
        } else if let Some(stamp) = row.stamp {
            let status = if done { "Completed" } else { "Ready" };
            if stamp.directory {
                ui.label(format!("{status} · Folder"));
            } else {
                ui.label(format!("{status} · {} bytes", stamp.size));
            }
        } else {
            ui.label("Missing identity.");
        }
    }
}
