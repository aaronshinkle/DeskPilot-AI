//! Reads the names and places of the controls in the front window, for `desktop::aim`.
//! It runs on its own thread while the model looks at the picture. Nothing waits for it.

use std::{
    sync::{Condvar, Mutex, OnceLock},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
        UI::{Accessibility::*, WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow, WindowFromPoint}},
    },
    core::{Interface, Result},
};

use super::{Rect, gdi::PhysicalPixels};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW};
use crate::desktop::{aim::{self, Control}, listing};

/// More than this is a huge page. Its first controls are enough, and the rest counts as unknown.
const MOST: i32 = 1500;
/// The address of a page stands this close to the top of the window.
const TOOLBAR: i32 = 200;
/// A page can make anything clickable. Larger things than this part of the window are its layout.
const LAYOUT: i64 = 6;
/// So are things that hold more controls than this.
const HOLDS: usize = 6;
/// The same for words. They only explain the controls.
const TEXTS: usize = 600;
/// What people click.
const CLICKED: [UIA_CONTROLTYPE_ID; 11] = [
    UIA_ButtonControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_MenuItemControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_TreeItemControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_EditControlTypeId,
    UIA_SplitButtonControlTypeId,
];
/// Where a page is scrolled to and how much of it is visible, in percent.
type Page = Option<(f64, f64)>;
/// Controls, their identity, whether they are on, and the words between them.
type Found = (Vec<Control>, Vec<u64>, Vec<Option<bool>>, Vec<listing::Words>, Page, listing::Drops);
/// A program that does not answer must not hold the thread for long.
const PATIENCE_MS: u32 = 800;

#[derive(Default)]
struct Board {
    /// Counts pictures. A list only counts for the newest one.
    wanted: u64,
    done: u64,
    window: usize,
    controls: Vec<Control>,
}

static BOARD: Mutex<Board> = Mutex::new(Board {
    wanted: 0,
    done: 0,
    window: 0,
    controls: Vec::new(),
});
static WAKE: Condvar = Condvar::new();

fn board() -> std::sync::MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|p| p.into_inner())
}

/// A new picture was taken: read the front window for it.
pub(super) fn look() {
    if !aim::wanted() {
        return;
    }
    static THREAD: OnceLock<bool> = OnceLock::new();
    let runs = *THREAD.get_or_init(|| {
        std::thread::Builder::new()
            .name("control-names".into())
            .spawn(work)
            .is_ok()
    });
    if runs {
        let mut board = board();
        board.wanted += 1;
        listing::asked();
        drop(board);
        WAKE.notify_one();
    }
}

/// The list for the newest picture, if it is ready and the same window is still in front.
pub(super) fn latest() -> Vec<Control> {
    let front = unsafe { GetForegroundWindow() }.0 as usize;
    let board = board();
    if board.done == board.wanted && board.window == front {
        board.controls.clone()
    } else {
        Vec::new()
    }
}

/// An open menu is a window of its own.
pub(super) fn in_front_at((x, y): (i32, i32)) -> bool {
    // Real pixels, like the pictures.
    let _pixels = PhysicalPixels::enter();
    unsafe {
        let there = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
        !there.is_invalid() && there == GetForegroundWindow()
    }
}

/// For the last look before a press. A program that hangs must not hold the mouse for long.
const LAST_LOOK: Duration = Duration::from_millis(250);
/// The words on a button are often a thing of their own inside it.
const INSIDE: usize = 5;

type Asked = (POINT, tokio::sync::oneshot::Sender<Option<Control>>);

/// What can be clicked at that pixel right now, in whichever window is there. When Windows does not
/// answer in time, the list for the newest picture has to do.
pub(super) async fn under((x, y): (i32, i32)) -> Option<Control> {
    static ASK: OnceLock<Option<std::sync::mpsc::Sender<Asked>>> = OnceLock::new();
    let ask = ASK.get_or_init(|| {
        let (send, asked) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("last-look".into()).spawn(|| last_looks(asked)).ok().map(|_| send)
    });
    let (reply, answer) = tokio::sync::oneshot::channel();
    if let Some(ask) = ask
        && ask.send((POINT { x, y }, reply)).is_ok()
        && let Ok(Ok(found)) = tokio::time::timeout(LAST_LOOK, answer).await
    {
        return found;
    }
    aim::on_top((x, y), &latest()).cloned()
}

fn last_looks(asked: std::sync::mpsc::Receiver<Asked>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Real pixels, like the pictures.
    let _pixels = PhysicalPixels::enter();
    let Ok(tools) = last_look_tools() else { return };
    for (point, reply) in asked {
        if !reply.is_closed() {
            let _ = reply.send(at_point(&tools, point));
        }
    }
}

type Tools = (IUIAutomation, IUIAutomationTreeWalker, IUIAutomationCacheRequest);

fn last_look_tools() -> Result<Tools> {
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(newer) = automation.cast::<IUIAutomation2>() {
            let _ = newer.SetConnectionTimeout(PATIENCE_MS);
            let _ = newer.SetTransactionTimeout(PATIENCE_MS);
        }
        let cache = automation.CreateCacheRequest()?;
        cache.AddProperty(UIA_NamePropertyId)?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_ControlTypePropertyId)?;
        cache.AddProperty(UIA_ProcessIdPropertyId)?;
        let walker = automation.RawViewWalker()?;
        Ok((automation, walker, cache))
    }
}

