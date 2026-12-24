//! The island around the top bar's clock: a pill behind the clock with a
//! wing on each side and a ring that shows how much has played, or a level.
//!
//! It is drawn in the top bar's window, under the clock, so the clock keeps
//! its place and its own clicks. The island owns it and decides what it
//! shows; the bar hosts the visual and reports the mouse over the wings.

use crate::satellite::Satellite;
use crate::topbar::CAP_HEIGHT;
use lunar_core::battery::{self, Battery, Picture};
use lunar_core::clock_pill::{ring_start, wing};
use lunar_core::config::ThemeLook;
use std::rc::Rc;
use ui_kit::glass::Glass;
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Color, Composition, Vector2, Vector3};
use windows::core::{h, Result, HSTRING};
use windows::Foundation::TimeSpan;
use windows::UI::Composition::{
    CompositionBrush, CompositionRoundedRectangleGeometry, CompositionSpriteShape, CompositionStrokeCap,
    ContainerVisual, ShapeVisual, SpriteVisual,
};

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
/// Room between a wing's content and the clock (logical pixels).
const GAP: f32 = 10.0;
/// Longest title or artist beside the clock.
const NAME_MAX: f32 = 160.0;
/// Space from the pill's end to an icon or a text.
const END: f32 = 12.0;
/// The unplayed part of the ring, and its share of the ring's light.
const TRACK_WIDTH: f32 = 1.4;
const TRACK_LIGHT: f32 = 0.3;
/// Strokes of the lit part, softest first: width and share of light.
const GLOW: [(f32, f32); 2] = [(6.0, 0.14), (4.0, 0.28)];
const RING_WIDTH: f32 = 2.2;

/// Where the clock is, in pixels of the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Left end and width of the clock with the items beside it.
    pub x: f32,
    pub width: f32,
    /// Space free on each side, up to the nearest item.
    pub room: f32,
}

/// What the mouse did over the wings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WingEvent {
    Hover,
    /// At this x of the bar, with the right button or the left one.
    Click(f32, bool),
    Wheel(i16),
}

/// An icon and a text, such as a running stopwatch.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub glyph: char,
    pub text: String,
    pub alpha: u8,
}

/// What the wings show.
pub enum Content<'a> {
    /// Nothing: only the clock, without a pill.
    Empty,
    Media {
        title: &'a str,
        artist: &'a str,
        art: Option<CompositionBrush>,
        playing: bool,
        /// The wings are open, with the names.
        named: bool,
        played: f32,
    },
    /// Volume or brightness, 0 to 100.
    Level {
        glyph: char,
        percent: u32,
    },
    Battery(Battery),
    /// The stopwatch, a reminder, the shelf.
    Parts(&'a [Part]),
}

/// One side of the clock: what it holds is cut at its edges while the pill
/// opens and closes.
struct Wing {
    root: ContainerVisual,
    media: ContainerVisual,
    parts: ContainerVisual,
}

