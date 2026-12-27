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
use crate::desktop::{aim::{self, Control}, listing, shape::*, sight::{Part, Sight, Thing}};

/// More than this is a huge page. Its first controls are enough, and the rest counts as unknown.
const MOST: i32 = 1500;
/// The address of a page stands this close to the top of the window.
const TOOLBAR: i32 = 200;
/// A page can make anything clickable. Larger things than this part of the window are its layout.
const LAYOUT: i64 = 6;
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
/// Letters of one text, when the AI reads the words themselves.
const PARAGRAPH: usize = 700;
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

enum Asked {
    Under(POINT, tokio::sync::oneshot::Sender<Option<Control>>),
    Thing(POINT, tokio::sync::oneshot::Sender<Option<Thing>>),
    Sight(Vec<(i32, i32)>, tokio::sync::oneshot::Sender<Option<Sight>>),
    List(String, tokio::sync::oneshot::Sender<bool>),
    TextBox(tokio::sync::oneshot::Sender<std::result::Result<Field, &'static str>>),
    Slider(tokio::sync::oneshot::Sender<Option<(Rect, [f64; 3], u64)>>),
}

/// Asks the thread that does nothing else. None: no answer in time.
async fn last_look<T>(asked: impl FnOnce(tokio::sync::oneshot::Sender<T>) -> Asked) -> Option<T> {
    look_within(LAST_LOOK, asked).await
}

async fn look_within<T>(patience: Duration, asked: impl FnOnce(tokio::sync::oneshot::Sender<T>) -> Asked) -> Option<T> {
    static ASK: OnceLock<Option<std::sync::mpsc::Sender<Asked>>> = OnceLock::new();
    let ask = ASK.get_or_init(|| {
        let (send, asked) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("last-look".into()).spawn(|| last_looks(asked)).ok().map(|_| send)
    });
    let (reply, answer) = tokio::sync::oneshot::channel();
    ask.as_ref()?.send(asked(reply)).ok()?;
    tokio::time::timeout(patience, answer).await.ok()?.ok()
}

/// What can be clicked at that pixel right now, in whichever window is there. When Windows does not
/// answer in time, the list for the newest picture has to do.
pub(super) async fn under((x, y): (i32, i32)) -> Option<Control> {
    match last_look(|reply| Asked::Under(POINT { x, y }, reply)).await {
        Some(found) => found,
        None => aim::on_top((x, y), &latest()).cloned(),
    }
}

/// The same with its identity, only from Windows itself and only from right now.
pub(super) async fn thing((x, y): (i32, i32)) -> Option<Thing> {
    last_look(|reply| Asked::Thing(POINT { x, y }, reply)).await.flatten()
}

/// Everything that can be read in the browser window in front. A question to the user is open or has
/// just been answered, so there is time for a large page.
pub(super) async fn sight(points: Vec<(i32, i32)>) -> Option<Sight> {
    const LARGE_PAGE: Duration = Duration::from_millis(1500);
    let start = std::time::Instant::now();
    let sight = look_within(LARGE_PAGE, |reply| Asked::Sight(points, reply)).await.flatten();
    crate::diary::note(match &sight {
        Some(sight) => format!("Read {} things in the window in front in {} ms, for the question to the user.", sight.parts.len(), start.elapsed().as_millis()),
        None => "The words in the window in front cannot be read, so for the question to the user its picture counts.".into(),
    });
    sight
}

/// Whether an open drop-down list has the keyboard right now, at the entry that begins with what
/// was typed. No answer is a no.
pub(super) async fn list_open(typed: String) -> bool {
    /// For the list to go to the entry.
    const AGAIN: Duration = Duration::from_millis(100);
    let look = |typed| last_look(|reply| Asked::List(typed, reply));
    if look(typed.clone()).await == Some(true) {
        return true;
    }
    tokio::time::sleep(AGAIN).await;
    look(typed).await == Some(true)
}

/// A text box: which one it is, where, and in which window.
type Field = (u64, Rect, usize);

/// The one in which Delete was allowed last.
static FIELD: Mutex<Option<Field>> = Mutex::new(None);

/// Whether Delete can only take away text at this moment. No answer is a no.
pub(super) async fn in_text_box() -> bool {
    let field = last_look(Asked::TextBox).await.unwrap_or(Err("Windows did not answer in time"));
    *FIELD.lock().unwrap_or_else(|p| p.into_inner()) = field.ok();
    crate::diary::note(match field {
        Ok(_) => "The keyboard is in a text field, so this key only takes text away.".into(),
        Err(why) => format!("This key may take away more than text, so far as the keyboard goes: {why}."),
    });
    field.is_ok()
}

/// Right before the key goes down. True as well when it was not allowed because of a text box.
pub(super) async fn still_in_text_box() -> bool {
    let Some(field) = FIELD.lock().unwrap_or_else(|p| p.into_inner()).take() else { return true };
    last_look(Asked::TextBox).await.is_some_and(|now| now.is_ok_and(|now| {
        // A box may grow or move a little while something is typed. Without an identity its place counts.
        now.2 == field.2 && now.0 == field.0 && (field.0 != 0 || now.1 == field.1)
    }))
}

/// The slider that the arrow keys go to right now.
pub(super) async fn slider_in_use() -> Option<(Rect, [f64; 3], u64)> {
    last_look(Asked::Slider).await.flatten()
}

fn keyboard_on_slider((automation, _, cache): &Tools) -> Option<(Rect, [f64; 3], u64)> {
    unsafe {
        let slider = automation.GetFocusedElementBuildCache(cache).ok()?;
        if slider.CurrentControlType().ok()? != UIA_SliderControlTypeId {
            return None;
        }
        let r = slider.CurrentBoundingRectangle().ok()?;
        let place = Rect { x: r.left, y: r.top, width: u32::try_from(r.right - r.left).ok()?, height: u32::try_from(r.bottom - r.top).ok()? };
        Some((place, range_of(|id| f64::try_from(&slider.GetCurrentPropertyValueEx(id, true).ok()?).ok())?, identity(&slider)))
    }
}

/// A text box in the window in front that can be written in, can be seen, and is not empty. Tables
/// and drawing programs in the browser keep the keyboard in a box that nobody sees or that is empty,
/// and there Delete takes away cells or drawings.
fn keyboard_in_text((automation, walker, cache): &Tools) -> std::result::Result<Field, &'static str> {
    const LEAST: (i32, i32) = (40, 12);
    /// Between the words in a box and the box itself.
    const DEEP: usize = 4;
    const SILENT: &str = "Windows does not say";
    unsafe {
        let field = automation.GetFocusedElementBuildCache(cache).map_err(|_| SILENT)?;
        let (kind, r) = (field.CachedControlType().map_err(|_| SILENT)?, field.CachedBoundingRectangle().map_err(|_| SILENT)?);
        if kind != UIA_EditControlTypeId {
            return Err("it is in something else than a text field");
        }
        if field.CurrentIsOffscreen().map_err(|_| SILENT)?.as_bool() || r.right - r.left < LEAST.0 || r.bottom - r.top < LEAST.1 {
            return Err("the field cannot be seen");
        }
        let text = field.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| SILENT)?;
        if text.CurrentIsReadOnly().map_err(|_| SILENT)?.as_bool() {
            return Err("the field cannot be changed");
        }
        // Drawing programs keep an invisible field with a blank in it, and Delete removes the drawing.
        if !takes_only_text(&text.CurrentValue().map_err(|_| SILENT)?.to_string()) {
            return Err("there is no text in the field, or not only text");
        }
        // In an editor for documents and mails a picture, a table or a file may be selected.
        let inside = automation.ControlViewWalker().map_err(|_| SILENT)?;
        if only_words(&inside, &field, 0) == Some(false) {
            return Err("there is more than text in the field");
        }
        // What is really there must be this box, in the window in front. A page can lay something over
        // it, which the window does not know.
        let middle = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let (_, mut there) = innermost(automation, cache, POINT { x: middle.0, y: middle.1 }).ok_or(SILENT)?;
        let mut deep = 0;
        // The same field can come with another number when its window was asked itself.
        let is_it = |there: &IUIAutomationElement| {
            automation.CompareElements(there, &field).is_ok_and(|same| same.as_bool())
                || (there.CachedControlType().is_ok_and(|kind| kind == UIA_EditControlTypeId)
                    && there.CachedProcessId().ok() == field.CachedProcessId().ok()
                    && there.CachedBoundingRectangle().is_ok_and(|at| at == r))
        };
        while !is_it(&there) {
            deep += 1;
            if deep > DEEP {
                return Err("something else is where the field is");
            }
            there = walker.GetParentElementBuildCache(&there, cache).map_err(|_| "something else is where the field is")?;
        }
        if !in_front_at(middle) {
            return Err("another window is over the field");
        }
        let place = Rect { x: r.left, y: r.top, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32 };
        Ok((identity(&field), place, GetForegroundWindow().0 as usize))
    }
}

