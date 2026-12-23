//! How the widgets are arranged: pages of slots on a two-column grid. A
//! slot holds one widget, or several stacked in the same place (one shows
//! at a time). The central panel lays the same slots out on a wider grid,
//! one page per tab. Platform independent; the panel draws it and edits it.

use crate::i18n::Lang;
use serde::{Deserialize, Serialize};

/// Every widget Lunar has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetKind {
    Weather,
    Focus,
    Calendar,
    Clocks,
    Devices,
    Photos,
    Tasks,
    Note,
    Board,
    System,
    Shortcuts,
    Reminders,
    Clipboard,
    Agenda,
    /// What is playing: artwork, timeline and controls.
    Media,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 15] = [
        WidgetKind::Weather,
        WidgetKind::Focus,
        WidgetKind::Calendar,
        WidgetKind::Clocks,
        WidgetKind::Devices,
        WidgetKind::Photos,
        WidgetKind::Tasks,
        WidgetKind::Note,
        WidgetKind::Board,
        WidgetKind::System,
        WidgetKind::Shortcuts,
        WidgetKind::Reminders,
        WidgetKind::Clipboard,
        WidgetKind::Agenda,
        WidgetKind::Media,
    ];

    /// The sizes it can be drawn at, smallest first.
    pub fn sizes(self) -> &'static [WidgetSize] {
        use WidgetSize::*;
        match self {
            WidgetKind::Weather | WidgetKind::Focus | WidgetKind::Clocks | WidgetKind::System => &[Small, Medium],
            WidgetKind::Devices | WidgetKind::Shortcuts | WidgetKind::Clipboard | WidgetKind::Media => &[Small, Medium],
            WidgetKind::Photos | WidgetKind::Note => &[Small, Medium, Large],
            WidgetKind::Calendar | WidgetKind::Tasks | WidgetKind::Board => &[Medium, Large],
            WidgetKind::Reminders | WidgetKind::Agenda => &[Medium, Large],
        }
    }

    /// The size it gets when added.
    pub fn default_size(self) -> WidgetSize {
        match self {
            WidgetKind::Weather | WidgetKind::Focus | WidgetKind::System | WidgetKind::Clocks => WidgetSize::Small,
            _ => WidgetSize::Medium,
        }
    }

    /// `size` if this widget has it, else the nearest one it has.
    pub fn fit(self, size: WidgetSize) -> WidgetSize {
        let sizes = self.sizes();
        if sizes.contains(&size) {
            return size;
        }
        *sizes.iter().min_by_key(|s| (s.rank() - size.rank()).abs()).unwrap_or(&sizes[0])
    }

    /// The next size it has, wrapping around (for the size button).
    pub fn next_size(self, size: WidgetSize) -> WidgetSize {
        let sizes = self.sizes();
        let i = sizes.iter().position(|s| *s == size).unwrap_or(0);
        sizes[(i + 1) % sizes.len()]
    }

    /// Columns it takes on the central panel until the user picks others.
    pub fn default_span(self) -> usize {
        match self {
            WidgetKind::Clocks | WidgetKind::Board | WidgetKind::Clipboard => 3,
            WidgetKind::Media => 2,
            _ => 1,
        }
    }

    /// Stands two rows tall on the central panel, beside shorter widgets.
    pub fn tall(self) -> bool {
        self == WidgetKind::Calendar
    }
}

/// Small is half the panel's width; medium and large take the whole width,
/// large with more room (more rows, a bigger picture).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl WidgetSize {
    fn rank(self) -> i32 {
        match self {
            WidgetSize::Small => 0,
            WidgetSize::Medium => 1,
            WidgetSize::Large => 2,
        }
    }
}

/// One place on the grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// One widget, or a stack of them.
    pub widgets: Vec<WidgetKind>,
    /// The one of the stack that shows.
    #[serde(default)]
    pub shown: usize,
    #[serde(default)]
    pub size: WidgetSize,
    /// Drawn without its title, for a cleaner look.
    #[serde(default)]
    pub compact: bool,
    /// Columns taken on the central panel; 0 leaves it to the widget.
    #[serde(default)]
    pub span: usize,
}

impl Slot {
    pub fn new(kind: WidgetKind) -> Self {
        Slot { widgets: vec![kind], shown: 0, size: kind.default_size(), compact: false, span: 0 }
    }

