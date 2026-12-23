//! The battery moon's satellite: a sprite of its own over the moon's
//! picture, so that going around needs no redrawing. The turning is a
//! Composition animation, which Windows' compositor runs without waking
//! Lunar.

use lunar_core::battery::{self, Picture};
use std::cell::Cell;
use ui_kit::{Composition, Vector2, Vector3};
use windows::core::{h, Result};
use windows::Foundation::TimeSpan;
use windows::UI::Composition::{AnimationIterationBehavior, SpriteVisual};

/// Time of one orbit, in 100 ns units.
const ORBIT_TIME: i64 = 60_000_000;

pub struct Satellite {
    sprite: SpriteVisual,
    turning: Cell<bool>,
}

impl Satellite {
    /// Hidden until [`Self::draw`], and moving along with `moon`.
    pub fn new(comp: &Composition, moon: &SpriteVisual) -> Result<Self> {
        let sprite = comp.compositor.CreateSpriteVisual()?;
        sprite.SetOpacity(0.0)?;
        moon.Children()?.InsertAtTop(&sprite)?;
        Ok(Self { sprite, turning: Cell::new(false) })
    }

    /// Draws it for a moon `side` pixels wide.
    pub fn draw(&self, comp: &Composition, side: u32, colors: &battery::Palette, plugged: bool) -> Result<()> {
        if !plugged {
            return self.sprite.SetOpacity(0.0);
        }
        let pixels = battery::pixels(side, 0.0, Picture::Satellite, colors);
        self.sprite.SetBrush(&comp.graphics.image_brush(side, side, &pixels, side)?)?;
        let side = side as f32;
        self.sprite.SetSize(Vector2 { x: side, y: side })?;
        self.sprite.SetCenterPoint(Vector3 { x: side / 2.0, y: side / 2.0, z: 0.0 })?;
        self.sprite.SetOpacity(1.0)
    }

    /// Goes around for as long as `on`, unless Windows' animations are off;
    /// otherwise it stays at its resting place.
    pub fn turn(&self, on: bool) -> Result<()> {
        let on = on && crate::theme::animations();
        if on == self.turning.get() {
            return Ok(());
        }
        if on {
            let c = self.sprite.Compositor()?;
            let spin = c.CreateScalarKeyFrameAnimation()?;
            let steady = c.CreateLinearEasingFunction()?;
            spin.InsertKeyFrame(0.0, 0.0)?;
            spin.InsertKeyFrameWithEasingFunction(1.0, std::f32::consts::TAU, &steady)?;
            spin.SetDuration(TimeSpan { duration: ORBIT_TIME })?;
            spin.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            self.sprite.StartAnimation(h!("RotationAngle"), &spin)?;
        } else {
            self.sprite.StopAnimation(h!("RotationAngle"))?;
            self.sprite.SetRotationAngle(0.0)?;
        }
        self.turning.set(on);
        Ok(())
    }

    /// Puts it `angle` radians past its resting place.
    pub fn set_angle(&self, angle: f32) -> Result<()> {
        self.turn(false)?;
        self.sprite.SetRotationAngle(angle)
    }
}