/// What is at that pixel inside one window.
unsafe fn within(
    window: HWND,
    point: POINT,
    automation: &IUIAutomation,
    cache: &IUIAutomationCacheRequest,
) -> Option<IUIAutomationElement> {
    use windows::Win32::{System::Variant::{VT_DISPATCH, VT_I4}, UI::WindowsAndMessaging::OBJID_CLIENT};
    unsafe {
        let mut found = std::ptr::null_mut();
        AccessibleObjectFromWindow(window, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut found).ok()?;
        let mut there = IAccessible::from_raw(found);
        let mut child = 0;
        // Some programs name the innermost thing at once, others one level at a time.
        for _ in 0..40 {
            let Ok(hit) = there.accHitTest(point.x, point.y) else { break };
            let hit = &hit.Anonymous.Anonymous;
            if hit.vt == VT_DISPATCH {
                match hit.Anonymous.pdispVal.as_ref().and_then(|next| next.cast::<IAccessible>().ok()) {
                    Some(next) if next != there => there = next,
                    _ => break,
                }
            } else {
                if hit.vt == VT_I4 {
                    child = hit.Anonymous.lVal;
                }
                break;
            }
        }
        automation.ElementFromIAccessibleBuildCache(&there, child, cache).ok()
    }
}

/// Presses what is at that pixel, if it still has that name. Once Windows was asked to press, this
/// says true, also without an answer: a second press could order something twice.
pub(super) async fn press((x, y): (i32, i32), name: String) -> bool {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let begun = asked.clone();
    // A button that opens a dialog may answer only when that is closed, so it gets its own thread.
    let thread = std::thread::Builder::new().name("press".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let _pixels = PhysicalPixels::enter();
        let pressed = last_look_tools().ok().and_then(|tools| found_at(&tools, POINT { x, y }))
            .filter(|(control, _)| control.name == name)
            .is_some_and(|(_, element)| unsafe { pressed(&element, &begun) });
        let _ = reply.send(pressed);
    });
    if thread.is_err() {
        return false;
    }
    match tokio::time::timeout(Duration::from_millis(u64::from(PATIENCE_MS)), answer).await {
        Ok(Ok(pressed)) => pressed,
        // Too late to begin now: the mouse does it.
        _ => asked.swap(true, std::sync::atomic::Ordering::SeqCst),
    }
}

/// `begun` is taken before the press, so that it happens either here or with the mouse.
unsafe fn pressed(element: &IUIAutomationElement, begun: &std::sync::atomic::AtomicBool) -> bool {
    let first = || !begun.swap(true, std::sync::atomic::Ordering::SeqCst);
    unsafe {
        if let Ok(button) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return first() && { let _ = button.Invoke(); true };
        }
        if let Ok(choice) = element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            return first() && { let _ = choice.Select(); true };
        }
        if let Ok(tick) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            return first() && { let _ = tick.Toggle(); true };
        }
    }
    false
}

fn at_point(tools: &Tools, point: POINT) -> Option<Control> {
    found_at(tools, point).map(|(control, _)| control)
}

fn found_at((automation, walker, cache): &Tools, point: POINT) -> Option<(Control, IUIAutomationElement)> {
    unsafe {
        // The window that gets the click.
        let inner = WindowFromPoint(point);
        let window = GetAncestor(inner, GA_ROOT);
        let mut owner = 0;
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, Some(&mut owner));
        // DeskPilot's own windows, and those that are nobody's business.
        if window.is_invalid() || owner == std::process::id() || super::shield::hides(window.0) {
            return None;
        }
        // Some programs lay a window over the whole screen that lets every click through. Automation
        // answers with that one, so then the right window is asked itself.
        let mut element = automation
            .ElementFromPointBuildCache(point, cache)
            .ok()
            .filter(|element| element.CachedProcessId().is_ok_and(|id| id as u32 == owner))
            .or_else(|| within(inner, point, automation, cache))?;
        for _ in 0..INSIDE {
            let kind = element.CachedControlType().ok()?;
            if [UIA_DocumentControlTypeId, UIA_WindowControlTypeId].contains(&kind) {
                return None;
            }
            let name = element.CachedName().map(|name| name.to_string()).unwrap_or_default();
            if CLICKED.contains(&kind) && !name.trim().is_empty() {
                let r = element.CachedBoundingRectangle().ok()?;
                let control = Control {
                    opens: false,
                    tick: [UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId].contains(&kind),
                    text: [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind),
                    name: name.chars().take(120).collect(),
                    bounds: Rect {
                        x: r.left,
                        y: r.top,
                        width: (r.right - r.left).max(0) as u32,
                        height: (r.bottom - r.top).max(0) as u32,
                    },
                };
                return Some((control, element));
            }
            element = walker.GetParentElementBuildCache(&element, cache).ok()?;
        }
        None
    }
}

/// Whether the front window was read since the newest picture, whatever came out of it.
pub(super) fn ready() -> bool {
    let board = board();
    board.done == board.wanted
}

