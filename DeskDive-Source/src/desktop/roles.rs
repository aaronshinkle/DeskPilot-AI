//! What the accessibility service of Linux calls its controls, and which of them count here.
//! No calls in this file, so its tests run everywhere. `x11::names` does the talking.

use super::{Rect, aim::Control};

/// Numbers of `AtspiRole` in at-spi2-core.
const CHECK_BOX: u32 = 7;
const CHECK_MENU_ITEM: u32 = 8;
const COMBO_BOX: u32 = 11;
const DESKTOP_ICON: u32 = 13;
const ICON: u32 = 26;
const IMAGE: u32 = 27;
const LIST_ITEM: u32 = 32;
const MENU: u32 = 33;
const MENU_ITEM: u32 = 35;
const PAGE_TAB: u32 = 37;
const PANEL: u32 = 39;
const PASSWORD_TEXT: u32 = 40;
const PUSH_BUTTON: u32 = 43;
const RADIO_BUTTON: u32 = 44;
const RADIO_MENU_ITEM: u32 = 45;
pub(super) const SLIDER: u32 = 51;
const SPIN_BUTTON: u32 = 52;
const TABLE_CELL: u32 = 56;
const TEXT: u32 = 61;
const TOGGLE_BUTTON: u32 = 62;
const PARAGRAPH: u32 = 73;
const ENTRY: u32 = 79;
const SECTION: u32 = 85;
const LINK: u32 = 88;
const TABLE_ROW: u32 = 90;
const TREE_ITEM: u32 = 91;
/// Web pages. Firefox and Chrome call them by the second, some others by the first.
pub(super) const PAGES: [u32; 2] = [82, 95];

/// Numbers of `AtspiStateType`.
pub(super) const ACTIVE: u32 = 1;
pub(super) const EDITABLE: u32 = 7;
pub(super) const SHOWING: u32 = 25;
pub(super) const SENSITIVE: u32 = 24;
pub(super) const VERTICAL: u32 = 29;
const CHECKED: u32 = 4;
const EXPANDABLE: u32 = 9;
pub(super) const FOCUSED: u32 = 12;
const PRESSED: u32 = 20;
const SELECTED: u32 = 23;
const INDETERMINATE: u32 = 32;
const HAS_POPUP: u32 = 42;

pub(super) const SCROLL_BAR: u32 = 48;
/// Words that nobody can click. Chrome gives every piece of text as the first of these. Firefox
/// keeps it inside paragraphs and the like.
pub(super) const WORDS: u32 = 116;
pub(super) const PARTS: [u32; 10] = [29, 56, 57, 58, 73, 81, 83, 85, 32, 116];

/// What a page can make clickable without a button or a link.
pub(super) const LOOSE: [u32; 6] = [PANEL, SECTION, PARAGRAPH, TABLE_ROW, TABLE_CELL, IMAGE];

/// How far apart the edges of a window may be by the two ways of asking. One counts the title
/// bar or the shadow and the other does not.
const APART: i64 = 110;

const ALWAYS: [u32; 19] = [
    CHECK_BOX, CHECK_MENU_ITEM, COMBO_BOX, LIST_ITEM, MENU, MENU_ITEM, PAGE_TAB, PASSWORD_TEXT,
    PUSH_BUTTON, RADIO_BUTTON, RADIO_MENU_ITEM, SPIN_BUTTON, TEXT, TOGGLE_BUTTON, ENTRY, LINK,
    TREE_ITEM, DESKTOP_ICON, SLIDER,
];
/// Files are icons or cells of a table. Elsewhere those are pictures and plain numbers.
const FILES: [u32; 2] = [ICON, TABLE_CELL];

pub(super) fn counts(role: u32, files: bool) -> bool {
    ALWAYS.contains(&role) || files && FILES.contains(&role)
}

/// The wanted roles as the service wants to hear them: one bit each.
pub(super) fn wanted(files: bool) -> Vec<i32> {
    roles((0..128).filter(|role| counts(*role, files)))
}

