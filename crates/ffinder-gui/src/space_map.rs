//! The disk space page as a map: every file is a rectangle inside those of its
//! folders, and its area is its share of the space. The rectangles follow the
//! published "squarified treemap" method (Bruls, Huizing and van Wijk, 2000).
use super::theme;
use super::*;
use egui::{Align2, FontId, Rect, pos2, vec2};
use std::collections::{HashMap, VecDeque};

/// Smaller parts of the whole are not listed. They are part of the rectangle
/// for smaller files. Few folders are enough to show where the files are.
const FOLDER_SHARE: u64 = 5_000;
const FILE_SHARE: u64 = 100_000;
/// The largest ones of each location. More would add little and take time.
const MAX_ITEMS: usize = 1_000;
/// A smaller folder is one block. What is inside would only be specks.
const SMALLEST_OPEN: f32 = 48.0;
/// Anything above this part of the largest one gets the full color. Otherwise
/// one huge file would leave everything else pale.
const FULL_COLOR: u64 = 8;
const HEADER: f32 = 18.0;

pub(super) struct Item {
    pub path: String,
    pub bytes: u64,
    pub is_folder: bool,
}

struct Node {
    path: String,
    name: String,
    bytes: u64,
    is_folder: bool,
    /// The position in `KINDS`. Folders have the one that fills most of them.
    kind: usize,
    /// The largest first.
    children: Vec<usize>,
}

/// What the user pointed at.
#[derive(Clone)]
pub(super) struct Target {
    pub path: String,
    pub bytes: u64,
    pub is_folder: bool,
}

#[derive(Default)]
pub(super) struct SpaceMap {
    /// The first node holds the shown folder or all locations.
    nodes: Vec<Node>,
    /// The first `top` ones are the locations, or the one folder.
    items: Vec<Item>,
    top: usize,
    /// Places to read with everything inside, first for the folders and then
    /// for the files. The first one is being read.
    waiting: VecDeque<(String, bool)>,
    offset: usize,
    received: usize,
    total: u64,
    largest_file: u64,
    categories: [u64; KINDS.len()],
    replacing: bool,
    /// The last layout. It only changes with the nodes and the area.
    layout: Option<(Rect, Vec<Tile>)>,
    /// The rectangle whose menu is open.
    pub menu: Option<Target>,
    pub selected: Option<Target>,
}

fn without_end(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
}

fn parent(path: &str) -> Option<&str> {
    path.rfind(['/', '\\']).map(|at| &path[..at])
}

impl SpaceMap {
    /// `top` are the locations, or the one folder that is shown.
    pub fn new(top: Vec<Item>) -> Self {
        let total = top.iter().map(|item| item.bytes);
        let total = total.fold(0, u64::saturating_add);
        let mut map = Self {
            waiting: top
                .iter()
                .flat_map(|item| [false, true].map(|files| (item.path.clone(), files)))
                .collect(),
            total,
            top: top.len(),
            items: top,
            ..Self::default()
        };
        map.rebuild();
        map
    }

    /// Keep a usable map while replacement pages arrive.
    pub fn after(mut self, earlier: Self) -> Self {
        self.replacing = true;
        self.categories = earlier.categories;
        self.nodes = earlier.nodes;
        self.largest_file = earlier.largest_file;
        self.layout = earlier.layout;
        self.selected = earlier.selected;
        self.menu = earlier.menu;
        self
    }

    fn rebuild(&mut self) {
        self.nodes = build(&self.items, self.top);
        let files = self.nodes.iter().filter(|node| !node.is_folder);
        self.categories = [0; KINDS.len()];
        for file in files.clone() {
            self.categories[file.kind] = self.categories[file.kind].saturating_add(file.bytes);
        }
        if let Some(selected) = &self.selected {
            self.selected = self
                .nodes
                .iter()
                .find(|node| node.path == selected.path)
                .map(|node| Target {
                    path: node.path.clone(),
                    bytes: node.bytes,
                    is_folder: node.is_folder,
                });
        }
        self.largest_file = files.map(|node| node.bytes).max().unwrap_or(0);
        self.layout = None;
    }