    fn sized(kind: WidgetKind, size: WidgetSize) -> Self {
        Slot { widgets: vec![kind], shown: 0, size: kind.fit(size), compact: false, span: 0 }
    }

    /// The widget that shows.
    pub fn current(&self) -> WidgetKind {
        self.widgets[self.shown.min(self.widgets.len().saturating_sub(1))]
    }

    /// The size the shown widget is drawn at.
    pub fn drawn_size(&self) -> WidgetSize {
        self.current().fit(self.size)
    }

    /// Columns taken on a central panel `cols` wide.
    pub fn drawn_span(&self, cols: usize) -> usize {
        let span = if self.span == 0 { self.current().default_span() } else { self.span };
        span.clamp(1, cols.max(1))
    }

    /// Shows the next (`step` 1) or previous (-1) widget of a stack.
    pub fn cycle(&mut self, step: i32) {
        let n = self.widgets.len() as i32;
        if n > 1 {
            self.shown = (self.shown as i32 + step).rem_euclid(n) as usize;
        }
    }
}

/// The tabs the panel comes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKind {
    Today,
    Agenda,
    Focus,
    Pc,
    Media,
}

impl PageKind {
    pub const ALL: [PageKind; 5] = [PageKind::Today, PageKind::Agenda, PageKind::Focus, PageKind::Pc, PageKind::Media];

    /// The widgets it starts with, in order.
    pub fn widgets(self) -> &'static [WidgetKind] {
        use WidgetKind::*;
        match self {
            PageKind::Today => &[Calendar, Weather, Agenda, Tasks, Focus],
            PageKind::Agenda => &[Calendar, Agenda, Reminders, Clocks],
            PageKind::Focus => &[Focus, Tasks, Note, Board],
            PageKind::Pc => &[System, Devices, Shortcuts, Clipboard],
            PageKind::Media => &[Media, Photos],
        }
    }
}

/// A named set of widgets ("Today", "Work").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Empty while a ready-made tab keeps its own name, which follows the
    /// language.
    pub name: String,
    /// Which ready-made tab it is, for its icon and name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<PageKind>,
    pub slots: Vec<Slot>,
}

impl Page {
    pub fn ready_made(kind: PageKind) -> Self {
        let slots = kind.widgets().iter().map(|w| Slot::new(*w)).collect();
        Page { name: String::new(), kind: Some(kind), slots }
    }

    /// The name to show.
    pub fn title(&self, lang: Lang) -> &str {
        match self.kind {
            Some(kind) if self.name.is_empty() => kind.name(lang),
            _ => &self.name,
        }
    }

    /// The icon to show, from Segoe MDL2 Assets.
    pub fn glyph(&self) -> char {
        self.kind.map_or('\u{E8A9}', PageKind::glyph)
    }

    pub fn contains(&self, kind: WidgetKind) -> bool {
        self.slots.iter().any(|s| s.widgets.contains(&kind))
    }
}

/// Ready-made layouts for the first run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Productivity,
    Minimal,
    Media,
}

impl Profile {
    pub const ALL: [Profile; 3] = [Profile::Productivity, Profile::Minimal, Profile::Media];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub pages: Vec<Page>,
    /// The page that shows.
    pub current: usize,
    /// False until a profile was picked or the layout edited: the panel
    /// offers the ready-made profiles meanwhile.
    pub chosen: bool,
    /// True once the central panel's first question ("what do you want to
    /// see here?") was answered or skipped.
    #[serde(default)]
    pub welcomed: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::profile(Profile::Productivity, "Hoje")
    }
}

impl Layout {
    /// A one-page layout from a ready-made profile.
    pub fn profile(profile: Profile, name: &str) -> Self {
        use WidgetKind::*;
        use WidgetSize::*;
        let slots = match profile {
            Profile::Productivity => vec![
                Slot::sized(Weather, Small),
                Slot::sized(Focus, Small),
                Slot::sized(Calendar, Medium),
                Slot::sized(Tasks, Medium),
                Slot::sized(System, Small),
                Slot::sized(Clocks, Small),
                Slot::sized(Note, Medium),
                Slot::sized(Reminders, Medium),
            ],
            Profile::Minimal => {
                vec![Slot::sized(Weather, Small), Slot::sized(Focus, Small), Slot::sized(Calendar, Medium)]
            }
            Profile::Media => vec![
                Slot::sized(Media, Medium),
                Slot::sized(Weather, Small),
                Slot::sized(Devices, Small),
                Slot::sized(Photos, Large),
                Slot::sized(Shortcuts, Medium),
                Slot::sized(Clipboard, Medium),
            ],
        };
        Layout {
            pages: vec![Page { name: name.to_string(), kind: None, slots }],
            current: 0,
            chosen: false,
            welcomed: false,
        }
    }

