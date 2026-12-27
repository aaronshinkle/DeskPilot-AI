//! Names and places for what a program or a page did not name itself: tick boxes, sliders, and rows or
//! signs that a page made clickable. Only words and places are needed here, so Windows and Linux
//! share it. `win32::controls` and `x11::names` read them.
use super::{Rect, aim::{self, Control}, listing};

/// What a page made clickable around more controls than this is its layout.
pub(super) const HOLDS: usize = 6;
pub(super) const NO_WORDS: &str = "(clickable, without words)";

/// Not only a sign such as a star.
pub(super) fn speaks(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

pub(super) fn within_of(outer: &Rect, inner: &Rect) -> bool {
    aim::contains(outer, aim::center(inner))
}

/// The words in the line of a box that has no name of its own, up to the third.
pub(super) fn beside(bounds: &Rect, texts: &[listing::Words]) -> String {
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

/// A slider is clicked at its handle: anywhere else, the click would change it.
pub(super) fn slider(bounds: &Rect, name: &str, [now, least, most]: [f64; 3], texts: &[listing::Words]) -> Option<Control> {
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

/// Only a number, such as "-15", "35%" or "20 px". Beside a slider this is what it is set to, and
/// not what it is called.
pub(super) fn only_a_value(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    letters == 0 || letters <= 3 && text.trim().trim_start_matches(['-', '+', '\u{2212}']).starts_with(|c: char| c.is_ascii_digit())
}

/// The words left of a slider in its line, or right above it.
pub(super) fn before(bounds: &Rect, texts: &[listing::Words]) -> String {
    let speaks = |text: &str| speaks(text) && !only_a_value(text);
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

/// Tick boxes of lines that were scrolled under a search field. Windows still names them, but a click
/// goes into the field: on 2026-12-27 a model clicked such a box twenty times. A text with boxes in it
/// is a field too, and a high one.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn under_a_field(controls: &[Control], fields: &[Rect]) -> Vec<usize> {
    const ONE_LINE: u32 = 60;
    let covered = |bounds: &Rect| fields.iter().any(|field| field.height <= ONE_LINE && within_of(field, bounds));
    (0..controls.len()).filter(|&index| controls[index].tick && covered(&controls[index].bounds)).collect()
}

/// Something lies over the middle of a line, such as a bar over a list that was scrolled. Its words
/// that are clear of that can still be clicked.
pub(super) fn in_sight(line: &Rect, cover: &Rect, texts: &[listing::Words]) -> Option<Rect> {
    const LINE: u32 = 120;
    /// The bar goes on a little beyond the field that is on it.
    const CLEAR: i32 = 12;
    let clear = |at: &Rect| {
        let (_, y) = aim::center(at);
        y >= cover.y + cover.height as i32 + CLEAR || y <= cover.y - CLEAR
    };
    let words = |(text, at): &&listing::Words| speaks(text) && within_of(line, at) && clear(at);
    (line.height <= LINE).then(|| texts.iter().find(words).map(|(_, at)| *at)).flatten()
}

/// A large area is named by the words in it, so that is where the click belongs when its middle is
/// empty. Words on a button of its own are not meant.
pub(super) fn on_words(area: &Rect, controls: &[Control], texts: &[listing::Words]) -> Option<Rect> {
    const LINE: u32 = 80;
    let middle = aim::center(area);
    if area.height <= LINE || texts.iter().any(|(_, at)| aim::contains(at, middle)) {
        return None;
    }
    let own = |at: &Rect| !controls.iter().any(|control| within_of(&control.bounds, at));
    texts.iter().find(|(text, at)| speaks(text) && within_of(area, at) && own(at)).map(|(_, at)| *at)
}

/// Rows, tiles and words that a page made clickable without a button or a link. Windows knows that
/// they can be pressed, but not as what. Their name is what is written in them.
pub(super) fn made_clickable(controls: &[Control], mut loose: Vec<(Control, u64)>, texts: &[listing::Words]) -> Vec<(Control, u64)> {
    let area = |bounds: &Rect| i64::from(bounds.width) * i64::from(bounds.height);
    let cover = |one: &Control| controls.iter().find(|control| within_of(&control.bounds, &one.bounds)).map(|control| control.bounds);
    // Inside a button or link its words count as clickable too, and around several controls it is layout.
    loose.retain(|(one, _)| {
        // And where something else lies over its middle, such as a bar above a list, a click would hit that.
        cover(one).is_none_or(|cover| in_sight(&one.bounds, &cover, texts).is_some())
            && controls.iter().filter(|control| within_of(&one.bounds, &control.bounds)).count() <= HOLDS
    });
    loose.sort_by_key(|(one, _)| std::cmp::Reverse(area(&one.bounds)));
    let mut kept: Vec<(Control, u64)> = Vec::new();
    for (mut one, id) in loose {
        if one.name.trim().is_empty() {
            let inside: Vec<_> = texts.iter().filter(|(_, at)| within_of(&one.bounds, at)).collect();
            let plain = !inside.iter().any(|(text, _)| speaks(text));
            one.name = inside.iter().filter(|(text, _)| plain || speaks(text)).take(6).map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(", ");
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
        // A day of a calendar has the name of the only event in it, but its middle is empty and makes a
        // new event. What is meant is the one inside.
        let same = |outer: &Control| outer.name == one.name && within_of(&outer.bounds, &one.bounds);
        if !one.name.starts_with(NO_WORDS) && let Some(outer) = kept.iter_mut().find(|(outer, _)| same(outer)) {
            *outer = (one, id);
            continue;
        }
        // The words of a row are the row. Something else in it, such as a star or a cross, is not.
        let words = texts.iter().any(|(text, at)| *at == one.bounds && speaks(text));
        if words && kept.iter().any(|(outer, _)| within_of(&outer.bounds, &one.bounds)) {
            continue;
        }
        kept.push((one, id));
    }
    for (one, _) in &mut kept {
        if let Some(there) = cover(one).and_then(|cover| in_sight(&one.bounds, &cover, texts)) {
            one.bounds = there;
        } else if let Some(there) = on_words(&one.bounds, controls, texts) {
            one.bounds = there;
        }
    }
    kept.sort_by_key(|(one, _)| (one.bounds.y, one.bounds.x));
    kept
}
