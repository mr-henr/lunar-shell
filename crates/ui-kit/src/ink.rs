//! The color of text and line art: white on dark glass, near black on
//! light glass. Brushes made here are remembered (weakly), so switching
//! between light and dark re-colors every live one in place.

use std::cell::{Cell, RefCell};
use windows::core::Result;
use windows::UI::Color;
use windows::UI::Composition::{CompositionColorBrush, Compositor};
use windows_core::{Interface, Weak};

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(false) };
    static BRUSHES: RefCell<Vec<(Weak<CompositionColorBrush>, u8)>> = const { RefCell::new(Vec::new()) };
}

/// The ink color with `alpha`.
pub fn color(alpha: u8) -> Color {
    if DARK.with(|d| d.get()) {
        Color { A: alpha, R: 0x1A, G: 0x1A, B: 0x1A }
    } else {
        Color { A: alpha, R: 255, G: 255, B: 255 }
    }
}

/// Ink is dark (light glass).
pub fn dark() -> bool {
    DARK.with(|d| d.get())
}

/// Switches between dark and light ink and re-colors every live brush.
pub fn set_dark(dark: bool) {
    if DARK.with(|d| d.replace(dark)) == dark {
        return;
    }
    BRUSHES.with(|b| {
        b.borrow_mut().retain(|(weak, alpha)| match weak.upgrade() {
            Some(brush) => {
                let _ = brush.SetColor(color(*alpha));
                true
            }
            None => false,
        })
    });
}

/// A brush in the ink color that follows light and dark changes.
pub fn brush(c: &Compositor, alpha: u8) -> Result<CompositionColorBrush> {
    let brush = c.CreateColorBrushWithColor(color(alpha))?;
    if let Ok(weak) = brush.downgrade() {
        BRUSHES.with(|b| {
            let mut list = b.borrow_mut();
            if list.len() % 32 == 31 {
                list.retain(|(w, _)| w.upgrade().is_some());
            }
            list.push((weak, alpha));
        });
    }
    Ok(brush)
}
