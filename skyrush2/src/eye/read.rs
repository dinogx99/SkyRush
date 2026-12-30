//! Reading a window through UI Automation: one question to Windows for the
//! whole window, and the answer made into things.

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::SafeArrayDestroy;
use windows::Win32::System::Variant::{VARIANT, VT_ARRAY, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, WindowFromPoint};

use super::{Act, Under};
use super::windows as win;
use crate::words::fold;
use crate::world::{Mark, Rect, Role, Thing, World};

/// A window may not hold the eye for ever.
const MOST: usize = 2500;
const VISITS: usize = 25_000;
const DEEP: usize = 60;
const VALUE: usize = 1500;

pub struct Reader {
    uia: IUIAutomation,
    all: IUIAutomationCacheRequest,
    one: IUIAutomationCacheRequest,
    up: IUIAutomationTreeWalker,
}

// SAFETY: made in the multithreaded apartment, where every thread may use it.
unsafe impl Send for Reader {}

const PROPS: [UIA_PROPERTY_ID; 27] = [
    UIA_RuntimeIdPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_HelpTextPropertyId,
    UIA_ClassNamePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsDialogPropertyId,
    UIA_WindowIsModalPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueMinimumPropertyId,
    UIA_RangeValueMaximumPropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_ScrollVerticalScrollPercentPropertyId,
    UIA_ScrollVerticalViewSizePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_AriaRolePropertyId,
];

fn err(e: windows::core::Error) -> String {
    format!("the eye: {e}")
}

/// Windows' id of a thing, as one number.
fn number(v: &VARIANT) -> u64 {
    // SAFETY: the array is looked at only when the variant says it is one of
    // numbers, inside its own bounds, and let go again.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt.0 != VT_ARRAY.0 | VT_I4.0 {
            return 0;
        }
        let a = inner.Anonymous.parray;
        let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(a, 1), SafeArrayGetUBound(a, 1)) else { return 0 };
        let mut p = std::ptr::null_mut();
        if hi < lo || SafeArrayAccessData(a, &mut p).is_err() {
            return 0;
        }
        let ids = std::slice::from_raw_parts(p.cast::<i32>(), (hi - lo + 1) as usize);
        let n = ids.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, i| (h ^ *i as u32 as u64).wrapping_mul(0x100_0000_01b3));
        let _ = SafeArrayUnaccessData(a);
        n.max(1)
    }
}

/// The rectangles of a passage (left, top, wide, high, one after another) as
/// one; the list is given back.
unsafe fn around(a: *mut SAFEARRAY) -> Rect {
    let mut all = Rect::default();
    // SAFETY: inside of the bounds the list tells; it holds numbers of 8 bytes.
    unsafe {
        let mut p = std::ptr::null_mut();
        if let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(a, 1), SafeArrayGetUBound(a, 1))
            && hi >= lo
            && SafeArrayAccessData(a, &mut p).is_ok()
        {
            for r in std::slice::from_raw_parts(p.cast::<f64>(), (hi - lo + 1) as usize).as_chunks::<4>().0 {
                let r = Rect::new(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
                all = if all.empty() { r } else { all.with(&r) };
            }
            let _ = SafeArrayUnaccessData(a);
        }
        let _ = SafeArrayDestroy(a);
    }
    all
}

/// Browsers give a passage some letters beside its place when there are
/// headings before it: moved until it holds just these words. None: it does
/// not come to that.
unsafe fn just(r: IUIAutomationTextRange, words: &str) -> Option<IUIAutomationTextRange> {
    let low = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<char>>();
    let want = low(words);
    // SAFETY: questions about a live range.
    unsafe {
        let text = |r: &IUIAutomationTextRange| r.GetText(-1).map(|t| low(&t.to_string())).unwrap_or_default();
        for _ in 0..4 {
            if text(&r) == want {
                return Some(r);
            }
            let wide = r.Clone().ok()?;
            wide.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -80).ok()?;
            wide.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 80).ok()?;
            let all = text(&wide);
            let i = all.windows(want.len().max(1)).position(|w| w == want)? as i32;
            r.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &wide, TextPatternRangeEndpoint_Start).ok()?;
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, i).ok()?;
            r.MoveEndpointByRange(TextPatternRangeEndpoint_End, &r, TextPatternRangeEndpoint_Start).ok()?;
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, want.len() as i32).ok()?;
        }
        None
    }
}

