//! Built-in isolated image conversion and image-to-PDF review modal (ADR 0017).
//!
//! External converters (FFmpeg, ImageMagick, HEIC->JPEG) and interactive
//! handoff apps (WinMerge, 7-Zip) remain disabled and hidden unless explicitly
//! approved and verified against confinement requirements.

use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum PresetChoice {
    #[default]
    PngToJpeg,
    PngToWebp,
    JpegToPng,
    JpegToWebp,
    ImagesToPdf,
}

impl PresetChoice {
    const ALL: [Self; 5] = [
        Self::PngToJpeg,
        Self::PngToWebp,
        Self::JpegToPng,
        Self::JpegToWebp,
        Self::ImagesToPdf,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::PngToJpeg => "PNG → JPEG",
            Self::PngToWebp => "PNG → WebP",
            Self::JpegToPng => "JPEG → PNG",
            Self::JpegToWebp => "JPEG → WebP",
            Self::ImagesToPdf => "Images → One PDF",
        }
    }

    fn supports(self, path: &str) -> bool {
        let ext = Path::new(path)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        match self {
            Self::PngToJpeg | Self::PngToWebp => ext == "png",
            Self::JpegToPng | Self::JpegToWebp => matches!(ext.as_str(), "jpg" | "jpeg"),
            Self::ImagesToPdf => {
                matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
                )
            }
        }
    }

    fn target_ext(self) -> &'static str {
        match self {
            Self::PngToJpeg => "jpg",
            Self::PngToWebp | Self::JpegToWebp => "webp",
            Self::JpegToPng => "png",
            Self::ImagesToPdf => "pdf",
        }
    }
}

type ConvertJob = (
    u64,
    Arc<AtomicBool>,
    Receiver<Result<ConversionSummary, String>>,
);

#[derive(Default)]
pub(super) struct ConversionState {
    open: bool,
    generation: u64,
    inputs: Vec<String>,
    preset: PresetChoice,
    quality: u8,
    matte: [u8; 3],
    dest_dir_or_pdf: String,
    job: Option<ConvertJob>,
    summary: Option<ConversionSummary>,
    issue: Option<String>,
    notice: Option<String>,
}

