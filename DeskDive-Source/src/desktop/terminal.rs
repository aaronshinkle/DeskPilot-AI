//! Terminals that were open before a task are left alone unless the person speaks of them.
//!
//! Something may be running in one: a server, an editor, another assistant. A single Ctrl+C ends
//! it. The model is not asked for this, the program refuses the step. It can still open a terminal
//! of its own. That limits belong outside the model is also how NVIDIA's NOCA does it (Apache-2.0);
//! no code was copied.

use std::sync::atomic::{AtomicBool, Ordering};

static GUARDED: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);

#[cfg_attr(windows, allow(dead_code))]
pub(crate) const REFUSED: &str = "This terminal was open before the task and something may be running in it, so nothing was pressed. The user did not ask for it. Use another window. If the task needs a terminal, open a new one with Ctrl+Alt+T.";

/// Before the desktop of a run is opened. Off unless the program that runs the engine wants it.
pub fn guard(on: bool) {
    GUARDED.store(on, Ordering::Release);
    WANTED.store(false, Ordering::Release);
}

/// What the person said or typed. Once they speak of a terminal, it stays open to the run.
pub fn heard(request: &str) {
    if speaks_of_one(request) {
        WANTED.store(true, Ordering::Release);
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn guarded() -> bool {
    GUARDED.load(Ordering::Acquire)
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn closed() -> bool {
    guarded() && !WANTED.load(Ordering::Acquire)
}

fn speaks_of_one(request: &str) -> bool {
    const WORDS: [&str; 9] = [
        "terminal", "terminals", "console", "shell", "bash", "command", "commands", "claude", "codex",
    ];
    request
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| WORDS.contains(&word))
}

/// By the class of the window, as in "gnome-terminal-server" or "org.kde.konsole".
#[cfg(any(target_os = "linux", test))]
pub(crate) fn is_one(class: &str) -> bool {
    const NAMES: [&str; 14] = [
        "xterm", "uxterm", "urxvt", "rxvt", "konsole", "kitty", "alacritty", "tilix", "terminator",
        "guake", "yakuake", "wezterm", "ghostty", "foot",
    ];
    let class = class.to_lowercase();
    class.contains("terminal") || class.split(['.', '-', '_', ' ']).any(|part| NAMES.contains(&part))
}

/// Keys that go to the desktop whatever window is in front, and keys that do nothing by themselves.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn passes_by(key: &str, held: &[String]) -> bool {
    let is = |key: &str, names: &[&str]| names.iter().any(|name| key.eq_ignore_ascii_case(name));
    let main = |key: &str| is(key, &["super", "super_l", "super_r", "meta", "win", "windows", "cmd", "command"]);
    let ctrl = |key: &str| is(key, &["ctrl", "control", "control_l", "control_r"]);
    let alt = |key: &str| is(key, &["alt", "alt_l", "alt_r", "option"]);
    let shift = |key: &str| is(key, &["shift", "shift_l", "shift_r"]);
    let any = |test: &dyn Fn(&str) -> bool| held.iter().any(|key| test(key));
    main(key)
        || ctrl(key)
        || alt(key)
        || shift(key)
        || any(&main)
        || (any(&ctrl) && any(&alt))
        || (any(&alt) && is(key, &["tab", "f1", "f2"]))
        || is(key, &["printscreen", "print"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_request_that_speaks_of_a_terminal_opens_one() {
        for text in ["Type ls in the terminal", "run this command", "Tell Claude to go on", "open a Terminal."] {
            assert!(speaks_of_one(text), "{text}");
        }
        for text in ["Open up the World Crown.", "open calculator", "determine the price", "seashells"] {
            assert!(!speaks_of_one(text), "{text}");
        }
    }

    #[test]
    fn terminals_are_known_by_their_class() {
        for class in ["Gnome-terminal", "gnome-terminal-server", "XTerm", "org.kde.konsole", "Xfce4-terminal", "kitty"] {
            assert!(is_one(class), "{class}");
        }
        for class in ["Google-chrome", "firefox", "Nemo", "deskpilot", "Footnote"] {
            assert!(!is_one(class), "{class}");
        }
    }

    #[test]
    fn keys_for_the_desktop_pass_and_keys_for_the_terminal_do_not() {
        let held = |keys: &[&str]| keys.iter().map(|key| key.to_string()).collect::<Vec<_>>();
        for (key, before) in [
            ("Ctrl", held(&[])),
            ("t", held(&["Ctrl", "Alt"])),
            ("Tab", held(&["Alt"])),
            ("Super", held(&[])),
            ("d", held(&["Super"])),
        ] {
            assert!(passes_by(key, &before), "{before:?} {key}");
        }
        for (key, before) in [
            ("c", held(&["Ctrl"])),
            ("t", held(&["Ctrl", "Shift"])),
            ("F4", held(&["Alt"])),
            ("Enter", held(&[])),
            ("Escape", held(&[])),
        ] {
            assert!(!passes_by(key, &before), "{before:?} {key}");
        }
    }
}