fn work() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Real pixels, like the pictures.
    let _pixels = PhysicalPixels::enter();
    let reader = Reader::new();
    let mut awake: Vec<usize> = Vec::new();
    loop {
        let turn = {
            let mut board = board();
            while board.wanted == board.done {
                board = WAKE.wait(board).unwrap_or_else(|p| p.into_inner());
            }
            board.wanted
        };
        let window = unsafe { GetForegroundWindow() };
        let (controls, ids, states, texts, page, drops) = match &reader {
            // The names in a password manager are nobody's business, like its picture.
            Ok(reader) if !window.is_invalid() && !super::shield::hides(window.0) => {
                let first = reader.read(window).unwrap_or_default();
                if wakes_late(window) && !awake.contains(&(window.0 as usize)) {
                    awake.push(window.0 as usize);
                    listing::waking(true);
                    grown(first, |list| list.0.len(), || reader.read(window).unwrap_or_default())
                } else {
                    first
                }
            }
            _ => Default::default(),
        };
        let mut board = board();
        board.done = turn;
        board.window = window.0 as usize;
        if board.wanted == turn {
            listing::page(page);
            listing::drops(drops);
            listing::read_with(&controls, &ids, &states, &texts);
        }
        board.controls = controls;
        drop(board);
        listing::waking(false);
        // Only pictures and clicks ask, so a short rest is enough. A click may be waiting for the next list.
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Browsers, and programs built from one, name the things on a page only after somebody has asked.
/// The first list then holds the window's own buttons at best.
fn wakes_late(window: HWND) -> bool {
    ["Chrome_WidgetWin_1", "MozillaWindowClass"].contains(&class(window).as_str())
}

/// Reads again until the list has grown and stopped growing, or does not grow at all.
fn grown<T>(first: T, size: impl Fn(&T) -> usize, mut read: impl FnMut() -> T) -> T {
    let start = std::time::Instant::now();
    let (mut list, mut grew) = (first, false);
    while start.elapsed() < Duration::from_millis(if grew { 1300 } else { 800 }) {
        std::thread::sleep(Duration::from_millis(150));
        let next = read();
        let more = size(&next) > size(&list);
        if !more && grew {
            return next;
        }
        grew |= more;
        list = next;
    }
    list
}

fn class(window: HWND) -> String {
    let mut class = [0u16; 32];
    let length = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
    String::from_utf16_lossy(&class[..length])
}

struct Reader {
    automation: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    /// Also what fields contain. A browser then hands over the address of every link, which takes time.
    addresses: IUIAutomationCacheRequest,
    /// The window and title at the last look at the address, and when that was.
    looked: std::cell::RefCell<Option<(isize, String, std::time::Instant)>>,
    filter: IUIAutomationCondition,
}

impl Reader {
    fn new() -> Result<Self> {
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(newer) = automation.cast::<IUIAutomation2>() {
                let _ = newer.SetConnectionTimeout(PATIENCE_MS);
                let _ = newer.SetTransactionTimeout(PATIENCE_MS);
            }
            let request = || -> Result<IUIAutomationCacheRequest> {
                let cache = automation.CreateCacheRequest()?;
                cache.AddProperty(UIA_NamePropertyId)?;
                cache.AddProperty(UIA_RuntimeIdPropertyId)?;
                cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
                cache.AddProperty(UIA_ControlTypePropertyId)?;
                cache.AddProperty(UIA_ToggleToggleStatePropertyId)?;
                cache.AddProperty(UIA_IsInvokePatternAvailablePropertyId)?;
                cache.AddProperty(UIA_SelectionItemIsSelectedPropertyId)?;
                cache.AddProperty(UIA_IsEnabledPropertyId)?;
                cache.SetAutomationElementMode(AutomationElementMode_None)?;
                cache.AddProperty(UIA_ScrollVerticallyScrollablePropertyId)?;
                cache.AddProperty(UIA_ScrollVerticalScrollPercentPropertyId)?;
                cache.AddProperty(UIA_ScrollVerticalViewSizePropertyId)?;
                for property in [UIA_RangeValueValuePropertyId, UIA_RangeValueMinimumPropertyId, UIA_RangeValueMaximumPropertyId] {
                    cache.AddProperty(property)?;
                }
                Ok(cache)
            };
            let (cache, addresses) = (request()?, request()?);
            addresses.AddProperty(UIA_ValueValuePropertyId)?;
            let mut kinds: Vec<_> = CLICKED
                .iter()
                .chain([&UIA_TextControlTypeId, &UIA_SliderControlTypeId])
                .map(|kind| {
                    automation
                        .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into())
                        .map(Some)
                })
                .collect::<Result<_>>()?;
            kinds.push(Some(automation.CreatePropertyCondition(UIA_IsInvokePatternAvailablePropertyId, &true.into())?));
            kinds.push(Some(automation.CreatePropertyCondition(
                UIA_ScrollVerticallyScrollablePropertyId,
                &true.into(),
            )?));
            let kinds = automation.CreateOrConditionFromNativeArray(&kinds)?;
            let shown =
                automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
            let filter = automation.CreateAndCondition(&kinds, &shown)?;
            Ok(Self {
                automation,
                cache,
                addresses,
                looked: Default::default(),
                filter,
            })
        }
    }

    /// Another page has another title nearly always. The rest is found a little later.
    fn address_is_due(&self, window: HWND) -> bool {
        const AGAIN: Duration = Duration::from_secs(3);
        let mut title = [0u16; 256];
        let length = unsafe { GetWindowTextW(window, &mut title) }.max(0) as usize;
        let title = String::from_utf16_lossy(&title[..length]);
        let mut looked = self.looked.borrow_mut();
        let same = looked.as_ref().is_some_and(|(at, old, when)| {
            *at == window.0 as isize && *old == title && when.elapsed() < AGAIN
        });
        if !same {
            *looked = Some((window.0 as isize, title, std::time::Instant::now()));
        }
        !same
    }

    /// The controls, and for each a number that stays the same when it moves.
    fn read(&self, window: HWND) -> Result<Found> {
        unsafe {
            let top = self.automation.ElementFromHandle(window)?;
            let files = holds_files(window);
            let browser_like = wakes_late(window);
            let browser = browser_like && self.address_is_due(window);
            let cache = if browser { &self.addresses } else { &self.cache };
            let found = top.FindAllBuildCache(TreeScope_Descendants, &self.filter, cache)?;
            let edge = top.CurrentBoundingRectangle().map(|r| r.top).unwrap_or_default();
            let mut site = None;
            // Start and Search count as switches to Windows. "Start [off]" would only confuse.
            let bar = class(window) == "Shell_TrayWnd";
            let (mut controls, mut ids, mut states, mut texts, mut page, mut drops) = Found::default();
            let mut entries: Vec<usize> = Vec::new();
            let mut lists: Vec<Rect> = Vec::new();
            let mut loose: Vec<(Control, u64)> = Vec::new();
            let mut boxes: Vec<usize> = Vec::new();
            let mut sliders: Vec<(Rect, String, [f64; 3], u64)> = Vec::new();
            let whole = top.CurrentBoundingRectangle().map_or(0, |r| i64::from(r.right - r.left) * i64::from(r.bottom - r.top));
            let mut largest = 0;
            let mut scrolls: Vec<(Rect, (f64, f64))> = Vec::new();
            for i in 0..found.Length()?.min(MOST + TEXTS as i32) {
                let Ok(element) = found.GetElement(i) else {
                    continue;
                };
                let (Ok(name), Ok(r)) = (element.CachedName(), element.CachedBoundingRectangle())
                else {
                    continue;
                };
                let (width, height) = (r.right - r.left, r.bottom - r.top);
                if width < 4 || height < 4 {
                    continue;
                }
                let kind = element.CachedControlType();
                if kind.as_ref().is_ok_and(|kind| *kind == UIA_TextControlTypeId) {
                    let text = name.to_string();
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() && texts.len() < TEXTS {
                        texts.push((
                            text.chars().take(80).collect(),
                            Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 },
                        ));
                    }
                    continue;
                }
                if kind.as_ref().is_ok_and(|kind| *kind == UIA_SliderControlTypeId) {
                    let bounds = Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 };
                    if let Some(range) = range(&element) && sliders.len() < SLIDERS {
                        sliders.push((bounds, name.to_string(), range, identity(&element)));
                    }
                    continue;
                }
                let area = i64::from(width) * i64::from(height);
                let known = kind.as_ref().is_ok_and(|kind| CLICKED.contains(kind));
                if browser_like && !known && area * LAYOUT < whole && loose.len() < MOST as usize && invokes(&element) {
                    let bounds = Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 };
                    loose.push((Control { opens: false, tick: false, text: false, name: name.to_string().chars().take(120).collect(), bounds }, identity(&element)));
                }
                if let Some(part) = part(&element) {
                    if area > largest {
                        largest = area;
                        page = Some(part);
                    }
                    scrolls.push((Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 }, part));
                }
                if !kind.as_ref().is_ok_and(|kind| CLICKED.contains(kind)) || controls.len() == MOST as usize {
                    continue;
                }
                if browser
                    && site.is_none()
                    && r.top - edge < TOOLBAR
                    && kind.as_ref().is_ok_and(|kind| *kind == UIA_EditControlTypeId)
                    && let Ok(value) = element.GetCachedPropertyValue(UIA_ValueValuePropertyId)
                {
                    site = crate::desktop::site::host(&value.to_string());
                }
                if kind.as_ref().is_ok_and(|kind| *kind == UIA_ListItemControlTypeId) {
                    entries.push(controls.len());
                }
                if kind.as_ref().is_ok_and(|kind| *kind == UIA_ComboBoxControlTypeId) {
                    lists.push(Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 });
                }
                if name.is_empty() && kind.as_ref().is_ok_and(|kind| [UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId].contains(kind)) {
                    boxes.push(controls.len());
                }
                if !enabled(&element) {
                    drops.locked.push(Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 });
                }
                ids.push(identity(&element));
                states.push(kind.as_ref().ok().filter(|_| !bar).and_then(|kind| state(&element, *kind)));
                controls.push(Control {
                    tick: kind.as_ref().is_ok_and(|kind| [UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId].contains(kind)),
                    opens: files && kind.as_ref().is_ok_and(|kind| *kind == UIA_ListItemControlTypeId),
                    // A search field with suggestions is a combo box to Windows.
                    text: kind.is_ok_and(|kind| {
                        [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind)
                    }),
                    name: name.to_string().chars().take(120).collect(),
                    bounds: Rect {
                        x: r.left,
                        y: r.top,
                        width: width as u32,
                        height: height as u32,
                    },
                });
            }
            // The largest is the page itself.
            drops.inner = scrolls.into_iter().filter(|(at, _)| at.height >= 40 && i64::from(at.width) * i64::from(at.height) < largest).collect();
            for index in boxes {
                controls[index].name = format!("box: {}", beside(&controls[index].bounds, &texts));
            }
            if !lists.is_empty() {
                drops.lists = self.chosen(&top)?;
                let hidden = out_of_sight(window, &controls, &entries, &lists);
                for index in hidden.into_iter().rev() {
                    drops.hidden.insert(0, controls.remove(index).name);
                    ids.remove(index);
                    states.remove(index);
                }
            }
            for (control, id) in made_clickable(&controls, loose, &texts) {
                if controls.len() < MOST as usize {
                    controls.push(control);
                    ids.push(id);
                    states.push(None);
                }
            }
            for (bounds, name, range, id) in sliders {
                if controls.len() < MOST as usize && let Some(control) = slider(&bounds, &name, range, &texts) {
                    controls.push(control);
                    ids.push(id);
                    states.push(None);
                }
            }
            if browser && site.is_none() {
                // Not there yet: look again with the next list.
                *self.looked.borrow_mut() = None;
            }
            if browser || !wakes_late(window) {
                crate::desktop::site::at(site);
            }
            Ok((controls, ids, states, texts, page, drops))
        }
    }

    /// The drop-down lists and what they are set to. A field with suggestions, where any text can be
    /// written, is none.
    unsafe fn chosen(&self, top: &IUIAutomationElement) -> Result<Vec<(Rect, String)>> {
        unsafe {
            let is = |property, value: bool| self.automation.CreatePropertyCondition(property, &value.into());
            let kind = self.automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ComboBoxControlTypeId.0.into())?;
            let shown = self.automation.CreateAndCondition(&kind, &is(UIA_IsOffscreenPropertyId, false)?)?;
            let filter = self.automation.CreateAndCondition(&shown, &is(UIA_IsTextPatternAvailablePropertyId, false)?)?;
            let found = top.FindAllBuildCache(TreeScope_Descendants, &filter, &self.addresses)?;
            Ok((0..found.Length()?)
                .filter_map(|i| {
                    let element = found.GetElement(i).ok()?;
                    let r = element.CachedBoundingRectangle().ok()?;
                    let value = element.GetCachedPropertyValue(UIA_ValueValuePropertyId).map(|value| value.to_string()).unwrap_or_default();
                    Some((Rect { x: r.left, y: r.top, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32 }, value))
                })
                .collect())
        }
    }
}

