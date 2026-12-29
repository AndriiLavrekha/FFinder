//! Colours, fonts and shared parts of the window.
//!
//! Text and icons come from fonts that Windows already has. Nothing is
//! bundled, and the built-in font is used where they are missing.
use super::{accessible, egui};
use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, Margin, RichText, Stroke};
use std::sync::Arc;

pub(super) struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub primary: Color32,
    pub selection: Color32,
    pub selected_text: Color32,
    pub good: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub folder: Color32,
    pub picture: Color32,
    pub video: Color32,
    pub audio: Color32,
    pub archive: Color32,
}

const DARK: Palette = Palette {
    background: Color32::from_rgb(22, 24, 29),
    surface: Color32::from_rgb(31, 34, 41),
    control: Color32::from_rgb(43, 47, 56),
    hover: Color32::from_rgb(38, 42, 50),
    line: Color32::from_rgb(49, 54, 64),
    text: Color32::from_rgb(232, 235, 240),
    muted: Color32::from_rgb(160, 167, 180),
    accent: Color32::from_rgb(98, 179, 255),
    primary: Color32::from_rgb(31, 111, 235),
    selection: Color32::from_rgb(28, 66, 112),
    selected_text: Color32::from_rgb(240, 247, 255),
    good: Color32::from_rgb(76, 201, 138),
    warning: Color32::from_rgb(255, 184, 92),
    error: Color32::from_rgb(255, 128, 128),
    folder: Color32::from_rgb(255, 200, 87),
    picture: Color32::from_rgb(64, 201, 190),
    video: Color32::from_rgb(181, 148, 255),
    audio: Color32::from_rgb(255, 138, 190),
    archive: Color32::from_rgb(255, 159, 94),
};

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(246, 247, 250),
    surface: Color32::WHITE,
    control: Color32::from_rgb(229, 232, 238),
    hover: Color32::from_rgb(234, 238, 245),
    line: Color32::from_rgb(216, 220, 228),
    text: Color32::from_rgb(27, 30, 37),
    muted: Color32::from_rgb(88, 95, 109),
    accent: Color32::from_rgb(10, 92, 200),
    primary: Color32::from_rgb(20, 98, 214),
    selection: Color32::from_rgb(205, 226, 255),
    selected_text: Color32::from_rgb(10, 36, 78),
    good: Color32::from_rgb(20, 122, 74),
    warning: Color32::from_rgb(150, 84, 0),
    error: Color32::from_rgb(190, 32, 38),
    folder: Color32::from_rgb(190, 126, 0),
    picture: Color32::from_rgb(0, 130, 120),
    video: Color32::from_rgb(112, 72, 200),
    audio: Color32::from_rgb(186, 48, 116),
    archive: Color32::from_rgb(186, 88, 16),
};

/// Bright colors for the disk space page, in the order of its legend.
/// The largest things get them in full.
pub(super) struct Vivid {
    pub kinds: [Color32; 8],
    pub large: Color32,
}

const VIVID_DARK: Vivid = Vivid {
    kinds: [
        Color32::from_rgb(51, 140, 237),
        Color32::from_rgb(10, 172, 35),
        Color32::from_rgb(152, 135, 239),
        Color32::from_rgb(226, 77, 139),
        Color32::from_rgb(231, 102, 36),
        Color32::from_rgb(235, 72, 72),
        Color32::from_rgb(225, 160, 5),
        Color32::from_rgb(0, 178, 152),
    ],
    large: Color32::from_rgb(255, 72, 66),
};

const VIVID_LIGHT: Vivid = Vivid {
    kinds: [
        Color32::from_rgb(37, 125, 224),
        Color32::from_rgb(0, 158, 40),
        Color32::from_rgb(106, 76, 226),
        Color32::from_rgb(232, 84, 148),
        Color32::from_rgb(244, 114, 48),
        Color32::from_rgb(236, 50, 50),
        Color32::from_rgb(242, 166, 0),
        Color32::from_rgb(0, 176, 150),
    ],
    large: Color32::from_rgb(230, 32, 38),
};

pub(super) fn vivid(ui: &egui::Ui) -> &'static Vivid {
    if ui.visuals().dark_mode {
        &VIVID_DARK
    } else {
        &VIVID_LIGHT
    }
}

