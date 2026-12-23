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
use crate::desktop::{aim::{self, Control}, listing};

/// More than this is a huge page. Its first controls are enough, and the rest counts as unknown.
const MOST: i32 = 1500;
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
    loop {
        let turn = {
            let mut board = board();
            while board.wanted == board.done {
                board = WAKE.wait(board).unwrap_or_else(|p| p.into_inner());
            }
            board.wanted
        };
        let window = unsafe { GetForegroundWindow() };
        let (controls, ids) = match &reader {
            // The names in a password manager are nobody's business, like its picture.
            Ok(reader) if !window.is_invalid() && !super::shield::hides(window.0) => {
                reader.read(window).unwrap_or_default()
            }
            _ => Default::default(),
        };
        let mut board = board();
        board.done = turn;
        board.window = window.0 as usize;
        if board.wanted == turn {
            listing::read(&controls, &ids);
        }
        board.controls = controls;
        drop(board);
        // Only pictures and clicks ask, so a short rest is enough. A click may be waiting for the next list.
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Reader {
    automation: IUIAutomation,
    cache: IUIAutomationCacheRequest,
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
            let cache = automation.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.AddProperty(UIA_RuntimeIdPropertyId)?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            let kinds: Vec<_> = [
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
            ]
            .into_iter()
            .map(|kind| {
                automation
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into())
                    .map(Some)
            })
            .collect::<Result<_>>()?;
            let kinds = automation.CreateOrConditionFromNativeArray(&kinds)?;
            let shown =
                automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
            let filter = automation.CreateAndCondition(&kinds, &shown)?;
            Ok(Self {
                automation,
                cache,
                filter,
            })
        }
    }

    /// The controls, and for each a number that stays the same when it moves.
    fn read(&self, window: HWND) -> Result<(Vec<Control>, Vec<u64>)> {
        unsafe {
            let top = self.automation.ElementFromHandle(window)?;
            let found = top.FindAllBuildCache(TreeScope_Descendants, &self.filter, &self.cache)?;
            let (mut controls, mut ids) = (Vec::new(), Vec::new());
            for i in 0..found.Length()?.min(MOST) {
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
                ids.push(identity(&element));
                let kind = element.CachedControlType();
                controls.push(Control {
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
            Ok((controls, ids))
        }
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
            let (list, ids) = reader.read(unsafe { GetForegroundWindow() }).unwrap();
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
