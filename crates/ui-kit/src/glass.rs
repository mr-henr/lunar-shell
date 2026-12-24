//! Glass plate: blurred backdrop, color tint, rounded corners and a thin edge
//! light (brighter at the top, like lit glass).

use crate::{argb, Vector2, Vector3};
use std::cell::{Cell, RefCell};
use windows::core::{h, Result};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionColorBrush, CompositionColorGradientStop, CompositionLinearGradientBrush,
    CompositionRoundedRectangleGeometry, CompositionSpriteShape, Compositor, ContainerVisual,
    ImplicitAnimationCollection, SpriteVisual,
};

/// How the theme lights the edge of every plate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    /// White light from above, as strong as the plate asks for.
    Top,
    /// Light of this color from the right, fading toward the left.
    Side(Color),
    /// A faint outline in `core`; the lead plate (the island) wears a full
    /// ring of light instead.
    Ring { glow: Color, core: Color },
}

/// The parts of a plate's edge the theme changes.
#[derive(Clone)]
struct EdgeLight {
    id: u64,
    /// The plate's own strength for [`Edge::Top`].
    own: u8,
    /// A plate with square corners spans a screen edge (the top bar).
    square: bool,
    /// The plate wears the ring in [`Edge::Ring`].
    lead: bool,
    gradient: CompositionLinearGradientBrush,
    stops: [CompositionColorGradientStop; 2],
    line: CompositionSpriteShape,
    glow: CompositionSpriteShape,
    glow_brush: CompositionColorBrush,
}

impl EdgeLight {
    fn apply(&self, edge: Edge) -> Result<()> {
        let point = |x: f32, y: f32| Vector2 { x, y };
        let clear = |c: Color, a: f32| Color { A: (c.A as f32 * a) as u8, ..c };
        let white = argb(255, 255, 255, 255);
        let own = self.own as f32 / 255.0;
        // Start and end of the light, its two colors, the line's width and
        // the soft band inside it.
        let (from, to, near, far, width, band) = match edge {
            Edge::Top => (point(0.5, 0.0), point(0.5, 1.0), clear(white, own), clear(white, own / 4.0), 1.0, None),
            // Across a whole screen edge the light runs along the bottom.
            Edge::Side(c) if self.square => (point(0.5, 1.0), point(0.5, 0.0), clear(c, 0.3), clear(c, 0.0), 1.0, None),
            Edge::Side(c) => {
                (point(1.0, 0.3), point(0.3, 0.7), clear(c, 0.9), clear(c, 0.08), 1.6, Some(clear(c, 0.05)))
            }
            Edge::Ring { glow, core } if self.lead => {
                (point(0.5, 0.0), point(0.5, 1.0), core, core, 1.6, Some(clear(glow, 0.55)))
            }
            Edge::Ring { core, .. } => {
                (point(0.5, 0.0), point(0.5, 1.0), clear(core, 0.2), clear(core, 0.1), 1.0, None)
            }
        };
        self.gradient.SetStartPoint(from)?;
        self.gradient.SetEndPoint(to)?;
        self.stops[0].SetColor(near)?;
        self.stops[1].SetColor(far)?;
        self.line.SetStrokeThickness(width)?;
        self.glow_brush.SetColor(band.unwrap_or(argb(0, 0, 0, 0)))?;
        self.glow.SetStrokeThickness(if band.is_some() { 6.0 } else { 0.0 })
    }
}

thread_local! {
    /// Theme glass strength: multiplies every tint's alpha.
    static STRENGTH: Cell<f32> = const { Cell::new(1.0) };
    /// Theme glass color replacing every plate's own tint color.
    static OVERRIDE: Cell<Option<(u8, u8, u8)>> = const { Cell::new(None) };
    /// Live tint brushes with their designed color, so a strength change
    /// reaches every plate at once. Each plate removes its own entry when
    /// dropped. (Weak references did not upgrade for every plate, so some
    /// panels missed a live theme change until Lunar restarted.)
    static TINTS: RefCell<Vec<(u64, CompositionColorBrush, Color, bool)>> = const { RefCell::new(Vec::new()) };
    static EDGE: Cell<Edge> = const { Cell::new(Edge::Top) };
    static EDGES: RefCell<Vec<EdgeLight>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
    /// Live backdrop sprites, so [`renew_backdrops`] reaches every plate.
    static BACKDROPS: RefCell<Vec<(u64, SpriteVisual)>> = const { RefCell::new(Vec::new()) };
}

/// Gives every live plate a new backdrop brush from DWM. Right after
/// sign-in DWM can hand out a backdrop that stays black until the window
/// is created again; a new brush picks up the real one.
pub fn renew_backdrops(c: &Compositor) -> usize {
    BACKDROPS.with(|list| {
        let mut n = 0;
        for (_, sprite) in list.borrow().iter() {
            if c.CreateHostBackdropBrush().and_then(|b| sprite.SetBrush(&b)).is_ok() {
                n += 1;
            }
        }
        n
    })
}