impl Wing {
    /// `at_end` anchors the content to the wing's right end instead.
    fn new(comp: &Composition, parent: &ContainerVisual, at_end: bool) -> Result<Self> {
        let c = &comp.compositor;
        let root = c.CreateContainerVisual()?;
        root.SetImplicitAnimations(&anim::implicit(c, crate::island::MORPH_MS, &["Offset"], &["Size"])?)?;
        root.SetClip(&c.CreateInsetClip()?)?;
        parent.Children()?.InsertAtTop(&root)?;
        let layer = || -> Result<ContainerVisual> {
            let v = c.CreateContainerVisual()?;
            if at_end {
                v.SetRelativeOffsetAdjustment(Vector3 { x: 1.0, y: 0.0, z: 0.0 })?;
            }
            v.SetOpacity(0.0)?;
            v.SetImplicitAnimations(&anim::implicit_scalar(c, 180, &["Opacity"])?)?;
            root.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        Ok(Self { media: layer()?, parts: layer()?, root })
    }
}

pub struct ClockPill {
    comp: Rc<Composition>,
    root: ContainerVisual,
    glass: Glass,
    track: CompositionRoundedRectangleGeometry,
    ring: CompositionRoundedRectangleGeometry,
    ring_visual: ShapeVisual,
    track_shape: CompositionSpriteShape,
    ring_shapes: Vec<CompositionSpriteShape>,
    left: Wing,
    right: Wing,
    art: Rounded,
    /// A note in the artwork's place when the song has none.
    art_note: SpriteVisual,
    title: SpriteVisual,
    artist: SpriteVisual,
    bars: Vec<SpriteVisual>,
    dancing: bool,
    moon: SpriteVisual,
    satellite: Satellite,
    /// Icon and text; the first is on the left, the others on the right.
    parts: Vec<(SpriteVisual, SpriteVisual)>,
    /// The pill from x to x, in pixels of the bar, while it shows.
    span: Option<(f32, f32)>,
    /// Which part is where, in pixels of the bar.
    hits: Vec<(f32, f32, usize)>,
}

impl ClockPill {
    /// `glass` is the island's plate, with its color.
    pub fn new(comp: &Rc<Composition>, glass: Glass) -> Result<Self> {
        let c = &comp.compositor;
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        root.SetOpacity(0.0)?;
        root.SetImplicitAnimations(&anim::implicit_scalar(c, 180, &["Opacity"])?)?;
        root.Children()?.InsertAtTop(&glass.visual)?;

        // The ring follows the plate while it opens and closes.
        let ring_visual = c.CreateShapeVisual()?;
        for property in ["Offset", "Size"] {
            let follow = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("host.{property}")))?;
            follow.SetReferenceParameter(h!("host"), &glass.visual)?;
            ring_visual.StartAnimation(&HSTRING::from(property), &follow)?;
        }
        root.Children()?.InsertAtTop(&ring_visual)?;
        let (track, ring) = (c.CreateRoundedRectangleGeometry()?, c.CreateRoundedRectangleGeometry()?);
        let shape = |geometry: &CompositionRoundedRectangleGeometry| -> Result<CompositionSpriteShape> {
            let shape = c.CreateSpriteShapeWithGeometry(geometry)?;
            ring_visual.Shapes()?.Append(&shape)?;
            Ok(shape)
        };
        let track_shape = shape(&track)?;
        let mut ring_shapes = Vec::new();
        for _ in 0..=GLOW.len() {
            let lit = shape(&ring)?;
            lit.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            lit.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            ring_shapes.push(lit);
        }