/// Black or white, whichever is easier to read on `fill`.
pub(super) fn text_on(fill: Color32) -> Color32 {
    let color = egui::Rgba::from(fill);
    let light = 0.2126 * color.r() + 0.7152 * color.g() + 0.0722 * color.b();
    // Both have the same contrast at this point.
    if light > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// From soft to full color, by the size compared to the largest one.
pub(super) fn by_size(surface: Color32, color: Color32, bytes: u64, largest: u64) -> Color32 {
    let share = (bytes as f64 / largest.max(1) as f64).min(1.0).sqrt() as f32;
    surface.lerp_to_gamma(color, 0.55 + 0.45 * share)
}

pub(super) fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Code points that Segoe Fluent Icons and Segoe MDL2 Assets share.
pub(super) mod icon {
    pub const SEARCH: &str = "\u{E721}";
    pub const CLEAR: &str = "\u{E711}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const HELP: &str = "\u{E897}";
    pub const BACK: &str = "\u{E72B}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const OPEN: &str = "\u{E8E5}";
    pub const COPY: &str = "\u{E8C8}";
    pub const SPACE: &str = "\u{EB05}";
    pub const PREVIEW: &str = "\u{E890}";
    pub const RECYCLE: &str = "\u{E74D}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const FILE: &str = "\u{E7C3}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const PICTURE: &str = "\u{E8B9}";
    pub const VIDEO: &str = "\u{E714}";
    pub const AUDIO: &str = "\u{E8D6}";
    pub const ARCHIVE: &str = "\u{E7B8}";
    pub const APP: &str = "\u{E756}";
    pub const CODE: &str = "\u{E943}";
}

fn icons_loaded() -> egui::Id {
    egui::Id::new("ffinder_icons_loaded")
}

pub(super) fn has_icons(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(icons_loaded()).unwrap_or(false))
}

/// Sets the look of the window. Call once, before the first frame.
pub fn install_theme(ctx: &egui::Context) {
    let directory = super::windows_directory().map(|path| path.join("Fonts"));
    let read = |name: &str| std::fs::read(directory.as_ref().ok()?.join(name)).ok();
    let mut fonts = egui::FontDefinitions::default();
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    let icons = read("SegoeIcons.ttf").or_else(|| read("segmdl2.ttf"));
    ctx.data_mut(|data| data.insert_temp(icons_loaded(), icons.is_some()));
    if let Some(bytes) = icons {
        let tweak = egui::FontTweak {
            y_offset_factor: 0.04,
            ..Default::default()
        };
        let font = FontData::from_owned(bytes).tweak(tweak);
        fonts.font_data.insert("icons".into(), Arc::new(font));
        regular.insert(0, "icons".into());
    }
    let mut semibold = regular.clone();
    for (family, file) in [
        (&mut regular, "segoeui.ttf"),
        (&mut semibold, "seguisb.ttf"),
    ] {
        if let Some(bytes) = read(file) {
            let font = FontData::from_owned(bytes);
            fonts.font_data.insert(file.into(), Arc::new(font));
            family.insert(0, file.into());
        }
    }
    let heading = FontFamily::Name("semibold".into());
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(heading.clone(), semibold);
    ctx.set_fonts(fonts);

    for (theme, colors) in [(egui::Theme::Dark, &DARK), (egui::Theme::Light, &LIGHT)] {
        ctx.style_mut_of(theme, |style| {
            style.text_styles = [
                (egui::TextStyle::Small, 12.0, FontFamily::Proportional),
                (egui::TextStyle::Body, 14.0, FontFamily::Proportional),
                (egui::TextStyle::Button, 14.0, FontFamily::Proportional),
                (egui::TextStyle::Monospace, 13.0, FontFamily::Monospace),
                (egui::TextStyle::Heading, 20.0, heading.clone()),
            ]
            .map(|(name, size, family)| (name, FontId::new(size, family)))
            .into();
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.icon_width = 18.0;
            style.spacing.icon_width_inner = 10.0;
            style.spacing.menu_margin = Margin::same(8);
            colors.apply(&mut style.visuals);
        });
    }
}