pub(super) fn roles(wanted: impl IntoIterator<Item = u32>) -> Vec<i32> {
    let mut bits = [0u32; 4];
    for role in wanted {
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

/// Controls that do one thing when pressed. Menus are left out: opened this way, some keep the keyboard.
pub(super) fn pressable(role: u32) -> bool {
    [PUSH_BUTTON, TOGGLE_BUTTON, CHECK_BOX, RADIO_BUTTON, LINK, PAGE_TAB].contains(&role)
}

/// Whether something is a switch, tick box or round button, which is on or off.
pub(super) fn may_be_on(role: u32) -> bool {
    [CHECK_BOX, CHECK_MENU_ITEM, RADIO_BUTTON, RADIO_MENU_ITEM, TOGGLE_BUTTON].contains(&role)
}

/// A tick box or a round choice, which leaves everything else on the page as it is.
pub(super) fn ticks(role: u32) -> bool {
    [CHECK_BOX, RADIO_BUTTON].contains(&role)
}

/// An entry of a list that is selected now, such as a file.
pub(super) fn picked(role: u32, states: &[u32]) -> bool {
    [LIST_ITEM, TREE_ITEM, ICON, TABLE_CELL, DESKTOP_ICON].contains(&role) && has(states, SELECTED)
}

/// Whether the program tells that something is switched off for now. Links always work.
pub(super) fn may_be_locked(role: u32) -> bool {
    role != LINK
}

/// The value of this one is chosen from a list and not written.
pub(super) fn chosen(role: u32) -> bool {
    role == COMBO_BOX
}

/// The first action of what a page made clickable itself. Browsers call it "click". What only lies
/// inside of such a thing has another word for it.
pub(super) fn made_to_click(action: &str) -> bool {
    action.trim().eq_ignore_ascii_case("click")
}

/// None for a box that is partly ticked, and for a button that only opens a menu.
pub(super) fn on(role: u32, states: &[u32]) -> Option<bool> {
    let opens = role == TOGGLE_BUTTON && (has(states, HAS_POPUP) || has(states, EXPANDABLE));
    (may_be_on(role) && !opens && !has(states, INDETERMINATE))
        .then(|| has(states, CHECKED) || role == TOGGLE_BUTTON && has(states, PRESSED))
}

/// The field for the address of a page, close to the top of the window of a browser.
pub(super) fn address(role: u32, bounds: &Rect, window: &Rect) -> bool {
    const TOOLBAR: i32 = 200;
    [ENTRY, TEXT, COMBO_BOX].contains(&role) && (0..TOOLBAR).contains(&(bounds.y - window.y))
}

/// Browsers, and programs built from one, name the things on a page only after somebody has asked.
pub(super) fn browser(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    ["firefox", "chrom", "brave", "edge", "vivaldi", "opera", "librewolf", "zen"].iter().any(|name| class.contains(name))
}

/// Where a page is scrolled to and how much of it is visible, both in percent: `view` is the top
/// and height of what is seen, `all` that of the whole page.
pub(super) fn part(view: (i32, i32), all: (i32, i32)) -> Option<(f64, f64)> {
    let hidden = f64::from(all.1) - f64::from(view.1);
    if view.1 < 40 || hidden < 8.0 {
        return None;
    }
    let above = (f64::from(view.0) - f64::from(all.0)).clamp(0.0, hidden);
    Some((above / hidden * 100.0, f64::from(view.1) / f64::from(all.1) * 100.0))
}

/// The words of a part of a page. Other parts inside it stand there as one strange character.
pub(super) fn words(text: &str) -> String {
    const LONG: usize = 80;
    let text = text.replace('\u{fffc}', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONG).collect()
}

/// All of a text that is too long for `words`, as far as a model has use for it.
pub(super) fn paragraph(text: &str) -> Option<String> {
    const LONG: usize = 80;
    const MOST: usize = 700;
    let text = text.replace('\u{fffc}', " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (text.chars().count() > LONG).then(|| text.chars().take(MOST).collect())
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
pub(super) fn control(found: Found, scale: f64, files: bool, double: bool) -> Option<Control> {
    let editable = has(&found.states, EDITABLE);
    if !counts(found.role, files) || found.role == SLIDER || found.role == TEXT && !editable {
        return None;
    }
    let bounds = bounds(found.place, scale)?;
    let file = files && [ICON, TABLE_CELL, LIST_ITEM, DESKTOP_ICON].contains(&found.role);
    Some(Control {
        name: found.name.chars().take(120).collect(),
        bounds,
        text: may_be_text(found.role) && (editable || found.role != COMBO_BOX),
        opens: file && double,
        tick: ticks(found.role),
    })
}

/// A place in pixels. None for what is too small or cannot be right.
pub(super) fn bounds((x, y, width, height): (i32, i32, i32, i32), scale: f64) -> Option<Rect> {
    if width < 4 || height < 4 || width > 1 << 20 || height > 1 << 20 {
        return None;
    }
    let pixels = |value: i32| {
        let value = (f64::from(value) * scale).round();
        (value.abs() < f64::from(1 << 24)).then_some(value as i32)
    };
    Some(Rect { x: pixels(x)?, y: pixels(y)?, width: pixels(width)? as u32, height: pixels(height)? as u32 })
}

/// How many pixels of the picture one unit of the service is. Programs disagree about that on
/// enlarged screens, so the window itself is the measure: its place is known from both sides.
/// None: the program answers with places that are of no use, and names without places help nobody.
pub(super) fn scale(frame: (i32, i32, i32, i32), window: Rect) -> Option<f64> {
    let (x, y, width, height) = frame;
    if width < 1 || height < 1 {
        return None;
    }
    if let Some(part) = enlarged(frame, window) {
        return Some(part);
    }
    let edges = |x: i32, y: i32, width: i64, height: i64, by: i64| {
        let (x, y) = (i64::from(x) * by, i64::from(y) * by);
        [x, y, x + width * by, y + height * by]
    };
    let real = edges(window.x, window.y, window.width.into(), window.height.into(), 1);
    (1..=3).find(|by| {
        let told = edges(x, y, width.into(), height.into(), (*by).into());
        told.iter().zip(&real).all(|(a, b)| (a - b).abs() <= APART)
    }).map(f64::from)
}

/// Chrome counts in larger units when the text of the desktop is enlarged, for example by 1.2.
/// Then both sides of its window are too small by the same factor, which no title bar or shadow does.
fn enlarged((x, y, width, height): (i32, i32, i32, i32), window: Rect) -> Option<f64> {
    let wide = f64::from(window.width) / f64::from(width);
    let high = f64::from(window.height) / f64::from(height);
    let by = (wide + high) / 2.0;
    if (wide - high).abs() > 0.02 || !(1.04..=3.1).contains(&by) {
        return None;
    }
    // The sizes are rounded, so 1.2 arrives as 1.2015.
    let near = (by * 20.0).round() / 20.0;
    let by = if (by - near).abs() < 0.01 { near } else { by };
    let close = |told: i32, real: i32| (f64::from(told) * by - f64::from(real)).abs() <= 16.0;
    (close(x, window.x) && close(y, window.y)).then_some(by)
}

/// The same for what is inside a web page. Chrome gives its own buttons in enlarged units, but
/// everything on the page in pixels (measured with Chrome 159 at 1.2).
pub(super) fn page_scale((x, y, width, height): (i32, i32, i32, i32), window: Rect, scale: f64) -> f64 {
    const LOOSE: f64 = 8.0;
    let fits = |by: f64| {
        let inside = |from: i32, long: i32, start: i32, size: u32| {
            f64::from(from) * by >= f64::from(start) - LOOSE
                && (f64::from(from) + f64::from(long)) * by <= f64::from(start) + f64::from(size) + LOOSE
        };
        width > 0 && height > 0 && inside(x, width, window.x, window.width) && inside(y, height, window.y, window.height)
    };
    if scale.fract() == 0.0 && fits(scale) { scale } else { 1.0 }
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
    fn switches_tell_whether_they_are_on() {
        let states = |all: &[u32]| found(0, all, (0, 0, 9, 9)).states;
        assert_eq!(on(CHECK_BOX, &states(&[CHECKED])), Some(true));
        assert_eq!(on(RADIO_BUTTON, &states(&[SHOWING])), Some(false));
        assert_eq!(on(TOGGLE_BUTTON, &states(&[PRESSED])), Some(true));
        assert_eq!(on(CHECK_BOX, &states(&[INDETERMINATE, CHECKED])), None, "partly");
        assert_eq!(on(TOGGLE_BUTTON, &states(&[HAS_POPUP])), None, "a menu");
        assert_eq!(on(PUSH_BUTTON, &states(&[PRESSED])), None);
    }

    #[test]
    fn ticks_selected_files_and_switched_off_buttons_are_told_apart() {
        let states = |all: &[u32]| found(0, all, (0, 0, 9, 9)).states;
        let place = (10, 20, 30, 30);
        assert!(control(found(CHECK_BOX, &[], place), 1.0, false, false).unwrap().tick);
        assert!(!control(found(PUSH_BUTTON, &[], place), 1.0, false, false).unwrap().tick);
        assert!(picked(ICON, &states(&[SELECTED])) && !picked(ICON, &states(&[SHOWING])));
        assert!(!picked(PAGE_TAB, &states(&[SELECTED])), "the open tab is not something that was chosen");
        assert!(may_be_locked(PUSH_BUTTON) && !may_be_locked(LINK));
        // A slider is asked for, and named in its own way.
        assert!(counts(SLIDER, false) && control(found(SLIDER, &[], place), 1.0, false, false).is_none());
        assert!(made_to_click("click") && made_to_click("Click"));
        for other in ["clickAncestor", "click ancestor", "showContextMenu", "", "press"] {
            assert!(!made_to_click(other), "{other}");
        }
    }

    #[test]
    fn a_long_text_is_kept_beside_its_short_name() {
        let long = "word ".repeat(200);
        assert_eq!(words(&long).chars().count(), 80);
        assert_eq!(paragraph(&long).unwrap().chars().count(), 700);
        assert_eq!(paragraph("A short line."), None);
    }

    #[test]
    fn a_long_page_tells_which_part_is_seen() {
        // As Chrome and Firefox give them: the page begins above the window once it is scrolled.
        assert_eq!(part((97, 600), (97, 2400)), Some((0.0, 25.0)));
        assert_eq!(part((97, 600), (-803, 2400)), Some((50.0, 25.0)));
        assert_eq!(part((97, 600), (-1703, 2400)), Some((100.0, 25.0)));
        assert_eq!(part((97, 600), (97, 603)), None, "all of it fits");
        assert_eq!(part((0, 0), (0, 900)), None);
        assert_eq!(words(" One\u{fffc}two\n three "), "One two three");
        assert!(browser("Google-chrome") && browser("firefox") && !browser("Nemo"));
    }

    #[test]
    fn plain_words_are_no_text_field() {
        let place = (10, 20, 80, 30);
        assert!(control(found(61, &[SHOWING], place), 1.0, false, false).is_none());
        let field = control(found(61, &[SHOWING, EDITABLE], place), 1.0, false, false).unwrap();
        assert!(field.text && !field.opens);
        assert!(control(found(79, &[SHOWING], place), 1.0, false, false).unwrap().text);
        // A list to pick from is no field, one with typing is.
        assert!(!control(found(11, &[SHOWING], place), 1.0, false, false).unwrap().text);
        assert!(control(found(11, &[EDITABLE], place), 1.0, false, false).unwrap().text);
        let button = control(found(43, &[SHOWING], place), 2.0, false, false).unwrap();
        assert!(!button.text);
        assert_eq!(button.bounds, Rect { x: 20, y: 40, width: 160, height: 60 });
        // Nothing to click.
        assert!(control(found(43, &[SHOWING], (0, 0, 0, 0)), 1.0, false, false).is_none());
        assert!(control(found(43, &[SHOWING], (i32::MIN, 0, 9, 9)), 2.0, false, false).is_none());
        assert!(control(found(29, &[SHOWING], place), 1.0, true, true).is_none());
    }

    #[test]
    fn files_open_with_a_double_click_unless_the_program_says_otherwise() {
        let place = (10, 20, 80, 90);
        assert!(control(found(26, &[], place), 1.0, true, true).unwrap().opens);
        assert!(!control(found(26, &[], place), 1.0, true, false).unwrap().opens);
        assert!(!control(found(43, &[], place), 1.0, true, true).unwrap().opens);
        assert!(control(found(26, &[], place), 1.0, false, false).is_none(), "a picture on a page");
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
        assert_eq!(scale((199, 123, 1602, 1238), window), Some(1.0));
        assert_eq!(scale((100, 62, 800, 618), window), Some(2.0));
        // GTK 4 only knows places inside its window.
        assert_eq!(scale((0, 0, 1600, 1200), window), None);
        assert_eq!(scale((0, 0, 0, 0), window), None);
        assert_eq!(scale((-1, -1, -1, -1), window), None);
        // A window that fills the screen starts at 0 anyway.
        let full = Rect { x: 0, y: 0, width: 1920, height: 1080 };
        assert_eq!(scale((0, 0, 1920, 1080), full), Some(1.0));
    }

    #[test]
    fn a_browser_on_a_desktop_with_larger_text_is_understood() {
        // As Chrome 159 told them on Linux Mint with text at 1.2: floating, full and moved.
        for (told, real) in [
            ((9, 9, 1052, 840), Rect { x: 12, y: 12, width: 1264, height: 1009 }),
            ((0, 0, 1596, 858), Rect { x: 0, y: 0, width: 1920, height: 1032 }),
            ((332, 124, 915, 666), Rect { x: 400, y: 150, width: 1100, height: 800 }),
            ((0, 0, 790, 749), Rect { x: 0, y: 0, width: 950, height: 900 }),
            // So small that the edges alone would pass for a window without enlargement.
            ((0, 0, 417, 333), Rect { x: 0, y: 0, width: 500, height: 400 }),
        ] {
            assert_eq!(scale(told, real), Some(1.2), "{told:?}");
        }
        // The terminal of Mint counts its title bar.
        assert_eq!(scale((32, 32, 934, 813), Rect { x: 32, y: 64, width: 934, height: 781 }), Some(1.0));
        // The size fits, the place does not.
        assert_eq!(scale((0, 0, 915, 666), Rect { x: 400, y: 150, width: 1100, height: 800 }), None);
    }

    #[test]
    fn a_page_counts_in_pixels_although_its_browser_does_not() {
        let window = Rect { x: 12, y: 12, width: 1264, height: 1009 };
        assert_eq!(page_scale((37, 138, 1213, 854), window, 1.2), 1.0);
        assert_eq!(page_scale((-1, -1, -1, -1), window, 1.2), 1.0);
        assert_eq!(page_scale((37, 138, 1213, 854), window, 1.0), 1.0);
        let large = Rect { x: 0, y: 0, width: 2000, height: 1600 };
        assert_eq!(page_scale((0, 100, 1000, 700), large, 2.0), 2.0);
        assert_eq!(page_scale((0, 200, 2000, 1400), large, 2.0), 1.0);
        let button = control(found(43, &[SHOWING], (92, 65, 28, 34)), 1.2, false, false).unwrap();
        assert_eq!(button.bounds, Rect { x: 110, y: 78, width: 34, height: 41 });
    }
}