/// Groups are the lines of a text. None: nothing is in it.
unsafe fn only_words(walker: &IUIAutomationTreeWalker, of: &IUIAutomationElement, deep: usize) -> Option<bool> {
    const LINES: usize = 60;
    unsafe {
        let mut child = walker.GetFirstChildElement(of).ok()?;
        for _ in 0..LINES {
            let kind = child.CurrentControlType().ok()?;
            let words = kind == UIA_TextControlTypeId
                || (kind == UIA_GroupControlTypeId && deep < 3 && only_words(walker, &child, deep + 1).unwrap_or(true));
            if !words {
                return Some(false);
            }
            let Ok(next) = walker.GetNextSiblingElement(&child) else { return Some(true) };
            child = next;
        }
        // Too long to look at all of it.
        Some(false)
    }
}

/// Whether something can be read in it, and nothing stands in it that is no text, such as a picture.
fn takes_only_text(written: &str) -> bool {
    let blank = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}');
    !written.contains('\u{fffc}') && !written.chars().all(blank)
}

/// What the keyboard is in, and the box around it: the entry of a list that begins with what was
/// typed, or a box whose list is open and that says so itself. Anywhere else, Enter can send what is
/// written, or choose what nobody asked for: the first entry of a menu, or the old one of the list.
fn keyboard_in_list((automation, walker, cache): &Tools, typed: &str) -> bool {
    const BOX: usize = 2;
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let typed = plain(typed);
    let begins = |text: String| !typed.is_empty() && plain(&text).starts_with(&typed);
    let (mut found, mut kinds) = (false, Vec::new());
    unsafe {
        let mut next = automation.GetFocusedElementBuildCache(cache).ok();
        for step in 0..BOX {
            let Some(element) = next.take() else { break };
            let kind = element.CachedControlType().unwrap_or_default();
            let entry = step == 0 && kind == UIA_ListItemControlTypeId && element.CachedName().is_ok_and(|name| begins(name.to_string()));
            let open = kind == UIA_ComboBoxControlTypeId
                && element
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                    .and_then(|list| list.CurrentExpandCollapseState())
                    .is_ok_and(|state| state == ExpandCollapseState_Expanded)
                && element.GetCurrentPropertyValue(UIA_ValueValuePropertyId).is_ok_and(|value| begins(value.to_string()));
            kinds.push(format!("{}{}", kind.0, if entry || open { " with what was typed" } else { "" }));
            if entry || open {
                found = true;
                break;
            }
            next = walker.GetParentElementBuildCache(&element, cache).ok();
        }
    }
    crate::diary::note(format!("The keyboard is in: {}.", kinds.join(", in ")));
    found
}

