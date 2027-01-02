//! Reads a bounded preview only when the user asks.
//! See `docs/adr/0013-reading-file-contents-on-request.md`.
use super::*;
use std::io::Read;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

mod documents;

const MAX_TEXT_BYTES: u64 = 64 * 1024;
const PICTURE_SIZE: u32 = 1024;

pub(super) struct Preview {
    path: String,
    /// Shows the selected search result, also after it changes.
    follows_selection: bool,
    content: Content,
}

enum Content {
    Loading,
    Picture(egui::TextureHandle),
    Text(String),
    Nothing(String),
}

pub(super) enum Loaded {
    Picture(Picture),
    Text(String),
    Nothing(String),
}

/// A file that is being read, for which path.
pub(super) type Load = (String, Receiver<Loaded>);

/// The file is only online. Reading it would download it.
pub(super) fn is_online_only(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Offline, recall on open, recall on data access.
        metadata.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

/// Without a last letter that the limit cut in half.
fn without_cut_letter(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => &bytes[..error.valid_up_to()],
        _ => bytes,
    }
}

/// The start of a file as text, or `None` if it is something else.
fn text(bytes: &[u8]) -> Option<String> {
    let units = |of: fn([u8; 2]) -> u16| {
        let pairs = bytes[2..].chunks_exact(2);
        let units: Vec<u16> = pairs.map(|pair| of([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Some(units(u16::from_le_bytes));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Some(units(u16::from_be_bytes));
    }
    if bytes.contains(&0) || bytes.starts_with(b"%PDF") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let unknown = text.matches(char::REPLACEMENT_CHARACTER).count();
    // Older encodings leave a few unreadable letters, other files many.
    (unknown * 5 <= text.chars().count())
        .then(|| text.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

fn load(path: &str, actions: Option<&dyn FileActions>) -> Loaded {
    let read = || -> std::io::Result<Loaded> {
        let metadata = std::fs::metadata(path)?;
        if metadata.is_dir() {
            return Ok(Loaded::Nothing("Folders have no preview.".into()));
        }
        if is_online_only(&metadata) {
            return Ok(Loaded::Nothing(
                "This file is only online. Open it to download it.".into(),
            ));
        }
        if metadata.len() == 0 {
            return Ok(Loaded::Nothing("This file is empty.".into()));
        }
        let mut bytes = Vec::new();
        let file = std::fs::File::open(path)?;
        if is_online_only(&file.metadata()?) {
            return Ok(Loaded::Nothing("This file is only online.".into()));
        }
        let extension = Path::new(path)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if documents::supports(&extension) {
            return documents::read(file, &extension);
        }
        file.take(MAX_TEXT_BYTES).read_to_end(&mut bytes)?;
        let cut = metadata.len() > MAX_TEXT_BYTES;
        let start = if cut {
            without_cut_letter(&bytes)
        } else {
            &bytes
        };
        if let Some(mut text) = text(start) {
            if theme::category(path) == "code" {
                text = documents::source(&text);
            }
            if cut {
                text.push_str("\n…");
            }
            return Ok(Loaded::Text(text));
        }
        let picture = actions.map(|actions| actions.picture(path, PICTURE_SIZE));
        Ok(match picture {
            Some(Ok(picture)) => Loaded::Picture(picture),
            _ => Loaded::Nothing("There is no preview for this type of file.".into()),
        })
    };
    read().unwrap_or_else(|error| Loaded::Nothing(format!("Cannot read this file: {error}")))
}

impl FFinderGuiApp {
    pub(super) fn open_preview(&mut self, ctx: &egui::Context, path: &str) {
        // Otherwise the space bar would type into the search box.
        if let Some(focused) = ctx.memory(egui::Memory::focused) {
            ctx.memory_mut(|memory| memory.surrender_focus(focused));
        }
        self.preview = Some(Preview {
            path: path.to_owned(),
            follows_selection: self.state.panel == GuiPanel::Search,
            content: Content::Loading,
        });
        ctx.request_repaint();
    }

    /// Runs before the page, which uses the same keys.
    pub(super) fn close_preview_with_keys(&mut self, ctx: &egui::Context) {
        if self.preview.is_none() || self.recycle.is_some() {
            return;
        }
        let close = ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Space)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        if close {
            self.preview = None;
        }
    }

    pub(super) fn drive_preview(&mut self, ctx: &egui::Context) {
        let selected = self.state.selected_result_path().map(str::to_owned);
        let Some(preview) = &mut self.preview else {
            return;
        };
        if preview.follows_selection {
            match selected {
                Some(path) if path != preview.path => {
                    preview.path = path;
                    preview.content = Content::Loading;
                }
                Some(_) => {}
                None => {
                    self.preview = None;
                    return;
                }
            }
        }
        // One file at a time, however fast the selection moves.
        if let Some((path, result)) = &self.preview_load {
            let loaded = match result.try_recv() {
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Loaded::Nothing("There is no preview.".into()))
                }
                Ok(loaded) => Some(loaded),
            };
            if let Some(loaded) = loaded {
                if *path == preview.path {
                    preview.content = match loaded {
                        Loaded::Text(text) => Content::Text(text),
                        Loaded::Nothing(reason) => Content::Nothing(reason),
                        Loaded::Picture(picture) => {
                            let image = egui::ColorImage::from_rgba_premultiplied(
                                picture.size,
                                &picture.rgba,
                            );
                            let options = egui::TextureOptions::LINEAR;
                            Content::Picture(ctx.load_texture("preview", image, options))
                        }
                    };
                }
                self.preview_load = None;
            }
        }
        if self.preview_load.is_none() && matches!(preview.content, Content::Loading) {
            let (sender, receiver) = channel();
            let (path, ctx) = (windows_path(&preview.path), ctx.clone());
            let actions = self.file_actions.clone();
            std::thread::spawn(move || {
                let _ = sender.send(load(&path, actions.as_deref()));
                ctx.request_repaint();
            });
            self.preview_load = Some((preview.path.clone(), receiver));
        }
        if self.render_preview(ctx) {
            self.preview = None;
        }
    }

    /// Returns whether to close it.
    fn render_preview(&mut self, ctx: &egui::Context) -> bool {
        let Some(preview) = &self.preview else {
            return false;
        };
        let screen = ctx.screen_rect().size();
        let size = egui::vec2(
            (screen.x - 80.0).clamp(200.0, 960.0),
            (screen.y - 190.0).clamp(100.0, 800.0),
        );
        let mut open = false;
        let mut close = false;
        let frame = egui::Frame::popup(&ctx.style()).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::new("preview")).frame(frame);
        let modal = modal.show(ctx, |ui| {
            ui.set_width(size.x);
            let name = display_name_from_path(&preview.path);
            ui.add(egui::Label::new(theme::strong(name).size(16.0)).truncate());
            let path = egui::RichText::new(windows_path(&preview.path)).weak();
            ui.add(egui::Label::new(path).truncate());
            ui.add_space(4.0);
            ui.allocate_ui(size, |ui| {
                ui.set_min_size(size);
                match &preview.content {
                    Content::Loading => {
                        ui.centered_and_justified(|ui| ui.weak("Loading…"));
                    }
                    Content::Nothing(reason) => {
                        ui.centered_and_justified(|ui| ui.weak(reason));
                    }
                    Content::Picture(texture) => {
                        // Never larger than it is.
                        let image = egui::Image::new(texture).max_size(texture.size_vec2());
                        let image = image.alt_text("Preview of the file");
                        ui.centered_and_justified(|ui| ui.add(image.shrink_to_fit()));
                    }
                    Content::Text(text) => {
                        egui::ScrollArea::both()
                            .id_salt(&preview.path)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let text = egui::RichText::new(text).monospace();
                                ui.add(egui::Label::new(text).extend().selectable(true));
                            });
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                open = ui.add(theme::primary_button(ui, "Open")).clicked();
                close = ui.button("Close").clicked();
                ui.weak("Space closes the preview");
            });
        });
        let path = preview.path.clone();
        if open {
            let action = search_view::RowRequest::Action(GuiResultAction::Open);
            self.run_row_request(ctx, &path, action);
        }
        open || close || self.recycle.is_none() && modal.should_close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(name: &str, data: &[u8]) -> Loaded {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(name);
        fs::write(&path, data).unwrap();
        load(path.to_str().unwrap(), None)
    }

    fn zip_data(name: &str, data: &str) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(data.as_bytes()).unwrap();
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn documents_and_archives_show_only_passive_local_data() {
        let xml = r#"<w:document><w:p><w:r><w:t>Salt &amp; pepper</w:t></w:r></w:p></w:document>"#;
        let data = zip_data("word/document.xml", xml);
        let Loaded::Text(text) = preview("tiny.docx", &data) else {
            panic!("Word text")
        };
        assert!(text.contains("Salt & pepper"));
        let Loaded::Text(text) = preview("files.zip", &data) else {
            panic!("ZIP listing")
        };
        assert!(text.contains("word/document.xml"));
        assert!(!text.contains("Salt"));
        let data = zip_data("content.xml", "<doc><text:p>Leaf</text:p></doc>");
        let Loaded::Text(text) = preview("tiny.odt", &data) else {
            panic!("OpenDocument text")
        };
        assert!(text.contains("Leaf"));
    }

    #[test]
    fn archive_listing_survives_a_name_that_is_not_valid_utf8() {
        let mut data = zip_data("caf\u{e9}.txt", "x");
        for at in 0..data.len() - 1 {
            if data[at..].starts_with("\u{e9}".as_bytes()) {
                data[at..at + 2].copy_from_slice(&[0xff, 0xff]);
            }
        }
        let Loaded::Text(text) = preview("names.zip", &data) else {
            panic!("ZIP listing")
        };
        assert!(text.contains("1 archive entries"));
        assert!(text.contains("caf") && text.contains(".txt"));
    }

    #[test]
    fn source_is_numbered_and_indentation_is_preserved() {
        let Loaded::Text(text) = preview("code.rs", b"fn run() {\n\twork();\n}\n") else {
            panic!("source")
        };
        assert!(text.contains("1   fn run()"));
        assert!(text.contains("2       work();"));
    }

    #[test]
    fn pdf_reads_simple_text_operators_from_plain_and_deflated_streams() {
        let stream = br"BT /F1 14 Tf (Hello \(there\)) Tj [(One) -110 (Two)] TJ ET";
        for compressed in [false, true] {
            let mut pdf = b"%PDF-1.4\n1 0 obj\n<< ".to_vec();
            let data = if compressed {
                pdf.extend_from_slice(b"/Filter /FlateDecode ");
                let mut writer =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                writer.write_all(stream).unwrap();
                writer.finish().unwrap()
            } else {
                stream.to_vec()
            };
            pdf.extend_from_slice(format!("/Length {} >>\nstream\n", data.len()).as_bytes());
            pdf.extend_from_slice(&data);
            pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF\n");
            let Loaded::Text(text) = preview("tiny.pdf", &pdf) else {
                panic!("PDF text")
            };
            assert!(text.contains("Hello (there)"));
            assert!(text.contains("One") && text.contains("Two"));
        }
    }

    #[test]
    fn malformed_or_oversized_previews_return_a_reason() {
        for (name, data) in [
            ("bad.pdf", b"%PDF-1.4\nstream\nBT (bad) Tj".to_vec()),
            ("bad.zip", vec![0xff; 150]),
            (
                "big.docx",
                zip_data("word/document.xml", &"x".repeat(2 * 1024 * 1024)),
            ),
            (
                "bad.docx",
                zip_data("word/document.xml", "<doc><p>Unclosed"),
            ),
            (
                "entity.docx",
                zip_data(
                    "word/document.xml",
                    r#"<!DOCTYPE x SYSTEM "file:///test"><doc><t>ignored</t></doc>"#,
                ),
            ),
            ("big.zip", vec![0; 9 * 1024 * 1024]),
        ] {
            let Loaded::Nothing(reason) = preview(name, &data) else {
                panic!("must decline {name}")
            };
            assert!(!reason.is_empty());
        }
    }

    #[test]
    fn text_is_told_apart_from_other_files() {
        assert_eq!(text("a\r\nй".as_bytes()).as_deref(), Some("a\nй"));
        assert_eq!(text(b"\xef\xbb\xbfa").as_deref(), Some("a"));
        assert_eq!(text(b"\xff\xfea\0b\0").as_deref(), Some("ab"));
        assert_eq!(text(b"\xfe\xff\0a").as_deref(), Some("a"));
        // One letter in an old encoding, and a letter that was cut in half.
        assert!(text(b"caf\xe9 au lait").is_some());
        assert!(text(&"a longer line й".as_bytes()[..15]).is_some());
        assert_eq!(text(b"%PDF-1.7 text"), None);
        assert_eq!(text(b"\x89PNG\0\0"), None);
        assert_eq!(text(&[0x90; 50]), None);
    }

    #[test]
    fn only_the_start_of_a_long_file_is_read() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("long.txt");
        std::fs::write(&file, "x".repeat(200_000)).unwrap();
        let Loaded::Text(text) = load(file.to_str().unwrap(), None) else {
            panic!("expected text")
        };
        assert_eq!(text.len() as u64, MAX_TEXT_BYTES + "\n…".len() as u64);
        // The limit cuts the last letter in half.
        std::fs::write(&file, format!("x{}", "й".repeat(100_000))).unwrap();
        let Loaded::Text(text) = load(file.to_str().unwrap(), None) else {
            panic!("expected text")
        };
        assert!(text.ends_with("й\n…"));
        for (path, reason) in [
            (directory.path().to_path_buf(), "Folders"),
            (directory.path().join("missing"), "Cannot read"),
        ] {
            let Loaded::Nothing(text) = load(path.to_str().unwrap(), None) else {
                panic!("expected a reason")
            };
            assert!(text.starts_with(reason), "{text}");
        }
    }
}
