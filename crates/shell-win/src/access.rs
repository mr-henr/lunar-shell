//! What a screen reader finds in Lunar's windows (UI Automation).
//!
//! The surfaces draw everything themselves, so Windows sees one empty
//! window. A surface that wants to be read describes what it shows as a flat
//! list of [`Node`]s: [`answer`] hands them over when a reader asks
//! (`WM_GETOBJECT`), and [`update`] renews them while one is listening.
//! Without a reader nothing is kept and nothing runs.
//!
//! Readers call from their own thread. The providers only read the shared
//! list and post [`WM_ACCESS_INVOKE`] to the window, so the UI thread is
//! never entered from outside.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::core::{implement, Error, IUnknown, IUnknownImpl, Interface, Result, BOOL, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_APP};

/// A reader pressed the node whose id is `wparam`.
pub const WM_ACCESS_INVOKE: u32 = WM_APP + 100;

const NOT_AVAILABLE: windows::core::HRESULT = windows::core::HRESULT(0x8004_0201_u32 as i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Button,
    /// On or off: see [`Node::state`].
    Toggle,
    /// One of several, of which one is chosen.
    Option,
    Text,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Stays the same while the thing does: see [`id_of`].
    pub id: i32,
    pub role: Role,
    pub name: String,
    /// A sentence more: what the option does, how many windows are open.
    pub help: String,
    /// Left, top, right and bottom in the window.
    pub area: (f32, f32, f32, f32),
    /// Turned on, or the chosen one.
    pub state: bool,
    pub focused: bool,
    /// Scrolled out of sight.
    pub hidden: bool,
}

/// A node id from anything that names the thing for good.
pub fn id_of(key: &str) -> i32 {
    // FNV-1a, kept positive and away from 0.
    let hash = key.bytes().fold(0x811C_9DC5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    ((hash >> 1) | 1) as i32
}

struct Shared {
    hwnd: isize,
    name: String,
    nodes: Mutex<Vec<Node>>,
}

impl Shared {
    fn nodes(&self) -> MutexGuard<'_, Vec<Node>> {
        self.nodes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    fn press(&self, id: i32) -> Result<()> {
        unsafe { PostMessageW(Some(self.hwnd()), WM_ACCESS_INVOKE, WPARAM(id as usize), LPARAM(0)) }
    }
}

thread_local! {
    static WINDOWS: RefCell<HashMap<isize, Arc<Shared>>> = RefCell::new(HashMap::new());
}

/// Answers `WM_GETOBJECT` with the nodes of the window, called `name`.
/// `None` when the question is not for UI Automation.
pub fn answer(
    hwnd: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
    name: &str,
    nodes: impl FnOnce() -> Vec<Node>,
) -> Option<LRESULT> {
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let key = hwnd.0 as isize;
    let shared = WINDOWS.with(|w| {
        let mut windows = w.borrow_mut();
        let found = windows.get(&key).filter(|s| s.name == name).cloned();
        found.unwrap_or_else(|| {
            log::info!("screen reader support: {name} is being read");
            let made = Arc::new(Shared { hwnd: key, name: name.to_string(), nodes: Mutex::default() });
            windows.insert(key, made.clone());
            made
        })
    });
    *shared.nodes() = nodes();
    let root: IRawElementProviderSimple = Root { shared }.into();
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) })
}

/// Renews what readers see in the window, if one ever asked and one is
/// listening now, and tells it what changed.
pub fn update(hwnd: HWND, nodes: impl FnOnce() -> Vec<Node>) {
    let Some(shared) = WINDOWS.with(|w| w.borrow().get(&(hwnd.0 as isize)).cloned()) else { return };
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let new = nodes();
    let old = std::mem::replace(&mut *shared.nodes(), new.clone());
    let element = |id: i32| -> IRawElementProviderSimple { Element { shared: shared.clone(), id }.into() };
    unsafe {
        if !old.iter().map(|n| n.id).eq(new.iter().map(|n| n.id)) {
            let root: IRawElementProviderSimple = Root { shared: shared.clone() }.into();
            let _ =
                UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
        }
        for n in &new {
            let before = old.iter().find(|o| o.id == n.id);
            if n.focused && before.is_none_or(|o| !o.focused) {
                let _ = UiaRaiseAutomationEvent(&element(n.id), UIA_AutomationFocusChangedEventId);
            }
            if n.role == Role::Toggle && before.is_some_and(|o| o.state != n.state) {
                let _ = UiaRaiseAutomationPropertyChangedEvent(
                    &element(n.id),
                    UIA_ToggleToggleStatePropertyId,
                    &VARIANT::from(i32::from(!n.state)),
                    &VARIANT::from(i32::from(n.state)),
                );
            }
        }
    }
}

/// The window itself.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    shared: Arc<Shared>,
}