fn last_looks(asked: std::sync::mpsc::Receiver<Asked>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Real pixels, like the pictures.
    let _pixels = PhysicalPixels::enter();
    let Ok(tools) = last_look_tools() else { return };
    for asked in asked {
        // Nobody waits any more for an answer that came too late.
        match asked {
            Asked::Under(point, reply) if !reply.is_closed() => drop(reply.send(at_point(&tools, point))),
            Asked::Thing(point, reply) if !reply.is_closed() => drop(reply.send(thing_at(&tools, point))),
            Asked::Sight(points, reply) if !reply.is_closed() => drop(reply.send(read_all(&tools, unsafe { GetForegroundWindow() }, &points).ok().flatten())),
            Asked::List(typed, reply) if !reply.is_closed() => drop(reply.send(keyboard_in_list(&tools, &typed))),
            Asked::TextBox(reply) if !reply.is_closed() => drop(reply.send(keyboard_in_text(&tools))),
            Asked::Slider(reply) if !reply.is_closed() => drop(reply.send(keyboard_on_slider(&tools))),
            _ => {}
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
        cache.AddProperty(UIA_RuntimeIdPropertyId)?;
        cache.AddProperty(UIA_IsInvokePatternAvailablePropertyId)?;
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

/// Presses what is at that pixel, if it is still the same: a tick box called "Send" may have become
/// a button with that name. Once Windows was asked to press, this says true, also without an answer:
/// a second press could order something twice.
pub(super) async fn press((x, y): (i32, i32), wanted: Control) -> bool {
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
            .filter(|(control, _)| (&control.name, control.tick, control.text) == (&wanted.name, wanted.tick, wanted.text))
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
    // Refused for certain: it is greyed out or gone. With any other error it may have been pressed.
    let done = |result: Result<()>| match result {
        Err(error) if [UIA_E_ELEMENTNOTENABLED, UIA_E_ELEMENTNOTAVAILABLE].contains(&(error.code().0 as u32)) => {
            crate::diary::note("Windows did not press the control: it is greyed out or gone.");
            false
        }
        Err(error) => {
            crate::diary::note(format!("Windows did not say whether the control was pressed ({:#x}).", error.code().0));
            true
        }
        Ok(()) => true,
    };
    unsafe {
        if let Ok(button) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return first() && done(button.Invoke());
        }
        if let Ok(choice) = element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            return first() && done(choice.Select());
        }
        if let Ok(tick) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            return first() && done(tick.Toggle());
        }
    }
    false
}