unsafe fn invokes(element: &IUIAutomationElement) -> bool {
    unsafe { element.GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId) }.is_ok_and(|value| bool::try_from(&value).unwrap_or(false))
}

/// Not only a sign such as a star.
fn speaks(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn within_of(outer: &Rect, inner: &Rect) -> bool {
    aim::contains(outer, aim::center(inner))
}

/// The words in the line of a box that has no name of its own, up to the third.
fn beside(bounds: &Rect, texts: &[listing::Words]) -> String {
    const FAR: i32 = 400;
    let (right, slack) = (bounds.x + bounds.width as i32, bounds.height as i32 / 2);
    let mut near: Vec<_> = texts
        .iter()
        .filter(|(text, at)| {
            if !speaks(text) {
                return false;
            }
            let middle = at.y + at.height as i32 / 2;
            at.x >= right - 4 && at.x - right < FAR && middle >= bounds.y - slack && middle <= bounds.y + bounds.height as i32 + slack
        })
        .collect();
    near.sort_by_key(|(_, at)| (at.x - right).max(0) + (at.y + at.height as i32 / 2 - bounds.y - bounds.height as i32 / 2).abs());
    near.truncate(3);
    near.sort_by_key(|(_, at)| (at.y / 8, at.x));
    near.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(", ")
}

const NO_WORDS: &str = "(clickable, without words)";
const SLIDERS: usize = 40;

/// What a slider is set to, its least and its most. None for one that does not tell.
fn range(element: &IUIAutomationElement) -> Option<[f64; 3]> {
    let number = |id| f64::try_from(&unsafe { element.GetCachedPropertyValueEx(id, true) }.ok()?).ok().filter(|n| n.is_finite());
    let range = [number(UIA_RangeValueValuePropertyId)?, number(UIA_RangeValueMinimumPropertyId)?, number(UIA_RangeValueMaximumPropertyId)?];
    (range[1] < range[2]).then_some(range)
}

/// A slider is clicked at its handle: anywhere else, the click would change it.
fn slider(bounds: &Rect, name: &str, [now, least, most]: [f64; 3], texts: &[listing::Words]) -> Option<Control> {
    let (long, short) = (bounds.width.max(bounds.height), bounds.width.min(bounds.height));
    let share = ((now - least) / (most - least)).clamp(0.0, 1.0);
    // Some pages call only the handle a slider.
    let at = if long * 2 < short * 5 {
        *bounds
    } else {
        let way = (f64::from(long - short) * if bounds.width >= bounds.height { share } else { 1.0 - share }).round() as i32;
        let (x, y) = if bounds.width >= bounds.height { (bounds.x + way, bounds.y) } else { (bounds.x, bounds.y + way) };
        Rect { x, y, width: short, height: short }
    };
    let number = |n: f64| format!("{}", (n * 100.0).round() / 100.0);
    let label = if speaks(name) { name.trim().to_owned() } else { before(bounds, texts) };
    let label = if label.is_empty() { label } else { format!(": {label}") };
    let name = format!("{}{} ({} to {}){label}", listing::SLIDER, number(now), number(least), number(most));
    Some(Control { opens: false, tick: false, text: false, name: name.chars().take(120).collect(), bounds: at })
}

/// The words left of a slider in its line, or right above it.
fn before(bounds: &Rect, texts: &[listing::Words]) -> String {
    // Across a wide page on a screen with many pixels. Nearer words in the line go first anyway.
    const FAR: i32 = 2400;
    let middle = |r: &Rect| r.y + r.height as i32 / 2;
    let slack = (bounds.height as i32).max(28);
    let line: Vec<_> = texts
        .iter()
        .filter(|(text, at)| speaks(text) && at.x + at.width as i32 <= bounds.x + 4 && bounds.x - at.x < FAR && (middle(at) - middle(bounds)).abs() <= slack)
        .collect();
    // The nearest words may be the small print under a heading: that one stands above them.
    let nearest = line.iter().max_by_key(|(_, at)| at.x + at.width as i32).map(|(_, at)| at.x);
    let left = line.iter().filter(|(_, at)| nearest.is_some_and(|x| (at.x - x).abs() < 8)).min_by_key(|(_, at)| at.y).copied();
    let above = || {
        texts
            .iter()
            .filter(|(text, at)| speaks(text) && at.y < bounds.y && bounds.y - at.y - at.height as i32 <= 40 && at.x < bounds.x + bounds.width as i32 && at.x + at.width as i32 > bounds.x)
            .max_by_key(|(_, at)| at.y)
    };
    left.or_else(above).map(|(text, _)| text.clone()).unwrap_or_default()
}

/// Rows, tiles and words that a page made clickable without a button or a link. Windows knows that
/// they can be pressed, but not as what. Their name is what is written in them.
fn made_clickable(controls: &[Control], mut loose: Vec<(Control, u64)>, texts: &[listing::Words]) -> Vec<(Control, u64)> {
    let area = |bounds: &Rect| i64::from(bounds.width) * i64::from(bounds.height);
    // Inside a button or link its words count as clickable too, and around several controls it is layout.
    loose.retain(|(one, _)| {
        // And where something else lies over its middle, such as a bar above a list, a click would hit that.
        !controls.iter().any(|control| within_of(&control.bounds, &one.bounds))
            && controls.iter().filter(|control| within_of(&one.bounds, &control.bounds)).count() <= HOLDS
    });
    loose.sort_by_key(|(one, _)| std::cmp::Reverse(area(&one.bounds)));
    let mut kept: Vec<(Control, u64)> = Vec::new();
    for (mut one, id) in loose {
        if one.name.trim().is_empty() {
            let inside: Vec<_> = texts.iter().filter(|(_, at)| within_of(&one.bounds, at)).collect();
            let plain = !inside.iter().any(|(text, _)| speaks(text));
            one.name = inside.iter().filter(|(text, _)| plain || speaks(text)).take(4).map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(", ");
        }
        if one.name.trim().is_empty() {
            // A dot on a picture, a cross or an icon. Larger ones without words are a background.
            const SIGN: std::ops::RangeInclusive<u32> = 6..=120;
            if !SIGN.contains(&one.bounds.width) || !SIGN.contains(&one.bounds.height) {
                continue;
            }
            one.name = NO_WORDS.into();
            // A switch that a page drew itself stands at the end of the line that says what it is for.
            if one.bounds.width * 10 > one.bounds.height * 13 {
                let label = before(&one.bounds, texts);
                if !label.is_empty() {
                    one.name += &format!(": {label}");
                }
            }
        }
        // The words of a row are the row. Something else in it, such as a star or a cross, is not.
        let words = texts.iter().any(|(text, at)| *at == one.bounds && speaks(text));
        if words && kept.iter().any(|(outer, _)| within_of(&outer.bounds, &one.bounds)) {
            continue;
        }
        kept.push((one, id));
    }
    kept.sort_by_key(|(one, _)| (one.bounds.y, one.bounds.x));
    kept
}

/// Which entries of an open drop-down list are not in its visible part. Windows gives them a place
/// all the same, above or below the list, and a click there hits something else.
fn out_of_sight(window: HWND, controls: &[Control], entries: &[usize], lists: &[Rect]) -> Vec<usize> {
    let owner = |window: HWND| {
        let mut process = 0;
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, Some(&mut process)) };
        process
    };
    let own = owner(window);
    let open = entries.iter().find_map(|index| {
        let (x, y) = aim::center(&controls[*index].bounds);
        let there = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        if there.is_invalid() || there == window || owner(there) != own {
            return None;
        }
        let mut r = windows_sys::Win32::Foundation::RECT::default();
        (unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(there.0, &mut r) } != 0).then(|| Rect {
            x: r.left,
            y: r.top,
            width: (r.right - r.left).max(0) as u32,
            height: (r.bottom - r.top).max(0) as u32,
        })
    });
    open.map_or(Vec::new(), |open| beyond(controls, entries, lists, open))
}