    /// The ready-made tabs `kinds`, or all of them when none is asked for.
    pub fn tabbed(kinds: &[PageKind]) -> Self {
        let kinds = if kinds.is_empty() { &PageKind::ALL } else { kinds };
        let pages = PageKind::ALL.into_iter().filter(|k| kinds.contains(k)).map(Page::ready_made).collect();
        Layout { pages, current: 0, chosen: false, welcomed: false }
    }

    /// Keeps the layout usable after loading an edited file.
    pub fn sanitize(&mut self) {
        for page in &mut self.pages {
            page.slots.retain(|s| !s.widgets.is_empty());
            for slot in &mut page.slots {
                slot.shown = slot.shown.min(slot.widgets.len() - 1);
            }
        }
        if self.pages.is_empty() {
            *self = Layout::default();
        }
        self.current = self.current.min(self.pages.len() - 1);
    }

    pub fn page(&self) -> &Page {
        &self.pages[self.current.min(self.pages.len() - 1)]
    }

    pub fn page_mut(&mut self) -> &mut Page {
        let i = self.current.min(self.pages.len() - 1);
        &mut self.pages[i]
    }

    /// Moves to the next (`step` 1) or previous (-1) page, wrapping.
    pub fn turn(&mut self, step: i32) {
        let n = self.pages.len() as i32;
        self.current = (self.current as i32 + step).rem_euclid(n) as usize;
    }

    /// Adds a page and shows it.
    pub fn add_page(&mut self, name: &str) {
        self.pages.push(Page { name: name.to_string(), kind: None, slots: Vec::new() });
        self.current = self.pages.len() - 1;
        self.chosen = true;
    }

    /// Removes the current page (never the last one).
    pub fn remove_page(&mut self) {
        if self.pages.len() > 1 {
            self.pages.remove(self.current.min(self.pages.len() - 1));
            self.current = self.current.min(self.pages.len() - 1);
            self.chosen = true;
        }
    }

    /// Shows the page with a `kind` widget and turns its stack to it, or
    /// adds one at the top of the current page. Returns the slot and
    /// whether it was added.
    pub fn bring_forward(&mut self, kind: WidgetKind) -> (usize, bool) {
        for (p, page) in self.pages.iter_mut().enumerate() {
            for (i, slot) in page.slots.iter_mut().enumerate() {
                if let Some(n) = slot.widgets.iter().position(|w| *w == kind) {
                    slot.shown = n;
                    self.current = p;
                    return (i, false);
                }
            }
        }
        self.page_mut().slots.insert(0, Slot::new(kind));
        self.chosen = true;
        (0, true)
    }

    /// Adds a widget at the end of the current page.
    pub fn add(&mut self, kind: WidgetKind) {
        self.page_mut().slots.push(Slot::new(kind));
        self.chosen = true;
    }

    /// Removes the shown widget of slot `i`; a stack keeps the others.
    pub fn remove(&mut self, i: usize) {
        let page = self.page_mut();
        let Some(slot) = page.slots.get_mut(i) else { return };
        if slot.widgets.len() > 1 {
            let shown = slot.shown.min(slot.widgets.len() - 1);
            slot.widgets.remove(shown);
            slot.shown = slot.shown.min(slot.widgets.len() - 1);
        } else {
            page.slots.remove(i);
        }
        self.chosen = true;
    }

    /// Moves slot `from` so it sits at `to` (an index before the move).
    pub fn move_slot(&mut self, from: usize, to: usize) {
        let slots = &mut self.page_mut().slots;
        if from >= slots.len() || from == to {
            return;
        }
        let slot = slots.remove(from);
        let to = if to > from { to - 1 } else { to }.min(slots.len());
        slots.insert(to, slot);
        self.chosen = true;
    }

    /// Next size for slot `i`.
    pub fn resize(&mut self, i: usize) {
        if let Some(slot) = self.page_mut().slots.get_mut(i) {
            slot.size = slot.current().next_size(slot.drawn_size());
            self.chosen = true;
        }
    }