    pub fn is_reading(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The next request, as its query and offset.
    pub fn request(&self) -> Option<(String, usize)> {
        let (folder, files) = self.waiting.front()?;
        let (kind, share) = match files {
            true => ("file", FILE_SHARE),
            false => ("folder", FOLDER_SHARE),
        };
        let smallest = (self.total / share).max(1);
        let query = format!("within:\"{folder}\" type:{kind} size:>={smallest}");
        Some((query, self.offset))
    }

    /// Takes the answer to [`Self::request`].
    pub fn receive(&mut self, items: Vec<Item>, next: Option<usize>) {
        self.received += items.len();
        self.items.extend(items);
        match next.filter(|next| *next > self.offset && self.received < MAX_ITEMS) {
            Some(next) => self.offset = next,
            None => {
                self.waiting.pop_front();
                self.offset = 0;
                self.received = 0;
            }
        }
        if !self.replacing || !self.is_reading() {
            self.replacing = false;
            self.rebuild();
        }
    }

    pub fn stop(&mut self) {
        self.waiting.clear();
    }
}

/// Connects the items. The first `top` ones are the locations.
fn build(items: &[Item], top: usize) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::with_capacity(items.len() + 1);
    if top != 1 {
        nodes.push(Node {
            path: String::new(),
            name: String::new(),
            bytes: 0,
            is_folder: true,
            kind: OTHER,
            children: Vec::new(),
        });
    }
    let first = nodes.len();
    let mut known: HashMap<&str, usize> = HashMap::new();
    for item in items {
        // The index can change between two answers and list an item twice.
        known.entry(without_end(&item.path)).or_insert_with(|| {
            let is_location = nodes.len() - first < top;
            nodes.push(Node {
                path: item.path.clone(),
                name: if is_location {
                    windows_path(&item.path)
                } else {
                    display_name_from_path(&item.path)
                },
                bytes: item.bytes,
                is_folder: item.is_folder,
                kind: kind_of(&item.path),
                children: Vec::new(),
            });
            nodes.len() - 1
        });
    }
    for index in 1..nodes.len() {
        let mut above = 0;
        if index >= first + top {
            let path = nodes[index].path.clone();
            let mut rest = parent(&path);
            while let Some(path) = rest {
                if let Some(found) = known.get(path) {
                    above = *found;
                    break;
                }
                rest = parent(path);
            }
        }
        nodes[above].children.push(index);
    }
    // The size of a single folder is only known from its largest items.
    let bytes = nodes[0].children.iter().map(|child| nodes[*child].bytes);
    nodes[0].bytes = nodes[0].bytes.max(bytes.fold(0, u64::saturating_add));
    for index in 0..nodes.len() {
        let mut children = std::mem::take(&mut nodes[index].children);
        children.sort_by_key(|child| std::cmp::Reverse(nodes[*child].bytes));
        nodes[index].children = children;
    }
    main_kind(&mut nodes, 0);
    nodes
}

/// More types than the filters of the search know. Without these, most of a
/// system drive would be other files.
const MORE_TYPES: [(&str, &str); 3] = [
    (
        "app",
        "dll,sys,so,dylib,ocx,drv,node,msp,msu,pkg,jar,apk,deb,rpm,whl,asar,pak,ucas",
    ),
    (
        "archive",
        "vhdx,vhd,vdi,vmdk,qcow2,img,wim,esd,dmg,bak,lz4,br",
    ),
    (
        "code",
        "pdb,lib,a,o,obj,rlib,rmeta,pch,ipch,gch,ilk,debug,sym,pack,idx,wasm,class,map",
    ),
];

fn kind_of(path: &str) -> usize {
    let name = display_name_from_path(path);
    let mut category = theme::category(&name);
    if category.is_empty() {
        let extension = name.rsplit_once('.').map_or("", |(_, end)| end);
        let known = |list: &str| list.split(',').any(|it| it.eq_ignore_ascii_case(extension));
        let more = MORE_TYPES.iter().find(|(_, list)| known(list));
        category = more.map_or("", |(category, _)| category);
    }
    let mut kinds = KINDS.iter();
    kinds.position(|kind| kind.0 == category).unwrap_or(OTHER)
}