/// `open` is the window of the open list. It touches the list that it belongs to; a menu that
/// lies over a page with lists of its own does not.
fn beyond(controls: &[Control], entries: &[usize], lists: &[Rect], open: Rect) -> Vec<usize> {
    const NEAR: i32 = 24;
    let (right, bottom) = (open.x + open.width as i32, open.y + open.height as i32);
    let touches = |list: &Rect| {
        let below = (open.y - list.y - list.height as i32).abs() <= NEAR;
        let above = (list.y - bottom).abs() <= NEAR;
        (below || above) && list.x < right && list.x + list.width as i32 > open.x
    };
    if !lists.iter().any(touches) {
        return Vec::new();
    }
    entries
        .iter()
        .copied()
        .filter(|index| {
            let (x, y) = aim::center(&controls[*index].bounds);
            (open.x..right).contains(&x) && !(open.y..bottom).contains(&y) && controls[*index].bounds.width * 2 > open.width
        })
        .collect()
}

/// Whether the entries of this window's lists open with a double click: the desktop and File
/// Explorer, unless Windows is set to open them with one.
fn holds_files(window: HWND) -> bool {
    if !["Progman", "WorkerW", "CabinetWClass"].contains(&class(window).as_str()) {
        return false;
    }
    use windows_sys::Win32::UI::Shell::{SHELLSTATEA, SHGetSetSettings, SSF_DOUBLECLICKINWEBVIEW};
    const DOUBLE_CLICK: i32 = 0x20;
    let mut state: SHELLSTATEA = unsafe { std::mem::zeroed() };
    unsafe { SHGetSetSettings(&mut state, SSF_DOUBLECLICKINWEBVIEW, 0) };
    // The structure is packed.
    let flags = state._bitfield1;
    flags & DOUBLE_CLICK != 0
}