/// What was read of one element.
struct Raw<'a>(&'a IUIAutomationElement);

impl Raw<'_> {
    fn var(&self, id: UIA_PROPERTY_ID) -> Option<VARIANT> {
        // SAFETY: a cached read.
        unsafe { self.0.GetCachedPropertyValue(id) }.ok()
    }
    fn yes(&self, id: UIA_PROPERTY_ID) -> bool {
        self.var(id).and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
    }
    fn int(&self, id: UIA_PROPERTY_ID) -> Option<i32> {
        self.var(id).and_then(|v| i32::try_from(&v).ok())
    }
    fn num(&self, id: UIA_PROPERTY_ID) -> Option<f64> {
        self.var(id).and_then(|v| f64::try_from(&v).ok())
    }
    fn at(&self) -> Rect {
        // SAFETY: a cached read.
        let r = unsafe { self.0.CachedBoundingRectangle() }.unwrap_or_default();
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
    fn text(&self, what: unsafe fn(&IUIAutomationElement) -> windows::core::Result<windows::core::BSTR>) -> String {
        // SAFETY: a cached read.
        unsafe { what(self.0) }.map(|s| s.to_string()).unwrap_or_default()
    }
    fn kind(&self) -> UIA_CONTROLTYPE_ID {
        // SAFETY: a cached read.
        unsafe { self.0.CachedControlType() }.unwrap_or_default()
    }
}

