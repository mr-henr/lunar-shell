//! Implicit animations: when code changes a visual's Offset, Scale or Size,
//! the compositor interpolates to the new value on its own.

use windows::core::{h, Result, HSTRING};
use windows::Foundation::TimeSpan;
use windows::UI::Composition::{CompositionEasingFunction, Compositor, ImplicitAnimationCollection};
use windows_numerics::Vector2;

/// Smooth deceleration curve, close to the macOS one.
pub fn ease(c: &Compositor) -> Result<CompositionEasingFunction> {
    windows::core::Interface::cast(
        &c.CreateCubicBezierEasingFunction(Vector2 { x: 0.2, y: 0.8 }, Vector2 { x: 0.2, y: 1.0 })?,
    )
}

fn duration(ms: u32) -> TimeSpan {
    TimeSpan { duration: ms as i64 * 10_000 }
}

/// Animates the given Vector3 properties (Offset, Scale) and Vector2
/// properties (Size) over `ms`. With `ms == 0` returns an empty collection.
pub fn implicit(c: &Compositor, ms: u32, vec3: &[&str], vec2: &[&str]) -> Result<ImplicitAnimationCollection> {
    let collection = c.CreateImplicitAnimationCollection()?;
    if ms == 0 {
        return Ok(collection);
    }
    let easing = ease(c)?;
    for prop in vec3 {
        let a = c.CreateVector3KeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(ms))?;
        a.SetTarget(&HSTRING::from(*prop))?;
        collection.Insert(&HSTRING::from(*prop), &a)?;
    }
    for prop in vec2 {
        let a = c.CreateVector2KeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(ms))?;
        a.SetTarget(&HSTRING::from(*prop))?;
        collection.Insert(&HSTRING::from(*prop), &a)?;
    }
    Ok(collection)
}

/// Animates scalar properties such as `Opacity` over `ms`.
pub fn implicit_scalar(c: &Compositor, ms: u32, props: &[&str]) -> Result<ImplicitAnimationCollection> {
    let collection = c.CreateImplicitAnimationCollection()?;
    if ms == 0 {
        return Ok(collection);
    }
    let easing = ease(c)?;
    for prop in props {
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(ms))?;
        a.SetTarget(&HSTRING::from(*prop))?;
        collection.Insert(&HSTRING::from(*prop), &a)?;
    }
    Ok(collection)
}
