//! A list that scrolls in a box of its own, such as a mailbox. A model sees the entries that are in
//! sight and takes them for all there are: on 2026-12-27 it opened the same fourteen messages again
//! and again, and the ones it looked for were above them. So the entries that were seen and are out
//! of sight now are named to it.
use std::{collections::HashMap, sync::Mutex};

use super::{Rect, aim, kin};

/// Fewer entries than this are no list.
const FEW: usize = 3;
/// In pixels. A list that got longer or shorter is not the same any more.
const SAME: f64 = 6.0;

struct Shelf {
    place: Rect,
    /// How long all of the list is, in pixels.
    long: f64,
    /// Where each entry stands in it.
    entries: Vec<(f64, String)>,
}

static SHELVES: Mutex<Vec<Shelf>> = Mutex::new(Vec::new());

pub(crate) fn start() {
    SHELVES.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

/// With every list of controls: `boxes` with how far each is scrolled and how much of it is in
/// sight, both in percent, and the entries on the screen with their centers.
pub(crate) fn text(boxes: &[(Rect, (f64, f64))], shown: &[(&str, (i32, i32))]) -> String {
    arrange(&mut SHELVES.lock().unwrap_or_else(|p| p.into_inner()), boxes, shown)
}

fn arrange(shelves: &mut Vec<Shelf>, boxes: &[(Rect, (f64, f64))], shown: &[(&str, (i32, i32))]) -> String {
    let mut old = std::mem::take(shelves);
    let mut text = String::new();
    for &(place, (at, size)) in boxes.iter().filter(|(_, (at, size))| (0.0..=100.0).contains(at) && *size > 0.0 && *size < 98.0) {
        let high = f64::from(place.height);
        let long = high * 100.0 / size;
        let from = at / 100.0 * (long - high);
        let in_sight = |y: f64| (from..from + high).contains(&y);
        let inside: Vec<_> = shown.iter().filter(|(_, at)| aim::contains(&place, *at)).collect();
        let mut count: HashMap<&str, usize> = HashMap::new();
        inside.iter().for_each(|(name, _)| *count.entry(name).or_default() += 1);
        // Twenty times "Edit" says nothing.
        let now: Vec<(f64, &str)> = inside.iter().filter(|(name, _)| count[name] == 1).map(|(name, (_, y))| (from + f64::from(y - place.y), *name)).collect();
        if now.len() < FEW {
            continue;
        }
        let mut entries = old
            .iter()
            .position(|shelf| shelf.place == place && (shelf.long - long).abs() < SAME)
            .map(|index| old.swap_remove(index).entries)
            .unwrap_or_default();
        // Another folder can have the same length.
        let known: Vec<&str> = entries.iter().filter(|(y, _)| in_sight(*y)).map(|(_, name)| name.as_str()).collect();
        let still = known.iter().filter(|name| now.iter().any(|(_, other)| other == *name)).count();
        if known.len() >= FEW && still * 2 < known.len() {
            entries.clear();
        }
        entries.retain(|(y, name)| !in_sight(*y) && !now.iter().any(|(_, other)| other == name));
        text += &told(&entries, from);
        entries.extend(now.into_iter().map(|(y, name)| (y, name.to_owned())));
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        shelves.push(Shelf { place, long, entries });
    }
    text
}

fn told(gone: &[(f64, String)], from: f64) -> String {
    const SOME: usize = 40;
    let (above, below): (Vec<_>, Vec<_>) = gone.iter().partition(|(y, _)| *y < from);
    let names = |side: &[&(f64, String)]| {
        let names: Vec<String> = side.iter().take(SOME).map(|(_, name)| format!("\"{name}\"{}", if kin::was_opened(name) { kin::OPENED } else { "" })).collect();
        names.join(", ") + if side.len() > SOME { ", and more" } else { "" }
    };
    let mut text = String::new();
    for (side, way) in [(&above, "above"), (&below, "below")] {
        if !side.is_empty() {
            text += &format!("\nAlso in this box, but out of sight {way}: {}. To click one of them, scroll there first.", names(side));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect { x: 100, y: 50, width: 400, height: 300 };

    /// Twenty messages of 60 pixels, five of them in sight.
    fn look(shelves: &mut Vec<Shelf>, first: usize, all: usize, name: impl Fn(usize) -> String) -> String {
        let names: Vec<(String, (i32, i32))> = (first..first + 5).map(|i| (name(i), (300, 50 + 30 + (i - first) as i32 * 60))).collect();
        let shown: Vec<(&str, (i32, i32))> = names.iter().map(|(name, at)| (name.as_str(), *at)).chain([("Reply", (900, 60))]).collect();
        let at = first as f64 / (all - 5) as f64 * 100.0;
        arrange(shelves, &[(BOX, (at, 500.0 / all as f64))], &shown)
    }

    #[test]
    fn entries_out_of_sight_are_named() {
        let mail = |i: usize| format!("Sender {i}, Subject");
        let mut shelves = Vec::new();
        assert_eq!(look(&mut shelves, 0, 20, mail), "");
        let text = look(&mut shelves, 4, 20, mail);
        assert!(text.contains("above: \"Sender 0, Subject\", \"Sender 1, Subject\", \"Sender 2, Subject\", \"Sender 3, Subject\". To"), "{text}");
        assert!(!text.contains("below") && !text.contains("Sender 4") && !text.contains("Reply"), "{text}");
        let text = look(&mut shelves, 0, 20, mail);
        assert!(text.contains("below: \"Sender 5, Subject\"") && !text.contains("above"), "{text}");
        // One was moved away: the list is shorter, and what is out of sight may not be true any more.
        assert_eq!(look(&mut shelves, 0, 19, mail), "");
        // Another folder of the same length at the same place.
        look(&mut shelves, 4, 19, mail);
        assert_eq!(look(&mut shelves, 4, 19, |i| format!("Archive {i}, Old")), "");
        // Entries of the same name cannot be told apart.
        let mut shelves = Vec::new();
        look(&mut shelves, 0, 20, |_| "Edit".into());
        assert_eq!(look(&mut shelves, 5, 20, |_| "Edit".into()), "");
        // All of it is in sight.
        assert_eq!(arrange(&mut shelves, &[(BOX, (0.0, 100.0))], &[]), "");
    }
}