/// A plate's tint as shown: its own color, chosen by the user for this
/// plate (`own`), exactly; otherwise its designed one as the theme shows it.
fn shown(c: Color, own: bool) -> Color {
    if own {
        c
    } else {
        themed(c)
    }
}

/// A plate's designed tint as the theme shows it: recolored by the theme
/// color, if any, with the alpha scaled by the glass strength.
fn themed(c: Color) -> Color {
    let strength = STRENGTH.with(|s| s.get());
    let (r, g, b) = OVERRIDE.with(|o| o.get()).unwrap_or((c.R, c.G, c.B));
    Color { A: themed_alpha(c.A, strength), R: r, G: g, B: b }
}

/// Lowest tint alpha a weak glass setting may reach: below it, a light
/// wallpaper shows through so plainly that text on the plate is lost.
const MIN_TINT_ALPHA: u8 = 120;

/// A designed alpha scaled by the glass strength, kept readable.
fn themed_alpha(alpha: u8, strength: f32) -> u8 {
    let scaled = (alpha as f32 * strength).round().clamp(0.0, 255.0) as u8;
    scaled.max(alpha.min(MIN_TINT_ALPHA))
}

fn retint() {
    TINTS.with(|t| {
        for (_, brush, base, own) in t.borrow().iter() {
            let _ = brush.SetColor(shown(*base, *own));
        }
    });
}

/// Sets one glass color for every plate (`None` keeps their own) and
/// re-tints every live plate.
pub fn set_glass_color(rgb: Option<(u8, u8, u8)>) {
    OVERRIDE.with(|o| o.set(rgb));
    retint();
}

/// Sets the theme's glass strength (1.0 as designed) and re-tints every
/// live plate.
pub fn set_glass_strength(strength: f32) {
    STRENGTH.with(|s| s.set(strength));
    retint();
}

/// Sets how every plate's edge is lit, live ones included.
pub fn set_edge(edge: Edge) {
    if EDGE.with(|e| e.replace(edge)) == edge {
        return;
    }
    EDGES.with(|list| {
        for light in list.borrow().iter() {
            let _ = light.apply(edge);
        }
    });
}

pub struct GlassStyle {
    pub corner_radius: f32,
    pub tint: Color,
    /// Edge light intensity, 0.0 to 1.0.
    pub edge_light: f32,
}

pub struct Glass {
    pub visual: ContainerVisual,
    /// This plate's entry in the live tint list.
    id: u64,
    geometry: CompositionRoundedRectangleGeometry,
    border: CompositionRoundedRectangleGeometry,
}

impl Glass {
    pub fn new(c: &Compositor, style: &GlassStyle, animations: &ImplicitAnimationCollection) -> Result<Self> {
        let visual = c.CreateContainerVisual()?;
        visual.SetImplicitAnimations(animations)?;
        let full = Vector2 { x: 1.0, y: 1.0 };

        // 1. Blurred backdrop provided by DWM.
        let backdrop = c.CreateSpriteVisual()?;
        backdrop.SetBrush(&c.CreateHostBackdropBrush()?)?;
        backdrop.SetRelativeSizeAdjustment(full)?;
        visual.Children()?.InsertAtTop(&backdrop)?;
        let backdrop_entry = backdrop.clone();

        // 2. Color tint over the blur.
        let tint = c.CreateSpriteVisual()?;
        let brush = c.CreateColorBrushWithColor(themed(style.tint))?;
        let id = NEXT_ID.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        TINTS.with(|t| t.borrow_mut().push((id, brush.clone(), style.tint, false)));
        BACKDROPS.with(|b| b.borrow_mut().push((id, backdrop_entry)));
        tint.SetBrush(&brush)?;
        tint.SetRelativeSizeAdjustment(full)?;
        visual.Children()?.InsertAtTop(&tint)?;

        // 3. Rounded clip that follows the plate size.
        let geometry = c.CreateRoundedRectangleGeometry()?;
        geometry.SetCornerRadius(Vector2 { x: style.corner_radius, y: style.corner_radius })?;
        let follow = c.CreateExpressionAnimationWithExpression(h!("host.Size"))?;
        follow.SetReferenceParameter(h!("host"), &visual)?;
        geometry.StartAnimation(h!("Size"), &follow)?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;

        // 4. Edge light: 1 px outline with a vertical gradient.
        let border = c.CreateRoundedRectangleGeometry()?;
        let r = (style.corner_radius - 0.5).max(0.0);
        border.SetCornerRadius(Vector2 { x: r, y: r })?;
        border.SetOffset(Vector2 { x: 0.5, y: 0.5 })?;
        let follow_border = c.CreateExpressionAnimationWithExpression(h!("host.Size - Vector2(1, 1)"))?;
        follow_border.SetReferenceParameter(h!("host"), &visual)?;
        border.StartAnimation(h!("Size"), &follow_border)?;

        let gradient = c.CreateLinearGradientBrush()?;
        let clear = argb(0, 255, 255, 255);
        let stops = [
            c.CreateColorGradientStopWithOffsetAndColor(0.0, clear)?,
            c.CreateColorGradientStopWithOffsetAndColor(1.0, clear)?,
        ];
        for stop in &stops {
            gradient.ColorStops()?.Append(stop)?;
        }
        let line = c.CreateSpriteShapeWithGeometry(&border)?;
        line.SetStrokeBrush(&gradient)?;
        let glow_brush = c.CreateColorBrushWithColor(argb(0, 0, 0, 0))?;
        let glow = c.CreateSpriteShapeWithGeometry(&border)?;
        glow.SetStrokeBrush(&glow_brush)?;
        let light = EdgeLight {
            id,
            own: (style.edge_light.clamp(0.0, 1.0) * 255.0) as u8,
            square: style.corner_radius <= 0.0,
            lead: false,
            gradient,
            stops,
            line: line.clone(),
            glow: glow.clone(),
            glow_brush,
        };
        light.apply(EDGE.with(|e| e.get()))?;
        EDGES.with(|list| list.borrow_mut().push(light));
        let shapes = c.CreateShapeVisual()?;
        shapes.SetRelativeSizeAdjustment(full)?;
        shapes.Shapes()?.Append(&glow)?;
        shapes.Shapes()?.Append(&line)?;
        visual.Children()?.InsertAtTop(&shapes)?;

        Ok(Self { visual, id, geometry, border })
    }