#[allow(non_upper_case_globals)]
fn role(kind: UIA_CONTROLTYPE_ID, raw: &Raw) -> Option<Role> {
    Some(match kind {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => Role::Button,
        UIA_HyperlinkControlTypeId => Role::Link,
        UIA_EditControlTypeId => Role::Field,
        UIA_ComboBoxControlTypeId if raw.yes(UIA_IsTextPatternAvailablePropertyId) => Role::Field,
        UIA_ComboBoxControlTypeId => Role::Choice,
        UIA_TabItemControlTypeId => Role::Tab,
        UIA_MenuItemControlTypeId => Role::Menu,
        UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId => Role::Row,
        UIA_CheckBoxControlTypeId => Role::Check,
        UIA_RadioButtonControlTypeId => Role::Radio,
        UIA_SliderControlTypeId | UIA_SpinnerControlTypeId => Role::Slider,
        UIA_ImageControlTypeId if raw.yes(UIA_IsInvokePatternAvailablePropertyId) => Role::Button,
        UIA_ImageControlTypeId => Role::Picture,
        UIA_TextControlTypeId if raw.yes(UIA_IsInvokePatternAvailablePropertyId) => Role::Button,
        UIA_TextControlTypeId => Role::Text,
        UIA_DocumentControlTypeId => {
            // A page is read; a document one writes in is a field.
            let writes = raw.yes(UIA_IsValuePatternAvailablePropertyId) && !raw.yes(UIA_ValueIsReadOnlyPropertyId);
            if writes { Role::Field } else { Role::Page }
        }
        UIA_GroupControlTypeId | UIA_CustomControlTypeId | UIA_PaneControlTypeId => {
            let writes = raw.yes(UIA_IsValuePatternAvailablePropertyId) && !raw.yes(UIA_ValueIsReadOnlyPropertyId) && raw.yes(UIA_IsKeyboardFocusablePropertyId);
            if writes && raw.yes(UIA_IsTextPatternAvailablePropertyId) {
                Role::Field
            } else if raw.yes(UIA_IsInvokePatternAvailablePropertyId) {
                Role::Button
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

fn state(role: Role, raw: &Raw) -> String {
    let toggle = raw.int(UIA_ToggleToggleStatePropertyId);
    let open = raw.int(UIA_ExpandCollapseExpandCollapseStatePropertyId);
    let chosen = raw.yes(UIA_SelectionItemIsSelectedPropertyId);
    match role {
        Role::Slider => {
            let n = |id| raw.num(id).map(|n| (n * 100.0).round() / 100.0);
            match (n(UIA_RangeValueValuePropertyId), n(UIA_RangeValueMinimumPropertyId), n(UIA_RangeValueMaximumPropertyId)) {
                (Some(v), Some(a), Some(b)) if b > a => format!("{v}, from {a} to {b}"),
                (v, ..) => v.map(|v| v.to_string()).unwrap_or_default(),
            }
        }
        Role::Radio => if chosen { "on" } else { "off" }.into(),
        Role::Check => if toggle == Some(1) { "on" } else { "off" }.into(),
        _ if chosen => "selected".into(),
        Role::Button | Role::Row if toggle == Some(1) => "on".into(),
        Role::Button | Role::Menu | Role::Choice | Role::Row => match open {
            Some(0) => "closed".into(),
            Some(1) => "open".into(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

struct Walk<'a> {
    view: Rect,
    browser: bool,
    things: Vec<Thing>,
    visits: usize,
    world: &'a mut World,
}

impl Reader {
    pub fn new() -> Result<Reader, String> {
        // SAFETY: COM is begun on this thread before it is used; it stays for
        // as long as the program lives.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(err)?;
            // A window that hangs is not waited for longer than this.
            if let Ok(two) = windows::core::Interface::cast::<IUIAutomation2>(&uia) {
                let _ = two.SetConnectionTimeout(1500);
                let _ = two.SetTransactionTimeout(3000);
            }
            let request = |scope| -> Result<IUIAutomationCacheRequest, String> {
                let c = uia.CreateCacheRequest().map_err(err)?;
                for p in PROPS {
                    let _ = c.AddProperty(p); // an older Windows does not know all
                }
                c.SetTreeScope(scope).map_err(err)?;
                c.SetTreeFilter(&uia.ControlViewCondition().map_err(err)?).map_err(err)?;
                Ok(c)
            };
            let (all, one) = (request(TreeScope_Subtree)?, request(TreeScope_Element)?);
            let up = uia.ControlViewWalker().map_err(err)?;
            Ok(Reader { uia, all, one, up })
        }
    }

    pub fn look(&mut self) -> Option<World> {
        let seen = win::seen()?;
        let front = win::hwnd(seen.front.handle);
        let class = win::class(front);
        let mut world = World { window: seen.front, others: seen.others, ..Default::default() };
        let mut walk = Walk {
            view: world.window.at,
            browser: class.starts_with("Chrome_WidgetWin") || class == "MozillaWindowClass",
            things: Vec::new(),
            visits: 0,
            world: &mut world,
        };
        // Menus and lists that hang over the window come first: they are in front.
        for h in seen.over.into_iter().chain([front]) {
            self.window(h, &mut walk);
        }
        let mut things = std::mem::take(&mut walk.things);
        tidy(&mut things);
        // The page before the browser around it.
        let (page, frame): (Vec<Thing>, Vec<Thing>) = things.into_iter().partition(|t| !t.frame);
        let (front, back): (Vec<Thing>, Vec<Thing>) = page.into_iter().partition(|t| !t.dialog.is_empty());
        world.things = front.into_iter().chain(back).chain(frame).collect();
        Some(world)
    }

    fn window(&self, h: HWND, walk: &mut Walk) {
        // SAFETY: a question about a window; one that is gone gives an error.
        let Ok(root) = (unsafe { self.uia.ElementFromHandleBuildCache(h, &self.all) }) else { return };
        walk.view = win::place(h);
        self.read(&root, walk, 0, "", false, false, false);
    }

    fn read(&self, e: &IUIAutomationElement, walk: &mut Walk, depth: usize, dialog: &str, in_page: bool, under_act: bool, bar: bool) {
        walk.visits += 1;
        if walk.visits > VISITS || walk.things.len() >= MOST || depth > DEEP {
            return;
        }
        let raw = Raw(e);
        let kind = raw.kind();
        // SAFETY: cached reads. Not knowing counts as a secret.
        let (secret, enabled, away) = unsafe {
            (
                e.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true),
                e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                e.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false),
            )
        };
        let at = raw.at();
        let part = at.meet(&walk.view);
        let role = role(kind, &raw);
        let is_page = kind == UIA_DocumentControlTypeId;
        let mut dialog = dialog.to_string();
        let modal = raw.yes(UIA_IsDialogPropertyId) || raw.yes(UIA_WindowIsModalPropertyId) || raw.text(IUIAutomationElement::CachedClassName) == "#32770";
        if modal && !part.empty() {
            let name = raw.text(IUIAutomationElement::CachedName);
            dialog = if name.trim().is_empty() { "a dialog".into() } else { name };
        }
        let bar = bar || kind == UIA_TitleBarControlTypeId;
        let mut act = false;
        let mut area = None;
        if let Some(role) = role
            && !part.empty()
            && !away
        {
            let mut t = Thing::new(role, "", part);
            t.id = raw.var(UIA_RuntimeIdPropertyId).map(|v| number(&v)).unwrap_or(0);
            t.name = raw.text(IUIAutomationElement::CachedName).split_whitespace().collect::<Vec<_>>().join(" ");
            if role == Role::Tab {
                t.name = tab_name(&t.name);
            }
            if t.name.is_empty() {
                t.name = raw.text(IUIAutomationElement::CachedHelpText).trim().to_string();
            }
            t.enabled = enabled;
            t.secret = secret;
            t.dialog = dialog.clone();
            t.frame = bar || (walk.browser && !in_page && !is_page && dialog.is_empty());
            if !secret {
                t.state = state(role, &raw);
                if matches!(role, Role::Field | Role::Choice) {
                    t.value = value(e);
                    if t.value == t.name && role == Role::Field {
                        t.value.clear(); // a hint, shown where the text will stand
                    }
                }
            }
            if role == Role::Page && raw.yes(UIA_ScrollVerticallyScrollablePropertyId) && walk.world.above == 0 && walk.world.below == 0 {
                let (p, seen) = (raw.num(UIA_ScrollVerticalScrollPercentPropertyId).unwrap_or(0.0), raw.num(UIA_ScrollVerticalViewSizePropertyId).unwrap_or(100.0));
                let rest = (100.0 - seen).clamp(0.0, 100.0);
                walk.world.above = (rest * p.clamp(0.0, 100.0) / 100.0).round() as u8;
                walk.world.below = (rest.round() as u8).saturating_sub(walk.world.above);
            }
            act = role.acts();
            // Text in a button is the button's name again.
            let again = matches!(role, Role::Text | Role::Picture) && under_act;
            let nameless = t.name.is_empty() && !matches!(role, Role::Field | Role::Choice | Role::Button | Role::Check);
            if role != Role::Page && !again && !nameless {
                walk.things.push(t);
                // A part of a page that answers to a press is only a button
                // when nothing else is in it.
                if role == Role::Button && !under_act && [UIA_GroupControlTypeId, UIA_CustomControlTypeId, UIA_PaneControlTypeId].contains(&kind) {
                    (area, act) = (Some(walk.things.len() - 1), false);
                }
            }
        }
        if secret && role == Some(Role::Field) {
            return;
        }
        // SAFETY: cached children.
        let Ok(children) = (unsafe { e.GetCachedChildren() }) else { return };
        for i in 0..unsafe { children.Length() }.unwrap_or(0) {
            if let Ok(c) = unsafe { children.GetElement(i) } {
                self.read(&c, walk, depth + 1, &dialog, in_page || is_page, under_act || act, bar);
            }
        }
        if let Some(i) = area {
            button_or_place(&mut walk.things, i, walk.view.h);
        }
    }

    /// Is the keyboard in this thing?
    pub fn writes(&self, into: &Mark) -> Option<bool> {
        // SAFETY: questions about live elements, as below.
        unsafe {
            // The keyboard of the computer is in another window: that says
            // nothing about where the keyboard of ours is.
            let fore = GetForegroundWindow();
            if !fore.is_invalid() && !win::belongs(fore, win::hwnd(into.window)) {
                return None;
            }
            let mut e = self.uia.GetFocusedElementBuildCache(&self.one).ok()?;
            if e.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true) {
                return Some(false);
            }
            let front = Raw(&e).at();
            for _ in 0..8 {
                let raw = Raw(&e);
                let id = raw.var(UIA_RuntimeIdPropertyId).map(|v| number(&v)).unwrap_or(0);
                if (into.id != 0 && id == into.id) || (into.id == 0 && fold(&raw.text(IUIAutomationElement::CachedName)) == fold(&into.name)) {
                    return Some(true);
                }
                e = self.up.GetParentElementBuildCache(&e, &self.one).ok()?;
            }
            // A field that holds the one with the keyboard, or the other way round.
            let (x, y) = front.middle();
            Some(!front.empty() && into.at.holds(x, y) && front.w <= into.at.w + 8)
        }
    }

    pub fn tabs(&self, h: isize) -> Vec<(isize, Mark)> {
        let w = win::hwnd(h);
        let class = win::class(w);
        if !class.starts_with("Chrome_WidgetWin") && class != "MozillaWindowClass" {
            return Vec::new();
        }
        // SAFETY: a question about a window; one that is gone gives an error.
        unsafe {
            let all = (self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0)))
                .and_then(|c| self.uia.ElementFromHandle(w)?.FindAllBuildCache(TreeScope_Descendants, &c, &self.one));
            let Ok(all) = all else { return Vec::new() };
            (0..all.Length().unwrap_or(0).min(100))
                .filter_map(|i| all.GetElement(i).ok())
                .map(|e| {
                    let raw = Raw(&e);
                    let id = raw.var(UIA_RuntimeIdPropertyId).map(|v| number(&v)).unwrap_or(0);
                    let name = tab_name(&raw.text(IUIAutomationElement::CachedName));
                    (h, Mark { id, role: Role::Tab, name, at: raw.at(), dialog: String::new(), window: h })
                })
                .collect()
        }
    }

    /// Ask a thing itself to do what a press would do, or to hold a text.
    pub fn act(&self, what: &Mark, act: &Act) -> bool {
        // What was done but took long gives an error too: it is not done again.
        const LATE: i32 = 0x8013_1505u32 as i32;
        let ok = |r: windows::core::Result<()>| r.is_ok() || r.is_err_and(|e| e.code().0 == LATE);
        // SAFETY: questions about live elements; what is gone gives an error.
        unsafe {
            let Ok(root) = self.uia.ElementFromHandle(win::hwnd(what.window)) else { return false };
            if let Act::Roll(down) = act {
                let Ok(all) = self.uia.CreatePropertyCondition(UIA_ScrollVerticallyScrollablePropertyId, &VARIANT::from(true)).and_then(|c| root.FindAll(TreeScope_Subtree, &c)) else { return false };
                // The largest one is the page.
                let size = |e: &IUIAutomationElement| e.CurrentBoundingRectangle().map_or(0, |r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64);
                let best = (0..all.Length().unwrap_or(0)).filter_map(|i| all.GetElement(i).ok()).max_by_key(size);
                return best.and_then(|e| e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId).ok()).is_some_and(|p| ok(p.Scroll(ScrollAmount_NoAmount, if *down { ScrollAmount_LargeIncrement } else { ScrollAmount_LargeDecrement })));
            }
            let Some(e) = self.again(&root, what) else { return false };
            macro_rules! with {
                ($t:ty, $id:expr, $f:expr) => {
                    if let Ok(p) = e.GetCurrentPatternAs::<$t>($id) {
                        #[allow(clippy::redundant_closure_call)]
                        if ok($f(p)) {
                            return true;
                        }
                    }
                };
            }
            match act {
                Act::Write(t) => with!(IUIAutomationValuePattern, UIA_ValuePatternId, |p: IUIAutomationValuePattern| p.SetValue(&windows::core::BSTR::from(t.as_str()))),
                // The older way first: a browser answers it at once, and the
                // newer one only after two seconds.
                Act::Slide(n) => {
                    with!(IUIAutomationLegacyIAccessiblePattern, UIA_LegacyIAccessiblePatternId, |p: IUIAutomationLegacyIAccessiblePattern| p.SetValue(&windows::core::HSTRING::from(n.to_string())));
                    with!(IUIAutomationRangeValuePattern, UIA_RangeValuePatternId, |p: IUIAutomationRangeValuePattern| p.SetValue(n.clamp(p.CurrentMinimum()?, p.CurrentMaximum()?)))
                }
                Act::Menu => return windows::core::Interface::cast::<IUIAutomationElement3>(&e).is_ok_and(|e| ok(e.ShowContextMenu())),
                _ => {
                    if what.role == Role::Check {
                        with!(IUIAutomationTogglePattern, UIA_TogglePatternId, |p: IUIAutomationTogglePattern| p.Toggle());
                    }
                    if matches!(what.role, Role::Radio | Role::Tab) {
                        with!(IUIAutomationSelectionItemPattern, UIA_SelectionItemPatternId, |p: IUIAutomationSelectionItemPattern| p.Select());
                    }
                    with!(IUIAutomationInvokePattern, UIA_InvokePatternId, |p: IUIAutomationInvokePattern| p.Invoke());
                    with!(IUIAutomationExpandCollapsePattern, UIA_ExpandCollapsePatternId, |p: IUIAutomationExpandCollapsePattern| {
                        if p.CurrentExpandCollapseState()? == ExpandCollapseState_Expanded { p.Collapse() } else { p.Expand() }
                    });
                    with!(IUIAutomationSelectionItemPattern, UIA_SelectionItemPatternId, |p: IUIAutomationSelectionItemPattern| p.Select());
                    with!(IUIAutomationTogglePattern, UIA_TogglePatternId, |p: IUIAutomationTogglePattern| p.Toggle());
                    with!(IUIAutomationLegacyIAccessiblePattern, UIA_LegacyIAccessiblePatternId, |p: IUIAutomationLegacyIAccessiblePattern| p.DoDefaultAction());
                }
            }
            false
        }
    }

    /// Marks a passage in the window; "first words … last words" means all
    /// between them too.
    pub fn select(&self, window: isize, words: &str) -> Option<Rect> {
        let words = words.replace("...", "…");
        let (from, to) = words.split_once('…').map_or((words.as_str(), ""), |x| (x.0.trim(), x.1.trim()));
        if from.is_empty() {
            return None;
        }
        // SAFETY: questions about live elements; what is gone gives an error.
        unsafe {
            let root = self.uia.ElementFromHandle(win::hwnd(window)).ok()?;
            let c = self.uia.CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &VARIANT::from(true)).ok()?;
            let all = root.FindAll(TreeScope_Subtree, &c).ok()?;
            for i in 0..all.Length().unwrap_or(0).min(60) {
                let Ok(p) = all.GetElement(i).and_then(|e| e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)) else { continue };
                let Ok(whole) = p.DocumentRange() else { continue };
                let find = |r: &IUIAutomationTextRange, s: &str| r.FindText(&windows::core::BSTR::from(s), false, true).ok().and_then(|f| just(f, s));
                let Some(found) = find(&whole, from) else { continue };
                if !to.is_empty() {
                    let rest = whole.Clone().ok()?;
                    rest.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &found, TextPatternRangeEndpoint_End).ok()?;
                    let Some(last) = find(&rest, to) else { continue };
                    found.MoveEndpointByRange(TextPatternRangeEndpoint_End, &last, TextPatternRangeEndpoint_End).ok()?;
                }
                let _ = found.ScrollIntoView(true);
                if found.Select().is_err() {
                    continue;
                }

                return Some(found.GetBoundingRectangles().map_or(Rect::default(), |a| around(a)));
            }
            None
        }
    }

    /// The live element of a thing that was seen: by its id, also when a
    /// window of somebody else lies over it.
    fn again(&self, root: &IUIAutomationElement, what: &Mark) -> Option<IUIAutomationElement> {
        // SAFETY: questions about live elements.
        unsafe {
            let is = |e: &IUIAutomationElement| Raw(e).var(UIA_RuntimeIdPropertyId).map(|v| number(&v)).unwrap_or(0) == what.id && what.id != 0;
            let (x, y) = what.at.middle();
            if let Ok(mut e) = self.uia.ElementFromPointBuildCache(POINT { x, y }, &self.one) {
                for _ in 0..8 {
                    if is(&e) {
                        return Some(e);
                    }
                    let Ok(p) = self.up.GetParentElementBuildCache(&e, &self.one) else { break };
                    e = p;
                }
            }
            let name = self.uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(what.name.as_str())).ok()?;
            let all = root.FindAllBuildCache(TreeScope_Subtree, &name, &self.one).ok()?;
            (0..all.Length().unwrap_or(0).min(200)).filter_map(|i| all.GetElement(i).ok()).find(is)
        }
    }

    /// What a press at this place would meet.
    pub fn under(&self, x: i32, y: i32, what: &Mark) -> Under {
        // SAFETY: questions about live elements; what is gone gives an error.
        unsafe {
            if what.window != 0 && !win::belongs(WindowFromPoint(POINT { x, y }), win::hwnd(what.window)) {
                return Under::Behind;
            }
            let Ok(mut e) = self.uia.ElementFromPointBuildCache(POINT { x, y }, &self.one) else { return Under::Unknown };
            let mut first = String::new();
            for i in 0..14 {
                let raw = Raw(&e);
                let id = raw.var(UIA_RuntimeIdPropertyId).map(|v| number(&v)).unwrap_or(0);
                let name = raw.text(IUIAutomationElement::CachedName);
                if (what.id != 0 && id == what.id) || (what.id == 0 && !what.name.is_empty() && fold(&name) == fold(&what.name)) {
                    return Under::It;
                }
                if first.is_empty() {
                    first = name.trim().chars().take(60).collect();
                }
                if i == 0 && [UIA_DocumentControlTypeId, UIA_WindowControlTypeId].contains(&raw.kind()) {
                    return Under::Page;
                }
                match self.up.GetParentElementBuildCache(&e, &self.one) {
                    Ok(p) => e = p,
                    Err(_) => break,
                }
            }
            Under::Other(first)
        }
    }
}

