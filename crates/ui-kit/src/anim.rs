//! Implicit animations: when code changes a visual's Offset, Scale or Size,
//! the compositor interpolates to the new value on its own.
//!
//! Every collection made here is remembered (weakly), so turning
//! animations off with [`set_animations`] empties them all at once and
//! turning them back on fills them again: Lunar follows the Windows
//! "Animation effects" setting live.

use std::cell::{Cell, RefCell};
use windows::core::{h, Result, HSTRING};
use windows::Foundation::TimeSpan;
use windows::UI::Composition::{CompositionEasingFunction, Compositor, ImplicitAnimationCollection};
use windows_core::Weak;
use windows_numerics::Vector2;

/// An immediate answer to the pointer: highlights, presses.
pub const FAST_MS: u32 = 100;
/// Something comes in: a panel, a menu, a name.
pub const OPEN_MS: u32 = 180;
/// The same thing leaves.
pub const CLOSE_MS: u32 = 120;
/// Something changes shape: the island, the Start menu.
pub const MORPH_MS: u32 = 280;

/// What a collection animates.
#[derive(Clone)]
struct Spec {
    ms: u32,
    vec3: Vec<String>,
    vec2: Vec<String>,
    scalar: Vec<String>,
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(true) };
    static MADE: RefCell<Vec<(Weak<ImplicitAnimationCollection>, Spec)>> = const { RefCell::new(Vec::new()) };
}

/// Smooth deceleration curve, close to the macOS one.
pub fn ease(c: &Compositor) -> Result<CompositionEasingFunction> {
    windows::core::Interface::cast(
        &c.CreateCubicBezierEasingFunction(Vector2 { x: 0.2, y: 0.8 }, Vector2 { x: 0.2, y: 1.0 })?,
    )
}

/// `ms` as the compositor counts time.
pub fn duration(ms: u32) -> TimeSpan {
    TimeSpan { duration: ms as i64 * 10_000 }
}

/// Whether animations are on (they follow Windows).
pub fn enabled() -> bool {
    ENABLED.with(|e| e.get())
}

/// Turns every implicit animation on or off, including those already
/// attached to visuals.
pub fn set_animations(on: bool) {
    if ENABLED.with(|e| e.replace(on)) == on {
        return;
    }
    MADE.with(|m| {
        m.borrow_mut().retain(|(weak, spec)| match weak.upgrade() {
            Some(collection) => {
                let _ = fill(&collection, spec);
                true
            }
            None => false,
        })
    });
}

fn fill(collection: &ImplicitAnimationCollection, spec: &Spec) -> Result<()> {
    collection.Clear()?;
    if spec.ms == 0 || !enabled() {
        return Ok(());
    }
    let c = collection.Compositor()?;
    let easing = ease(&c)?;
    for prop in &spec.vec3 {
        let a = c.CreateVector3KeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(spec.ms))?;
        a.SetTarget(&HSTRING::from(prop))?;
        collection.Insert(&HSTRING::from(prop), &a)?;
    }
    for prop in &spec.vec2 {
        let a = c.CreateVector2KeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(spec.ms))?;
        a.SetTarget(&HSTRING::from(prop))?;
        collection.Insert(&HSTRING::from(prop), &a)?;
    }
    for prop in &spec.scalar {
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.FinalValue"), &easing)?;
        a.SetDuration(duration(spec.ms))?;
        a.SetTarget(&HSTRING::from(prop))?;
        collection.Insert(&HSTRING::from(prop), &a)?;
    }
    Ok(())
}

fn make(c: &Compositor, spec: Spec) -> Result<ImplicitAnimationCollection> {
    let collection = c.CreateImplicitAnimationCollection()?;
    if spec.ms == 0 {
        // Nothing to animate now or later.
        return Ok(collection);
    }
    fill(&collection, &spec)?;
    if let Ok(weak) = windows::core::Interface::downgrade(&collection) {
        MADE.with(|m| {
            let mut list = m.borrow_mut();
            if list.len() % 32 == 31 {
                list.retain(|(w, _)| w.upgrade().is_some());
            }
            list.push((weak, spec));
        });
    }
    Ok(collection)
}

fn owned(props: &[&str]) -> Vec<String> {
    props.iter().map(|p| p.to_string()).collect()
}

/// Animates the given Vector3 properties (Offset, Scale) and Vector2
/// properties (Size) over `ms`. With `ms == 0` returns an empty collection.
pub fn implicit(c: &Compositor, ms: u32, vec3: &[&str], vec2: &[&str]) -> Result<ImplicitAnimationCollection> {
    make(c, Spec { ms, vec3: owned(vec3), vec2: owned(vec2), scalar: Vec::new() })
}

/// Animates scalar properties such as `Opacity` over `ms`.
pub fn implicit_scalar(c: &Compositor, ms: u32, props: &[&str]) -> Result<ImplicitAnimationCollection> {
    make(c, Spec { ms, vec3: Vec::new(), vec2: Vec::new(), scalar: owned(props) })
}