    /// Next width for slot `i` on a central panel `cols` wide.
    pub fn widen(&mut self, i: usize, cols: usize) {
        if let Some(slot) = self.page_mut().slots.get_mut(i) {
            slot.span = slot.drawn_span(cols) % cols.max(1) + 1;
            self.chosen = true;
        }
    }

    /// Puts slot `i + 1` into slot `i`'s stack.
    pub fn stack_with_next(&mut self, i: usize) {
        let slots = &mut self.page_mut().slots;
        if i + 1 < slots.len() {
            let next = slots.remove(i + 1);
            slots[i].widgets.extend(next.widgets);
            self.chosen = true;
        }
    }

    /// Takes every widget of slot `i`'s stack into a slot of its own.
    pub fn unstack(&mut self, i: usize) {
        let slots = &mut self.page_mut().slots;
        let Some(slot) = slots.get_mut(i) else { return };
        if slot.widgets.len() < 2 {
            return;
        }
        let rest: Vec<WidgetKind> = slot.widgets.drain(1..).collect();
        slot.shown = 0;
        let size = slot.size;
        for (k, kind) in rest.into_iter().enumerate() {
            slots.insert(i + 1 + k, Slot::sized(kind, size));
        }
        self.chosen = true;
    }
}

/// A row of the grid: two small slots side by side (the second may be
/// missing), or one wide slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Pair(usize, Option<usize>),
    Wide(usize),
}

/// Lays slots out in rows, in order: small slots pair up left to right; a
/// wide slot after a lone small one leaves the small one alone on its row.
pub fn rows(sizes: &[WidgetSize]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut pending: Option<usize> = None;
    for (i, size) in sizes.iter().enumerate() {
        if *size == WidgetSize::Small {
            match pending.take() {
                Some(left) => out.push(Row::Pair(left, Some(i))),
                None => pending = Some(i),
            }
        } else {
            if let Some(left) = pending.take() {
                out.push(Row::Pair(left, None));
            }
            out.push(Row::Wide(i));
        }
    }
    if let Some(left) = pending {
        out.push(Row::Pair(left, None));
    }
    out
}

/// Something to place on the central panel's grid: the columns it takes,
/// and whether it stands two rows tall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub span: usize,
    pub tall: bool,
}

/// Where an [`Item`] landed on the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub col: usize,
    pub row: usize,
    pub span: usize,
    pub rows: usize,
}

/// Places items on a grid `cols` wide, each in the first gap it fits, from
/// the top left. A tall item with nothing under its neighbours takes a
/// single row.
pub fn grid(items: &[Item], cols: usize) -> Vec<Cell> {
    let cols = cols.max(1);
    let mut taken: Vec<Vec<bool>> = Vec::new();
    let mut cells: Vec<Cell> = Vec::with_capacity(items.len());
    for item in items {
        let span = item.span.clamp(1, cols);
        let rows = if item.tall { 2 } else { 1 };
        let mut row = 0;
        let col = loop {
            while taken.len() < row + rows {
                taken.push(vec![false; cols]);
            }
            let free = |c: usize| (row..row + rows).all(|r| taken[r][c..c + span].iter().all(|t| !t));
            if let Some(c) = (0..=cols - span).find(|c| free(*c)) {
                break c;
            }
            row += 1;
        };
        for line in &mut taken[row..row + rows] {
            line[col..col + span].fill(true);
        }
        cells.push(Cell { col, row, span, rows });
    }
    // Rows where nothing starts only stretch the tall items above them.
    let used = cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
    for cell in &mut cells {
        cell.rows = cell.rows.min(used - cell.row);
    }
    cells
}

/// Widens cell `i` over the free columns beside it.
pub fn widen_cell(cells: &mut [Cell], i: usize, cols: usize) {
    let me = cells[i];
    let blocked = |col: usize| {
        cells.iter().enumerate().any(|(k, c)| {
            k != i && (c.col..c.col + c.span).contains(&col) && c.row < me.row + me.rows && me.row < c.row + c.rows
        })
    };
    let mut from = me.col;
    let mut to = me.col + me.span;
    while from > 0 && !blocked(from - 1) {
        from -= 1;
    }
    while to < cols && !blocked(to) {
        to += 1;
    }
    cells[i].col = from;
    cells[i].span = to - from;
}

