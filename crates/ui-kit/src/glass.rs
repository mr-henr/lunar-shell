//! Glass plate: blurred backdrop, color tint, rounded corners and a thin edge
//! light (brighter at the top, like lit glass).

use crate::{argb, Vector2, Vector3};
use windows::core::{h, Result};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, ImplicitAnimationCollection,
};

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
        tint.SetBrush(&c.CreateColorBrushWithColor(style.tint)?)?;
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
