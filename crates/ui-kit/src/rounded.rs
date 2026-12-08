//! A sprite clipped to a rounded rectangle: artwork, tiles, slider tracks.

use crate::{Vector2, Vector3};
use windows::core::Result;
use windows::UI::Color;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual};

pub struct Rounded {
    pub visual: SpriteVisual,
    pub geometry: CompositionRoundedRectangleGeometry,
}

impl Rounded {
    /// Creates the sprite on top of `parent`'s children.
    pub fn new(c: &Compositor, parent: &ContainerVisual) -> Result<Self> {
        let visual = c.CreateSpriteVisual()?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
        parent.Children()?.InsertAtTop(&visual)?;
        Ok(Self { visual, geometry })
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
        self.geometry.SetCornerRadius(Vector2 { x: radius, y: radius })
    }

    pub fn set_color(&self, c: &Compositor, color: Color) -> Result<()> {
        self.visual.SetBrush(&c.CreateColorBrushWithColor(color)?)
    }
}
