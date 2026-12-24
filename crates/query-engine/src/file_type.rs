//! What a file is, judged by its name.
use super::*;
use std::sync::LazyLock;

/// In alphabetical order, so that sorting follows the text on screen.
const LABELS: [&str; 10] = [
    "App", "Archive", "Audio", "Code", "Document", "File", "Folder", "Other", "Picture", "Video",
];
const FILE: usize = 5;
const FOLDER: usize = 6;
const OTHER: usize = 7;

/// Longer endings are part of a name rather than an extension.
const MAX_EXTENSION: usize = 10;

static CATEGORIES: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| {
    let mut found = HashMap::new();
    for (category, extensions) in FILE_CATEGORIES {
        let label = LABELS.iter().position(|l| l.eq_ignore_ascii_case(category));
        for extension in extensions.split(',') {
            found.insert(extension, label.unwrap_or(FILE));
        }
    }
    found
});

/// Position in `LABELS` and the extension of a name in lower case.
fn parts(name: &str, kind: ItemKind) -> (usize, &str) {
    match kind {
        ItemKind::Directory => return (FOLDER, ""),
        ItemKind::Other => return (OTHER, ""),
        ItemKind::File => {}
    }
    let extension = match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && extension.len() <= MAX_EXTENSION
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
        {
            extension
        }
        _ => "",
    };
    (*CATEGORIES.get(extension).unwrap_or(&FILE), extension)
}

/// For example `Document (PDF)`, `File (BIN)` or `Folder`.
#[must_use]
pub fn file_type(name: &str, kind: ItemKind) -> String {
    let name = name.to_lowercase();
    match parts(&name, kind) {
        (label, "") => LABELS[label].to_owned(),
        (label, extension) => format!("{} ({})", LABELS[label], extension.to_uppercase()),
    }
}

/// Sorts like the text of `file_type`. Expects a name in lower case.
pub(super) fn type_rank(name: &str, kind: ItemKind) -> u64 {
    let (label, extension) = parts(name, kind);
    let mut letters = extension.bytes();
    // Every letter or digit has 37 values with the end of the text, so ten of
    // them fit beside the label.
    (0..MAX_EXTENSION).fold(label as u64, |rank, _| {
        rank * 37
            + match letters.next() {
                None => 0,
                Some(digit @ b'0'..=b'9') => u64::from(digit - b'0') + 1,
                Some(letter) => u64::from(letter - b'a') + 11,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_name_the_category_and_extension() {
        let text = |name: &str| file_type(name, ItemKind::File);
        assert_eq!(text("Report.PDF"), "Document (PDF)");
        assert_eq!(text("a.b.jpg"), "Picture (JPG)");
        assert_eq!(text("data.bin"), "File (BIN)");
        for plain in [
            "LICENSE",
            ".gitignore",
            "v1. final",
            "x.averylongending",
            "x.звіт",
            "x.",
        ] {
            assert_eq!(text(plain), "File", "{plain}");
        }
        assert_eq!(file_type("Photos.jpg", ItemKind::Directory), "Folder");
        for (category, extensions) in FILE_CATEGORIES {
            let extension = extensions.split(',').next().unwrap();
            let label = text(&format!("x.{extension}")).to_lowercase();
            assert_eq!(label, format!("{category} ({extension})"));
        }
    }

    #[test]
    fn sorting_follows_the_text() {
        let mut names = vec![
            "a.zip",
            "b.pdf",
            "c.jpg",
            "d",
            "e.bin",
            "f.7z",
            "g.mp3",
            "h.doc",
            "i.docx",
            "j.exe",
            "k.properties",
            "l.zzzzzzzzzz",
            "m.mp4",
            "n.rs",
            "o.b1",
            "p.b",
        ];
        names.sort_by_key(|name| type_rank(name, ItemKind::File));
        let sorted: Vec<_> = names.iter().map(|n| file_type(n, ItemKind::File)).collect();
        let mut expected = sorted.clone();
        expected.sort_by_key(|text| text.replace(['(', ')'], ""));
        assert_eq!(sorted, expected);
        let (file, folder) = ("l.zzzzzzzzzz", "a");
        assert!(type_rank(file, ItemKind::File) < type_rank(folder, ItemKind::Directory));
    }
}
