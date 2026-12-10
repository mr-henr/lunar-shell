//! Glass plate: blurred backdrop, color tint, rounded corners and a thin edge
//! light (brighter at the top, like lit glass).

use crate::{argb, Vector2, Vector3};
use std::cell::{Cell, RefCell};
use windows::core::{h, Result};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
    ImplicitAnimationCollection,
};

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
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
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

        // 2. Color tint over the blur.
        let tint = c.CreateSpriteVisual()?;
        let brush = c.CreateColorBrushWithColor(themed(style.tint))?;
        let id = NEXT_ID.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        TINTS.with(|t| t.borrow_mut().push((id, brush.clone(), style.tint, false)));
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

        let light = (style.edge_light.clamp(0.0, 1.0) * 255.0) as u8;
        let gradient = c.CreateLinearGradientBrush()?;
        gradient.SetStartPoint(Vector2 { x: 0.5, y: 0.0 })?;
        gradient.SetEndPoint(Vector2 { x: 0.5, y: 1.0 })?;
        let stops = gradient.ColorStops()?;
        stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, argb(light, 255, 255, 255))?)?;
        stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, argb(light / 4, 255, 255, 255))?)?;

        let shape = c.CreateSpriteShapeWithGeometry(&border)?;
        shape.SetStrokeBrush(&gradient)?;
        shape.SetStrokeThickness(1.0)?;
        let shapes = c.CreateShapeVisual()?;
        shapes.SetRelativeSizeAdjustment(full)?;
        shapes.Shapes()?.Append(&shape)?;
        visual.Children()?.InsertAtTop(&shapes)?;

        Ok(Self { visual, id, geometry, border })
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
