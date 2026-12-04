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
use windows_core::{Interface, Weak};

thread_local! {
    /// Theme glass strength: multiplies every tint's alpha.
    static STRENGTH: Cell<f32> = const { Cell::new(1.0) };
    /// Theme glass color replacing every plate's own tint color.
    static OVERRIDE: Cell<Option<(u8, u8, u8)>> = const { Cell::new(None) };
    /// Live tint brushes with their designed color, so a strength change
    /// reaches every plate at once. Weak: a dropped plate is not kept.
    static TINTS: RefCell<Vec<(Weak<CompositionColorBrush>, Color)>> = const { RefCell::new(Vec::new()) };
}

/// A plate's designed tint as the theme shows it: recolored by the theme
/// color, if any, with the alpha scaled by the glass strength.
fn themed(c: Color) -> Color {
    let strength = STRENGTH.with(|s| s.get());
    let (r, g, b) = OVERRIDE.with(|o| o.get()).unwrap_or((c.R, c.G, c.B));
    Color { A: (c.A as f32 * strength).round().clamp(0.0, 255.0) as u8, R: r, G: g, B: b }
}

fn retint() {
    TINTS.with(|t| {
        t.borrow_mut().retain(|(weak, base)| match weak.upgrade() {
            Some(brush) => {
                let _ = brush.SetColor(themed(*base));
                true
            }
            None => false,
        })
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
        if let Ok(weak) = brush.downgrade() {
            TINTS.with(|t| {
                let mut list = t.borrow_mut();
                list.retain(|(w, _)| w.upgrade().is_some());
                list.push((weak, style.tint));
            });
        }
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

        Ok(Self { visual, geometry, border })
    }

    /// Moves and resizes the plate (animated, if animations are on).
    pub fn set_bounds(&self, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        self.visual.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })
    }

    pub fn set_corner_radius(&self, r: f32) -> Result<()> {
        self.geometry.SetCornerRadius(Vector2 { x: r, y: r })?;
        let b = (r - 0.5).max(0.0);
        self.border.SetCornerRadius(Vector2 { x: b, y: b })
    }
}
