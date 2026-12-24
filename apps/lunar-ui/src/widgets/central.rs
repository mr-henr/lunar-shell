//! The central panel: tabs with an icon and a name, a grid of up to three
//! columns, the question of the first run and the gallery that explains
//! each widget. The cards themselves are drawn by the parent module, which
//! the narrow panel and the desktop share.

use super::*;
use crate::text::{BODY, CAPTION, CARD_RADIUS, DISPLAY, FAINT, HEADING, SMALL_RADIUS, SOFT, STRONG, TITLE};
use lunar_core::widget_catalog::Interest;
use lunar_core::widget_layout::{grid, row_heights, widen_cell, Item, Page, PageKind};

/// Widest the central panel gets, in logical pixels.
pub(super) const WIDTH: f32 = 940.0;
pub(super) const RADIUS: f32 = 26.0;
const PAD: f32 = 18.0;
const GAP: f32 = 12.0;
const TAB_H: f32 = 36.0;
/// Below this inner width the grid has two columns.
const THREE_COLUMNS: f32 = 760.0;
/// From this width on, cards have room for a second column of details.
pub(super) const ROOMY: f32 = 240.0;

/// A pill button: its glyph, its label and what fills it.
struct Pill<'a> {
    glyph: Option<char>,
    label: &'a str,
    fill: Fill,
    /// The fill is the accent, so the text may need to be dark.
    active: bool,
}

impl Widgets {
    /// The wide panel with tabs is in use.
    pub(super) fn central(&self) -> bool {
        self.cfg.central && !self.cfg.on_desktop
    }

    /// Whether the panel is open, for the ring around the clock. Widgets
    /// kept on the desktop are not a panel.
    pub fn is_open(&self) -> bool {
        self.visible && !self.on_desktop()
    }

    /// Answers the first question with everything marked (smoke run).
    pub fn answer_first_run(&mut self) {
        if self.welcome {
            self.build_panel();
            self.render();
        }
    }

    /// The layout until the user arranges one: the ready-made tabs, or on
    /// the narrow panel the widgets switched on in the settings.
    pub(super) fn starting_layout(&self) -> Layout {
        let ready = if self.central() { Layout::tabbed(&[]) } else { layout_from(&self.cfg) };
        Layout { welcomed: self.data.layout.welcomed, ..ready }
    }

    /// Columns of the grid at the panel's current width.
    pub(super) fn columns(&self) -> usize {
        if self.width / self.scale - 2.0 * PAD >= THREE_COLUMNS {
            3
        } else {
            2
        }
    }

    /// Draws the whole panel and returns the height of its content.
    pub(super) fn render_central(&mut self) -> Result<f32> {
        let s = self.scale;
        let pad = PAD * s;
        let inner = self.width - 2.0 * pad;
        let mut y = pad - self.scroll;
        if self.gallery {
            y = self.render_gallery(pad, y, inner)?;
        } else if self.welcome && !self.editing {
            y = self.render_welcome(pad, y, inner)?;
        } else {
            y += self.tab_bar(pad, y, inner)? + GAP * s;
            y = self.render_grid(pad, y, inner)?;
            if self.editing {
                let style = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
                let (_, h) = self.text(tr(self.lang, Text::WidgetKeys), style, inner, pad, y)?;
                y += h + GAP * s;
            }
        }
        Ok(y + self.scroll - GAP * s + pad)
    }