impl Palette {
    fn apply(&self, visuals: &mut egui::Visuals) {
        visuals.panel_fill = self.background;
        visuals.window_fill = self.surface;
        visuals.window_stroke = Stroke::new(1.0_f32, self.line);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.extreme_bg_color = self.background;
        visuals.faint_bg_color = self.surface;
        visuals.weak_text_color = Some(self.muted);
        visuals.hyperlink_color = self.accent;
        visuals.warn_fg_color = self.warning;
        visuals.error_fg_color = self.error;
        visuals.selection.bg_fill = self.selection;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.selected_text);
        visuals.text_cursor.stroke = Stroke::new(2.0_f32, self.accent);
        let widgets = &mut visuals.widgets;
        for (widget, fill, border) in [
            (&mut widgets.noninteractive, self.surface, self.line),
            (&mut widgets.inactive, self.control, self.line),
            (&mut widgets.hovered, self.hover, self.line),
            // Also marks the control that has the keyboard focus.
            (&mut widgets.active, self.hover, self.accent),
            (&mut widgets.open, self.hover, self.line),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0_f32, border);
            widget.fg_stroke = Stroke::new(1.0_f32, self.text);
            widget.corner_radius = CornerRadius::same(5);
            widget.expansion = 0.0;
        }
    }
}

/// Semibold text in the size of normal text.
pub(super) fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).heading().size(14.0)
}

pub(super) fn muted(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).weak()).wrap())
}

/// A decorative icon in a fixed square. Draws nothing without an icon font.
pub(super) fn paint_icon(ui: &mut egui::Ui, icon: &str, size: f32, color: Color32) {
    let space = egui::Vec2::splat(size + 4.0);
    let (rect, _) = ui.allocate_exact_size(space, egui::Sense::hover());
    if has_icons(ui.ctx()) {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            FontId::proportional(size),
            color,
        );
    }
}

/// Shows the label instead when there is no icon font.
pub(super) fn icon_button<'a>(ui: &egui::Ui, icon: &'a str, label: &'a str) -> egui::Button<'a> {
    let text = if has_icons(ui.ctx()) { icon } else { label };
    egui::Button::new(RichText::new(text).size(16.0))
        .frame_when_inactive(false)
        .min_size(egui::Vec2::splat(34.0))
}

pub(super) fn show_icon_button(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    let button = icon_button(ui, icon, label);
    accessible(ui.add(button).on_hover_text(label), label)
}

/// A button with an icon before its label. Narrow windows show only the icon.
pub(super) fn action_button(
    ui: &mut egui::Ui,
    enabled: bool,
    icon: &str,
    label: &str,
    narrow: bool,
) -> egui::Response {
    let button = match (has_icons(ui.ctx()), narrow) {
        (true, true) => egui::Button::new(icon),
        (true, false) => egui::Button::new((icon, label)),
        (false, _) => egui::Button::new(label),
    };
    accessible(ui.add_enabled(enabled, button), label)
}

/// The one action a screen is about.
pub(super) fn primary_button(ui: &egui::Ui, label: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(strong(label).color(Color32::WHITE)).fill(palette(ui).primary)
}

/// A group of related settings.
pub(super) fn card<R>(
    ui: &mut egui::Ui,
    title: &str,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let colors = palette(ui);
    let result = egui::Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0_f32, colors.line))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(strong(title).size(16.0));
            content(ui)
        });
    ui.add_space(4.0);
    result.inner
}

/// A message above the content that needs attention or an answer.
pub(super) fn callout(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(ui);
    egui::Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0_f32, colors.line))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

/// A coloured dot with its meaning in words.
pub(super) fn status(ui: &mut egui::Ui, color: Color32, text: &str) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        ui.label(text);
    })
    .response
}

/// Icon and colour for a result.
/// The name of the `type:` filter for this file, or nothing.
pub(super) fn category(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    ffinder_query_engine::FILE_CATEGORIES
        .iter()
        .find(|(_, list)| {
            list.split(',')
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
        .map_or("", |(category, _)| category)
}

pub(super) fn file_icon(ui: &egui::Ui, name: &str, is_folder: bool) -> (&'static str, Color32) {
    let colors = palette(ui);
    if is_folder {
        return (icon::FOLDER, colors.folder);
    }
    match category(name) {
        "document" => (icon::DOCUMENT, colors.accent),
        "picture" => (icon::PICTURE, colors.picture),
        "video" => (icon::VIDEO, colors.video),
        "audio" => (icon::AUDIO, colors.audio),
        "archive" => (icon::ARCHIVE, colors.archive),
        "app" => (icon::APP, colors.good),
        "code" => (icon::CODE, colors.accent),
        _ => (icon::FILE, colors.muted),
    }
}