    /// Makes this the plate that wears the ring of light when the theme
    /// draws one.
    pub fn lead(self) -> Self {
        EDGES.with(|list| {
            for light in list.borrow_mut().iter_mut().filter(|l| l.id == self.id) {
                light.lead = true;
                let _ = light.apply(EDGE.with(|e| e.get()));
            }
        });
        self
    }

    /// Moves and resizes the plate (animated, if animations are on).
    pub fn set_bounds(&self, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        self.visual.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })
    }

    /// Gives the plate a color of its own (`Some`, shown as is, over the
    /// theme's), or puts back its designed `tint` (`None`), which follows
    /// the theme.
    pub fn set_tint(&self, own: Option<Color>, designed: Color) {
        TINTS.with(|t| {
            for (i, brush, base, is_own) in t.borrow_mut().iter_mut() {
                if *i == self.id {
                    *base = own.unwrap_or(designed);
                    *is_own = own.is_some();
                    let _ = brush.SetColor(shown(*base, *is_own));
                }
            }
        });
    }

    /// Like [`Self::set_corner_radius`], gliding there over `ms`, in step
    /// with a plate that changes size.
    pub fn morph_corner_radius(&self, r: f32, ms: u32) -> Result<()> {
        if !crate::anim::enabled() {
            return self.set_corner_radius(r);
        }
        let c = self.geometry.Compositor()?;
        let ease = crate::anim::ease(&c)?;
        for (geometry, r) in [(&self.geometry, r), (&self.border, (r - 0.5).max(0.0))] {
            let a = c.CreateVector2KeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, Vector2 { x: r, y: r }, &ease)?;
            a.SetDuration(crate::anim::duration(ms))?;
            geometry.StartAnimation(h!("CornerRadius"), &a)?;
        }
        Ok(())
    }

    pub fn set_corner_radius(&self, r: f32) -> Result<()> {
        self.geometry.SetCornerRadius(Vector2 { x: r, y: r })?;
        let b = (r - 0.5).max(0.0);
        self.border.SetCornerRadius(Vector2 { x: b, y: b })
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        let id = self.id;
        let _ = TINTS.try_with(|t| t.borrow_mut().retain(|(i, _, _, _)| *i != id));
        let _ = EDGES.try_with(|l| l.borrow_mut().retain(|e| e.id != id));
        let _ = BACKDROPS.try_with(|l| l.borrow_mut().retain(|(i, _)| *i != id));
    }
}

#[cfg(test)]
mod tests {
    use super::themed_alpha;

    #[test]
    fn weak_glass_keeps_a_readable_tint() {
        assert_eq!(themed_alpha(190, 1.0), 190);
        assert_eq!(themed_alpha(190, 2.2), 255);
        // Strength 0.2 would leave 38: kept at the floor instead.
        assert_eq!(themed_alpha(190, 0.2), 120);
        // A plate designed lighter than the floor keeps its own alpha.
        assert_eq!(themed_alpha(60, 0.2), 60);
    }
}
