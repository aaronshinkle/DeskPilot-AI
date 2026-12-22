//! Keyboard shortcuts as text, such as `Ctrl+Alt+Space`. Turning a key into a system code is left to each system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

const NAMED: &[&str] = &[
    "Escape", "Delete", "Insert", "PageUp", "PageDown", "Pause", "Enter", "Space", "Tab", "Home",
    "End", "Up", "Down", "Left", "Right", "Back",
];

impl Shortcut {
    /// None for anything unusable, including a key with no modifier.
    pub fn parse(s: &str) -> Option<Self> {
        let mut r = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: String::new(),
        };
        for p in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => r.ctrl = true,
                "alt" => r.alt = true,
                "shift" => r.shift = true,
                "win" | "windows" | "super" => r.win = true,
                _ if !r.key.is_empty() => return None,
                other => r.key = key(other)?,
            }
        }
        (!r.key.is_empty() && (r.ctrl || r.alt || r.shift || r.win)).then_some(r)
    }
}

fn key(lower: &str) -> Option<String> {
    let name = match lower {
        "esc" => "escape",
        "del" => "delete",
        "ins" => "insert",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "break" => "pause",
        "return" => "enter",
        "backspace" => "back",
        n => n,
    };
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.to_ascii_uppercase());
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then(|| format!("F{n}"));
    }
    NAMED
        .iter()
        .find(|k| k.eq_ignore_ascii_case(name))
        .map(|k| k.to_string())
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.win, "Win+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(if self.key == "Escape" {
            "Esc"
        } else {
            &self.key
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_defaults_and_their_spellings() {
        for (s, shown) in [
            ("Ctrl+Alt+Shift+Escape", "Ctrl+Alt+Shift+Esc"),
            ("control + alt + SPACE", "Ctrl+Alt+Space"),
            ("win+pgdn", "Win+PageDown"),
            ("shift+f12", "Shift+F12"),
            ("alt+7", "Alt+7"),
        ] {
            let k = Shortcut::parse(s).unwrap();
            assert_eq!(k.to_string(), shown);
            assert_eq!(Shortcut::parse(shown), Some(k));
        }
    }
    #[test]
    fn unusable_ones() {
        for s in [
            "",
            "Space",
            "Ctrl+Alt",
            "Ctrl+A+B",
            "Ctrl+Nonsense",
            "Ctrl+F25",
            "Ctrl+F0",
        ] {
            assert_eq!(Shortcut::parse(s), None, "{s}");
        }
    }
}