impl ConversionState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    fn clear_feedback(&mut self) {
        self.summary = None;
        self.issue = None;
        self.notice = None;
    }

    fn cancel_job(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some((_, cancel, _)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl FFinderGuiApp {
    pub(super) fn open_conversion(&mut self, inputs: Vec<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Conversion needs Windows file actions.".into());
            return;
        }
        self.conversion.cancel_job();
        self.conversion.open = true;
        self.conversion.inputs = inputs.iter().map(|p| windows_path(p)).collect();
        self.conversion.preset = PresetChoice::PngToJpeg;
        self.conversion.quality = 88;
        self.conversion.matte = [255, 255, 255];
        self.conversion.dest_dir_or_pdf.clear();
        self.conversion.summary = None;
        self.conversion.issue = None;
        self.conversion.notice = None;
    }

    pub(super) fn drive_conversion(&mut self, ctx: &egui::Context) {
        if let Some((gen_id, _, rx)) = &self.conversion.job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.conversion.generation;
                    self.conversion.job = None;
                    if matches {
                        match res {
                            Ok(sum) => {
                                self.conversion.notice = Some(format!(
                                    "Completed {} output(s), {} failed{}. Originals stay untouched.",
                                    sum.completed.len(),
                                    sum.failed.len(),
                                    if sum.cancelled { " (cancelled)" } else { "" }
                                ));
                                self.conversion.summary = Some(sum);
                                self.conversion.issue = None;
                            }
                            Err(err) => self.conversion.issue = Some(err),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    let matches = *gen_id == self.conversion.generation;
                    self.conversion.job = None;
                    if matches {
                        self.conversion.issue = Some("Conversion stopped unexpectedly.".into());
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.conversion.open {
            return;
        }
        let mut close = false;
        let mut start = false;
        let mut remove_idx: Option<usize> = None;
        let mut move_up: Option<usize> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("conversion_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 680.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Convert"), "Convert");
                close = ui.button("Close").clicked();
            });
            ui.weak("Runs inside the Low-IL worker with independent output verification. Originals are never overwritten. Audio/video and HEIC external providers are currently disabled and hidden.");
            egui::ScrollArea::vertical()
                .id_salt("conversion_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.conversion.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.conversion.notice {
                        ui.label(notice);
                    }
                    let busy = self.conversion.job.is_some();
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for p in PresetChoice::ALL {
                                if ui
                                    .selectable_label(self.conversion.preset == p, p.label())
                                    .clicked()
                                {
                                    self.conversion.preset = p;
                                    self.conversion.clear_feedback();
                                }
                            }
                        });
                        if self.conversion.preset == PresetChoice::PngToJpeg {
                            if ui
                                .add(
                                    egui::Slider::new(&mut self.conversion.quality, 1..=100)
                                        .text("JPEG quality"),
                                )
                                .changed()
                            {
                                self.conversion.clear_feedback();
                            }
                            ui.weak("Transparency is composited onto white matte (#FFFFFF).");
                        }
                        let dest_label = if self.conversion.preset == PresetChoice::ImagesToPdf {
                            "Output PDF path"
                        } else {
                            "Output folder"
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(dest_label);
                            if accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.conversion.dest_dir_or_pdf)
                                        .hint_text(if self.conversion.preset == PresetChoice::ImagesToPdf {
                                            r"C:\Out\pages.pdf"
                                        } else {
                                            r"C:\Out"
                                        })
                                        .desired_width(210.0),
                                ),
                                dest_label,
                            )
                            .changed()
                            {
                                self.conversion.clear_feedback();
                            }
                        });
                        let unsupported_count = self
                            .conversion
                            .inputs
                            .iter()
                            .filter(|p| !self.conversion.preset.supports(p))
                            .count();
                        if unsupported_count > 0 {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                format!(
                                    "{unsupported_count} selected file(s) are unsupported for {}. Remove them before starting.",
                                    self.conversion.preset.label()
                                ),
                            );
                        }
                        if ui
                            .add_enabled(
                                !self.conversion.inputs.is_empty()
                                    && unsupported_count == 0
                                    && !self.conversion.dest_dir_or_pdf.trim().is_empty(),
                                egui::Button::new("Start conversion"),
                            )
                            .clicked()
                        {
                            start = true;
                        }
                    });
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            if ui.button("Cancel").clicked() {
                                self.conversion.cancel_job();
                                self.conversion.notice = Some("Cancellation requested.".into());
                            }
                        });
                    }
                    ui.separator();
                    for (i, path) in self.conversion.inputs.iter().enumerate() {
                        let ok = self.conversion.preset.supports(path);
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("{}.", i + 1));
                            let label = crate::archives::escape_member_display(&display_name_from_path(path));
                            if ok {
                                ui.label(label);
                            } else {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("{label} (unsupported)"),
                                );
                            }
                            if !busy && i > 0 && ui.button("↑").clicked() {
                                move_up = Some(i);
                            }
                            if !busy && ui.button("Remove").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(sum) = &self.conversion.summary {
                        ui.separator();
                        for (src, err) in &sum.failed {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!(
                                    "{}: {err}",
                                    crate::archives::escape_member_display(&display_name_from_path(src))
                                ),
                            );
                        }
                    }
                });
        });
        if close || modal.should_close() {
            self.conversion.cancel_job();
            self.conversion.open = false;
            return;
        }
        if let Some(i) = move_up
            && i > 0
            && i < self.conversion.inputs.len()
        {
            self.conversion.inputs.swap(i - 1, i);
            self.conversion.clear_feedback();
        }
        if let Some(i) = remove_idx
            && i < self.conversion.inputs.len()
        {
            self.conversion.inputs.remove(i);
            self.conversion.clear_feedback();
        }
        if start && let Some(host) = self.file_actions.clone() {
            self.conversion.cancel_job();
            let gen_id = self.conversion.generation;
            let inputs = self.conversion.inputs.clone();
            let preset = self.conversion.preset;
            let quality = self.conversion.quality;
            let matte = self.conversion.matte;
            let dest_raw = windows_path(self.conversion.dest_dir_or_pdf.trim());
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("convert-job".into())
                .spawn(move || {
                    let res = if preset == PresetChoice::ImagesToPdf {
                        host.images_to_pdf(&inputs, &dest_raw, &flag)
                            .map(|()| ConversionSummary {
                                completed: vec![dest_raw],
                                failed: vec![],
                                cancelled: false,
                            })
                    } else {
                        let kind = match preset {
                            PresetChoice::PngToJpeg => ConversionKind::PngToJpeg { quality, matte },
                            PresetChoice::PngToWebp => ConversionKind::PngToWebp,
                            PresetChoice::JpegToPng => ConversionKind::JpegToPng,
                            PresetChoice::JpegToWebp => ConversionKind::JpegToWebp,
                            PresetChoice::ImagesToPdf => unreachable!(),
                        };
                        let ext = preset.target_ext();
                        let mut seen_stems: std::collections::HashMap<String, usize> =
                            std::collections::HashMap::new();
                        let base_dir = dest_raw.trim_end_matches('\\');
                        let destinations: Vec<String> = inputs
                            .iter()
                            .map(|p| {
                                let stem = Path::new(p)
                                    .file_stem()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                let count = seen_stems.entry(stem.to_lowercase()).or_insert(0);
                                *count += 1;
                                if *count == 1 {
                                    format!("{base_dir}\\{stem}-converted.{ext}")
                                } else {
                                    format!("{base_dir}\\{stem}-converted-{count}.{ext}")
                                }
                            })
                            .collect();
                        host.convert_images(kind, &inputs, &destinations, &flag)
                    };
                    let _ = tx.send(res);
                })
                .is_ok()
            {
                self.conversion.job = Some((gen_id, cancel, rx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHost;
    impl FileActions for DummyHost {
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
    }

    /// The index stores forward slashes, which the checked open refuses.
    #[test]
    fn conversion_gets_windows_paths_from_a_search_selection() {
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        );
        app.file_actions = Some(Arc::new(DummyHost));
        app.open_conversion(vec!["C:/p/one.png".into()]);
        assert_eq!(app.conversion.inputs, [r"C:\p\one.png"]);
    }

    #[test]
    fn conversion_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(DummyHost));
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
            app.open_conversion(vec![r"C:\p\one.png".into(), r"C:\p\clip.mp4".into()]);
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
            for label in ["Convert", "Close", "Output folder", "Start conversion"] {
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
