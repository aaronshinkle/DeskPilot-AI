//! Greys out password managers in every picture, before the engine or a model sees it.
//! It knows programs, not web pages: a password manager inside a browser stays visible.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    },
};

use super::{Rect, RgbaImage, focus, gdi::PhysicalPixels, rect};

/// Parts of program names, in lower case and without spaces.
const PRIVATE: [&str; 15] = [
    "1password",
    "authenticator",
    "bitwarden",
    "credentialuibroker",
    "dashlane",
    "enpass",
    "keepass",
    "keeperpassword",
    "lastpass",
    "nordpass",
    "passwordmanager",
    "passwordsafe",
    "protonpass",
    "pwsafe",
    "roboform",
];
const GREY: [u8; 4] = [70, 70, 70, 255];

fn private(program: &str) -> bool {
    let name = program.to_ascii_lowercase().replace([' ', '-', '_'], "");
    PRIVATE.iter().any(|part| name.contains(part))
}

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

fn edges(r: Rect) -> [i64; 4] {
    let (x, y) = (i64::from(r.x), i64::from(r.y));
    [x, y, x + i64::from(r.width), y + i64::from(r.height)]
}

fn area([left, top, right, bottom]: [i64; 4]) -> Option<Rect> {
    (left < right && top < bottom).then(|| Rect {
        x: left as i32,
        y: top as i32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    })
}

/// What remains of `part` once `cover` lies on it.
fn without(part: Rect, cover: Rect) -> Vec<Rect> {
    let ([l, t, r, b], [cl, ct, cr, cb]) = (edges(part), edges(cover));
    let (il, it, ir, ib) = (l.max(cl), t.max(ct), r.min(cr), b.min(cb));
    if il >= ir || it >= ib {
        return vec![part];
    }
    [
        [l, t, r, it],
        [l, ib, r, b],
        [l, it, il, ib],
        [ir, it, r, ib],
    ]
    .into_iter()
    .filter_map(area)
    .collect()
}

pub(super) fn cover(image: &mut RgbaImage, bounds: Rect, areas: &[Rect]) {
    let ([l, t, r, b], width) = (edges(bounds), bounds.width as usize);
    for &part in areas {
        let [pl, pt, pr, pb] = edges(part);
        let (left, right) = ((pl.max(l) - l) as usize, (pr.min(r) - l).max(0) as usize);
        if left >= right {
            continue;
        }
        let pixels = image.as_flat_samples_mut().samples.as_chunks_mut::<4>().0;
        for y in pt.max(t)..pb.min(b) {
            let row = (y - t) as usize * width;
            pixels[row + left..row + right].fill(GREY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn password_managers_are_known_by_program_name() {
        for name in [
            "1Password.exe",
            "Bitwarden.exe",
            "KeePassXC.exe",
            "Proton Pass.exe",
            "CredentialUIBroker.exe",
        ] {
            assert!(private(name), "{name}");
        }
        for name in [
            "chrome.exe",
            "notepad.exe",
            "Passport Photo.exe",
            "explorer.exe",
        ] {
            assert!(!private(name), "{name}");
        }
    }

    #[test]
    fn only_the_visible_part_is_greyed_out() {
        // A window in front hides the middle; one beside it changes nothing.
        let left = without(r(0, 0, 10, 10), r(2, 3, 4, 5));
        assert_eq!(left.iter().map(|p| p.width * p.height).sum::<u32>(), 80);
        assert_eq!(without(r(0, 0, 10, 10), r(10, 0, 5, 10)), [r(0, 0, 10, 10)]);
        assert!(without(r(2, 2, 3, 3), r(0, 0, 10, 10)).is_empty());

        // The second screen starts at -8; the area reaches beyond the picture on every side.
        let mut image = RgbaImage::from_pixel(8, 6, image::Rgba([255; 4]));
        cover(
            &mut image,
            r(-8, 0, 8, 6),
            &[r(-10, 4, 5, 9), r(0, 0, 4, 4), r(-1, -5, 9, 6)],
        );
        let grey = |x, y| image.get_pixel(x, y).0 == GREY;
        for (x, y) in (0..8).flat_map(|x| (0..6).map(move |y| (x, y))) {
            assert_eq!(grey(x, y), x < 3 && y >= 4 || x == 7 && y == 0, "{x} {y}");
        }
    }

    #[test]
    fn looking_for_password_managers_is_quick() {
        let start = std::time::Instant::now();
        for _ in 0..10 {
            areas();
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