/// Of something that can be scrolled up and down.
fn part(element: &IUIAutomationElement) -> Page {
    let read = |id| unsafe { element.GetCachedPropertyValue(id) }.ok();
    if !bool::try_from(&read(UIA_ScrollVerticallyScrollablePropertyId)?).ok()? {
        return None;
    }
    let number = |id| f64::try_from(&read(id)?).ok();
    Some((number(UIA_ScrollVerticalScrollPercentPropertyId)?, number(UIA_ScrollVerticalViewSizePropertyId)?))
}

/// A program that does not tell has it switched on.
fn enabled(element: &IUIAutomationElement) -> bool {
    unsafe { element.GetCachedPropertyValue(UIA_IsEnabledPropertyId) }.ok().and_then(|value| bool::try_from(&value).ok()).unwrap_or(true)
}

/// Whether a switch, tick box or round button is on, where the program tells.
fn state(element: &IUIAutomationElement, kind: UIA_CONTROLTYPE_ID) -> Option<bool> {
    let round = kind == UIA_RadioButtonControlTypeId;
    if !round && ![UIA_CheckBoxControlTypeId, UIA_ButtonControlTypeId].contains(&kind) {
        return None;
    }
    let property = if round { UIA_SelectionItemIsSelectedPropertyId } else { UIA_ToggleToggleStatePropertyId };
    // Without this, a plain button would have the usual value of a switch.
    let value = unsafe { element.GetCachedPropertyValueEx(property, true) }.ok()?;
    if round {
        return bool::try_from(&value).ok();
    }
    match i32::try_from(&value).ok()? {
        0 => Some(false),
        1 => Some(true),
        // Neither: a box for a group that is partly ticked.
        _ => None,
    }
}

