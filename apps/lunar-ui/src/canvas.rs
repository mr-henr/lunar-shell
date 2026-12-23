//! A small immediate-mode drawing surface for panels: rounded rectangles on
//! one layer, text and images on another above it. Visuals are pooled and
//! reused on every redraw, and text images are cached, so a panel can
//! redraw all of its content on each change cheaply.

use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
pub struct Style(pub &'static str, pub f32, pub Weight, pub u8);

pub struct Canvas {
    comp: Rc<Composition>,
    rect_layer: ContainerVisual,
    text_layer: ContainerVisual,
    rects: Vec<Rounded>,
    sprites: Vec<SpriteVisual>,
    used_rects: usize,
    used_sprites: usize,
    texts: HashMap<String, (CompositionSurfaceBrush, f32, f32)>,
    /// Logical to physical pixels.
    pub scale: f32,
    /// Opacity of what is drawn next (1.0 unless something is dimmed).
    pub fade: f32,
}

impl Canvas {
    /// Adds the two layers on top of `win`'s root.
    pub fn new(comp: Rc<Composition>, win: &WindowRoot) -> Result<Self> {
        Self::over(comp, &win.root)
    }

    /// Adds the two layers on top of `parent`'s children.
    pub fn over(comp: Rc<Composition>, parent: &ContainerVisual) -> Result<Self> {
        let layer = || -> Result<ContainerVisual> {
            let l = comp.compositor.CreateContainerVisual()?;
            l.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            parent.Children()?.InsertAtTop(&l)?;
            Ok(l)
        };
        Ok(Self {
            rect_layer: layer()?,
            text_layer: layer()?,
            comp,
            rects: Vec::new(),
            sprites: Vec::new(),
            used_rects: 0,
            used_sprites: 0,
            texts: HashMap::new(),
            scale: 1.0,
            fade: 1.0,
        })
    }

    pub fn begin(&mut self) {
        self.used_rects = 0;
        self.used_sprites = 0;
    }

    /// Hides every visual not drawn since [`Canvas::begin`].
    pub fn end(&mut self) -> Result<()> {
        for r in &self.rects[self.used_rects..] {
            r.visual.SetIsVisible(false)?;
        }
        for s in &self.sprites[self.used_sprites..] {
            s.SetIsVisible(false)?;
        }
        Ok(())
    }

    /// Drops cached text images (after a language or display change).
    pub fn clear_cache(&mut self) {
        self.texts.clear();
    }

    /// Lets go of every text image and every image a sprite still holds,
    /// so a hidden panel keeps no surfaces alive. Visuals stay pooled.
    pub fn release(&mut self) {
        self.texts.clear();
        for s in &self.sprites {
            let _ = s.SetBrush(None::<&windows::UI::Composition::CompositionBrush>);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: impl Into<Fill>) -> Result<()> {
        if self.used_rects == self.rects.len() {
            self.rects.push(Rounded::new(&self.comp.compositor, &self.rect_layer)?);
        }
        let r = &self.rects[self.used_rects];
        self.used_rects += 1;
        r.set_fill(&self.comp.compositor, fill.into())?;
        r.set_rect(x, y, w, h, radius)?;
        r.visual.SetOpacity(self.fade)?;
        r.visual.SetIsVisible(true)
    }

    fn sprite(&mut self) -> Result<SpriteVisual> {
        if self.used_sprites == self.sprites.len() {
            let v = self.comp.compositor.CreateSpriteVisual()?;
            self.text_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let s = self.sprites[self.used_sprites].clone();
        self.used_sprites += 1;
        s.SetOpacity(self.fade)?;
        s.SetIsVisible(true)?;
        Ok(s)
    }

    /// Draws an image `w` × `h` at (x, y).
    pub fn image(&mut self, brush: &CompositionSurfaceBrush, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let sprite = self.sprite()?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
    }

    /// Size of a text run without drawing it.
    pub fn measure(&mut self, text: &str, style: Style, max_w: f32) -> Result<(f32, f32)> {
        self.text_image(text, style, max_w, None).map(|(_, w, h)| (w, h))
    }

    /// Draws a one-line text run at (x, y) and returns its size.
    pub fn text(&mut self, text: &str, style: Style, max_w: f32, x: f32, y: f32) -> Result<(f32, f32)> {
        self.text_box(text, style, max_w, None, x, y)
    }

    /// Draws text wrapped at `max_w`, at most `wrap` tall when given.
    pub fn text_box(
        &mut self,
        text: &str,
        style: Style,
        max_w: f32,
        wrap: Option<f32>,
        x: f32,
        y: f32,
    ) -> Result<(f32, f32)> {
        let (brush, w, h) = self.text_image(text, style, max_w, wrap)?;
        let sprite = self.sprite()?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        Ok((w, h))
    }

    fn text_image(
        &mut self,
        text: &str,
        style: Style,
        max_w: f32,
        wrap: Option<f32>,
    ) -> Result<(CompositionSurfaceBrush, f32, f32)> {
        let Style(font, size, weight, alpha) = style;
        let key = format!("{font}|{size}|{}|{:?}|{max_w}|{wrap:?}|{text}", weight as u8, crate::theme::ink(alpha));
        if !self.texts.contains_key(&key) {
            if self.texts.len() > 300 {
                self.texts.clear();
            }
            let ts = TextStyle {
                font,
                size: size * self.scale,
                weight,
                color: crate::theme::ink(alpha),
                max_width: max_w.max(1.0),
            };
            let img = match wrap {
                Some(h) => self.comp.graphics.paragraph(text, &ts, h)?,
                None => self.comp.graphics.text(text, &ts)?,
            };
            self.texts.insert(key.clone(), (img.brush, img.width, img.height));
        }
        Ok(self.texts[&key].clone())
    }
}