/// Finds the kind that fills most of each folder. Returns the bytes per kind.
fn main_kind(nodes: &mut [Node], node: usize) -> [u64; KINDS.len()] {
    let mut sums = [0; KINDS.len()];
    if !nodes[node].is_folder {
        sums[nodes[node].kind] = nodes[node].bytes;
        return sums;
    }
    for child in nodes[node].children.clone() {
        for (sum, bytes) in sums.iter_mut().zip(main_kind(nodes, child)) {
            *sum = u64::saturating_add(*sum, bytes);
        }
    }
    let largest = (0..KINDS.len()).filter(|kind| sums[*kind] > 0);
    nodes[node].kind = largest.max_by_key(|kind| sums[*kind]).unwrap_or(OTHER);
    sums
}

/// Splits `area` into one rectangle per value, close to squares. The values
/// go from large to small. `total` can be larger than their sum, and leaves
/// the rest of the area empty.
fn squarify(values: &[f64], total: f64, area: Rect) -> Vec<Rect> {
    let mut found = Vec::with_capacity(values.len());
    let scale = f64::from(area.width()) * f64::from(area.height()) / total.max(1.0);
    let mut free = area;
    let mut start = 0;
    while start < values.len() {
        let side = f64::from(free.width().min(free.height()));
        if side <= 0.0 {
            found.resize(values.len(), Rect::from_min_size(free.min, vec2(0.0, 0.0)));
            break;
        }
        // Add to the row while that makes its worst shape better.
        let (mut end, mut sum, mut worst) = (start, 0.0, f64::INFINITY);
        while end < values.len() {
            let area = (values[end] * scale).max(f64::MIN_POSITIVE);
            let next = sum + area;
            let largest = (values[start] * scale).max(f64::MIN_POSITIVE);
            let shape =
                (side * side * largest / (next * next)).max(next * next / (side * side * area));
            if shape > worst {
                break;
            }
            (worst, sum) = (shape, next);
            end += 1;
        }
        let wide = free.width() >= free.height();
        let depth = (sum / side) as f32;
        let mut along = if wide { free.top() } else { free.left() };
        for value in &values[start..end] {
            let length = (value * scale / sum * side) as f32;
            found.push(if wide {
                Rect::from_min_size(pos2(free.left(), along), vec2(depth, length))
            } else {
                Rect::from_min_size(pos2(along, free.top()), vec2(length, depth))
            });
            along += length;
        }
        if wide {
            free.min.x = (free.min.x + depth).min(free.max.x);
        } else {
            free.min.y = (free.min.y + depth).min(free.max.y);
        }
        start = end;
    }
    found
}

struct Tile {
    node: usize,
    area: Rect,
    /// A folder that is large enough to show what is inside.
    open: bool,
    header: bool,
    /// Everything in the folder `node` that is too small to be listed.
    rest: bool,
}

/// Folders come before what is inside them.
fn tiles(nodes: &[Node], area: Rect) -> Vec<Tile> {
    let mut found = Vec::new();
    if !nodes.is_empty() {
        place(nodes, 0, area, &mut found);
    }
    found
}

fn place(nodes: &[Node], node: usize, area: Rect, found: &mut Vec<Tile>) {
    let children = &nodes[node].children;
    let sizes: Vec<f64> = children
        .iter()
        .map(|child| nodes[*child].bytes as f64)
        .collect();
    let listed = sizes.iter().sum::<f64>();
    let rest = 1.0 - listed / (nodes[node].bytes as f64).max(listed).max(1.0);
    let mut area = area;
    if rest > 0.0 {
        // Smaller files are always at the end, not between the large ones.
        let mut part = area;
        if area.width() >= area.height() {
            part.min.x = area.max.x - area.width() * rest as f32;
            area.max.x = part.min.x;
        } else {
            part.min.y = area.max.y - area.height() * rest as f32;
            area.max.y = part.min.y;
        }
        let part = part.shrink(0.5);
        if part.width() >= 1.0 && part.height() >= 1.0 {
            found.push(Tile {
                node,
                area: part,
                open: false,
                header: false,
                rest: true,
            });
        }
    }
    for (child, area) in children.iter().zip(squarify(&sizes, listed, area)) {
        // Neighbours stay apart by one point.
        let area = area.shrink(0.5);
        if !(area.width() >= 1.0 && area.height() >= 1.0) {
            continue;
        }
        let is_folder = nodes[*child].is_folder;
        let open = is_folder && area.width().min(area.height()) >= SMALLEST_OPEN;
        let header = open && area.width() >= 40.0 && area.height() >= HEADER * 2.0;
        found.push(Tile {
            node: *child,
            area,
            open,
            header,
            rest: false,
        });
        if open {
            let mut inside = area.shrink(2.0);
            if header {
                inside.min.y = area.min.y + HEADER;
            }
            place(nodes, *child, inside, found);
        }
    }
}