/// 0 for a program that gives its controls no identity.
fn identity(element: &IUIAutomationElement) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let (mut parts, mut count) = ([0i32; 32], 0u32);
    let read = unsafe {
        element.GetCachedPropertyValue(UIA_RuntimeIdPropertyId).and_then(|value| {
            windows::Win32::System::Variant::VariantToInt32Array(&value, &mut parts, &mut count)
        })
    };
    if read.is_err() || count == 0 {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    parts[..(count as usize).min(parts.len())].hash(&mut hasher);
    hasher.finish() | 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks about 60 places of whatever is on the screen. Moves nothing and tells no names.
    #[tokio::test]
    #[ignore = "looks at the real screen"]
    async fn the_last_look_is_quick() {
        let _pixels = PhysicalPixels::enter();
        let (mut times, mut named) = (vec![], 0);
        for i in 0..60 {
            let start = std::time::Instant::now();
            named += u32::from(under((60 + i % 10 * 120, 20 + i / 10 * 130)).await.is_some());
            times.push(start.elapsed().as_micros());
        }
        let first = times[0];
        times.sort();
        println!("first {first} us, middle {} us, slowest {} us, {named} of 60 are controls", times[30], times[59]);
        if let Some((x, y)) = std::env::var("AT").ok().as_deref().and_then(|at| at.split_once(',')) {
            println!("there: {:?}", under((x.parse().unwrap(), y.parse().unwrap())).await.map(|c| c.name));
        }
        assert!(times[30] < 100_000);
    }

    #[test]
    fn what_a_page_made_clickable_gets_a_number_and_a_name() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let control = |name: &str, bounds| Control { name: name.into(), bounds, text: false, opens: false, tick: false };
        let words = |text: &str, bounds| (text.to_owned(), bounds);
        // A row with a box, a star and two lines, a button with its words, and a wrapper of it all.
        let texts = [
            words("City Museum", at(80, 100, 90, 20)),
            words("What is on", at(80, 122, 90, 20)),
            words("\u{2606}", at(50, 110, 16, 16)),
            words("Next row", at(80, 160, 90, 20)),
            words("Reply", at(610, 104, 40, 16)),
        ];
        let (tick, button) = (at(20, 110, 18, 18), at(600, 100, 60, 24));
        let named = [control("box", tick), control("Reply", button)];
        let loose = vec![
            (control("", at(10, 96, 300, 50)), 1),
            (control("City Museum", at(80, 100, 90, 20)), 2),
            (control("\u{2606}", at(50, 110, 16, 16)), 3),
            (control("Reply", at(610, 104, 40, 16)), 4),
            (control("", at(400, 300, 20, 20)), 5),
            (control("", at(400, 400, 300, 20)), 6),
            (control("Under the bar", at(500, 90, 260, 44)), 7),
        ];
        let found = made_clickable(&named, loose, &texts);
        let names: Vec<_> = found.iter().map(|(one, id)| (one.name.as_str(), *id)).collect();
        assert_eq!(names, [("City Museum, What is on", 1), ("\u{2606}", 3), (NO_WORDS, 5)]);
        assert_eq!(beside(&tick, &texts), "City Museum, What is on");
        let switch = made_clickable(&named, vec![(control("", at(1500, 160, 44, 22)), 8), (control("", at(700, 200, 22, 22)), 9)], &texts);
        assert_eq!(switch.iter().map(|(one, _)| one.name.clone()).collect::<Vec<_>>(), [format!("{NO_WORDS}: Next row"), NO_WORDS.to_owned()]);
        let many: Vec<_> = (0..9).map(|i| control("a", at(10, i * 30, 20, 20))).collect();
        assert!(made_clickable(&many, vec![(control("", at(0, 0, 400, 400)), 1)], &texts).is_empty());
    }

    #[test]
    fn a_slider_is_named_by_its_value_and_clicked_at_its_handle() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let words = |text: &str, bounds| (text.to_owned(), bounds);
        let texts = [words("Volume", at(300, 190, 60, 20)), words("Applies to this computer only.", at(300, 212, 200, 16)), words("35%", at(870, 196, 30, 20)), words("Balance", at(300, 260, 60, 20))];
        let found = slider(&at(600, 200, 240, 16), "", [35.0, 0.0, 100.0], &texts).unwrap();
        assert_eq!((found.name.as_str(), found.bounds), ("slider at 35 (0 to 100): Volume", at(678, 200, 16, 16)));
        let end = |now| slider(&at(600, 200, 240, 16), "Loudness", [now, 0.0, 1.0], &[]).unwrap();
        assert_eq!((end(0.0).bounds.x, end(1.0).bounds.x, end(7.0).bounds.x), (600, 824, 824));
        assert_eq!(end(0.255).name, "slider at 0.26 (0 to 1): Loudness");
        // Upright, more is further up. A slider that is only its handle stays where it is.
        assert_eq!(slider(&at(50, 100, 20, 220), "", [100.0, 0.0, 100.0], &[]).unwrap().bounds, at(50, 100, 20, 20));
        let handle = slider(&at(50, 100, 20, 20), "", [10.0, 0.0, 100.0], &[]).unwrap();
        assert_eq!((handle.name.as_str(), handle.bounds), ("slider at 10 (0 to 100)", at(50, 100, 20, 20)));
    }

    #[test]
    fn entries_out_of_sight_are_not_offered() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let control = |bounds| Control { name: "x".into(), bounds, text: false, opens: false, tick: false };
        // The list opened upwards over its field at 500. Its window ends there, its entries do not.
        let all: Vec<_> = (0..20).map(|i| control(at(100, 200 + i * 30, 80, 30))).collect();
        let entries: Vec<usize> = (0..20).collect();
        let field = at(100, 500, 80, 40);
        assert_eq!(beyond(&all, &entries, &[field], at(100, 200, 90, 300)), (10..20).collect::<Vec<_>>());
        // A menu somewhere else over a page with a list of things.
        assert!(beyond(&all, &entries, &[at(600, 20, 80, 40)], at(100, 200, 90, 300)).is_empty());
        // Things on the page beside the open list.
        assert!(beyond(&[control(at(400, 700, 80, 30))], &[0], &[field], at(100, 200, 90, 300)).is_empty());
    }

    #[test]
    fn a_list_that_grows_is_waited_for() {
        let run = |sizes: &[usize]| {
            let (mut rest, mut reads) = (sizes.iter().copied(), 0);
            let last = *sizes.last().unwrap();
            let got = grown(rest.next().unwrap(), |n| *n, || {
                reads += 1;
                rest.next().unwrap_or(last)
            });
            (got, reads)
        };
        assert_eq!(run(&[1, 1, 9, 15, 15, 99]), (15, 4));
        // It was awake already: a few looks, then on.
        let (got, reads) = run(&[40]);
        assert!(got == 40 && (2..=6).contains(&reads), "{reads}");
    }

    /// Reads the real front window. Run by hand: it needs a desktop. Prints counts, no names.
    #[test]
    #[ignore = "needs a desktop"]
    fn reading_the_front_window_is_quick() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let _pixels = PhysicalPixels::enter().unwrap();
        let reader = Reader::new().unwrap();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let (list, ids, states, texts, page, drops) = reader.read(unsafe { GetForegroundWindow() }).unwrap();
            println!("{} words, page {page:?}", texts.len());
            // Only for the practice pages of ours: DESKPILOT_NAMES=1 prints what the model would get.
            if std::env::var_os("DESKPILOT_NAMES").is_some() {
                listing::set_on(true);
                listing::asked();
                listing::page(page);
                println!("{} drop-down lists, {} entries out of sight", drops.lists.len(), drops.hidden.len());
                listing::drops(drops);
                listing::read_with(&list, &ids, &states, &texts);
                let screen = Rect { x: 0, y: 0, width: 4000, height: 3000 };
                let all = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                println!("{}", all.block_on(listing::text(screen)).unwrap_or_default());
                listing::set_on(false);
                // A browser names its page only after the first question.
                std::thread::sleep(Duration::from_millis(1500));
            }
            println!("{} on, {} off", states.iter().filter(|s| **s == Some(true)).count(), states.iter().filter(|s| **s == Some(false)).count());
            println!("{} with an identity", ids.iter().filter(|id| **id != 0).count());
            println!(
                "{} controls in {} ms",
                list.len(),
                start.elapsed().as_millis()
            );
            // Same pixels as the pictures, also when Windows enlarges everything.
            let mut r = windows_sys::Win32::Foundation::RECT::default();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(
                    GetForegroundWindow().0,
                    &mut r,
                )
            };
            let inside = |c: &&Control| {
                let (x, y) = (
                    c.bounds.x + c.bounds.width as i32 / 2,
                    c.bounds.y + c.bounds.height as i32 / 2,
                );
                (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
            };
            let right = list
                .iter()
                .map(|c| c.bounds.x + c.bounds.width as i32)
                .max()
                .unwrap_or(0);
            println!(
                "{} inside {}..{}, rightmost edge {right}",
                list.iter().filter(inside).count(),
                r.left,
                r.right
            );
        }
    }
}