        let left = Wing::new(comp, &root, false)?;
        let right = Wing::new(comp, &root, true)?;
        let sprite = |parent: &ContainerVisual| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            parent.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let fading = |parent: &ContainerVisual| -> Result<SpriteVisual> {
            let v = sprite(parent)?;
            v.SetOpacity(0.0)?;
            v.SetImplicitAnimations(&anim::implicit_scalar(c, 220, &["Opacity"])?)?;
            Ok(v)
        };
        let art = Rounded::new(c, &left.media)?;
        let art_note = c.CreateSpriteVisual()?;
        art.visual.Children()?.InsertAtTop(&art_note)?;
        art.visual.SetImplicitAnimations(&anim::implicit_scalar(c, 220, &["Opacity"])?)?;
        let mut bars = Vec::new();
        for _ in 0..3 {
            let bar = sprite(&right.media)?;
            bar.SetBrush(&ui_kit::ink::brush(c, 235)?)?;
            bars.push(bar);
        }
        let moon = sprite(&left.parts)?;
        let satellite = Satellite::new(comp, &moon)?;
        let mut parts = Vec::new();
        for i in 0..3 {
            let side = if i == 0 { &left.parts } else { &right.parts };
            parts.push((sprite(side)?, sprite(side)?));
        }
        Ok(Self {
            title: fading(&left.media)?,
            artist: fading(&right.media)?,
            comp: comp.clone(),
            root,
            glass,
            track,
            ring,
            ring_visual,
            track_shape,
            ring_shapes,
            left,
            right,
            art_note,
            art,
            bars,
            dancing: false,
            moon,
            satellite,
            parts,
            span: None,
            hits: Vec::new(),
        })
    }

    /// The visual the bar shows under its clock.
    pub fn visual(&self) -> &ContainerVisual {
        &self.root
    }

    /// The pill from x to x in the bar, while it shows something.
    pub fn span(&self) -> Option<(f32, f32)> {
        self.span
    }

    /// The part at `x` of the bar (an index into [`Content::Parts`]).
    pub fn part_at(&self, x: f32) -> Option<usize> {
        self.hits.iter().find(|(a, b, _)| x >= *a && x <= *b).map(|hit| hit.2)
    }

    /// Draws `text` and returns its width, and the height to center it by.
    fn text(&self, sprite: &SpriteVisual, text: &str, font: &str, size: f32, alpha: u8, max: f32) -> Result<Vector2> {
        let weight = if font == TEXT_FONT { Weight::SemiBold } else { Weight::Regular };
        let style = TextStyle { font, size, weight, color: crate::theme::ink(alpha), max_width: max.max(1.0) };
        let img = self.comp.graphics.text(text, &style)?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        // Twice the height of the middle line: the capitals and digits, as
        // in the bar, so letters below the line do not lift the text.
        let middle =
            if font == TEXT_FONT { img.baseline - CAP_HEIGHT * size / 2.0 } else { (img.ink.0 + img.ink.1) / 2.0 };
        Ok(Vector2 { x: img.width, y: 2.0 * middle })
    }

    /// Shows `content` around the clock at `spot`. The pill is `h` pixels
    /// tall and starts `y` pixels down the bar.
    pub fn show(&mut self, spot: Spot, y: f32, h: f32, scale: f32, content: &Content) -> Result<()> {
        let s = scale;
        let middle = |height: f32| ((h - height) / 2.0).round();
        let at = |x: f32, height: f32| Vector3 { x: x.round(), y: middle(height), z: 0.0 };
        // As wide as the picture with its margins.
        let least = (h - 6.0 * s) + 5.0 * s + GAP * s;
        // Parts on each side, from x to x inside the wing, for the mouse.
        let mut marks: Vec<(bool, f32, f32, usize)> = Vec::new();
        let (mut left, mut right) = (0.0_f32, 0.0_f32);
        let mut moon_up = false;
        match content {
            Content::Empty => {}
            Content::Media { title, artist, art, playing, named, .. } => {
                let side = h - 6.0 * s;
                match art {
                    Some(brush) => self.art.visual.SetBrush(brush)?,
                    None => self
                        .art
                        .visual
                        .SetBrush(&self.comp.compositor.CreateColorBrushWithColor(crate::theme::ink(50))?)?,
                }
                self.art.set_rect(5.0 * s, middle(side), side, side, 5.0 * s)?;
                self.art_note.SetIsVisible(art.is_none())?;
                if art.is_none() {
                    let g = self.text(&self.art_note, crate::island::GLYPH_NOTE, ICON_FONT, 10.0 * s, 200, side)?;
                    self.art_note.SetOffset(Vector3 {
                        x: ((side - g.x) / 2.0).round(),
                        y: ((side - g.y) / 2.0).round(),
                        z: 0.0,
                    })?;
                }
                self.art.visual.SetOpacity(if *playing { 1.0 } else { 0.55 })?;
                left = 5.0 * s + side + GAP * s;
                let (bw, bh, gap) = (2.5 * s, 11.0 * s, 2.5 * s);
                let bars_w = 3.0 * bw + 2.0 * gap;
                for (i, bar) in self.bars.iter().enumerate() {
                    bar.SetSize(Vector2 { x: bw, y: bh })?;
                    bar.SetCenterPoint(Vector3 { x: bw / 2.0, y: bh, z: 0.0 })?;
                    bar.SetOffset(at(i as f32 * (bw + gap) - bars_w - END * s, bh))?;
                }
                right = bars_w + END * s + GAP * s;
                let shown = if *named { 1.0 } else { 0.0 };
                if *named {
                    let space = 8.0 * s;
                    let max = |used: f32| (NAME_MAX * s).min(spot.room - used - space);
                    let t = self.text(&self.title, title, TEXT_FONT, crate::text::BODY * s, 240, max(left))?;
                    self.title.SetOffset(at(5.0 * s + side + space, t.y))?;
                    left += t.x + space;
                    let a = self.text(&self.artist, artist, TEXT_FONT, crate::text::BODY * s, 185, max(right))?;
                    self.artist.SetOffset(at(-(END * s + bars_w + space + a.x), a.y))?;
                    right += a.x + space;
                }
                self.title.SetOpacity(shown)?;
                self.artist.SetOpacity(if artist.is_empty() { 0.0 } else { shown })?;
            }
            Content::Level { glyph, percent } => {
                let icon = self.text(&self.parts[0].0, &glyph.to_string(), ICON_FONT, 13.0 * s, 240, 40.0 * s)?;
                self.parts[0].0.SetOffset(at(END * s, icon.y))?;
                let text =
                    self.text(&self.parts[1].1, &percent.to_string(), TEXT_FONT, crate::text::BODY * s, 240, 40.0 * s)?;
                self.parts[1].1.SetOffset(at(-(END * s + text.x), text.y))?;
                // The same width from 0 to 100.
                left = (END + 24.0 + GAP) * s;
            }
            Content::Battery(b) => {
                moon_up = true;
                let side = (h - 2.0 * s).round();
                let colors = crate::theme::battery_palette(b.is_low());
                let picture = if b.plugged { Picture::Orbit } else { Picture::Moon };
                let pixels = battery::pixels(side as u32, b.phase(), picture, &colors);
                self.moon.SetBrush(&self.comp.graphics.image_brush(
                    side as u32,
                    side as u32,
                    &pixels,
                    side as u32,
                )?)?;
                self.moon.SetSize(Vector2 { x: side, y: side })?;
                self.moon.SetOffset(at(8.0 * s, side))?;
                self.satellite.draw(&self.comp, side as u32, &colors, b.plugged)?;
                let label = format!("{}%", b.percent);
                let text = self.text(&self.parts[1].1, &label, TEXT_FONT, crate::text::BODY * s, 240, 60.0 * s)?;
                self.parts[1].1.SetOffset(at(-(END * s + text.x), text.y))?;
                left = 8.0 * s + side + GAP * s;
                right = END * s + text.x + GAP * s;
            }
            Content::Parts(list) => {
                // One part has its icon on the left and its text on the
                // right; with more, the first stays on the left whole.
                let max = (spot.room - (END + GAP + 20.0) * s).min(220.0 * s);
                let alone = list.len() == 1;
                let space = 6.0 * s;
                let mut x = END * s;
                for (i, part) in list.iter().enumerate().take(1) {
                    let (icon, label) = &self.parts[0];
                    let g = self.text(icon, &part.glyph.to_string(), ICON_FONT, 11.5 * s, part.alpha, 40.0 * s)?;
                    icon.SetOffset(at(x, g.y))?;
                    x += g.x;
                    if !alone {
                        let t = self.text(label, &part.text, TEXT_FONT, crate::text::BODY * s, part.alpha, max)?;
                        label.SetOffset(at(x + space, t.y))?;
                        x += space + t.x;
                    }
                    marks.push((false, 0.0, x + GAP * s, i));
                }
                left = x + GAP * s;
                // From the right end inwards.
                let mut x = END * s;
                if let (true, Some(part)) = (alone, list.first()) {
                    let label = &self.parts[1].1;
                    let t = self.text(label, &part.text, TEXT_FONT, crate::text::BODY * s, part.alpha, max)?;
                    label.SetOffset(at(-(x + t.x), t.y))?;
                    x += t.x;
                    // Seconds change the width a little: room in steps.
                    x = (x / (8.0 * s)).ceil() * 8.0 * s;
                    marks.push((true, x + GAP * s, 0.0, 0));
                }
                for (i, part) in list.iter().enumerate().skip(1).rev() {
                    let Some((icon, label)) = self.parts.get(i) else { continue };
                    let from = x;
                    let t = self.text(label, &part.text, TEXT_FONT, crate::text::BODY * s, part.alpha, max)?;
                    label.SetOffset(at(-(x + t.x), t.y))?;
                    x += t.x + space;
                    let g = self.text(icon, &part.glyph.to_string(), ICON_FONT, 11.5 * s, part.alpha, 40.0 * s)?;
                    icon.SetOffset(at(-(x + g.x), g.y))?;
                    x += g.x;
                    marks.push((true, x + 7.0 * s, from - 7.0 * s, i));
                    x += 14.0 * s;
                }
                if !alone {
                    x -= 14.0 * s;
                }
                right = x + GAP * s;
            }
        }

        let empty = matches!(content, Content::Empty);
        let wide = if empty { 0.0 } else { wing(left, right, least, spot.room) };
        let (x, w) = (spot.x - wide, spot.width + 2.0 * wide);
        self.glass.set_corner_radius(h / 2.0)?;
        self.glass.set_bounds(x, y, w, h)?;
        let size = Vector2 { x: wide, y: h };
        self.left.root.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.left.root.SetSize(size)?;
        self.right.root.SetOffset(Vector3 { x: spot.x + spot.width, y, z: 0.0 })?;
        self.right.root.SetSize(size)?;
        self.root.SetOpacity(if empty { 0.0 } else { 1.0 })?;
        self.span = (!empty).then_some((x, x + w));
        self.hits = marks
            .into_iter()
            .map(|(at_end, a, b, i)| if at_end { (x + w - a, x + w - b, i) } else { (x + a, x + b, i) })
            .collect();

        let media = matches!(content, Content::Media { .. });
        let on = |shown: bool| if shown { 1.0 } else { 0.0 };
        if !empty {
            // An empty pill fades out as it is.
            for wing in [&self.left, &self.right] {
                wing.media.SetOpacity(on(media))?;
                wing.parts.SetOpacity(on(!media))?;
            }
            self.moon.SetIsVisible(moon_up)?;
            let used = |i: usize, icon: bool| match content {
                Content::Level { .. } => (i == 0) == icon && i < 2,
                Content::Battery(_) => i == 1 && !icon,
                Content::Parts([_]) => (i == 0) == icon && i < 2,
                Content::Parts(list) => i < list.len(),
                _ => false,
            };
            for (i, (icon, label)) in self.parts.iter().enumerate() {
                icon.SetIsVisible(used(i, true))?;
                label.SetIsVisible(used(i, false))?;
            }
        }
        self.satellite.turn(matches!(content, Content::Battery(b) if b.charging))?;
        self.dance(matches!(content, Content::Media { playing: true, .. }))?;
        self.draw_ring(w, h, s, content)
    }

    /// Lights the ring for `content`: how much has played, a level, or a
    /// charge. A stopwatch or a reminder has none.
    fn draw_ring(&self, w: f32, h: f32, s: f32, content: &Content) -> Result<()> {
        let c = &self.comp.compositor;
        let (share, color, glow, light) = match content {
            Content::Media { playing, played, .. } => {
                let (color, glow) = ring_light();
                (*played, color, glow, if *playing { 1.0 } else { 0.45 })
            }
            Content::Level { percent, .. } => (*percent as f32 / 100.0, level_light(), None, 1.0),
            Content::Battery(b) => (b.percent as f32 / 100.0, charge_light(b.is_low()), None, 1.0),
            Content::Parts(_) => return self.ring_visual.SetIsVisible(false),
            // Fades out with the pill.
            Content::Empty => return Ok(()),
        };
        self.ring_visual.SetIsVisible(true)?;
        let faded = |color: Color, share: f32| Color { A: (color.A as f32 * share) as u8, ..color };
        // The strokes sit just inside the pill's edge.
        let inset = RING_WIDTH * s / 2.0;
        let radius = h / 2.0 - inset;
        for geometry in [&self.track, &self.ring] {
            geometry.SetOffset(Vector2 { x: inset, y: inset })?;
            geometry.SetCornerRadius(Vector2 { x: radius, y: radius })?;
            let follow = c.CreateExpressionAnimationWithExpression(h!("host.Size - Vector2(inset, inset)"))?;
            follow.SetReferenceParameter(h!("host"), &self.glass.visual)?;
            follow.SetScalarParameter(h!("inset"), 2.0 * inset)?;
            geometry.StartAnimation(h!("Size"), &follow)?;
        }
        self.track_shape.SetStrokeThickness(TRACK_WIDTH * s)?;
        self.track_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(faded(color, TRACK_LIGHT))?)?;
        for (i, shape) in self.ring_shapes.iter().enumerate() {
            let (width, brush) = match (GLOW.get(i), glow) {
                (Some((width, share)), Some(glow)) => (*width, faded(glow, share * light)),
                (Some((width, _)), None) => (*width, argb(0, 0, 0, 0)),
                (None, _) => (RING_WIDTH, faded(color, light)),
            };
            shape.SetStrokeThickness(width * s)?;
            shape.SetStrokeBrush(&c.CreateColorBrushWithColor(brush)?)?;
        }
        self.ring.SetTrimOffset(ring_start(w - 2.0 * inset, h - 2.0 * inset))?;
        self.set_played(share, !matches!(content, Content::Media { .. }))
    }

    /// Moves the end of the ring's lit part; `glide` animates it.
    pub fn set_played(&self, share: f32, glide: bool) -> Result<()> {
        if glide && crate::theme::animations() {
            let c = &self.comp.compositor;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, share, &anim::ease(c)?)?;
            a.SetDuration(TimeSpan { duration: 1_600_000 })?;
            return self.ring.StartAnimation(h!("TrimEnd"), &a);
        }
        self.ring.StopAnimation(h!("TrimEnd"))?;
        self.ring.SetTrimEnd(share)
    }

    /// The waves move while music plays.
    fn dance(&mut self, on: bool) -> Result<()> {
        if on != self.dancing {
            self.dancing = on;
            crate::island::dance(&self.comp.compositor, &self.bars, on)?;
        }
        Ok(())
    }
}