fn value(e: &IUIAutomationElement) -> String {
    // SAFETY: a question about a live element that is no password field.
    let v = unsafe { e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|p| p.CurrentValue()) };
    let v = v.map(|v| v.to_string()).unwrap_or_default();
    v.replace("\r\n", "\n").replace('\r', "\n").chars().take(VALUE).collect()
}

/// "Grow | LinkedIn - Memory usage - 21.2 MB" is "Grow | LinkedIn".
fn tab_name(name: &str) -> String {
    let parts: Vec<&str> = name.split(" - ").collect();
    let size = |p: &str| p.chars().next().is_some_and(|c| c.is_numeric()) && p.split_whitespace().count() == 2 && p.chars().count() < 16;
    if parts.len() >= 3 && size(parts[parts.len() - 1]) { parts[..parts.len() - 2].join(" - ") } else { name.into() }
}

/// A part of a page that answers to a press, with what stands in it behind
/// it. With buttons of its own, or much to read, it is only a place: a whole
/// video site was one nameless button once, and none of its words were seen.
/// Else it is a button, and its words are its name.
fn button_or_place(things: &mut Vec<Thing>, i: usize, high: i32) {
    let inner = &things[i + 1..];
    if inner.is_empty() {
        return;
    }
    if inner.len() > 4 || things[i].at.h > high / 4 || inner.iter().any(|t| t.role.acts()) {
        things.remove(i);
        return;
    }
    if things[i].name.is_empty() {
        things[i].name = inner.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    }
    things.truncate(i + 1);
}