fn at_point(tools: &Tools, point: POINT) -> Option<Control> {
    found_at(tools, point).map(|(control, _)| control)
}

fn thing_at(tools: &Tools, point: POINT) -> Option<Thing> {
    found_at(tools, point).map(|(control, element)| Thing::of(&control, identity(&element)))
}

/// All words, controls and fields of a browser window that are in sight, in the order of the page.
/// None: another kind of program, which may draw words that Windows does not know, or a page that
/// is too large to read all of it.
fn read_all(tools: &Tools, window: HWND, points: &[(i32, i32)]) -> Result<Option<Sight>> {
    const ALL: i32 = 5000;
    const MORE: [UIA_CONTROLTYPE_ID; 6] =
        [UIA_TextControlTypeId, UIA_SliderControlTypeId, UIA_SpinnerControlTypeId, UIA_DataItemControlTypeId, UIA_HeaderItemControlTypeId, UIA_DocumentControlTypeId];
    if window.is_invalid() || super::shield::hides(window.0) || !wakes_late(window) {
        return Ok(None);
    }
    let (automation, _, plain) = tools;
    unsafe {
        let cache = automation.CreateCacheRequest()?;
        for property in [
            UIA_NamePropertyId, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_ToggleToggleStatePropertyId,
            UIA_SelectionItemIsSelectedPropertyId, UIA_ValueValuePropertyId, UIA_IsPasswordPropertyId, UIA_RangeValueValuePropertyId,
        ] {
            cache.AddProperty(property)?;
        }
        cache.SetAutomationElementMode(AutomationElementMode_None)?;
        let kinds = CLICKED.iter().chain(&MORE)
            .map(|kind| automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into()).map(Some))
            .collect::<Result<Vec<_>>>()?;
        let shown = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
        let filter = automation.CreateAndCondition(&automation.CreateOrConditionFromNativeArray(&kinds)?, &shown)?;
        let found = automation.ElementFromHandle(window)?.FindAllBuildCache(TreeScope_Descendants, &filter, &cache)?;
        let taken = tokio::time::Instant::now();
        if found.Length()? > ALL {
            return Ok(None);
        }
        let (mut parts, mut page) = (Vec::new(), None);
        for i in 0..found.Length()? {
            let element = found.GetElement(i)?;
            let (kind, r) = (element.CachedControlType()?, element.CachedBoundingRectangle()?);
            if kind == UIA_DocumentControlTypeId {
                // The first one is the page itself, the others are parts of it.
                page.get_or_insert(r.top);
                continue;
            }
            // Without this, a thing that has no such value would have the usual one.
            let own = |id| element.GetCachedPropertyValueEx(id, true).ok();
            let number = |id| i32::try_from(&own(id)?).ok();
            let chosen = || bool::try_from(&own(UIA_SelectionItemIsSelectedPropertyId)?).ok().map(|on| 10 + i32::from(on));
            let field = [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId, UIA_SpinnerControlTypeId].contains(&kind);
            let secret = own(UIA_IsPasswordPropertyId).and_then(|value| bool::try_from(&value).ok()).unwrap_or(false);
            let value = if field && !secret { own(UIA_ValueValuePropertyId).map_or(0, |value| code(&value.to_string())) } else { 0 };
            parts.push(Part {
                kind: kind.0,
                words: element.CachedName()?.to_string().split_whitespace().collect::<Vec<_>>().join(" "),
                value,
                on: number(UIA_ToggleToggleStatePropertyId).or_else(chosen),
                level: if kind == UIA_SliderControlTypeId { own(UIA_RangeValueValuePropertyId).and_then(|value| f64::try_from(&value).ok()) } else { None },
                at: (r.left, r.top),
            });
        }
        let Some(page) = page else { return Ok(None) };
        // Other tabs have titles that count messages, and Reload turns into Stop and back. Of what
        // stands above the page only the address counts.
        parts.retain(|part| part.at.1 >= page || part.kind == UIA_EditControlTypeId.0);
        let keyboard = automation.GetFocusedElementBuildCache(plain).ok().and_then(|element| {
            let r = element.CachedBoundingRectangle().ok()?;
            Some(Thing {
                name: String::new(),
                place: Rect { x: r.left, y: r.top, width: (r.right - r.left).max(0) as u32, height: (r.bottom - r.top).max(0) as u32 },
                id: identity(&element),
                is_final: false,
            })
        });
        let under = points.iter().map(|&(x, y)| thing_at(tools, POINT { x, y })).collect();
        Ok(Some(Sight { window: window.0 as usize as u64, taken, parts, under, keyboard }))
    }
}

