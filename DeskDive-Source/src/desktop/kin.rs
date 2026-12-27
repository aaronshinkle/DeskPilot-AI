//! Two entries of a list from the same sender, maker or folder are easily mixed up: a model that
//! was to answer the invoice of a shop opened its quote, found an amount in it and was content.
//! When another entry of the same origin is named more like what the user asked for and was never
//! opened, the model is told so once.
use std::{collections::HashSet, sync::Mutex};

#[derive(Default)]
struct Kin {
    /// The words of the task that say something.
    wish: HashSet<String>,
    opened: Vec<String>,
    told: HashSet<String>,
}

static KIN: Mutex<Option<Kin>> = Mutex::new(None);

/// Common in tasks, and in names they say nothing about which one is meant.
const PLAIN: &[&str] = &[
    "about", "after", "again", "also", "been", "before", "each", "every", "find", "from", "have", "into", "leave", "make", "message", "more", "move", "name", "number", "open", "other", "page", "please", "read", "save", "send", "that", "their", "them",
    "then", "there", "these", "they", "this", "time", "type", "what", "when", "where", "which", "with", "work", "write", "your",
];

/// "Invoices" and "invoice" are the same wish.
fn words(text: &str) -> HashSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 4 && !PLAIN.contains(word))
        .map(|word| word.strip_suffix('s').unwrap_or(word).to_owned())
        .collect()
}

/// Where an entry comes from, and what it is about.
fn parts(name: &str) -> Option<(&str, &str)> {
    let (from, about) = name.split_once(", ")?;
    (from.chars().count() >= 4 && !about.trim().is_empty() && !from.starts_with("box:")).then(|| (from.trim(), about.trim()))
}

impl Kin {
    fn clicked(&mut self, name: &str) {
        if parts(name).is_some() && !self.opened.iter().any(|other| other == name) {
            self.opened.push(name.to_owned());
        }
    }

    fn hint<'a>(&mut self, shown: impl Iterator<Item = &'a str>) -> Option<String> {
        let fits = |about: &str| words(about).intersection(&self.wish).count();
        for name in shown {
            let Some((from, about)) = parts(name) else { continue };
            if self.told.contains(name) || self.opened.iter().any(|other| other == name) {
                continue;
            }
            let mine = fits(about);
            let family: Vec<_> = self.opened.iter().filter(|other| parts(other).is_some_and(|(other, _)| other == from)).collect();
            // One of the family that fits as well was opened: it knows.
            if mine == 0 || family.is_empty() || family.iter().any(|other| parts(other).is_some_and(|(_, about)| fits(about) >= mine)) {
                continue;
            }
            let text = format!("\nNot opened yet: \"{name}\". It is from the same source as \"{}\", which you opened, and its name is closer to the words of the user. Open it and compare before you rely on the other one. If you already acted on the wrong one, put that right.", family[0]);
            self.told.insert(name.to_owned());
            return Some(text);
        }
        None
    }
}

fn with<T>(change: impl FnOnce(&mut Kin) -> T) -> T {
    change(KIN.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_default())
}

pub(crate) fn start(task: &str) {
    with(|kin| *kin = Kin { wish: words(task), ..Kin::default() });
}

/// None: the task mentions `label`, or nothing can be said about it. Otherwise what to tell the
/// model, which set the brightness to the value that was meant for the volume.
pub(crate) fn unasked(label: &str) -> Option<String> {
    let label = label.trim();
    let missing = with(|kin| {
        let names = words(label);
        !names.is_empty() && !kin.wish.is_empty() && names.is_disjoint(&kin.wish)
    });
    missing.then(|| {
        crate::diary::note("The user's words do not name this slider. Told the AI to make sure that it is meant.");
        format!(" The user's words do not contain \"{label}\". Read them again: change it only if it is what they mean, and if you changed it already without need, set it back.")
    })
}

/// The same before a value is set by the next step of a group, when the model has not read the hint
/// above yet. Once for each control: after that it is meant.
pub(crate) fn unread(label: &str) -> Option<String> {
    let label = label.trim();
    let hint = unasked(label)?;
    with(|kin| kin.told.insert(format!("value of {label}"))).then(|| {
        crate::diary::note("The value for it came in the same answer. Not set, asking the AI first.");
        format!("Nothing was set, and the steps after this one were not done.{hint} If it is right, click it and type the value again.")
    })
}

/// The model set it in a step of its own, after it had read the hint: it is meant.
pub(crate) fn meant(label: &str) {
    with(|kin| kin.told.insert(format!("value of {}", label.trim())));
}

/// Written behind the name of an entry that was clicked before.
pub(crate) const OPENED: &str = " [opened]";

pub(crate) fn was_opened(name: &str) -> bool {
    with(|kin| kin.opened.iter().any(|other| other == name))
}

pub(crate) fn clicked(name: &str) {
    with(|kin| kin.clicked(name));
}

/// With the list of the newest picture.
pub(crate) fn hint<'a>(shown: impl Iterator<Item = &'a str>) -> String {
    let text = with(|kin| kin.hint(shown)).unwrap_or_default();
    if !text.is_empty() {
        crate::diary::note("Another entry from the same source is named more like the task. Told the AI to look at it.");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_that_is_named_like_the_task_is_pointed_out_once() {
        let mut kin = Kin { wish: words("Find the invoice from Harbor Print and star the message with the time of the dentist."), ..Kin::default() };
        let list = ["Harbor Print, Your quote", "Harbor Print, Invoice for your order", "Mira Olsen, Photos", "Library, Invoices and more"];
        // Nothing was opened, or something else was.
        assert_eq!(kin.hint(list.into_iter()), None);
        kin.clicked("Mira Olsen, Photos");
        assert_eq!(kin.hint(list.into_iter()), None);
        kin.clicked("Harbor Print, Your quote");
        let text = kin.hint(list.into_iter()).unwrap();
        assert!(text.contains("yet: \"Harbor Print, Invoice for your order\"") && text.contains("as \"Harbor Print, Your quote\""), "{text}");
        assert_eq!(kin.hint(list.into_iter()), None);
        // The right one first, the other one never matters.
        let mut kin = Kin { wish: kin.wish, ..Kin::default() };
        kin.clicked("Harbor Print, Invoice for your order");
        assert_eq!(kin.hint(["Harbor Print, Your quote", "Harbor Print, Second invoice"].into_iter()), None);
        // What the user did not name is pointed out. Without a task nothing is known.
        start("Set the volume to 80% and Night light: on");
        assert!(unasked("Volume").is_none() && unasked("Night light").is_none() && unasked("").is_none());
        assert!(unasked("Brightness").unwrap().contains("do not contain \"Brightness\""));
        assert!(unread("Volume").is_none() && unread("Brightness").unwrap().starts_with("Nothing was set") && unread("Brightness").is_none(), "once");
        meant("Contrast");
        assert!(unread("Contrast").is_none() && unread("Balance").is_some());
        start("");
        assert!(unasked("Brightness").is_none());
        clicked("Library, Two books are due");
        assert!(was_opened("Library, Two books are due") && !was_opened("Library, New books"));
        start("");
        assert!(!was_opened("Library, Two books are due"));
        // Tick boxes and plain buttons are no entries.
        kin.clicked("box: Mira Olsen, Photos");
        kin.clicked("Reply");
        assert_eq!(kin.opened.len(), 1);
    }
}
