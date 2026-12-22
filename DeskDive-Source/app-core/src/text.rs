//! Labels, previews, clocks and cleaning of engine output.

/// A model name such as `google/gemini-3.8-flash`.
pub fn slug(s: &str) -> bool {
    s.len() <= 200
        && s.split('/').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphanumeric())
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._:@+~-".contains(c))
        })
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        s.chars().take(max - 1).chain(['\u{2026}']).collect()
    } else {
        s.into()
    }
}

/// One line for lists and logs.
pub fn preview(s: &str, max: usize) -> String {
    let line = s.replace("\r\n", "\n").replace('\n', " \u{23CE} ");
    cut(line.trim(), max)
}

/// The first four words, used as a preset's button text.
pub fn preset_label(prompt: &str) -> String {
    let words: Vec<_> = prompt.split_whitespace().take(4).collect();
    if words.is_empty() {
        "Preset".into()
    } else {
        cut(&words.join(" "), 24)
    }
}

/// `m:ss`, or `h:mm:ss` from one hour.
pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn seconds(clock: &str) -> u64 {
    clock.split(':').fold(0u64, |n, p| {
        n.saturating_mul(60)
            .saturating_add(p.trim().parse().unwrap_or(0))
    })
}

/// Removes terminal colour codes and control characters. Tabs and line breaks stay.
pub fn clean_block(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\x1B' {
            if !c.is_ascii_control() || matches!(c, '\t' | '\n' | '\r') {
                out.push(c);
            }
            continue;
        }
        match it.peek().copied() {
            Some('[') => {
                it.next();
                while it.next_if(|c| ('\x20'..='\x3F').contains(c)).is_some() {}
                it.next_if(|c| ('@'..='~').contains(c));
            }
            Some(']') => {
                it.next();
                // Ends at BEL or ESC \.
                while let Some(c) = it.next_if(|c| *c != '\x1B') {
                    if c == '\x07' {
                        break;
                    }
                }
            }
            Some(c) if ('@'..='_').contains(&c) => {
                it.next();
            }
            _ => {}
        }
    }
    out
}

/// One line as a terminal would leave it: text after the last carriage return wins.
pub fn clean_line(s: &str) -> String {
    let t = clean_block(s);
    t.rsplit('\r')
        .find(|p| !p.is_empty())
        .unwrap_or("")
        .replace('\n', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_names() {
        for ok in [
            "google/gemini-3.8-flash",
            "deepseek-flash",
            "a/b:free",
            "x/y@1+z~2",
        ] {
            assert!(slug(ok), "{ok}");
        }
        for bad in [
            "",
            " ",
            "a b",
            "/a",
            "a/",
            "a//b",
            "-a",
            "a/\u{e9}",
            &"a".repeat(201),
        ] {
            assert!(!slug(bad), "{bad}");
        }
    }
    #[test]
    fn labels_and_previews() {
        assert_eq!(
            preset_label("  Open   Notepad and type: Hello "),
            "Open Notepad and type:"
        );
        assert_eq!(preset_label(" "), "Preset");
        assert_eq!(
            preset_label("Antidisestablishmentarianism now")
                .chars()
                .count(),
            24
        );
        assert_eq!(
            preview("one\r\ntwo\nthree", 90),
            "one \u{23CE} two \u{23CE} three"
        );
        assert_eq!(
            preview("\u{e9}\u{e9}\u{e9}\u{e9}", 3),
            "\u{e9}\u{e9}\u{2026}"
        );
    }
    #[test]
    fn clocks() {
        for (n, s) in [(0, "0:00"), (65, "1:05"), (3725, "1:02:05")] {
            assert_eq!(clock(n), s);
            assert_eq!(seconds(s), n);
        }
        assert_eq!(seconds(""), 0);
    }
    #[test]
    fn terminal_codes_go() {
        assert_eq!(clean_line("\x1B[1;32mok\x1B[0m done"), "ok done");
        assert_eq!(clean_line("\x1B]0;title\x07text"), "text");
        assert_eq!(clean_line("\x1B]0;title\x1B\\text"), "text");
        assert_eq!(clean_line("10%\r50%\r100%\r"), "100%");
        assert_eq!(clean_line("bell\x07"), "bell");
        assert_eq!(clean_block("a\r\nb\tc"), "a\r\nb\tc");
    }
}