/// Stands for a text, so that two can be compared without keeping them.
fn code(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn found_at(tools: &Tools, point: POINT) -> Option<(Control, IUIAutomationElement)> {
    let (automation, walker, cache) = tools;
    unsafe {
        let (window, mut element) = innermost(automation, cache, point)?;
        let whole = if wakes_late(window) { element_area(window) } else { 0 };
        let mut drawn: Option<(Control, IUIAutomationElement)> = None;
        for _ in 0..INSIDE {
            let Ok(kind) = element.CachedControlType() else { break };
            if [UIA_DocumentControlTypeId, UIA_WindowControlTypeId].contains(&kind) {
                break;
            }
            let name = element.CachedName().map(|name| name.to_string()).unwrap_or_default();
            let known = CLICKED.contains(&kind);
            let Ok(r) = element.CachedBoundingRectangle() else { break };
            let bounds = Rect { x: r.left, y: r.top, width: (r.right - r.left).max(0) as u32, height: (r.bottom - r.top).max(0) as u32 };
            let control = |name: String| Control {
                opens: false,
                tick: [UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId].contains(&kind),
                text: [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind),
                name: name.chars().take(120).collect(),
                bounds,
            };
            if known && !name.trim().is_empty() {
                // A row may hold a button of the page's own, and that is what gets the click. The words
                // of a real button or link count as clickable as well, but there the whole name counts.
                let row = [UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId].contains(&kind);
                return drawn.filter(|(control, _)| row && control.is_final()).or_else(|| Some((control(name), element)));
            }
            let area = i64::from(bounds.width) * i64::from(bounds.height);
            if !known && drawn.is_none() && area * LAYOUT < whole && invokes(&element) {
                let name = if name.trim().is_empty() { words_in(automation, cache, &element) } else { name };
                if speaks(&name) {
                    drawn = Some((control(name), element.clone()));
                }
            }
            let Ok(parent) = walker.GetParentElementBuildCache(&element, cache) else { break };
            element = parent;
        }
        drawn
    }
}

/// The innermost thing at a pixel, and the window that gets the click. None for DeskPilot's own windows
/// and those that are nobody's business.
///
/// Some programs lay a window over the whole screen that lets every click through, such as LG's
/// display service. Automation answers with that one, so then the right window is asked itself.
unsafe fn innermost(automation: &IUIAutomation, cache: &IUIAutomationCacheRequest, point: POINT) -> Option<(HWND, IUIAutomationElement)> {
    unsafe {
        let inner = WindowFromPoint(point);
        let window = GetAncestor(inner, GA_ROOT);
        let mut owner = 0;
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, Some(&mut owner));
        if window.is_invalid() || owner == std::process::id() || super::shield::hides(window.0) {
            return None;
        }
        let element = automation
            .ElementFromPointBuildCache(point, cache)
            .ok()
            .filter(|element| element.CachedProcessId().is_ok_and(|id| id as u32 == owner))
            .or_else(|| within(inner, point, automation, cache))?;
        Some((window, element))
    }
}

fn element_area(window: HWND) -> i64 {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(window, &mut r) }.map_or(0, |_| i64::from(r.right - r.left) * i64::from(r.bottom - r.top))
}

