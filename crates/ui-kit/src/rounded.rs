//! A sprite clipped to a rounded rectangle: artwork, tiles, slider tracks.

use crate::{Vector2, Vector3};
use std::cell::RefCell;
use windows::core::Result;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionRoundedRectangleGeometry, CompositionSpriteShape, Compositor, ContainerVisual, ShapeVisual, SpriteVisual,
};

/// What a rounded rectangle is painted with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    Solid(Color),
    /// A plate with a ring of light just inside its outline: a thin `core`
    /// line over a wider, softer `glow`.
    Ring {
        fill: Color,
        glow: Color,
        core: Color,
    },
    /// Light coming from the right: clear on the left, `Color` on the right.
    Lit(Color),
}

impl From<Color> for Fill {
    fn from(c: Color) -> Self {
        Fill::Solid(c)
    }
}

/// The strokes of a ring, from the widest and softest to the core line:
/// width (as a multiple of the core's) and share of the color's alpha.
const RING: [(f32, f32); 4] = [(9.0, 0.16), (6.0, 0.24), (3.4, 0.5), (1.0, 1.0)];

struct Ring {
    visual: ShapeVisual,
    geometry: CompositionRoundedRectangleGeometry,
    strokes: Vec<CompositionSpriteShape>,
}

pub struct Rounded {
    pub visual: SpriteVisual,
    pub geometry: CompositionRoundedRectangleGeometry,
    /// Made the first time the rectangle gets a ring.
    ring: RefCell<Option<Ring>>,
}

impl Rounded {
    /// Creates the sprite on top of `parent`'s children.
    pub fn new(c: &Compositor, parent: &ContainerVisual) -> Result<Self> {
        let visual = c.CreateSpriteVisual()?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
        parent.Children()?.InsertAtTop(&visual)?;
        Ok(Self { visual, geometry, ring: RefCell::new(None) })
    }

    /// Same, filled with a solid color.
    pub fn filled(c: &Compositor, parent: &ContainerVisual, color: Color) -> Result<Self> {
        let r = Self::new(c, parent)?;
        r.visual.SetBrush(&c.CreateColorBrushWithColor(color)?)?;
        Ok(r)
    }

    /// Filled with the ink color, following light and dark changes.
    pub fn filled_ink(c: &Compositor, parent: &ContainerVisual, alpha: u8) -> Result<Self> {
        let r = Self::new(c, parent)?;
        r.visual.SetBrush(&crate::ink::brush(c, alpha)?)?;
        Ok(r)
    }

    pub fn set_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        self.visual.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })?;
        self.geometry.SetSize(Vector2 { x: w, y: h })?;
        self.geometry.SetCornerRadius(Vector2 { x: radius, y: radius })?;
        if let Some(ring) = self.ring.borrow().as_ref() {
            // The core line scales with small things such as switches.
            let core = (w.min(h) / 24.0).clamp(1.0, 1.8);
            ring.geometry.SetSize(Vector2 { x: (w - core).max(0.0), y: (h - core).max(0.0) })?;
            ring.geometry.SetOffset(Vector2 { x: core / 2.0, y: core / 2.0 })?;
            let r = (radius - core / 2.0).max(0.0);
            ring.geometry.SetCornerRadius(Vector2 { x: r, y: r })?;
            for (stroke, (width, _)) in ring.strokes.iter().zip(RING) {
                stroke.SetStrokeThickness(width * core)?;
            }
        }
        Ok(())
    }

    pub fn set_color(&self, c: &Compositor, color: Color) -> Result<()> {
        self.set_fill(c, color.into())
    }

    /// Paints the rectangle. Call it before [`Self::set_rect`], which sizes
    /// the ring.
    pub fn set_fill(&self, c: &Compositor, fill: Fill) -> Result<()> {
        if let Some(ring) = self.ring.borrow().as_ref() {
            ring.visual.SetIsVisible(matches!(fill, Fill::Ring { .. }))?;
        }
        match fill {
            Fill::Solid(color) => self.visual.SetBrush(&c.CreateColorBrushWithColor(color)?),
            Fill::Lit(color) => {
                let brush = c.CreateLinearGradientBrush()?;
                brush.SetStartPoint(Vector2 { x: 0.0, y: 0.5 })?;
                brush.SetEndPoint(Vector2 { x: 1.0, y: 0.5 })?;
                let stops = brush.ColorStops()?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, Color { A: color.A / 6, ..color })?)?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, color)?)?;
                self.visual.SetBrush(&brush)
            }
            Fill::Ring { fill, glow, core } => {
                self.visual.SetBrush(&c.CreateColorBrushWithColor(fill)?)?;
                if self.ring.borrow().is_none() {
                    *self.ring.borrow_mut() = Some(self.make_ring(c)?);
                }
                if let Some(ring) = self.ring.borrow().as_ref() {
                    for (i, (stroke, (_, share))) in ring.strokes.iter().zip(RING).enumerate() {
                        let color = if i + 1 == RING.len() { core } else { glow };
                        let color = Color { A: (color.A as f32 * share) as u8, ..color };
                        stroke.SetStrokeBrush(&c.CreateColorBrushWithColor(color)?)?;
                    }
                }
                Ok(())
            }
        }
    }

    fn make_ring(&self, c: &Compositor) -> Result<Ring> {
        let visual = c.CreateShapeVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        let mut strokes = Vec::with_capacity(RING.len());
        for _ in RING {
            let stroke = c.CreateSpriteShapeWithGeometry(&geometry)?;
            visual.Shapes()?.Append(&stroke)?;
            strokes.push(stroke);
        }
        self.visual.Children()?.InsertAtTop(&visual)?;
        Ok(Ring { visual, geometry, strokes })
    }
}
