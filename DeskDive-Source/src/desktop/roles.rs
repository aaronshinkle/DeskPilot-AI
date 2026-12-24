//! What the accessibility service of Linux calls its controls, and which of them count here.
//! No calls in this file, so its tests run everywhere. `x11::names` does the talking.

use super::{Rect, aim::Control};

/// Numbers of `AtspiRole` in at-spi2-core.
const CHECK_BOX: u32 = 7;
const CHECK_MENU_ITEM: u32 = 8;
const COMBO_BOX: u32 = 11;
const DESKTOP_ICON: u32 = 13;
const ICON: u32 = 26;
const LIST_ITEM: u32 = 32;
const MENU: u32 = 33;
const MENU_ITEM: u32 = 35;
const PAGE_TAB: u32 = 37;
const PASSWORD_TEXT: u32 = 40;
const PUSH_BUTTON: u32 = 43;
const RADIO_BUTTON: u32 = 44;
const RADIO_MENU_ITEM: u32 = 45;
const SPIN_BUTTON: u32 = 52;
const TABLE_CELL: u32 = 56;
const TEXT: u32 = 61;
const TOGGLE_BUTTON: u32 = 62;
const ENTRY: u32 = 79;
const LINK: u32 = 88;
const TREE_ITEM: u32 = 91;

/// Numbers of `AtspiStateType`.
pub(super) const ACTIVE: u32 = 1;
pub(super) const EDITABLE: u32 = 7;
pub(super) const SHOWING: u32 = 25;

/// How far apart the edges of a window may be by the two ways of asking. One counts the title
/// bar or the shadow and the other does not.
const APART: i64 = 110;

const ALWAYS: [u32; 18] = [
    CHECK_BOX, CHECK_MENU_ITEM, COMBO_BOX, LIST_ITEM, MENU, MENU_ITEM, PAGE_TAB, PASSWORD_TEXT,
    PUSH_BUTTON, RADIO_BUTTON, RADIO_MENU_ITEM, SPIN_BUTTON, TEXT, TOGGLE_BUTTON, ENTRY, LINK,
    TREE_ITEM, DESKTOP_ICON,
];
/// Files are icons or cells of a table. Elsewhere those are pictures and plain numbers.
const FILES: [u32; 2] = [ICON, TABLE_CELL];

pub(super) fn counts(role: u32, files: bool) -> bool {
    ALWAYS.contains(&role) || files && FILES.contains(&role)
}

/// The wanted roles as the service wants to hear them: one bit each.
pub(super) fn wanted(files: bool) -> Vec<i32> {
    let mut bits = [0u32; 4];
    for role in (0..128).filter(|role| counts(*role, files)) {
        bits[role as usize / 32] |= 1 << (role % 32);
    }
    bits.map(|part| part as i32).to_vec()
}

pub(super) fn states(wanted: &[u32]) -> Vec<i32> {
    let mut bits = [0u32; 2];
    for state in wanted {
        bits[*state as usize / 32] |= 1 << (state % 32);
    }
    bits.map(|part| part as i32).to_vec()
}

pub(super) fn has(states: &[u32], state: u32) -> bool {
    states.get(state as usize / 32).is_some_and(|part| part & (1 << (state % 32)) != 0)
}

/// Whether it takes a look at the states to know if text can be typed there. A web page calls
/// its plain words "text" too.
pub(super) fn may_be_text(role: u32) -> bool {
    [TEXT, ENTRY, PASSWORD_TEXT, COMBO_BOX, SPIN_BUTTON].contains(&role)
}

/// One control as the service describes it.
pub(super) struct Found {
    pub role: u32,
    pub name: String,
    pub states: Vec<u32>,
    /// Left, top, width, height.
    pub place: (i32, i32, i32, i32),
}

/// None for what is not a control after all, or has no place on the screen.
pub(super) fn control(found: Found, scale: i32, files: bool, double: bool) -> Option<Control> {
    let editable = has(&found.states, EDITABLE);
    if !counts(found.role, files) || found.role == TEXT && !editable {
        return None;
    }
    let (x, y, width, height) = found.place;
    if width < 4 || height < 4 || width > 1 << 20 || height > 1 << 20 {
        return None;
    }
    let bounds = Rect {
        x: x.checked_mul(scale)?,
        y: y.checked_mul(scale)?,
        width: width as u32 * scale as u32,
        height: height as u32 * scale as u32,
    };
    let file = files && [ICON, TABLE_CELL, LIST_ITEM, DESKTOP_ICON].contains(&found.role);
    Some(Control {
        name: found.name.chars().take(120).collect(),
        bounds,
        text: may_be_text(found.role) && (editable || found.role != COMBO_BOX),
        opens: file && double,
    })
}

/// How many pixels of the picture one unit of the service is. Programs disagree about that on
/// enlarged screens, so the window itself is the measure: its place is known from both sides.
/// None: the program answers with places that are of no use, and names without places help nobody.
pub(super) fn scale(frame: (i32, i32, i32, i32), window: Rect) -> Option<i32> {
    let (x, y, width, height) = frame;
    if width < 1 || height < 1 {
        return None;
    }
    let edges = |x: i32, y: i32, width: i64, height: i64, by: i64| {
        let (x, y) = (i64::from(x) * by, i64::from(y) * by);
        [x, y, x + width * by, y + height * by]
    };
    let real = edges(window.x, window.y, window.width.into(), window.height.into(), 1);
    (1..=3).find(|by| {
        let told = edges(x, y, width.into(), height.into(), (*by).into());
        told.iter().zip(&real).all(|(a, b)| (a - b).abs() <= APART)
    })
}