    fn pill_width(&mut self, pill: &Pill, h: f32) -> Result<f32> {
        let s = self.scale;
        if pill.label.is_empty() {
            return Ok(h);
        }
        let (tw, _) = self.measure(pill.label, Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG), 260.0 * s)?;
        Ok(tw + 28.0 * s + if pill.glyph.is_some() { 21.0 * s } else { 0.0 })
    }

    /// Draws a pill button `h` tall and returns its width.
    fn pill(&mut self, pill: Pill, x: f32, y: f32, h: f32, hit: Hit) -> Result<f32> {
        let s = self.scale;
        let w = self.pill_width(&pill, h)?;
        self.rect(x, y, w, h, h / 2.0, pill.fill)?;
        let _over = crate::theme::over_accent(pill.active);
        let mut tx = x + 14.0 * s;
        if let Some(glyph) = pill.glyph {
            let g = glyph.to_string();
            let style = Style(ICON_FONT, 13.0, Weight::Regular, 235);
            let (gw, gh) = self.measure(&g, style, h)?;
            let gx = if pill.label.is_empty() { x + (w - gw) / 2.0 } else { tx };
            self.text(&g, style, h, gx, y + (h - gh) / 2.0)?;
            tx += 21.0 * s;
        }
        if !pill.label.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            let (_, th) = self.measure(pill.label, style, 260.0 * s)?;
            self.text(pill.label, style, 260.0 * s, tx, y + (h - th) / 2.0 - 0.5 * s)?;
        }
        self.hits.push((x, y, x + w, y + h, hit));
        Ok(w)
    }

    /// The tabs at the left; adding and editing at the right.
    fn tab_bar(&mut self, x: f32, y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let h = TAB_H * s;
        let gap = 6.0 * s;
        let soft: Fill = crate::theme::ink(26).into();
        let mut right = x + inner;
        let done = tr(lang, Text::Done);
        let edit = if self.editing {
            Pill { glyph: Some('\u{E73E}'), label: done, fill: crate::theme::active(235), active: true }
        } else {
            Pill { glyph: Some('\u{E70F}'), label: "", fill: soft, active: false }
        };
        right -= self.pill_width(&edit, h)?;
        self.pill(edit, right, y, h, Hit::Edit)?;
        if self.editing {
            // Color and position of the panel.
            right -= gap + h;
            let look = Pill { glyph: Some('\u{E790}'), label: "", fill: soft, active: false };
            self.pill(look, right, y, h, Hit::Appearance)?;
        }
        let add = Pill { glyph: Some('\u{E710}'), label: tr(lang, Text::AddShort), fill: soft, active: false };
        right -= gap + self.pill_width(&add, h)?;
        self.pill(add, right, y, h, Hit::AddWidget)?;

        let current = self.data.layout.current;
        let tabs: Vec<(char, String)> = self
            .data
            .layout
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let renaming = i == current && self.field == Field::PageName;
                (p.glyph(), if renaming { format!("{}{CARET}", self.input) } else { p.title(lang).to_string() })
            })
            .collect();
        let plus = if self.editing { h + gap } else { 0.0 };
        let room = right - gap * 2.0 - x - plus;
        let label = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let mut widths = Vec::with_capacity(tabs.len());
        for (_, name) in &tabs {
            widths.push(self.measure(name, label, 160.0 * s)?.0 + 49.0 * s);
        }
        // With many tabs, only the open one keeps its name.
        let names = widths.iter().sum::<f32>() + gap * tabs.len() as f32 <= room;
        let mut tx = x;
        for (i, (glyph, name)) in tabs.iter().enumerate() {
            let open = i == current;
            let named = names || open;
            let w = if named { widths[i] } else { h };
            if tx + w > x + room {
                break;
            }
            if open {
                self.rect(tx, y, w, h, h / 2.0, crate::theme::active(235))?;
            } else if self.editing {
                self.rect(tx, y, w, h, h / 2.0, crate::theme::ink(14))?;
            }
            let _over = crate::theme::over_accent(open);
            let alpha = if open { STRONG } else { SOFT };
            let g = glyph.to_string();
            let icon = Style(ICON_FONT, 14.0, Weight::Regular, alpha);
            let (gw, gh) = self.measure(&g, icon, h)?;
            let gx = if named { tx + 15.0 * s } else { tx + (w - gw) / 2.0 };
            self.text(&g, icon, h, gx, y + (h - gh) / 2.0)?;
            if named {
                let style = Style(TEXT_FONT, BODY, Weight::SemiBold, alpha);
                let (_, th) = self.measure(name, style, 160.0 * s)?;
                self.text(name, style, 160.0 * s, tx + 36.0 * s, y + (h - th) / 2.0 - 0.5 * s)?;
            }
            self.hits.push((tx, y, tx + w, y + h, Hit::PageTab(i)));
            tx += w + gap;
        }
        if self.editing && tx + h <= right - gap {
            let new = Pill { glyph: Some('\u{E710}'), label: "", fill: crate::theme::ink(14).into(), active: false };
            self.pill(new, tx, y, h, Hit::AddPage)?;
        }
        Ok(h)
    }

    /// The tab's widgets on the grid, with the empty ones together as lines;
    /// returns the y below them.
    fn render_grid(&mut self, x: f32, y: f32, inner: f32) -> Result<f32> {
        let gap = GAP * self.scale;
        let cols = self.columns();
        let col_w = (inner - gap * (cols - 1) as f32) / cols as f32;
        let slots = self.data.layout.page().slots.clone();
        let (full, empty) = self.split_empty();
        let mut items: Vec<Item> =
            full.iter().map(|&i| Item { span: slots[i].drawn_span(cols), tall: slots[i].current().tall() }).collect();
        if !empty.is_empty() {
            items.push(Item { span: 2.min(cols), tall: false });
        }
        if items.is_empty() {
            return self.empty_tab(x, y, inner);
        }
        let mut cells = grid(&items, cols);
        if !self.editing {
            // No holes: what was not given a width takes the room beside it.
            for (k, item) in items.iter().enumerate() {
                let auto = full.get(k).is_none_or(|&i| slots[i].span == 0);
                if auto && !item.tall {
                    widen_cell(&mut cells, k, cols);
                }
            }
        }
        let width = |span: usize| col_w * span as f32 + gap * (span - 1) as f32;
        let draw = |me: &mut Self, k: usize, cx: f32, cy: f32| -> Result<f32> {
            let w = width(cells[k].span);
            match full.get(k) {
                Some(&i) => {
                    let size = if cells[k].span > 1 { WidgetSize::Large } else { WidgetSize::Medium };
                    me.slot(i, cx, cy, w, slots[i].current().fit(size))
                }
                None => me.empty_lines(&empty, cx, cy, w),
            }
        };
        // Once without drawing, for the heights; then with every card as
        // tall as its row.
        self.pool.quiet = true;
        let marks = (self.hits.len(), self.slot_rects.len(), self.pool.used_sprites);
        let mut heights = Vec::with_capacity(cells.len());
        for k in 0..cells.len() {
            match draw(self, k, 0.0, 0.0) {
                Ok(h) => heights.push(h),
                Err(e) => {
                    self.pool.quiet = false;
                    return Err(e);
                }
            }
        }
        self.pool.quiet = false;
        self.hits.truncate(marks.0);
        self.slot_rects.truncate(marks.1);
        self.pool.used_sprites = marks.2;
        let rows = row_heights(&cells, &heights, gap);
        let top = |row: usize| y + rows[..row].iter().sum::<f32>() + gap * row as f32;
        for (k, cell) in cells.iter().enumerate() {
            let (from, to) = (cell.row, cell.row + cell.rows);
            self.min_h = rows[from..to].iter().sum::<f32>() + gap * (cell.rows - 1) as f32;
            let drawn = draw(self, k, x + (col_w + gap) * cell.col as f32, top(from));
            self.min_h = 0.0;
            drawn?;
        }
        Ok(top(rows.len()))
    }

    /// The page's slots to draw: those with something to show and, unless
    /// editing, apart from them those still empty.
    pub(super) fn split_empty(&self) -> (Vec<usize>, Vec<usize>) {
        let slots = &self.data.layout.page().slots;
        (0..slots.len())
            .filter(|&i| self.editing || self.media_here || slots[i].current() != WidgetKind::Media)
            .partition(|&i| self.editing || slots[i].widgets.len() > 1 || !self.is_empty(slots[i].current()))
    }

    /// Whether a widget has nothing to show yet and is not being filled in.
    fn is_empty(&self, kind: WidgetKind) -> bool {
        match kind {
            WidgetKind::Weather => self.data.place.is_none() && self.field != Field::City,
            WidgetKind::Clocks => self.data.clocks.is_empty() && self.field != Field::Clock,
            WidgetKind::Photos => self.data.photo_folder.is_empty(),
            WidgetKind::Reminders => self.data.reminders.is_empty() && self.field != Field::Reminder,
            WidgetKind::Agenda => self.data.calendar_url.is_empty() && self.field != Field::CalendarUrl,
            WidgetKind::Shortcuts => self.data.shortcuts.is_empty() && self.field != Field::Site,
            WidgetKind::Devices => self.devices.is_empty(),
            WidgetKind::Clipboard => self.clips.is_empty(),
            WidgetKind::Media => self.media.is_none(),
            _ => false,
        }
    }

    /// Empty widgets, one line each; returns their height with the gaps
    /// between them.
    pub(super) fn empty_lines(&mut self, slots: &[usize], x: f32, y: f32, w: f32) -> Result<f32> {
        let gap = 8.0 * self.scale;
        let mut at = y;
        for &i in slots {
            let kind = self.data.layout.page().slots[i].current();
            let h = self.empty_line(kind, x, at, w)?;
            self.slot_rects.push((x, at, x + w, at + h, i));
            at += h + gap;
        }
        Ok(at - gap - y)
    }

    /// An empty widget: its icon, its name, what it is for and the button
    /// that sets it up.
    fn empty_line(&mut self, kind: WidgetKind, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let p = CARD_PAD * s;
        // On the narrow panel the description goes under the name.
        let stacked = w < 520.0 * s;
        let h = if stacked { 52.0 * s } else { 46.0 * s };
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let mut right = x + w - p;
        let setup = kind.setup(lang);
        if let Some(label) = setup {
            self.hits.push((x, y, x + w, y + h, Hit::Setup(kind)));
            let bh = 28.0 * s;
            let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
            let (lw, lh) = self.measure(label, style, w / 2.0)?;
            let bw = lw + 22.0 * s;
            right = x + w - 10.0 * s - bw;
            self.rect(right, y + (h - bh) / 2.0, bw, bh, bh / 2.0, crate::theme::ink(38))?;
            self.text(label, style, w / 2.0, right + 11.0 * s, y + (h - lh) / 2.0 - 0.5 * s)?;
            right -= 10.0 * s;
        }
        let icon = Style(ICON_FONT, 14.0, Weight::Regular, 200);
        let g = kind.glyph().to_string();
        let (_, gh) = self.measure(&g, icon, h)?;
        self.text(&g, icon, h, x + p, y + (h - gh) / 2.0)?;
        let tx = x + p + 26.0 * s;
        let name = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let room = (right - tx).max(1.0);
        let (nw, nh) = self.measure(kind.name(lang), name, room)?;
        let about = if setup.is_some() { kind.about(lang) } else { kind.waiting(lang) };
        let small = Style(TEXT_FONT, if stacked { 11.0 } else { 12.0 }, Weight::Regular, 165);
        let (_, ah) = self.measure(about, small, room)?;
        if stacked {
            let ty = y + (h - nh - ah) / 2.0;
            self.text(kind.name(lang), name, room, tx, ty)?;
            self.text(about, small, room, tx, ty + nh)?;
        } else {
            // Descriptions line up under each other.
            let ax = tx + nw.max(150.0 * s) + 12.0 * s;
            self.text(kind.name(lang), name, room, tx, y + (h - nh) / 2.0)?;
            self.text(about, small, (right - ax).max(1.0), ax, y + (h - ah) / 2.0)?;
        }
        Ok(h)
    }

    /// A tab without widgets: how to add the first one.
    fn empty_tab(&mut self, x: f32, y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let h = 120.0 * s;
        self.rect(x, y, inner, h, 14.0 * s, card_color())?;
        let text = tr(self.lang, Text::EmptyTab);
        let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
        let (tw, _) = self.measure(text, style, inner)?;
        self.text(text, style, inner, x + (inner - tw) / 2.0, y + 28.0 * s)?;
        let add = Pill {
            glyph: Some('\u{E710}'),
            label: tr(self.lang, Text::AddWidget),
            fill: crate::theme::active(235),
            active: true,
        };
        let w = self.pill_width(&add, 34.0 * s)?;
        self.pill(add, x + (inner - w) / 2.0, y + 60.0 * s, 34.0 * s, Hit::AddWidget)?;
        Ok(y + h + GAP * s)
    }

    /// The button of an empty widget: opens its field, or the dialog that
    /// fills it.
    pub(super) fn set_up(&mut self, kind: WidgetKind) {
        match kind {
            WidgetKind::Weather => self.focus(Field::City),
            WidgetKind::Clocks => {
                self.clock_error = None;
                self.focus(Field::Clock);
            }
            WidgetKind::Photos => self.pick_photo_folder(),
            WidgetKind::Reminders => self.focus(Field::Reminder),
            WidgetKind::Agenda => self.focus(Field::CalendarUrl),
            WidgetKind::Shortcuts => self.shortcut_menu(),
            _ => {}
        }
    }

    // ----------------------------------------------------------- first run

    /// "What do you want to see here?", with one card per answer.
    fn render_welcome(&mut self, x: f32, y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let gap = GAP * s;
        let mut y = y + 10.0 * s;
        let title = Style(TEXT_FONT, TITLE, Weight::SemiBold, STRONG);
        let text = tr(lang, Text::WelcomeTitle);
        let (tw, th) = self.measure(text, title, inner)?;
        self.text(text, title, inner, x + (inner - tw) / 2.0, y)?;
        y += th + 4.0 * s;
        let about = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
        let text = tr(lang, Text::WelcomeAbout);
        let (tw, th) = self.measure(text, about, inner)?;
        self.text(text, about, inner, x + (inner - tw) / 2.0, y)?;
        y += th + 18.0 * s;

        let cols = if self.columns() == 3 { 4 } else { 2 };
        let w = (inner - gap * (cols - 1) as f32) / cols as f32;
        let h = 124.0 * s;
        let p = CARD_PAD * s;
        for (k, interest) in Interest::ALL.into_iter().enumerate() {
            let (cx, cy) = (x + (w + gap) * (k % cols) as f32, y + (h + gap) * (k / cols) as f32);
            let on = self.interests[k];
            let fill = if on { crate::theme::row(44) } else { card_color().into() };
            self.rect(cx, cy, w, h, CARD_RADIUS * s, fill)?;
            let icon = Style(ICON_FONT, 20.0, Weight::Regular, if on { 245 } else { 170 });
            self.text(&interest.glyph().to_string(), icon, w, cx + p, cy + p)?;
            let mark = if on { GLYPH_CHECKED } else { GLYPH_BOX };
            let check = Style(ICON_FONT, 16.0, Weight::Regular, if on { 245 } else { 130 });
            self.text(&mark.to_string(), check, w, cx + w - p - 16.0 * s, cy + p)?;
            let max = w - 2.0 * p;
            let name = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
            self.text(interest.name(lang), name, max, cx + p, cy + p + 32.0 * s)?;
            let small = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            self.text_box(interest.about(lang), small, max, Some(36.0 * s), cx + p, cy + p + 54.0 * s)?;
            self.hits.push((cx, cy, cx + w, cy + h, Hit::Interest(k)));
        }
        y += (h + gap) * Interest::ALL.len().div_ceil(cols) as f32 + 6.0 * s;

        let bh = 38.0 * s;
        // Someone who already arranged the panel can leave it alone.
        let keep = if self.data.layout.chosen { Text::KeepLayout } else { Text::Skip };
        let keep = Pill { glyph: None, label: tr(lang, keep), fill: crate::theme::ink(26).into(), active: false };
        let build =
            Pill { glyph: None, label: tr(lang, Text::BuildPanel), fill: crate::theme::active(235), active: true };
        let (kw, bw) = (self.pill_width(&keep, bh)?, self.pill_width(&build, bh)?);
        let bx = x + (inner - kw - bw - 10.0 * s) / 2.0;
        self.pill(build, bx, y, bh, Hit::BuildPanel)?;
        self.pill(keep, bx + bw + 10.0 * s, y, bh, Hit::KeepPanel)?;
        Ok(y + bh + 10.0 * s + gap)
    }

    /// The tabs for what was marked. Pages the user had arranged stay,
    /// after the new ones.
    pub(super) fn build_panel(&mut self) {
        let mut kinds: Vec<PageKind> = Vec::new();
        for (interest, on) in Interest::ALL.into_iter().zip(self.interests) {
            if on {
                kinds.extend(interest.pages());
            }
        }
        let mut layout = Layout::tabbed(&kinds);
        if self.data.layout.chosen {
            let lang = self.lang;
            let own = tr(lang, Text::MyWidgets);
            let taken: Vec<String> = layout.pages.iter().map(|p| p.title(lang).to_string()).collect();
            let old = std::mem::take(&mut self.data.layout.pages);
            layout.pages.extend(
                old.into_iter()
                    .map(|p| Page { name: if taken.contains(&p.name) { own.to_string() } else { p.name }, ..p }),
            );
        }
        self.data.layout = layout;
        self.keep_panel();
    }

    /// Answers the first question with the panel as it is.
    pub(super) fn keep_panel(&mut self) {
        self.data.layout.chosen = true;
        self.data.layout.welcomed = true;
        self.welcome = false;
        self.scroll = 0.0;
        log::info!("widgets: panel set up with {} tabs", self.data.layout.pages.len());
        self.after_layout_change();
    }

    // ------------------------------------------------------------- gallery

    pub(super) fn open_gallery(&mut self) {
        self.gallery = true;
        self.group = None;
        self.scroll = 0.0;
        self.focus(Field::Search);
    }

    pub(super) fn close_gallery(&mut self) {
        self.gallery = false;
        self.scroll = 0.0;
        self.focus(Field::None);
    }

    /// The widgets the gallery lists now: what was typed searches them all,
    /// else those of the picked group.
    pub(super) fn found_widgets(&self) -> Vec<WidgetKind> {
        let query = if self.field == Field::Search { self.input.trim() } else { "" };
        WidgetKind::ALL
            .into_iter()
            .filter(|k| match query {
                "" => self.group.is_none_or(|g| k.group() == g),
                _ => k.matches(query, self.lang),
            })
            .collect()
    }

    /// Every widget with its name and what it is for, to add to the tab.
    pub(super) fn render_gallery(&mut self, x: f32, mut y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let gap = 8.0 * s;
        let title = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
        let done = Pill {
            glyph: Some('\u{E73E}'),
            label: tr(lang, Text::Done),
            fill: crate::theme::active(235),
            active: true,
        };
        let h = 32.0 * s;
        let w = self.pill_width(&done, h)?;
        self.pill(done, x + inner - w, y, h, Hit::CloseGallery)?;
        let (_, th) = self.measure(tr(lang, Text::AddWidget), title, inner)?;
        self.text(tr(lang, Text::AddWidget), title, inner - w, x, y + (h - th) / 2.0)?;
        y += h + 12.0 * s;
        let hint = tr(lang, Text::SearchWidgets);
        y += self.field(Field::Search, hint, x, y, inner, Hit::SearchField)? + 12.0 * s;

        // Groups in a column at the left; on the narrow panel, the search
        // is enough.
        let groups = [None, Some(PageKind::Agenda), Some(PageKind::Focus), Some(PageKind::Pc), Some(PageKind::Media)];
        let wide = self.central();
        let side = if wide { 168.0 * s } else { 0.0 };
        let mut gy = y;
        if wide {
            for (k, group) in groups.into_iter().enumerate() {
                let picked = self.group == group && (self.field != Field::Search || self.input.is_empty());
                let gh = 34.0 * s;
                if picked {
                    self.rect(x, gy, side - 16.0 * s, gh, SMALL_RADIUS * s, crate::theme::row(38))?;
                }
                let alpha = if picked { STRONG } else { SOFT };
                let glyph = group.map_or('\u{E8A9}', PageKind::glyph).to_string();
                let icon = Style(ICON_FONT, 13.0, Weight::Regular, alpha);
                let (_, ih) = self.measure(&glyph, icon, gh)?;
                self.text(&glyph, icon, gh, x + 12.0 * s, gy + (gh - ih) / 2.0)?;
                let name = group.map_or(tr(lang, Text::AllGroups), |g| g.group_name(lang));
                let style = Style(TEXT_FONT, BODY, Weight::SemiBold, alpha);
                let (_, nh) = self.measure(name, style, side)?;
                self.text(name, style, side - 50.0 * s, x + 34.0 * s, gy + (gh - nh) / 2.0)?;
                self.hits.push((x, gy, x + side - 16.0 * s, gy + gh, Hit::Group(k)));
                gy += gh + 4.0 * s;
            }
        }
        let kinds = self.found_widgets();
        let (gx, gw) = (x + side, inner - side);
        if kinds.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            let (_, h) = self.text(tr(lang, Text::NoWidgetFound), style, gw, gx, y + 8.0 * s)?;
            y += h + 16.0 * s;
        }
        let cols = if wide { 2 } else { 1 };
        let w = (gw - gap * (cols - 1) as f32) / cols as f32;
        for pair in kinds.chunks(cols) {
            let mut row = 0.0f32;
            for (k, kind) in pair.iter().enumerate() {
                row = row.max(self.gallery_card(*kind, gx + (w + gap) * k as f32, y, w)?);
            }
            y += row + gap;
        }
        Ok(y.max(gy) + (GAP - 8.0) * s)
    }

    fn gallery_card(&mut self, kind: WidgetKind, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let h = 56.0 * s;
        let here = self.data.layout.page().contains(kind);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let tile = 34.0 * s;
        let (ix, iy) = (x + 11.0 * s, y + (h - tile) / 2.0);
        self.rect(ix, iy, tile, tile, SMALL_RADIUS * s, crate::theme::ink(24))?;
        let icon = Style(ICON_FONT, 16.0, Weight::Regular, 235);
        let g = kind.glyph().to_string();
        let (gw, gh) = self.measure(&g, icon, tile)?;
        self.text(&g, icon, tile, ix + (tile - gw) / 2.0, iy + (tile - gh) / 2.0)?;

        let label = tr(lang, if here { Text::OnThisTab } else { Text::AddShort });
        let glyph = if here { "\u{E73E}" } else { "\u{E710}" };
        let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, if here { FAINT } else { STRONG });
        let (lw, lh) = self.measure(label, style, w / 2.0)?;
        let bw = lw + 38.0 * s;
        let bh = 28.0 * s;
        let (bx, by) = (x + w - 11.0 * s - bw, y + (h - bh) / 2.0);
        if !here {
            self.rect(bx, by, bw, bh, bh / 2.0, crate::theme::ink(38))?;
            // Anywhere on the card adds it.
            self.hits.push((x, y, x + w, y + h, Hit::Pick(kind)));
        }
        let mark = Style(ICON_FONT, 10.0, Weight::Regular, if here { 150 } else { 235 });
        let (_, mh) = self.measure(glyph, mark, bh)?;
        self.text(glyph, mark, bh, bx + 11.0 * s, by + (bh - mh) / 2.0)?;
        self.text(label, style, w / 2.0, bx + 27.0 * s, by + (bh - lh) / 2.0 - 0.5 * s)?;

        let tx = ix + tile + 12.0 * s;
        let room = (bx - 10.0 * s - tx).max(1.0);
        let name = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let (_, nh) = self.measure(kind.name(lang), name, room)?;
        let about = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
        let (_, ah) = self.measure(kind.about(lang), about, room)?;
        let ty = y + (h - nh - ah) / 2.0;
        self.text(kind.name(lang), name, room, tx, ty)?;
        self.text(kind.about(lang), about, room, tx, ty + nh)?;
        Ok(h)
    }

    // --------------------------------------------------------- roomy cards

    /// The weather with its title, what comes next and the hours, on one
    /// card. Returns its height.
    pub(super) fn weather_wide(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let Some((place, wx)) = self.data.place.clone().zip(self.weather.clone()) else {
            let h = self.tall(TOP_H * s);
            self.weather_card(x, y, w, h)?;
            return Ok(h);
        };
        if self.field == Field::City {
            let h = self.tall(TOP_H * s);
            self.weather_card(x, y, w, h)?;
            return Ok(h);
        }
        let hours = wx.hours.clone();
        let hours_h = if hours.is_empty() { 0.0 } else { 66.0 * s };
        let h = self.tall(p + 26.0 * s + 42.0 * s + hours_h + p);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.hits.push((x, y, x + w, y + h, Hit::City));
        self.header(WidgetKind::Weather.name(lang), x + p, y + p, max / 2.0)?;
        let city = place.name.split(',').next().unwrap_or(&place.name).trim().to_string();
        self.hint(&city, x + w - p, y + p, max / 2.0)?;
        let top = y + p + 26.0 * s;
        let (emoji, desc) = describe(wx.code, wx.is_day, lang);
        let (ew, _) = self.text(emoji, Style(EMOJI_FONT, 22.0, Weight::Regular, 255), max, x + p, top + 4.0 * s)?;
        let big = Style(TEXT_FONT, DISPLAY, Weight::SemiBold, STRONG);
        let tx = x + p + ew + 8.0 * s;
        let (tw, _) = self.text(&format!("{:.0}°", wx.temperature), big, max, tx, top - 2.0 * s)?;
        let dx = tx + tw + 12.0 * s;
        let room = (x + w - p - dx).max(1.0);
        self.text(desc, Style(TEXT_FONT, BODY, Weight::Regular, STRONG), room, dx, top + 2.0 * s)?;
        let next = match lunar_core::widgets::rain_ahead(&wx) {
            Some(hour) => tr(lang, Text::RainAt).replace("{}", &hour.to_string()),
            None => format!("↑{:.0}°  ↓{:.0}°", wx.high, wx.low),
        };
        self.text(&next, Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT), room, dx, top + 19.0 * s)?;
        if hours.is_empty() {
            return Ok(h);
        }
        // The hours at the foot of the card.
        let col = max / hours.len() as f32;
        let hy = y + h - p - 56.0 * s;
        for (i, hour) in hours.iter().enumerate() {
            let cx = x + p + col * (i as f32 + 0.5);
            let (icon, _) = describe(hour.code, hour.is_day, lang);
            let runs = [
                (format!("{}h", hour.hour), Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT), 0.0),
                (icon.to_string(), Style(EMOJI_FONT, 15.0, Weight::Regular, 255), 16.0),
                (format!("{:.0}°", hour.temperature), Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG), 40.0),
            ];
            for (text, style, dy) in runs {
                let (tw, _) = self.measure(&text, style, col)?;
                self.text(&text, style, col, cx - tw / 2.0, hy + dy * s)?;
            }
        }
        Ok(h)
    }

    /// The focus timer with a labelled button and, before the first
    /// session, how it works. Returns its height.
    pub(super) fn focus_wide(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let now = self.now();
        let running = self.pomodoro.running();
        let fresh = self.pomodoro.untouched();
        let h = self.tall(p + 26.0 * s + 46.0 * s + 34.0 * s + p);
        let fill = match (running, self.pomodoro.phase) {
            (true, Phase::Focus) => argb(46, 235, 87, 87),
            (true, _) => argb(40, 87, 200, 140),
            _ => card_color(),
        };
        self.rect(x, y, w, h, CARD_RADIUS * s, fill)?;
        let count = format!("{} {}", self.data.pomodoros_on(&sysinfo::today()), tr(lang, Text::Today));
        self.header(tr(lang, phase_text(self.pomodoro.phase)), x + p, y + p, max * 0.65)?;
        self.hint(&count, x + w - p, y + p, max / 3.0)?;
        let top = y + p + 26.0 * s;
        let time = clock(self.pomodoro.remaining(now));
        let (tw, _) =
            self.text(&time, Style(TEXT_FONT, DISPLAY, Weight::SemiBold, STRONG), max, x + p, top - 2.0 * s)?;
        let (glyph, label) = match (running, fresh) {
            (true, _) => (GLYPH_PAUSE, Text::Pause),
            (_, true) => (GLYPH_PLAY, Text::StartFocus),
            _ => (GLYPH_PLAY, Text::Resume),
        };
        let start = Pill { glyph: Some(glyph), label: tr(lang, label), fill: crate::theme::active(235), active: true };
        self.pill(start, x + p + tw + 16.0 * s, top + 3.0 * s, 34.0 * s, Hit::PomodoroToggle)?;
        let foot = top + 48.0 * s;
        if fresh {
            let about = tr(lang, Text::FocusAbout)
                .replace("{focus}", &self.cfg.focus_minutes.to_string())
                .replace("{break}", &self.cfg.short_break_minutes.to_string());
            let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            self.text_box(&about, style, max, Some(34.0 * s), x + p, foot)?;
            return Ok(h);
        }
        let d = 28.0 * s;
        let mut right = x + w - p;
        for (glyph, hit) in [(GLYPH_SKIP, Hit::PomodoroSkip), (GLYPH_RESET, Hit::PomodoroReset)] {
            right -= d;
            let button = Pill { glyph: Some(glyph), label: "", fill: crate::theme::ink(30).into(), active: false };
            self.pill(button, right, foot, d, hit)?;
            right -= 6.0 * s;
        }
        let bar = (right - 6.0 * s - (x + p)).max(10.0 * s);
        let by = foot + (d - 4.0 * s) / 2.0;
        self.rect(x + p, by, bar, 4.0 * s, 2.0 * s, crate::theme::ink(40))?;
        let done = (self.pomodoro.progress(now).clamp(0.0, 1.0) * bar).max(4.0 * s);
        self.rect(x + p, by, done, 4.0 * s, 2.0 * s, crate::theme::ink(235))?;
        Ok(h)
    }

    /// World clocks side by side; returns the height.
    pub(super) fn clocks_wide(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let clocks = self.data.clocks.clone();
        let typing = self.field == Field::Clock;
        let error = self.clock_error.filter(|_| typing);
        let field_h = if typing { FIELD_H * s + 10.0 * s + if error.is_some() { 18.0 * s } else { 0.0 } } else { 0.0 };
        let tile_h = if clocks.is_empty() { 0.0 } else { 62.0 * s };
        let h = self.tall(p + 28.0 * s + field_h + tile_h + p);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Clocks.name(lang), x + p, y + p, max / 2.0)?;
        if clocks.len() < MAX_CLOCKS && !typing && !self.editing {
            let label = format!("+ {}", tr(lang, Text::AddCity));
            let lw = self.hint(&label, x + w - p, y + p, max / 2.0)?;
            self.hits.push((x + w - p - lw - 8.0 * s, y, x + w, y + p + 22.0 * s, Hit::AddClock));
        }
        let mut top = y + p + 28.0 * s;
        if typing {
            let placeholder = tr(lang, Text::AddClock);
            self.field(Field::Clock, placeholder, x + p, top, max.min(420.0 * s), Hit::AddClock)?;
            top += FIELD_H * s + 10.0 * s;
            if let Some(err) = error {
                self.text(tr(lang, err), Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT), max, x + p, top - 6.0 * s)?;
                top += 18.0 * s;
            }
        }
        let gap = 10.0 * s;
        let tw = (max - gap * (MAX_CLOCKS - 1) as f32) / MAX_CLOCKS as f32;
        let (utc, local) = sysinfo::utc_minutes_and_offset();
        for (i, c) in clocks.iter().enumerate() {
            let cx = x + p + (tw + gap) * i as f32;
            self.rect(cx, top, tw, tile_h, SMALL_RADIUS * s, crate::theme::ink(14))?;
            let city = c.place.name.split(',').next().unwrap_or(&c.place.name).trim().to_string();
            let small = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            self.text(&city, small, tw - 24.0 * s, cx + 12.0 * s, top + 8.0 * s)?;
            let (hh, mm) = c.time(utc);
            let big = Style(TEXT_FONT, TITLE, Weight::SemiBold, STRONG);
            self.text(&format!("{hh:02}:{mm:02}"), big, tw, cx + 12.0 * s, top + 25.0 * s)?;
            self.hint(&c.difference(local), cx + tw - 12.0 * s, top + 33.0 * s, tw / 2.0)?;
            self.hits.push((cx, top, cx + tw, top + tile_h, Hit::Clock(i)));
        }
        Ok(h)
    }
}