/// The height of each row, from each cell's own height: a tall cell only
/// stretches its last row when the rows it covers are too short.
pub fn row_heights(cells: &[Cell], heights: &[f32], gap: f32) -> Vec<f32> {
    let rows = cells.iter().map(|c| c.row + c.rows).max().unwrap_or(0);
    let mut out = vec![0.0f32; rows];
    for (cell, h) in cells.iter().zip(heights).filter(|(c, _)| c.rows == 1) {
        out[cell.row] = out[cell.row].max(*h);
    }
    for (cell, h) in cells.iter().zip(heights).filter(|(c, _)| c.rows > 1) {
        let last = cell.row + cell.rows - 1;
        let have: f32 = out[cell.row..=last].iter().sum::<f32>() + gap * (cell.rows - 1) as f32;
        out[last] += (h - have).max(0.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(kinds: &[WidgetKind]) -> Vec<Cell> {
        let items: Vec<Item> =
            kinds.iter().map(|k| Item { span: Slot::new(*k).drawn_span(3), tall: k.tall() }).collect();
        grid(&items, 3)
    }

    #[test]
    fn the_ready_made_tabs_fill_the_grid() {
        let at = |c: Cell| (c.col, c.row, c.span, c.rows);
        let today: Vec<_> = cells(PageKind::Today.widgets()).into_iter().map(at).collect();
        assert_eq!(today, vec![(0, 0, 1, 2), (1, 0, 1, 1), (2, 0, 1, 1), (1, 1, 1, 1), (2, 1, 1, 1)]);
        let agenda: Vec<_> = cells(PageKind::Agenda.widgets()).into_iter().map(at).collect();
        // The clocks take the whole width, below the calendar's two rows.
        assert_eq!(agenda, vec![(0, 0, 1, 2), (1, 0, 1, 1), (2, 0, 1, 1), (0, 2, 3, 1)]);
        let media: Vec<_> = cells(PageKind::Media.widgets()).into_iter().map(at).collect();
        assert_eq!(media, vec![(0, 0, 2, 1), (2, 0, 1, 1)]);
    }

    #[test]
    fn a_cell_grows_into_the_room_beside_it() {
        // A calendar and one more item: it takes the rest of the row.
        let mut c = grid(&[Item { span: 1, tall: true }, Item { span: 1, tall: false }], 3);
        assert_eq!(c[0].rows, 1);
        widen_cell(&mut c, 1, 3);
        assert_eq!((c[1].col, c[1].span), (1, 2));
        let mut alone = grid(&[Item { span: 2, tall: false }], 3);
        widen_cell(&mut alone, 0, 3);
        assert_eq!((alone[0].col, alone[0].span), (0, 3));
    }

    #[test]
    fn rows_are_as_tall_as_what_they_hold() {
        let c = cells(PageKind::Today.widgets());
        // The calendar needs more than its neighbours: the last row grows.
        assert_eq!(row_heights(&c, &[300.0, 100.0, 90.0, 120.0, 110.0], 10.0), vec![100.0, 190.0]);
        // Or less: the rows keep their own heights.
        assert_eq!(row_heights(&c, &[200.0, 100.0, 90.0, 120.0, 110.0], 10.0), vec![100.0, 120.0]);
        assert!(row_heights(&[], &[], 10.0).is_empty());
    }

    #[test]
    fn tabs_follow_what_was_asked_for() {
        let l = Layout::tabbed(&[PageKind::Media, PageKind::Focus]);
        assert_eq!(l.pages.iter().map(|p| p.kind.unwrap()).collect::<Vec<_>>(), vec![PageKind::Focus, PageKind::Media]);
        assert_eq!(l.page().title(Lang::PtBr), "Foco");
        assert_eq!(Layout::tabbed(&[]).pages.len(), 5);
        let mut l = Layout::tabbed(&[]);
        l.page_mut().name = "Casa".into();
        assert_eq!(l.page().title(Lang::En), "Casa");
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn a_layout_from_before_the_tabs_is_kept() {
        let old = "current = 0\nchosen = true\n[[pages]]\nname = \"Casa\"\n\
                   [[pages.slots]]\nwidgets = [\"tasks\"]\nshown = 0\nsize = \"large\"\ncompact = true\n";
        let l: Layout = toml::from_str(old).unwrap();
        assert!(l.chosen && !l.welcomed);
        assert_eq!((l.page().title(Lang::En), l.page().kind), ("Casa", None));
        assert_eq!((l.page().slots[0].span, l.page().slots[0].compact), (0, true));
    }

    #[test]
    fn widths_go_around() {
        let mut l = Layout::tabbed(&[PageKind::Focus]);
        l.widen(0, 3);
        assert_eq!(l.page().slots[0].drawn_span(3), 2);
        l.widen(3, 3);
        assert_eq!(l.page().slots[3].drawn_span(3), 1);
        assert_eq!(l.page().slots[0].drawn_span(1), 1);
    }

    #[test]
    fn a_widget_is_brought_forward_or_added() {
        let mut l = Layout::profile(Profile::Minimal, "A");
        l.add_page("B");
        l.add(WidgetKind::Tasks);
        l.page_mut().slots[0].widgets.insert(0, WidgetKind::Note);
        l.current = 0;
        assert_eq!(l.bring_forward(WidgetKind::Tasks), (0, false));
        assert_eq!((l.current, l.page().slots[0].shown), (1, 1));
        l.current = 0;
        assert_eq!(l.bring_forward(WidgetKind::Reminders), (0, true));
        assert_eq!(l.page().slots[0].current(), WidgetKind::Reminders);
        assert_eq!(l.page().slots.len(), 4);
    }
    use WidgetSize::*;

    #[test]
    fn small_slots_pair_up() {
        assert_eq!(rows(&[Small, Small, Medium]), vec![Row::Pair(0, Some(1)), Row::Wide(2)]);
        assert_eq!(rows(&[Small, Medium, Small]), vec![Row::Pair(0, None), Row::Wide(1), Row::Pair(2, None)]);
        assert_eq!(rows(&[Large, Small, Small, Small]), vec![Row::Wide(0), Row::Pair(1, Some(2)), Row::Pair(3, None)]);
        assert!(rows(&[]).is_empty());
    }

    #[test]
    fn sizes_fit_each_widget() {
        assert_eq!(WidgetKind::Calendar.fit(Small), Medium);
        assert_eq!(WidgetKind::Weather.fit(Large), Medium);
        assert_eq!(WidgetKind::Note.fit(Large), Large);
        assert_eq!(WidgetKind::Weather.next_size(Medium), Small);
        assert_eq!(WidgetKind::Photos.next_size(Small), Medium);
    }

    #[test]
    fn editing_keeps_the_layout_whole() {
        let mut l = Layout::profile(Profile::Minimal, "Hoje");
        assert_eq!(l.page().slots.len(), 3);
        l.move_slot(2, 0);
        assert_eq!(l.page().slots[0].current(), WidgetKind::Calendar);
        l.stack_with_next(1);
        assert_eq!(l.page().slots.len(), 2);
        assert_eq!(l.page().slots[1].widgets, vec![WidgetKind::Weather, WidgetKind::Focus]);
        l.page_mut().slots[1].cycle(1);
        assert_eq!(l.page().slots[1].current(), WidgetKind::Focus);
        l.remove(1);
        assert_eq!(l.page().slots[1].widgets, vec![WidgetKind::Weather]);
        l.add(WidgetKind::Tasks);
        l.unstack(0);
        assert_eq!(l.page().slots.len(), 3);
        l.add_page("Trabalho");
        assert_eq!(l.current, 1);
        l.turn(1);
        assert_eq!(l.current, 0);
        l.remove_page();
        assert_eq!(l.pages.len(), 1);
        l.remove_page();
        assert_eq!(l.pages.len(), 1);
        assert!(l.chosen);
    }

    #[test]
    fn a_broken_layout_is_repaired() {
        let mut l = Layout { pages: vec![], current: 5, chosen: true, welcomed: false };
        l.sanitize();
        assert_eq!(l.pages.len(), 1);
        let mut l = Layout::default();
        l.page_mut().slots.push(Slot { widgets: vec![], shown: 0, size: Small, compact: false, span: 0 });
        l.page_mut().slots[0].shown = 9;
        l.current = 3;
        l.sanitize();
        assert_eq!(l.current, 0);
        assert!(l.page().slots.iter().all(|s| !s.widgets.is_empty()));
        assert_eq!(l.page().slots[0].shown, 0);
    }

    #[test]
    fn layout_round_trips() {
        let l = Layout::profile(Profile::Media, "Casa");
        let text = toml::to_string(&l).unwrap();
        let back: Layout = toml::from_str(&text).unwrap();
        assert_eq!(back, l);
    }
}