impl Root {
    fn child(&self, id: i32) -> IRawElementProviderFragment {
        Element { shared: self.shared.clone(), id }.into()
    }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match property {
            p if p == UIA_NamePropertyId => VARIANT::from(BSTR::from(self.shared.name.as_str())),
            p if p == UIA_ControlTypePropertyId => VARIANT::from(UIA_PaneControlTypeId.0),
            p if p == UIA_IsControlElementPropertyId || p == UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.shared.hwnd()) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let nodes = self.shared.nodes();
        let id = match direction {
            d if d == NavigateDirection_FirstChild => nodes.first().map(|n| n.id),
            d if d == NavigateDirection_LastChild => nodes.last().map(|n| n.id),
            _ => None,
        };
        drop(nodes);
        id.map(|id| self.child(id)).ok_or_else(Error::empty)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // Windows names the window's own element.
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.shared.hwnd(), &mut r) }?;
        Ok(on_screen(&self.shared, (0.0, 0.0, r.right as f32, r.bottom as f32)))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT { x: x as i32, y: y as i32 };
        unsafe {
            let _ = ScreenToClient(self.shared.hwnd(), &mut p);
        }
        let (x, y) = (p.x as f32, p.y as f32);
        // Later nodes are drawn over earlier ones.
        let hit = |n: &&Node| !n.hidden && x >= n.area.0 && y >= n.area.1 && x < n.area.2 && y < n.area.3;
        let id = self.shared.nodes().iter().rev().find(hit).map(|n| n.id);
        match id {
            Some(id) => Ok(self.child(id)),
            None => Ok(self.to_interface()),
        }
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let id = self.shared.nodes().iter().find(|n| n.focused).map(|n| n.id);
        id.map(|id| self.child(id)).ok_or_else(Error::empty)
    }
}

/// One node, looked up by its id at every question: the list may change
/// between two of them.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider
)]
struct Element {
    shared: Arc<Shared>,
    id: i32,
}

impl Element {
    fn node(&self) -> Result<Node> {
        let gone = || Error::from_hresult(NOT_AVAILABLE);
        self.shared.nodes().iter().find(|n| n.id == self.id).cloned().ok_or_else(gone)
    }
}

/// An area of the window, on the screen.
fn on_screen(shared: &Shared, (l, t, r, b): (f32, f32, f32, f32)) -> UiaRect {
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(shared.hwnd(), &mut p);
    }
    UiaRect {
        left: f64::from(p.x) + f64::from(l),
        top: f64::from(p.y) + f64::from(t),
        width: f64::from(r - l),
        height: f64::from(b - t),
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let role = self.node()?.role;
        let has = match role {
            Role::Button => pattern == UIA_InvokePatternId,
            Role::Toggle => pattern == UIA_TogglePatternId,
            Role::Option => pattern == UIA_SelectionItemPatternId,
            Role::Text => false,
        };
        if !has {
            return Err(Error::empty());
        }
        self.to_interface::<IRawElementProviderSimple>().cast()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let n = self.node()?;
        Ok(match property {
            p if p == UIA_NamePropertyId => VARIANT::from(BSTR::from(n.name.as_str())),
            p if p == UIA_HelpTextPropertyId && !n.help.is_empty() => VARIANT::from(BSTR::from(n.help.as_str())),
            p if p == UIA_ControlTypePropertyId => VARIANT::from(
                match n.role {
                    Role::Button => UIA_ButtonControlTypeId,
                    Role::Toggle => UIA_CheckBoxControlTypeId,
                    Role::Option => UIA_RadioButtonControlTypeId,
                    Role::Text => UIA_TextControlTypeId,
                }
                .0,
            ),
            p if p == UIA_IsControlElementPropertyId
                || p == UIA_IsContentElementPropertyId
                || p == UIA_IsEnabledPropertyId =>
            {
                VARIANT::from(true)
            }
            p if p == UIA_IsKeyboardFocusablePropertyId => VARIANT::from(n.role != Role::Text),
            p if p == UIA_HasKeyboardFocusPropertyId => VARIANT::from(n.focused),
            p if p == UIA_IsOffscreenPropertyId => VARIANT::from(n.hidden),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(Root { shared: self.shared.clone() }.into());
        }
        let nodes = self.shared.nodes();
        let at = nodes.iter().position(|n| n.id == self.id);
        let next = match direction {
            d if d == NavigateDirection_NextSibling => at.map(|i| i + 1),
            d if d == NavigateDirection_PreviousSibling => at.and_then(|i| i.checked_sub(1)),
            _ => None,
        };
        let id = next.and_then(|i| nodes.get(i)).map(|n| n.id);
        drop(nodes);
        id.map(|id| Element { shared: self.shared.clone(), id }.into()).ok_or_else(Error::empty)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let parts = [UiaAppendRuntimeId as i32, self.id];
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, parts.len() as u32);
            if array.is_null() {
                return Err(Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY));
            }
            for (i, part) in parts.iter().enumerate() {
                SafeArrayPutElement(array, &(i as i32), part as *const i32 as *const _)?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(on_screen(&self.shared, self.node()?.area))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { shared: self.shared.clone() }.into())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.shared.press(self.id)
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.shared.press(self.id)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.node()?.state { ToggleState_On } else { ToggleState_Off })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.shared.press(self.id)
    }

    fn AddToSelection(&self) -> Result<()> {
        self.shared.press(self.id)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        // One option is always chosen.
        Ok(())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.node()?.state.into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(Root { shared: self.shared.clone() }.into())
    }
}

#[cfg(test)]
mod tests {
    use super::id_of;

    #[test]
    fn ids_are_stable_positive_and_apart() {
        assert_eq!(id_of("dock:notepad"), id_of("dock:notepad"));
        assert_ne!(id_of("dock:notepad"), id_of("dock:calc"));
        assert!(["", "a", "Toggle((1, 2))"].iter().all(|k| id_of(k) > 0));
    }
}