/// The file managers and desktops of the common Linux systems, by the class of their windows.
pub(super) fn holds_files(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    let name = class.rsplit('.').next().unwrap_or(&class);
    [
        "nemo", "nemo-desktop", "nautilus", "caja", "thunar", "pcmanfm", "pcmanfm-qt", "xfdesktop",
        "desktop_window", "dolphin", "files",
    ]
    .contains(&name)
}

/// The question whether this program opens files with one click, and the answer that says so.
pub(super) fn single_click(class: &str) -> Option<([&'static str; 4], &'static str)> {
    let class = class.to_ascii_lowercase();
    let settings = |schema| (["gsettings", "get", schema, "click-policy"], "'single'");
    match class.rsplit('.').next().unwrap_or(&class) {
        "nemo" | "nemo-desktop" => Some(settings("org.nemo.preferences")),
        "nautilus" => Some(settings("org.gnome.nautilus.preferences")),
        "caja" => Some(settings("org.mate.caja.preferences")),
        "thunar" => Some((["xfconf-query", "-c", "thunar", "-p/misc-single-click"], "true")),
        "xfdesktop" => Some((
            ["xfconf-query", "-c", "xfce4-desktop", "-p/desktop-icons/single-click"],
            "true",
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(role: u32, states: &[u32], place: (i32, i32, i32, i32)) -> Found {
        let mut bits = vec![0u32; 2];
        for state in states {
            bits[*state as usize / 32] |= 1 << (state % 32);
        }
        Found { role, name: "Save".into(), states: bits, place }
    }

    #[test]
    fn the_question_names_the_right_bits() {
        let bits = wanted(false);
        assert_eq!(bits.len(), 4);
        let set = |bits: &[i32], role: u32| bits[role as usize / 32] as u32 & (1 << (role % 32)) != 0;
        // Push button 43, link 88, entry 79, menu item 35; not a frame, an icon or a table cell.
        for role in [43, 88, 79, 35, 7, 44, 91] {
            assert!(set(&bits, role), "{role}");
        }
        for role in [0, 23, 26, 56, 95, 1] {
            assert!(!set(&bits, role), "{role}");
        }
        assert!(set(&wanted(true), 26) && set(&wanted(true), 56));
        assert_eq!(states(&[SHOWING]), [1 << 25, 0]);
        assert!(has(&[1 << 25, 0], SHOWING) && !has(&[1 << 25, 0], ACTIVE) && !has(&[], ACTIVE));
    }

    #[test]
    fn plain_words_are_no_text_field() {
        let place = (10, 20, 80, 30);
        assert!(control(found(61, &[SHOWING], place), 1, false, false).is_none());
        let field = control(found(61, &[SHOWING, EDITABLE], place), 1, false, false).unwrap();
        assert!(field.text && !field.opens);
        assert!(control(found(79, &[SHOWING], place), 1, false, false).unwrap().text);
        // A list to pick from is no field, one with typing is.
        assert!(!control(found(11, &[SHOWING], place), 1, false, false).unwrap().text);
        assert!(control(found(11, &[EDITABLE], place), 1, false, false).unwrap().text);
        let button = control(found(43, &[SHOWING], place), 2, false, false).unwrap();
        assert!(!button.text);
        assert_eq!(button.bounds, Rect { x: 20, y: 40, width: 160, height: 60 });
        // Nothing to click.
        assert!(control(found(43, &[SHOWING], (0, 0, 0, 0)), 1, false, false).is_none());
        assert!(control(found(43, &[SHOWING], (i32::MIN, 0, 9, 9)), 2, false, false).is_none());
        assert!(control(found(29, &[SHOWING], place), 1, true, true).is_none());
    }

    #[test]
    fn files_open_with_a_double_click_unless_the_program_says_otherwise() {
        let place = (10, 20, 80, 90);
        assert!(control(found(26, &[], place), 1, true, true).unwrap().opens);
        assert!(!control(found(26, &[], place), 1, true, false).unwrap().opens);
        assert!(!control(found(43, &[], place), 1, true, true).unwrap().opens);
        assert!(control(found(26, &[], place), 1, false, false).is_none(), "a picture on a page");
        for class in ["Nemo", "Nemo-desktop", "org.gnome.Nautilus", "Thunar", "Caja"] {
            assert!(holds_files(class) && single_click(class).is_some(), "{class}");
        }
        for class in ["firefox", "Google-chrome", "org.gnome.TextEditor", ""] {
            assert!(!holds_files(class) && single_click(class).is_none(), "{class}");
        }
    }

    #[test]
    fn places_that_do_not_fit_the_window_are_refused() {
        let window = Rect { x: 200, y: 160, width: 1600, height: 1200 };
        // With a title bar, and on a screen that is enlarged twice.
        assert_eq!(scale((199, 123, 1602, 1238), window), Some(1));
        assert_eq!(scale((100, 62, 800, 618), window), Some(2));
        // GTK 4 only knows places inside its window.
        assert_eq!(scale((0, 0, 1600, 1200), window), None);
        assert_eq!(scale((0, 0, 0, 0), window), None);
        assert_eq!(scale((-1, -1, -1, -1), window), None);
        // A window that fills the screen starts at 0 anyway.
        let full = Rect { x: 0, y: 0, width: 1920, height: 1080 };
        assert_eq!(scale((0, 0, 1920, 1080), full), Some(1));
    }
}