/// The colors of the map with their names.
const KINDS: [(&str, &str); 8] = [
    ("document", "Documents"),
    ("picture", "Pictures"),
    ("video", "Videos"),
    ("audio", "Audio"),
    ("archive", "Archives and disk images"),
    ("app", "Apps and system"),
    ("code", "Code and builds"),
    ("", "Other files"),
];
const OTHER: usize = KINDS.len() - 1;

pub(super) enum Action {
    /// Go into this folder.
    Enter(String),
    /// Open this file.
    Open(String),
}

/// What a click on something does. The first click of a double-click can put
/// something else under the pointer, so the second one opens only a file that
/// the first one `selected`, and never goes further into a folder.
pub(super) fn click_action(
    response: &egui::Response,
    path: &str,
    is_folder: bool,
    selected: Option<&str>,
) -> Option<Action> {
    let second = response.double_clicked();
    if is_folder {
        (response.clicked() && !second).then(|| Action::Enter(path.to_owned()))
    } else {
        (second && selected == Some(path)).then(|| Action::Open(path.to_owned()))
    }
}

impl SpaceMap {
    /// Fills the available space, and leaves the menu to the caller.
    pub fn render(&mut self, ui: &mut egui::Ui) -> (egui::Response, Option<Action>) {
        let colors = theme::palette(ui);
        let vivid = theme::vivid(ui);
        ui.horizontal_wrapped(|ui| {
            for (((_, label), color), bytes) in
                KINDS.into_iter().zip(vivid.kinds).zip(self.categories)
            {
                // The square is part of the label, so that both wrap together.
                let amount = if bytes > 0 {
                    size_text(bytes)
                } else {
                    "—".into()
                };
                let text = format!("{}{label} {amount}  ", "\u{a0}".repeat(6));
                let text = egui::RichText::new(text).small();
                let area = ui.add(egui::Label::new(text).extend()).rect;
                let square =
                    Rect::from_center_size(area.left_center() + vec2(6.0, 0.0), vec2(12.0, 12.0));
                ui.painter().rect_filled(square, 3.0, color);
            }
        });
        let listed = self.categories.into_iter().fold(0, u64::saturating_add);
        ui.small(format!(
            "Category totals cover {} of mapped files. Smaller or unlisted files are excluded.",
            size_text(listed)
        ));
        // One line below the map tells what is selected.
        let size = ui.available_size() - vec2(0.0, 30.0);
        let size = size.max(vec2(50.0, 50.0));
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let response = accessible(
            response,
            "Map of the used space. Choose Bars for a list with names and sizes.",
        );
        let layout = self.layout.take().filter(|layout| layout.0 == area);
        let tiles = layout.map_or_else(|| tiles(&self.nodes, area), |layout| layout.1);
        let whole = self.nodes.first().map_or(0, |root| root.bytes).max(1);
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 4.0, colors.surface);
        for tile in &tiles {
            let node = &self.nodes[tile.node];
            let (largest, corner) = match node.is_folder {
                true => (whole, 3.0),
                false => (self.largest_file, 1.0),
            };
            let color = vivid.kinds[node.kind];
            let fill = if tile.rest {
                colors.surface.lerp_to_gamma(color, 0.35)
            } else {
                theme::by_size(colors.surface, color, node.bytes, largest / FULL_COLOR)
            };
            painter.rect_filled(tile.area, corner, fill);
            if tile.open {
                let mut inside = tile.area.shrink(1.0);
                if tile.header {
                    inside.min.y = tile.area.min.y + HEADER;
                }
                painter.rect_filled(inside, 0.0, colors.control);
                let line = egui::Stroke::new(1.0_f32, fill);
                painter.rect_stroke(tile.area, corner, line, egui::StrokeKind::Inside);
            }
            let labelled = tile.header
                || !tile.open && tile.area.width() >= 60.0 && tile.area.height() >= 16.0;
            if labelled {
                let inside = painter.with_clip_rect(tile.area.shrink2(vec2(3.0, 0.0)));
                let font = FontId::proportional(12.0);
                let at = tile.area.min + vec2(5.0, 2.0);
                let color = theme::text_on(fill);
                let size = size_text(node.bytes);
                let name = if tile.rest {
                    "Smaller files".to_owned()
                } else if tile.header && !node.name.is_empty() {
                    format!("{}  ·  {size}", node.name)
                } else {
                    node.name.clone()
                };
                inside.text(at, Align2::LEFT_TOP, name, font.clone(), color);
                if !tile.header && !tile.rest && tile.area.height() >= 34.0 {
                    let below = at + vec2(0.0, 15.0);
                    inside.text(below, Align2::LEFT_TOP, size, font, color);
                }
            }
        }
        let pointed = response.hover_pos().and_then(|at| {
            let mut above = tiles.iter().rev();
            above.find(|tile| tile.area.contains(at))
        });
        let target = pointed.map(|tile| {
            let node = &self.nodes[tile.node];
            Target {
                path: node.path.clone(),
                bytes: node.bytes,
                is_folder: node.is_folder,
            }
        });
        if let Some(tile) = pointed {
            let line = egui::Stroke::new(2.0_f32, colors.accent);
            painter.rect_stroke(tile.area, 2.0, line, egui::StrokeKind::Inside);
        }
        if let Some(selected) = &self.selected
            && let Some(tile) = tiles
                .iter()
                .find(|tile| !tile.rest && self.nodes[tile.node].path == selected.path)
        {
            let line = egui::Stroke::new(2.0_f32, colors.text);
            painter.rect_stroke(tile.area, 2.0, line, egui::StrokeKind::Inside);
        }
        let mut action = None;
        if response.secondary_clicked() {
            self.menu.clone_from(&target);
            self.selected.clone_from(&target);
        } else if response.clicked() {
            let selected = self.selected.as_ref().map(|it| it.path.as_str());
            action = target
                .as_ref()
                .and_then(|it| click_action(&response, &it.path, it.is_folder, selected));
            if target.as_ref().is_none_or(|target| !target.is_folder) {
                self.selected.clone_from(&target);
            }
        }
        let rest = pointed.filter(|tile| tile.rest).map(|tile| {
            let node = &self.nodes[tile.node];
            let listed = node.children.iter().map(|child| self.nodes[*child].bytes);
            let listed = listed.fold(0, u64::saturating_add);
            (node.bytes.saturating_sub(listed), &node.path)
        });
        let detail = |bytes: u64, path: &str| {
            let share = bytes as f64 * 100.0 / whole as f64;
            let (size, path) = (size_text(bytes), windows_path(path));
            format!("{size}  ·  {share:.1}%  ·  {path}")
        };
        let text = if let Some((bytes, path)) = rest {
            detail(bytes, path) + "  ·  smaller files and folders"
        } else if let Some(target) = target.as_ref().or(self.selected.as_ref()) {
            detail(target.bytes, &target.path)
        } else {
            "Point at a rectangle to see its name. Select a folder name to look inside, or double-click a file to open it.".to_owned()
        };
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate());
        self.layout = Some((area, tiles));
        (response, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, bytes: u64) -> Item {
        Item {
            path: path.into(),
            bytes,
            is_folder: !path.contains('.'),
        }
    }

    const AREA: Rect = Rect {
        min: pos2(10.0, 20.0),
        max: pos2(610.0, 420.0),
    };

    #[test]
    fn areas_match_the_sizes_and_do_not_overlap() {
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let areas = squarify(&values, 24.0, AREA);
        let unit = AREA.area() / 24.0;
        for (value, area) in values.iter().zip(&areas) {
            assert!((area.area() - *value as f32 * unit).abs() < 1.0);
            assert!(AREA.expand(0.1).contains_rect(*area));
            let shape = area.width() / area.height();
            assert!((0.2..5.0).contains(&shape), "{area:?}");
        }
        for (index, one) in areas.iter().enumerate() {
            for other in &areas[index + 1..] {
                let both = one.shrink(0.1).intersect(other.shrink(0.1));
                assert!(!both.is_positive(), "{one:?} {other:?}");
            }
        }
    }

    #[test]
    fn unusual_sizes_do_not_break_the_map() {
        assert!(squarify(&[], 0.0, AREA).is_empty());
        for values in [vec![0.0; 3], vec![1e18, 1.0, 0.0]] {
            let total = values.iter().sum();
            let areas = squarify(&values, total, AREA);
            assert_eq!(areas.len(), values.len());
            assert!(areas.iter().all(|area| area.is_finite()));
        }
        let flat = Rect::from_min_size(AREA.min, vec2(0.0, 50.0));
        assert_eq!(squarify(&[2.0, 1.0], 3.0, flat).len(), 2);
        assert!(tiles(&[], AREA).is_empty());
    }

    #[test]
    fn answers_become_a_tree_whatever_their_order() {
        let mut map = SpaceMap::new(vec![item("C:/", 1_000_000)]);
        let (query, offset) = map.request().unwrap();
        assert_eq!(
            (query.as_str(), offset),
            ("within:\"C:/\" type:folder size:>=200", 0)
        );
        let answer = vec![
            item("C:/a/b/big.iso", 600_000),
            item("C:/a", 700_000),
            item("C:/a/b", 700_000),
        ];
        map.receive(answer, Some(3));
        assert_eq!(map.request().unwrap().1, 3);
        // A repeated row, and one whose folder is missing.
        let answer = vec![item("C:/a", 700_000), item("C:/x/y/z.bin", 100)];
        map.receive(answer, None);
        let (query, offset) = map.request().unwrap();
        assert_eq!(
            (query.as_str(), offset),
            ("within:\"C:/\" type:file size:>=10", 0)
        );
        map.receive(vec![], None);
        assert!(!map.is_reading());
        let names = |node: usize| {
            let children = map.nodes[node].children.iter();
            children
                .map(|child| map.nodes[*child].path.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["C:/a", "C:/x/y/z.bin"]);
        assert_eq!(names(2), ["C:/a/b"]);
        assert_eq!(names(3), ["C:/a/b/big.iso"]);
        let tiles = tiles(&map.nodes, AREA);
        let big = tiles
            .iter()
            .find(|tile| map.nodes[tile.node].path.ends_with("iso"))
            .unwrap();
        let share = big.area.area() / AREA.area();
        assert!((0.5..0.6).contains(&share), "{share}");
    }

    #[test]
    fn all_locations_share_one_map() {
        let top = vec![item("C:/", 300), item("D:/Photos", 700)];
        let mut map = SpaceMap::new(top);
        map.receive(vec![item("C:/a.bin", 300)], None);
        map.receive(vec![], None);
        let (query, _) = map.request().unwrap();
        assert!(query.starts_with("within:\"D:/Photos\""));
        map.receive(vec![item("D:/Photos/b.jpg", 700)], None);
        assert_eq!(map.nodes[0].bytes, 1000);
        let names: Vec<_> = map.nodes.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["", "C:\\", "D:\\Photos", "a.bin", "b.jpg"]);
        assert_eq!(map.nodes[0].children, [2, 1]);
        assert_eq!(map.nodes[1].children, [3]);
        assert_eq!(map.nodes[2].children, [4]);
    }

    #[test]
    fn a_folder_has_the_color_of_what_fills_it() {
        let mut map = SpaceMap::new(vec![item("C:/", 100)]);
        let answer = vec![
            item("C:/a", 90),
            item("C:/a/film.mp4", 50),
            item("C:/a/one.zip", 20),
            item("C:/a/two.zip", 20),
            item("C:/empty", 10),
        ];
        map.receive(answer, None);
        let kinds = map.nodes.iter().map(|node| KINDS[node.kind].1);
        let expected = [
            "Videos",
            "Videos",
            "Videos",
            "Archives and disk images",
            "Archives and disk images",
            "Other files",
        ];
        assert_eq!(kinds.collect::<Vec<_>>(), expected);
        assert_eq!(map.largest_file, 50);
    }

    #[test]
    fn smaller_files_fill_the_rest_of_their_folder() {
        let mut map = SpaceMap::new(vec![item("C:/", 100)]);
        map.receive(vec![item("C:/a.dll", 60), item("C:/b.vhdx", 15)], None);
        let tiles = tiles(&map.nodes, AREA);
        let rest: Vec<_> = tiles.iter().filter(|tile| tile.rest).collect();
        assert_eq!((rest.len(), rest[0].node), (1, 0));
        let share = rest[0].area.area() / AREA.area();
        assert!((0.24..0.26).contains(&share), "{share}");
        let others = tiles.iter().filter(|tile| !tile.rest);
        for other in others {
            let both = other.area.intersect(rest[0].area);
            assert!(!both.is_positive());
        }
        assert_eq!(KINDS[map.nodes[1].kind].1, "Apps and system");
        assert_eq!(KINDS[map.nodes[2].kind].1, "Archives and disk images");
    }

    #[test]
    fn items_with_an_unknown_folder_do_not_count_as_locations() {
        let top = vec![item("C:/", 300), item("D:/", 700)];
        let mut map = SpaceMap::new(top);
        map.receive(vec![item("E:/a.bin", 100)], Some(1));
        map.receive(vec![item("C:/x", 200)], None);
        let named = |path: &str| map.nodes.iter().position(|node| node.path == path);
        let folder = named("C:/x").unwrap();
        assert_eq!(map.nodes[folder].name, "x");
        assert!(!map.nodes[0].children.contains(&folder));
    }

    #[test]
    fn an_earlier_map_stays_until_all_replacement_pages_arrive() {
        let mut earlier = SpaceMap::new(vec![item("C:/", 100)]);
        earlier.receive(vec![item("C:/a.bin", 100)], None);
        let mut map = SpaceMap::new(vec![item("C:/", 50)]).after(earlier);
        assert!(map.is_reading());
        assert_eq!(map.nodes[1].path, "C:/a.bin");
        map.receive(vec![item("C:/b.bin", 50)], None);
        assert_eq!(map.nodes[1].path, "C:/a.bin");
        map.receive(vec![], None);
        assert_eq!(map.nodes.len(), 2);
        assert_eq!(map.nodes[1].path, "C:/b.bin");
    }

    #[test]
    fn category_totals_only_count_distinct_files_not_their_parents() {
        let mut map = SpaceMap::new(vec![item("C:/", 100)]);
        map.receive(vec![item("C:/a", 100)], None);
        map.receive(
            vec![
                item("C:/a/p.jpg", 20),
                item("C:/a/p.jpg", 20),
                item("C:/a/p.pdf", 50),
            ],
            None,
        );
        assert_eq!(map.categories[kind_of("x.jpg")], 20);
        assert_eq!(map.categories[kind_of("x.pdf")], 50);
        assert_eq!(map.categories.iter().sum::<u64>(), 70);
    }

    #[test]
    fn the_whole_is_never_smaller_than_its_parts() {
        let mut map = SpaceMap::new(vec![item("C:/", 100)]);
        map.receive(vec![item("C:/a.bin", 90), item("C:/b.bin", 60)], None);
        assert_eq!(map.nodes[0].bytes, 150);
    }

    /// Two fast clicks at the same place, with something new after the first.
    fn double_click(first: &mut SpaceMap, second: &mut SpaceMap) -> Option<Action> {
        let ctx = egui::Context::default();
        let at = pos2(300.0, 300.0);
        let frame = |map: &mut SpaceMap, time, pressed: Option<bool>| {
            let mut events = vec![egui::Event::PointerMoved(at)];
            events.extend(pressed.map(|pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }));
            let input = egui::RawInput {
                screen_rect: Some(AREA),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut action = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| action = map.render(ui).1);
            });
            action
        };
        frame(first, 0.0, None);
        frame(first, 0.02, Some(true));
        frame(first, 0.04, Some(false));
        frame(second, 0.06, None);
        frame(second, 0.08, Some(true));
        frame(second, 0.10, Some(false))
    }

    #[test]
    fn a_double_click_that_starts_on_a_folder_opens_nothing_inside_it() {
        let map = |inside| {
            let mut map = SpaceMap::new(vec![item("C:/", 100)]);
            map.receive(vec![item(inside, 100)], None);
            map
        };
        let action = double_click(&mut map("C:/a"), &mut map("C:/a/b.exe"));
        assert!(action.is_none());
        assert!(double_click(&mut map("C:/a"), &mut map("C:/a/b")).is_none());
        let mut same = map("C:/b.txt");
        same.selected = None;
        let mut other = map("C:/b.txt");
        other.selected = Some(Target {
            path: "C:/b.txt".into(),
            bytes: 100,
            is_folder: false,
        });
        let action = double_click(&mut same, &mut other);
        assert!(matches!(action, Some(Action::Open(path)) if path == "C:/b.txt"));
        assert_eq!(same.selected.unwrap().path, "C:/b.txt");
    }
}