/// What a page wrote on something that it made clickable itself, as in `made_clickable`.
unsafe fn words_in(automation: &IUIAutomation, cache: &IUIAutomationCacheRequest, element: &IUIAutomationElement) -> String {
    let words = || -> Result<Vec<String>> {
        unsafe {
            let text = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TextControlTypeId.0.into())?;
            let found = element.FindAllBuildCache(TreeScope_Descendants, &text, cache)?;
            (0..found.Length()?.min(40)).map(|i| found.GetElement(i)?.CachedName().map(|name| name.to_string())).collect()
        }
    };
    words().unwrap_or_default().into_iter().filter(|text| speaks(text)).take(4).collect::<Vec<_>>().join(", ")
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
                .chain([&UIA_TextControlTypeId, &UIA_SliderControlTypeId, &UIA_DataItemControlTypeId, &UIA_HeaderItemControlTypeId])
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
            let mut fields: Vec<Rect> = Vec::new();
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
                // A browser names the words in a table only as the name of their cell. Without them the
                // model had to read every table from the picture, and no row could be told from another.
                let cell = kind.as_ref().is_ok_and(|kind| [UIA_DataItemControlTypeId, UIA_HeaderItemControlTypeId].contains(kind));
                if cell && !browser_like {
                    continue;
                }
                if cell || kind.as_ref().is_ok_and(|kind| *kind == UIA_TextControlTypeId) {
                    let text = name.to_string();
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() && texts.len() < TEXTS {
                        if text.chars().count() > 80 {
                            drops.long.push((texts.len(), text.chars().take(PARAGRAPH).collect()));
                        }
                        texts.push((
                            text.chars().take(80).collect(),
                            Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 },
                        ));
                    }
                    // A cell or a whole row can be something to click as well.
                    if !(cell && invokes(&element)) {
                        continue;
                    }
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
                if kind.as_ref().is_ok_and(|kind| *kind == UIA_EditControlTypeId) {
                    fields.push(Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 });
                }
                if !bar && kind.as_ref().is_ok_and(|kind| selected(&element, *kind)) {
                    drops.picked.push(Rect { x: r.left, y: r.top, width: width as u32, height: height as u32 });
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
            // The largest is the page itself, unless it is only a list at the side of one that does
            // not scroll. A list of messages that was at its end was called a page seen in full.
            let size = |at: &Rect| i64::from(at.width) * i64::from(at.height);
            if largest * 2 < whole {
                page = None;
                largest = i64::MAX;
            }
            drops.sheet = scrolls.iter().map(|(at, _)| *at).find(|at| size(at) == largest);
            drops.inner = scrolls.into_iter().filter(|(at, _)| at.height >= 40 && size(at) < largest).collect();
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
            // The numbers of the entries above are not needed any more.
            for index in under_a_field(&controls, &fields).into_iter().rev() {
                // In a list that opened over the field the box is on top.
                let (x, y) = aim::center(&controls[index].bounds);
                let there = innermost(&self.automation, &self.cache, POINT { x, y }).and_then(|(_, element)| element.CurrentControlType().ok());
                if there.is_some_and(|kind| [UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId].contains(&kind)) {
                    continue;
                }
                controls.remove(index);
                ids.remove(index);
                states.remove(index);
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

const SLIDERS: usize = 40;

/// What a slider is set to, its least and its most. None for one that does not tell.
fn range(element: &IUIAutomationElement) -> Option<[f64; 3]> {
    range_of(|id| f64::try_from(&unsafe { element.GetCachedPropertyValueEx(id, true) }.ok()?).ok())
}

fn range_of(value: impl Fn(UIA_PROPERTY_ID) -> Option<f64>) -> Option<[f64; 3]> {
    let number = |id| value(id).filter(|n| n.is_finite());
    let range = [number(UIA_RangeValueValuePropertyId)?, number(UIA_RangeValueMinimumPropertyId)?, number(UIA_RangeValueMaximumPropertyId)?];
    (range[1] < range[2]).then_some(range)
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

/// Whether an entry that can be selected is: a file, a row or a branch. Of the tabs one always is.
fn selected(element: &IUIAutomationElement, kind: UIA_CONTROLTYPE_ID) -> bool {
    [UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId, UIA_DataItemControlTypeId].contains(&kind)
        && unsafe { element.GetCachedPropertyValueEx(UIA_SelectionItemIsSelectedPropertyId, true) }.ok().and_then(|value| bool::try_from(&value).ok()) == Some(true)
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
    #[test]
    fn a_blank_in_an_invisible_field_is_no_text() {
        assert!(takes_only_text("Mira") && takes_only_text(" 42\n"));
        for other in ["", " ", "\u{200b}", "\u{feff}\n", "See \u{fffc} here"] {
            assert!(!takes_only_text(other), "{other:?}");
        }
    }

    /// WATCH=<seconds>: reads the page in front twice and says what is different. The number of things
    /// is told, and on our own practice pages with DESKPILOT_NAMES=1 also what they are.
    /// What Windows finds at a place, from the inside to the outside. For looking into a page.
    #[test]
    #[ignore = "looks at the real screen"]
    fn what_is_there() {
        let _pixels = PhysicalPixels::enter();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (automation, walker, cache) = &last_look_tools().unwrap();
            let mut points: Vec<(String, POINT)> = std::env::var("AT").unwrap_or_default().split(' ').filter_map(|at| at.split_once(',')).map(|(x, y)| (format!("{x},{y}"), POINT { x: x.parse().unwrap(), y: y.parse().unwrap() })).collect();
            let field = automation.GetFocusedElementBuildCache(cache).unwrap();
            let r = field.CachedBoundingRectangle().unwrap();
            points.push((format!("middle of the field with the keyboard, id {}", identity(&field)), POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }));
            for (what, point) in points {
                println!("at {what}:");
                let Some((_, mut element)) = innermost(automation, cache, point) else { continue };
                for _ in 0..7 {
                    let r = element.CachedBoundingRectangle().unwrap_or_default();
                    println!("  kind {} {:?} {},{} {}x{} invokes {} id {}", element.CachedControlType().unwrap().0, element.CachedName().map(|n| n.to_string().chars().take(40).collect::<String>()).unwrap_or_default(), r.left, r.top, r.right - r.left, r.bottom - r.top, invokes(&element), identity(&element));
                    let Ok(parent) = walker.GetParentElementBuildCache(&element, cache) else { break };
                    element = parent;
                }
            }
        }
    }

    #[tokio::test]
    #[ignore = "looks at the real screen"]
    async fn the_page_is_compared_with_itself() {
        let _pixels = PhysicalPixels::enter();
        let seconds = std::env::var("WATCH").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        let points: Vec<(i32, i32)> = std::env::var("AT").ok().as_deref().and_then(|at| at.split_once(',')).map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).into_iter().collect();
        let names = std::env::var_os("DESKPILOT_NAMES").is_some();
        let _ = sight(points.clone()).await;
        let start = std::time::Instant::now();
        let before = sight(points.clone()).await;
        println!("{} ms", start.elapsed().as_millis());
        let Some(before) = before else { return println!("cannot be read") };
        println!("{} things, under {:?}, keyboard {:?}, slider {:?}", before.parts.len(), before.under, before.keyboard, slider_in_use().await);
        println!("text box: {} {:?}", in_text_box().await, crate::diary::rest().last());
        if names {
            before.parts.iter().for_each(|part| println!("  {part:?}"));
        }
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        let Some(now) = sight(points).await else { return println!("cannot be read any more") };
        println!("with the mouse: {:?}", crate::desktop::sight::differs(&before, &now, false));
        println!("with keys: {:?}", crate::desktop::sight::differs(&before, &now, true));
        if names {
            before.parts.iter().zip(&now.parts).filter(|(a, b)| a != b).for_each(|(a, b)| println!("  {a:?}\n  -> {b:?}"));
        }
    }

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

    /// The words in a table are the names of its cells. On 2026-12-27 they were not read at all, so
    /// the rows had no number, and a model opened the row above the one it wanted seven times.
    #[test]
    fn a_row_of_a_table_is_one_thing_to_click() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let area = |name: &str, bounds, id| (Control { name: name.into(), bounds, text: false, opens: false, tick: false }, id);
        let mut texts = Vec::new();
        let mut loose = Vec::new();
        for (row, cells) in [["Olga Weiss", "Aachen", "825"], ["Rosa Adler", "Aachen", "12"]].iter().enumerate() {
            let y = 100 + row as i32 * 40;
            loose.push(area("", at(10, y, 900, 40), row as u64));
            for (column, text) in cells.iter().enumerate() {
                texts.push(((*text).to_owned(), at(10 + column as i32 * 300, y, 300, 40)));
            }
        }
        // One cell can be clicked by itself as well, which is the same as the row.
        loose.push(area("Rosa Adler", texts[3].1, 9));
        let found = made_clickable(&[], loose, &texts);
        let shown: Vec<_> = found.iter().map(|(one, id)| (one.name.as_str(), *id, aim::center(&one.bounds).1)).collect();
        assert_eq!(shown, [("Olga Weiss, Aachen, 825", 0, 120), ("Rosa Adler, Aachen, 12", 1, 160)]);
        // Without a row around them each cell is a thing of its own.
        let found = made_clickable(&[], vec![area("Olga Weiss", texts[0].1, 1), area("825", texts[2].1, 2)], &texts);
        assert_eq!(found.len(), 2);
    }

    /// In a calendar a click on an event opens it, and one beside it in the same day makes a new one.
    #[test]
    fn an_event_is_chosen_and_not_the_day_it_is_in() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let words = |text: &str, bounds| (text.to_owned(), bounds);
        let area = |bounds, id| (Control { name: String::new(), bounds, text: false, opens: false, tick: false }, id);
        let texts = [
            words("Team lunch", at(110, 304, 70, 16)),
            words("12:00", at(110, 322, 30, 16)),
            words("Budget review", at(310, 204, 80, 16)),
            words("One to one", at(310, 504, 70, 16)),
        ];
        let (one, two) = (at(100, 100, 180, 600), at(300, 100, 180, 600));
        let loose = vec![area(one, 1), area(two, 2), area(at(104, 300, 172, 44), 3), area(at(304, 200, 172, 24), 4), area(at(304, 500, 172, 24), 5)];
        let found = made_clickable(&[], loose, &texts);
        let shown: Vec<_> = found.iter().map(|(one, id)| (one.name.as_str(), *id, aim::center(&one.bounds))).collect();
        assert!(shown.contains(&("Team lunch, 12:00", 3, (190, 322))), "{shown:?}");
        assert!(!shown.iter().any(|(_, id, _)| *id == 1), "{shown:?}");
        // The day with two events is clicked at the first one, not between them.
        assert!(shown.contains(&("Budget review, One to one", 2, aim::center(&texts[2].1))), "{shown:?}");
        assert!(shown.contains(&("One to one", 5, (390, 512))), "{shown:?}");
    }

    /// A list under a search field, scrolled so that the field lies over its first line.
    #[test]
    fn a_line_half_under_a_field_is_clicked_where_it_is_in_sight() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let words = |text: &str, bounds| (text.to_owned(), bounds);
        let line = |name: &str, y, tick| Control { name: name.into(), bounds: at(if tick { 20 } else { 10 }, y, if tick { 14 } else { 300 }, if tick { 14 } else { 58 }), text: false, opens: false, tick };
        let field = Control { name: "Search".into(), bounds: at(20, 100, 220, 30), text: true, opens: false, tick: false };
        // The second line of words is clear of the field, then not.
        for (top, seen) in [(92, true), (80, false)] {
            let texts = [words("Budget Kitchen", at(60, top + 8, 90, 18)), words("Soup for a week", at(60, top + 46, 90, 18)), words("Next", at(60, top + 70, 90, 18))];
            let named = [field.clone(), line("box: Budget Kitchen", top + 22, true), line("box: Next", top + 80, true)];
            assert_eq!(under_a_field(&named, &[field.bounds]), [1], "the box of the second line is free");
            assert!(under_a_field(&named, &[at(0, 0, 900, 700)]).is_empty(), "a text with boxes in it");
            let found = made_clickable(&named[..1], vec![(line("", top, false), 7)], &texts);
            if seen {
                assert_eq!((found[0].0.name.as_str(), found[0].0.bounds), ("Budget Kitchen, Soup for a week", texts[1].1));
            } else {
                assert!(found.is_empty(), "{found:?}");
            }
        }
        // A button with some space around it that was made clickable as well is one thing.
        let button = Control { name: "Save".into(), bounds: at(30, 220, 60, 24), ..field };
        let around = Control { name: String::new(), bounds: at(10, 200, 100, 64), ..button.clone() };
        assert!(made_clickable(&[button], vec![(around, 1)], &[words("Save", at(40, 224, 40, 16))]).is_empty());
    }

    #[test]
    fn a_slider_is_named_by_its_value_and_clicked_at_its_handle() {
        let at = |x, y, width, height| Rect { x, y, width, height };
        let words = |text: &str, bounds| (text.to_owned(), bounds);
        let texts = [words("Volume", at(300, 190, 60, 20)), words("Applies to this computer only.", at(300, 212, 200, 16)), words("35%", at(870, 196, 30, 20)), words("Balance", at(300, 260, 60, 20))];
        let found = slider(&at(600, 200, 240, 16), "", [35.0, 0.0, 100.0], &texts).unwrap();
        assert_eq!((found.name.as_str(), found.bounds), ("slider at 35 (0 to 100): Volume", at(678, 200, 16, 16)));
        // The number stands right behind the name, above the slider, as in a photo editor.
        let above = [words("Contrast", at(600, 230, 60, 20)), words("-15", at(664, 230, 24, 20))];
        assert_eq!(slider(&at(600, 256, 240, 16), "", [-15.0, -50.0, 50.0], &above).unwrap().name, "slider at -15 (-50 to 50): Contrast");
        assert!(only_a_value("35%") && only_a_value("\u{2212}15 px") && !only_a_value("Bass") && !only_a_value("3 stars"));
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
