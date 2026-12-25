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
type Found = (Vec<Control>, Vec<u64>, Vec<Option<bool>>, Vec<listing::Words>, Page);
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
        let (controls, ids, states, texts, page) = match &reader {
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
                cache.AddProperty(UIA_SelectionItemIsSelectedPropertyId)?;
                cache.SetAutomationElementMode(AutomationElementMode_None)?;
                cache.AddProperty(UIA_ScrollVerticallyScrollablePropertyId)?;
                cache.AddProperty(UIA_ScrollVerticalScrollPercentPropertyId)?;
                cache.AddProperty(UIA_ScrollVerticalViewSizePropertyId)?;
                Ok(cache)
            };
            let (cache, addresses) = (request()?, request()?);
            addresses.AddProperty(UIA_ValueValuePropertyId)?;
            let mut kinds: Vec<_> = CLICKED
                .iter()
                .chain([&UIA_TextControlTypeId])
                .map(|kind| {
                    automation
                        .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into())
                        .map(Some)
                })
                .collect::<Result<_>>()?;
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
            let browser = wakes_late(window) && self.address_is_due(window);
            let cache = if browser { &self.addresses } else { &self.cache };
            let found = top.FindAllBuildCache(TreeScope_Descendants, &self.filter, cache)?;
            let edge = top.CurrentBoundingRectangle().map(|r| r.top).unwrap_or_default();
            let mut site = None;
            // Start and Search count as switches to Windows. "Start [off]" would only confuse.
            let bar = class(window) == "Shell_TrayWnd";
            let (mut controls, mut ids, mut states, mut texts, mut page) = Found::default();
            let mut largest = 0;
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
                let area = i64::from(width) * i64::from(height);
                if area > largest && let Some(part) = part(&element) {
                    largest = area;
                    page = Some(part);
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
                ids.push(identity(&element));
                states.push(kind.as_ref().ok().filter(|_| !bar).and_then(|kind| state(&element, *kind)));
                controls.push(Control {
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
            if browser && site.is_none() {
                // Not there yet: look again with the next list.
                *self.looked.borrow_mut() = None;
            }
            if browser || !wakes_late(window) {
                crate::desktop::site::at(site);
            }
            Ok((controls, ids, states, texts, page))
        }
    }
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
            let (list, ids, states, texts, page) = reader.read(unsafe { GetForegroundWindow() }).unwrap();
            println!("{} words, page {page:?}", texts.len());
            // Only for the practice pages of ours: DESKPILOT_NAMES=1 prints what the model would get.
            if std::env::var_os("DESKPILOT_NAMES").is_some() {
                listing::set_on(true);
                listing::asked();
                listing::page(page);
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
