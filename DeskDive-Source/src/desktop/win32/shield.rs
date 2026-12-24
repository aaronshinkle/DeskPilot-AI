//! Finds the windows of password managers. See `desktop::private`.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    },
};

use super::{Rect, focus, gdi::PhysicalPixels, rect};
use crate::desktop::private::{private, without};

/// The window belongs to a password manager.
pub(super) fn hides(hwnd: HWND) -> bool {
    focus::window_process_name(hwnd).is_some_and(|name| private(&name))
}

/// The visible parts of all password manager windows, in screen pixels.
pub(super) fn areas() -> Vec<Rect> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && !focus::is_window_cloaked(hwnd)
            {
                (*(data as *mut Vec<HWND>)).push(hwnd);
            }
        }
        1
    }
    let Ok(_pixels) = PhysicalPixels::enter() else {
        return Vec::new();
    };
    // Front to back.
    let mut windows: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(collect), std::ptr::from_mut(&mut windows) as LPARAM) };
    let mut areas = Vec::new();
    for (index, &hwnd) in windows.iter().enumerate() {
        let mut bounds = RECT::default();
        if !hides(hwnd)
            || unsafe { GetWindowRect(hwnd, &mut bounds) } == 0
        {
            continue;
        }
        let mut parts = vec![rect(bounds)];
        for cover in windows[..index].iter().filter_map(|&hwnd| opaque(hwnd)) {
            parts = parts
                .into_iter()
                .flat_map(|part| without(part, cover))
                .collect();
        }
        areas.extend(parts);
    }
    areas
}

/// The area a window hides completely. Nothing for see-through ones, such as our own drawings.
fn opaque(hwnd: HWND) -> Option<Rect> {
    let mut bounds = RECT::default();
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) != 0 {
            return None;
        }
        // Without the invisible border that GetWindowRect includes.
        (DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        ) == 0)
            .then(|| rect(bounds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_for_password_managers_is_quick() {
        let start = std::time::Instant::now();
        for _ in 0..10 {
            areas();
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