/// One line of a page comes in many pieces: they are one text again. And of
/// two things in one place with one name, one is enough.
pub fn tidy(things: &mut Vec<Thing>) {
    let mut out: Vec<Thing> = Vec::with_capacity(things.len());
    for t in things.drain(..) {
        if let Some(last) = out.last_mut() {
            let line = |a: &Rect, b: &Rect| (a.y - b.y).abs() < a.h.min(b.h) / 2 + 1;
            if t.role == Role::Text && last.role == Role::Text && t.dialog == last.dialog && line(&t.at, &last.at) && last.name.len() + t.name.len() < 400 {
                last.name = format!("{} {}", last.name, t.name);
                last.at.w = last.at.w.max(t.at.x + t.at.w - last.at.x);
                continue;
            }
        }
        out.push(t);
    }
    // A name both on a picture and on the link around it.
    // Side by side the same word belongs to different things and stays.
    let mut held: HashMap<String, Vec<Rect>> = HashMap::new();
    // A headline and the link in it: the link is enough.
    for t in out.iter().filter(|t| matches!(t.role, Role::Link | Role::Button) && t.name.chars().count() > 3) {
        held.entry(fold(&t.name)).or_default().push(t.at);
    }
    out.retain(|t| {
        if t.role == Role::Picture || t.role == Role::Text {
            let all = held.entry(fold(&t.name)).or_default();
            let again = all.iter().any(|r| (r.y - t.at.y).abs() < 24 && r.x < t.at.x + t.at.w && t.at.x < r.x + r.w);
            all.push(t.at);
            return !again;
        }
        true
    });
    *things = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_has_the_name_of_its_page() {
        assert_eq!(tab_name("Grow | LinkedIn - Memory usage - 21.2 MB"), "Grow | LinkedIn");
        assert_eq!(tab_name("A - B - C"), "A - B - C");
    }

    #[test]
    fn a_page_that_can_be_pressed_hides_none_of_its_words() {
        let thing = |r, n: &str, h| Thing::new(r, n, Rect::new(0, 0, 200, h));
        let names = |v: &[Thing]| v.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        let mut page = vec![thing(Role::Link, "Home", 20), thing(Role::Button, "", 900), thing(Role::Text, "Like this video?", 20), thing(Role::Text, "Sign in to make your opinion count.", 20), thing(Role::Button, "Sign in", 30)];
        button_or_place(&mut page, 1, 1000);
        assert_eq!(names(&page), ["Home", "Like this video?", "Sign in to make your opinion count.", "Sign in"]);
        let mut card = vec![thing(Role::Button, "", 60), thing(Role::Text, "Dark", 20), thing(Role::Text, "Easy on the eyes", 20)];
        button_or_place(&mut card, 0, 1000);
        assert_eq!(names(&card), ["Dark Easy on the eyes"]);
    }

    #[test]
    fn pieces_of_a_line_are_one_text() {
        let text = |n: &str, x, y| Thing::new(Role::Text, n, Rect::new(x, y, 50, 20));
        let mut v = vec![text("You have", 0, 0), text("3", 55, 1), text("messages", 70, 0), text("Next line", 0, 30), text("Next line", 0, 30)];
        v.insert(4, Thing::new(Role::Button, "Go", Rect::new(0, 40, 20, 20)));
        tidy(&mut v);
        assert_eq!(v.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["You have 3 messages", "Next line", "Go"]);
    }
}