/// The ring's color in the current look, and the glow around it.
fn ring_light() -> (Color, Option<Color>) {
    use lunar_core::theme::{CORONA, MOONLIGHT};
    let solid = |(r, g, b): (u8, u8, u8)| argb(255, r, g, b);
    match crate::theme::style() {
        ThemeLook::Eclipse => (solid(CORONA), Some(crate::theme::accent(255))),
        ThemeLook::Luar => (solid(MOONLIGHT), Some(solid(MOONLIGHT))),
        ThemeLook::Classic => (crate::theme::accent(255), None),
    }
}

/// The ring's color while it shows the volume or the brightness, apart from
/// the one of the music.
fn level_light() -> Color {
    let dark_ink = crate::theme::ink(255).R < 128;
    match crate::theme::style() {
        ThemeLook::Eclipse => argb(255, 0xFF, 0x5C, 0x69),
        ThemeLook::Luar => argb(255, 0x9F, 0xB9, 0xD8),
        ThemeLook::Classic if dark_ink => argb(255, 0x0E, 0x8A, 0x5F),
        ThemeLook::Classic => argb(255, 0x7E, 0xE0, 0xB5),
    }
}

/// The charge uses the level's color, and the battery's red when low.
fn charge_light(low: bool) -> Color {
    if low {
        let (r, g, b, a) = crate::theme::battery_palette(true).lit;
        return argb(a, r, g, b);
    }
    level_light()
}
