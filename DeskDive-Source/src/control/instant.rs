//! Recognizes exact local commands and hands their updates to the control gate.
use url::Url;

use super::{Action, NormPoint, Target, Update};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::desktop::{Media, WindowInfo};

pub(super) fn parse(text: &str) -> Option<Update> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 80 {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if [" and ", " then ", "然后", "接着", "并且", ";", "，", ","]
        .iter()
        .any(|connector| lower.contains(connector))
    {
        return None;
    }
    if let Some(update) = super::opening::parse(text) {
        return Some(update);
    }
    if lower.starts_with("open ") {
        return open_url(text["open ".len()..].trim());
    }

    let phrase = lower.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let phrase = phrase.trim_end_matches(['.', '!', '。', '！']);
    if let Some(chord) = phrase.strip_prefix("press ").and_then(chord) {
        return Some(Update::Ready(Action::Key { chord }));
    }
    let action = match phrase {
        "clear" | "clear screen" | "clear annotations" | "clear overlay" | "清除标注"
        | "清空标注" => Action::Clear,
        _ => Action::Scroll {
            target: Target::Point(NormPoint { x: 0.5, y: 0.5 }),
            delta: scroll_delta(phrase)?,
        },
    };
    Some(Update::Ready(action))
}

/// Keys named outright, such as "ctrl+t", "control shift t" or "escape".
fn chord(keys: &str) -> Option<Vec<String>> {
    let keys = keys
        .split(['+', ' '])
        .map(|key| {
            Some(match key {
                "ctrl" | "control" => "Ctrl",
                "alt" => "Alt",
                "shift" => "Shift",
                "win" | "windows" => "Win",
                "enter" | "return" => "Enter",
                "esc" | "escape" => "Escape",
                "tab" => "Tab",
                "space" => "Space",
                "home" => "Home",
                "end" => "End",
                "left" => "Left",
                "right" => "Right",
                "up" => "Up",
                "down" => "Down",
                "pageup" => "PageUp",
                "pagedown" => "PageDown",
                key if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => key,
                key if matches!(key.strip_prefix('f')?.parse(), Ok(1u8..=12)) => key,
                _ => return None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let (last, before) = keys.split_last()?;
    let modifier = |key: &&str| matches!(*key, "Ctrl" | "Alt" | "Shift" | "Win");
    // Closing something can lose work, so those keys take the normal way.
    if before.contains(&"Ctrl") && matches!(*last, "w" | "q" | "f4")
        || before.contains(&"Alt") && *last == "f4"
    {
        return None;
    }
    // "press a" may mean a button called A.
    (before.iter().all(modifier) && !modifier(last) && (!before.is_empty() || last.len() > 1))
        .then(|| keys.iter().map(|key| (*key).to_owned()).collect())
}

/// "click Next" and nothing more: the name of one control. Only for `models::motor::quick`.
pub(super) fn named_click(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let lower = text.to_ascii_lowercase();
    let start = ["click on ", "click ", "tap on ", "tap ", "press "]
        .iter()
        .find(|start| lower.starts_with(**start))?;
    // The same bytes: only ASCII letters were changed.
    let name = text[start.len()..].trim();
    let words: Vec<String> = name
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .collect();
    // Words that make it more than one plain click, or point at something without naming it.
    const MORE: [&str; 24] = [
        "and", "then", "twice", "double", "right", "until", "every", "all", "each", "if", "when",
        "after", "before", "times", "it", "that", "this", "here", "there", "or", "not", "unless",
        "around", "through",
    ];
    let plain = (1..=6).contains(&words.len())
        && name.chars().count() <= 60
        && !name.contains([',', ';', ':', '?', '+', '\n'])
        && name.chars().any(char::is_alphanumeric)
        && !words.iter().any(|word| MORE.contains(&word.as_str()));
    plain.then(|| name.to_owned())
}

/// A request that needs no model, given the right window.
pub(super) fn known(text: &str) -> bool {
    parse(text).is_some() || browser_keys(text).is_some() || match media(text) {
        // "Play it again" can be meant for a child with a piano, unless something was just paused here.
        Some(Media::Play) => PAUSED_HERE.load(Ordering::Relaxed),
        other => other.is_some(),
    }
}

/// Whether something was paused by a spoken or typed request and has not gone on since.
static PAUSED_HERE: AtomicBool = AtomicBool::new(false);

pub(super) fn done(media: Media) {
    match media {
        Media::Pause => PAUSED_HERE.store(true, Ordering::Relaxed),
        Media::Play => PAUSED_HERE.store(false, Ordering::Relaxed),
        _ => {}
    }
}

/// The way back from the last step, if it has one that is certain. A click has none.
static LAST: std::sync::Mutex<Option<(Action, String)>> = std::sync::Mutex::new(None);

/// `window` is where the step went. In another window the way back would hit something else.
pub(super) fn carried_out(update: &Update, window: Option<&str>) {
    let back = match update {
        Update::Ready(Action::Text(text)) if !text.contains(['\n', '\r']) => {
            Some(Action::Key { chord: vec!["ctrl".into(), "z".into()] })
        }
        Update::Ready(Action::Scroll { target, delta }) => Some(Action::Scroll { target: target.clone(), delta: -delta }),
        // Looking and waiting change nothing.
        Update::Ready(Action::Inspect { .. } | Action::Wait(_) | Action::Move { .. }) => return,
        _ => None,
    };
    *LAST.lock().unwrap_or_else(|broken| broken.into_inner()) =
        back.zip(window.map(str::to_owned));
}

pub(super) fn undoes(text: &str) -> bool {
    let text = text.trim().trim_end_matches(['.', '!']).to_ascii_lowercase();
    let text = text.strip_prefix("please ").unwrap_or(&text);
    matches!(
        text.strip_suffix(" please").unwrap_or(text).trim_end_matches(','),
        "undo" | "undo that" | "undo it" | "undo this" | "undo the last step" | "take that back" | "undo what you just did"
    )
}

/// Without a certain way back the model looks what can be done.
pub(super) fn undo(window: Option<&str>) -> Option<Update> {
    let (back, there) = LAST.lock().unwrap_or_else(|broken| broken.into_inner()).take()?;
    (window == Some(there.as_str())).then_some(Update::Ready(back))
}

pub(super) const PAUSE: &str = "media_pause";
pub(super) const PLAY: &str = "media_play";

/// "Pause this", "stop the video", "resume the music": Windows can do that by itself, whichever
/// window is in front. Only for what plays now, or what was paused that way.
pub(super) fn media(text: &str) -> Option<Media> {
    const THINGS: [&str; 16] = [
        "the video", "this video", "that video", "the music", "the song", "this song", "the movie", "the clip", "the audio",
        "the sound", "the playback", "video", "music", "the podcast", "the show", "the player",
    ];
    let lower = text.to_lowercase();
    let whole: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let whole = whole.join(" ");
    let mut text = whole.as_str();
    while let Some(rest) = ["please ", "okay ", "ok ", "now ", "just ", "can you ", "could you ", "go ahead and ", "and "]
        .iter()
        .find_map(|start| text.strip_prefix(start))
    {
        text = rest;
    }
    if let Some(volume) = volume(text) {
        return Some(volume);
    }
    let text = [" please", " now", " again"].iter().find_map(|end| text.strip_suffix(end)).unwrap_or(text);
    let (verb, rest) = text.split_once(' ').unwrap_or((text, ""));
    let thing = THINGS.contains(&rest);
    let any = thing || matches!(rest, "" | "it" | "this" | "that");
    match verb {
        "pause" if any => Some(Media::Pause),
        "stop" if thing => Some(Media::Pause),
        "unpause" | "play" if any => Some(Media::Play),
        "resume" if thing => Some(Media::Play),
        _ => None,
    }
}

pub(super) const VOLUME: &str = "volume";

/// "Turn it up a little", "volume down", "set the volume to 40 percent", "mute". Not a microphone.
fn volume(text: &str) -> Option<Media> {
    const THINGS: [&str; 10] = [
        "it", "the volume", "volume", "the sound", "sound", "the music", "the audio", "the video", "the computer", "this",
    ];
    let mut text = text;
    let mut by = 10_i8;
    loop {
        let (rest, step) = if let Some(rest) = [" a little bit", " a little", " a bit", " slightly", " a tad"].iter().find_map(|end| text.strip_suffix(end)) {
            (rest, 5)
        } else if let Some(rest) = [" a lot", " way", " much"].iter().find_map(|end| text.strip_suffix(end)) {
            (rest, 25)
        } else if let Some(rest) = [" please", " now", " more", " again", " some"].iter().find_map(|end| text.strip_suffix(end)) {
            (rest, by)
        } else {
            break;
        };
        (text, by) = (rest, step);
    }
    let to = |rest: &str| {
        let number = rest.strip_suffix(" percent").unwrap_or(rest);
        number.parse::<u8>().ok().filter(|level| *level <= 100).map(Media::Level)
    };
    for start in ["set the volume to ", "turn the volume to ", "turn the volume up to ", "turn the volume down to ", "put the volume at ", "set the volume at ", "volume to ", "volume "] {
        if let Some(level) = text.strip_prefix(start).and_then(to) {
            return Some(level);
        }
    }
    let up = Some(Media::Louder(by));
    let down = Some(Media::Louder(-by));
    match text {
        "volume up" | "louder" | "make it louder" => return up,
        "volume down" | "quieter" | "softer" | "make it quieter" | "make it softer" => return down,
        "mute" => return Some(Media::Mute(true)),
        "unmute" => return Some(Media::Mute(false)),
        _ => {}
    }
    let (verb, rest) = text.split_once(' ')?;
    if verb == "turn" {
        // "Turn up the volume" and "turn the volume up".
        return if let Some(thing) = rest.strip_prefix("up ").or_else(|| rest.strip_suffix(" up")) {
            THINGS.contains(&thing).then_some(up).flatten()
        } else if let Some(thing) = rest.strip_prefix("down ").or_else(|| rest.strip_suffix(" down")) {
            THINGS.contains(&thing).then_some(down).flatten()
        } else {
            None
        };
    }
    let sound = matches!(rest, "the volume" | "volume" | "the sound" | "the audio");
    match verb {
        "raise" | "increase" if sound => up,
        "lower" | "decrease" | "reduce" if sound => down,
        "mute" if THINGS.contains(&rest) => Some(Media::Mute(true)),
        "unmute" if THINGS.contains(&rest) => Some(Media::Mute(false)),
        _ => None,
    }
}

pub(super) fn media_step(media: Media) -> Update {
    let (intent, target, effect) = match media {
        Media::Pause => (PAUSE, "what is playing".into(), "It is paused"),
        Media::Play => (PLAY, "what is playing".into(), "It plays"),
        Media::Louder(by) => (VOLUME, format!("volume {by:+}"), "The volume changes"),
        Media::Level(level) => (VOLUME, format!("volume {level}"), "The volume changes"),
        Media::Mute(true) => (VOLUME, "volume off".into(), "It is silent"),
        Media::Mute(false) => (VOLUME, "volume on".into(), "The sound is back"),
    };
    Update::SemanticAction { intent: intent.into(), target, expected_effect: effect.into() }
}

/// The way back from `media_step`.
pub(super) fn media_of(update: &Update) -> Option<Media> {
    let Update::SemanticAction { intent, target, .. } = update else {
        return None;
    };
    match intent.as_str() {
        PAUSE => Some(Media::Pause),
        PLAY => Some(Media::Play),
        VOLUME => match target.strip_prefix("volume ")? {
            "off" => Some(Media::Mute(true)),
            "on" => Some(Media::Mute(false)),
            by if by.starts_with(['+', '-']) => by.parse().ok().map(Media::Louder),
            level => level.parse().ok().map(Media::Level),
        },
        _ => None,
    }
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn typing_and_scrolling_can_be_undone_in_the_same_window() {
        for text in ["Undo that.", "undo", "Please undo that", "Take that back, please."] {
            assert!(undoes(text), "{text}");
        }
        for text in ["Undo the order", "Click undo", "Undo that and close it"] {
            assert!(!undoes(text), "{text}");
        }
        let point = Target::Point(NormPoint { x: 0.5, y: 0.5 });
        let typed = Update::Ready(Action::Text("hello".into()));
        let click = Update::Ready(Action::Click { target: point.clone(), button: crate::desktop::MouseButton::Left, count: 1 });
        carried_out(&typed, Some("a"));
        assert!(matches!(undo(Some("a")), Some(Update::Ready(Action::Key { .. }))));
        assert!(undo(Some("a")).is_none(), "only once");
        carried_out(&typed, Some("a"));
        assert!(undo(Some("b")).is_none(), "another window is in front");
        carried_out(&typed, None);
        assert!(undo(None).is_none(), "nobody knows where it went");
        carried_out(&Update::Ready(Action::Scroll { target: point, delta: -3 }), Some("a"));
        assert!(matches!(undo(Some("a")), Some(Update::Ready(Action::Scroll { delta: 3, .. }))));
        carried_out(&typed, Some("a"));
        carried_out(&click, Some("a"));
        assert!(undo(Some("a")).is_none(), "a click has no way back");
        carried_out(&Update::Ready(Action::Text("hello\n".into())), Some("a"));
        assert!(undo(Some("a")).is_none(), "it was sent");
    }

    #[test]
    fn the_volume_is_understood() {
        for (text, media) in [
            ("Turn up the volume.", Media::Louder(10)),
            ("Turn it down a little.", Media::Louder(-5)),
            ("Turn the volume up a lot", Media::Louder(25)),
            ("Can you turn it up some more please", Media::Louder(10)),
            ("Louder", Media::Louder(10)),
            ("Lower the volume", Media::Louder(-10)),
            ("Set the volume to 40%", Media::Level(40)),
            ("Turn the volume down to 20 percent.", Media::Level(20)),
            ("Mute", Media::Mute(true)),
            ("Unmute the video", Media::Mute(false)),
            ("Pause the video.", Media::Pause),
            ("Play it again.", Media::Play),
        ] {
            assert_eq!(super::media(text), Some(media), "{text}");
            assert_eq!(media_of(&media_step(media)), Some(media), "{text}");
        }
        for text in [
            "Turn that off", "Turn up the heat", "Turn it off", "Mute my microphone", "Turn down the offer", "Set the volume to 400",
            "Turn up the volume on the TV", "Turn up", "Volume", "Turn the lights down", "Play the next video", "Turn up at noon",
        ] {
            assert_eq!(super::media(text), None, "{text}");
        }
    }

    #[test]
    fn play_counts_only_after_a_pause() {
        done(Media::Play);
        assert!(!known("Play it again."));
        done(Media::Pause);
        assert!(known("Play it again."));
        done(Media::Play);
        assert!(!known("Play it again."));
    }
}

pub(super) fn parse_browser(text: &str, active_window: Option<&WindowInfo>) -> Option<Update> {
    let chord = browser_keys(text)?;
    is_browser(active_window).then_some(Update::Ready(Action::Key { chord }))
}

pub(super) fn browser_keys(text: &str) -> Option<Vec<String>> {
    if text.trim().chars().count() > 80 {
        return None;
    }
    let phrase = text
        .to_ascii_lowercase()
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let (modifier, back, forward) = crate::desktop::BROWSER_SHORTCUTS;
    let keys: &[&str] = match phrase.trim_end_matches(['.', '!', '。', '！']) {
        "next tab" | "下一个标签页" => &["Ctrl", "Tab"],
        "previous tab" | "prev tab" | "上一个标签页" => &["Ctrl", "Shift", "Tab"],
        "select all" | "全选" => &[modifier, "a"],
        "reload" | "refresh" | "刷新" | "刷新页面" | "重新加载" => &[modifier, "r"],
        "back" | "go back" | "后退" | "返回上一页" => &back,
        "forward" | "go forward" | "前进" => &forward,
        "find" | "查找" | "页内查找" => &[modifier, "f"],
        "new tab" | "open a new tab" => &[modifier, "t"],
        "zoom in" => &[modifier, "="],
        "zoom out" => &[modifier, "-"],
        _ => return None,
    };
    Some(keys.iter().map(|key| (*key).to_owned()).collect())
}

fn open_url(target: &str) -> Option<Update> {
    if target.starts_with('-') || target.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let url = Url::parse(target).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then(|| Update::SemanticAction {
        intent: "open_url".into(),
        target: target.into(),
        expected_effect: "Open URL".into(),
    })
}

fn scroll_delta(phrase: &str) -> Option<i32> {
    // The desktop backends use positive for up (X11 button 4) and negative
    // for down (X11 button 5).
    match phrase {
        "scroll up" | "向上滚" => Some(3),
        "scroll down" | "向下滚" => Some(-3),
        "page up" => Some(8),
        "page down" => Some(-8),
        _ => {
            let (direction, count) = phrase.strip_prefix("scroll ")?.split_once(' ')?;
            let sign = match direction {
                "up" => 1,
                "down" => -1,
                _ => return None,
            };
            if !count.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let steps = count.bytes().fold(0, |steps, digit| {
                (steps * 10 + i32::from(digit - b'0')).min(20)
            });
            (steps > 0).then_some(sign * steps)
        }
    }
}

pub(super) fn is_browser(window: Option<&WindowInfo>) -> bool {
    const NAMES: &[&str] = &[
        "firefox", "chrome", "chromium", "brave", "safari", "vivaldi", "opera",
    ];
    const TITLE_EXACT: &[&str] = &[
        "firefox",
        "mozilla firefox",
        "google chrome",
        "chromium",
        "brave",
        "safari",
        "vivaldi",
        "opera",
        "microsoft edge",
    ];
    const TITLE_BROWSERS: &[&str] = &[
        "google chrome",
        "chrome",
        "chromium",
        "mozilla firefox",
        "firefox",
        "brave",
        "microsoft edge",
        "edge",
        "vivaldi",
        "opera",
        "safari",
    ];
    let Some(window) = window else { return false };
    let boundary = |c: char| !c.is_alphanumeric();
    let app = window
        .app
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // Windows reports window classes here. Electron shares Chromium's classes.
    let generic = app.starts_with("chrome_widgetwin_")
        || matches!(
            app.as_str(),
            "chrome_renderwidgethosthwnd" | "mozillawindowclass"
        );
    if !app.is_empty() && !generic {
        // Hyphenated app IDs such as google-chrome and microsoft-edge split into tokens.
        return app
            .split(boundary)
            .any(|token| NAMES.contains(&token) || matches!(token, "msedge" | "edge" | "arc"));
    }
    let title = window.title.trim().to_ascii_lowercase();
    TITLE_EXACT.contains(&title.as_str())
        || TITLE_BROWSERS.iter().any(|browser| {
            title.ends_with(&format!(" - {browser}"))
                || title.ends_with(&format!(" — {browser}"))
                || title.ends_with(&format!(" | {browser}"))
                || title.ends_with(&format!(" ({browser})"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_clear_and_scroll_phrases_follow_the_desktop_scroll_sign() {
        for text in [
            "clear",
            "  CLEAR\t SCREEN!  ",
            "clear annotations.",
            "clear overlay",
            "清除标注。",
            "清空标注！",
        ] {
            assert_eq!(parse(text), Some(Update::Ready(Action::Clear)), "{text}");
        }
        for (text, delta) in [
            ("scroll up", 3),
            ("向上滚", 3),
            ("scroll up 5", 5),
            ("scroll up 100000000000000000000", 20),
            ("page up", 8),
            ("scroll down", -3),
            ("向下滚", -3),
            ("scroll down 25", -20),
            ("page down", -8),
        ] {
            assert_eq!(
                parse(text),
                Some(Update::Ready(Action::Scroll {
                    target: Target::Point(NormPoint { x: 0.5, y: 0.5 }),
                    delta,
                })),
                "{text}"
            );
        }
    }

    #[test]
    fn a_plain_click_names_one_control() {
        for (text, name) in [
            ("click Next", "Next"),
            (" Click on the Sign in button. ", "the Sign in button"),
            ("tap \u{dc}bernehmen", "\u{dc}bernehmen"),
        ] {
            assert_eq!(named_click(text).as_deref(), Some(name), "{text}");
        }
        for text in [
            "click", "click ", "click it", "click Next twice", "click Next and Save", "right click Next",
            "click next until the end", "click the first link, then stop", "clicks", "do not click Next",
            "click ...", "click the answer that you think is best for me", "\u{dc}",
        ] {
            assert_eq!(named_click(text), None, "{text}");
        }
    }

    #[test]
    fn rejects_composite_and_unrecognized_commands() {
        for text in [
            "",
            "   ",
            "clear screen AND scroll up",
            "clear THEN next tab",
            "清除标注然后向上滚",
            "清除标注接着向上滚",
            "清除标注并且向上滚",
            "clear;scroll down",
            "clear,scroll down",
            "清除标注，向上滚",
            "scroll down 0",
            "scroll up -5",
            "scroll down 3 pages",
            "click here",
            "type hello",
            "again",
            "open terminal",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        let long = format!("open https://example.com/{}", "界".repeat(60));
        assert_eq!(parse(&long), None);
    }

    #[test]
    fn tab_switching_requires_a_browser_name_or_token() {
        let window = |app: &str, title: &str| WindowInfo {
            editable: None,
            id: String::new(),
            title: title.into(),
            app: Some(app.into()),
            bounds: None,
        };
        let firefox = window("FireFox", "Inbox");
        let chrome = window("org.chromium.Chromium", "Draft");
        let safari = window("", "Inbox (Safari)");
        let editor = window("Editor", "Knowledge");
        let next = Some(Update::Ready(Action::Key {
            chord: vec!["Ctrl".into(), "Tab".into()],
        }));
        let previous = Some(Update::Ready(Action::Key {
            chord: vec!["Ctrl".into(), "Shift".into(), "Tab".into()],
        }));
        for app in [
            "Chrome_WidgetWin_1",
            "chrome_widgetwin_0",
            "Chrome_WidgetWin_2",
            "Chrome_RenderWidgetHostHWND",
        ] {
            assert_eq!(
                parse_browser(
                    "next tab",
                    Some(&window(app, "main.rs — Visual Studio Code"))
                ),
                None
            );
            for title in ["Inbox — Google Chrome", "Inbox — Microsoft Edge"] {
                assert_eq!(parse_browser("next tab", Some(&window(app, title))), next);
            }
        }
        assert_eq!(
            parse_browser(
                "next tab",
                Some(&window("MozillaWindowClass", "Docs — Mozilla Firefox"))
            ),
            next
        );
        assert_eq!(
            parse_browser("next tab", Some(&window("MozillaWindowClass", "Notes"))),
            None
        );
        assert_eq!(parse_browser("next tab", Some(&firefox)), next);
        assert_eq!(parse_browser("下一个标签页", Some(&chrome)), next);
        for text in ["previous tab", "prev tab", "上一个标签页"] {
            assert_eq!(parse_browser(text, Some(&safari)), previous);
        }
        assert_eq!(parse_browser("next tab", Some(&editor)), None);
        assert_eq!(parse_browser("next tab", None), None);
        assert_eq!(parse("next tab"), None);
        for w in [
            window("Editor", "Google Chrome"),
            window("", "Edge Case Handling — VS Code"),
            window("", "Arc"),
            window("", "Microsoft Edgeware"),
            window("", "firefox-notes.md"),
        ] {
            assert_eq!(parse_browser("next tab", Some(&w)), None);
        }
        assert_eq!(
            parse_browser("NEXT TAB!", Some(&window("", "Inbox — Microsoft Edge"))),
            next
        );
    }

    #[test]
    fn named_keys_are_pressed_and_anything_unclear_goes_to_the_model() {
        for (text, keys) in [
            ("press ctrl+t", "Ctrl t"),
            ("Press Control Shift T.", "Ctrl Shift t"),
            ("press alt+left", "Alt Left"),
            ("press Escape", "Escape"),
            ("press f5", "f5"),
        ] {
            let chord = keys.split(' ').map(str::to_owned).collect();
            assert_eq!(parse(text), Some(Update::Ready(Action::Key { chord })), "{text}");
        }
        for text in [
            "press save",
            "press a",
            "press ctrl",
            "press t+ctrl",
            "press f13",
            "press ctrl++",
            "press alt+f4",
            "press ctrl+w",
            "press ctrl+shift+q",
            "press the login button",
            "press ",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        for text in ["next tab", "Go back.", "zoom in", "new tab", "scroll down 5", "press ctrl+t"] {
            assert!(known(text), "{text}");
        }
        assert!(!known("next tab\n(a note)") && !known("go back to the first page"));
    }

    #[test]
    fn opens_only_a_single_http_url_and_preserves_its_spelling() {
        for target in ["https://example.com/Mixed?q=2", "http://localhost:8080"] {
            assert_eq!(
                parse(&format!("  OpEn  {target}  ")),
                Some(Update::SemanticAction {
                    intent: "open_url".into(),
                    target: target.into(),
                    expected_effect: "Open URL".into(),
                })
            );
        }
        for text in [
            "open ",
            "open example.com",
            "open https://",
            "open -https://example.com",
            "open ftp://example.com/",
            "open file:///tmp/example",
            "open https://example.com/ next please",
            "open https://exam\tple.com",
            "open https://example.com/\0abc",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn browser_shortcuts_are_exact_and_require_browser_focus() {
        let mut window = WindowInfo {
            editable: None,
            id: String::new(),
            title: "Inbox".into(),
            app: Some("Firefox".into()),
            bounds: None,
        };
        for text in [
            "select all and press delete",
            "find foo",
            "全选然后删除",
            "刷新并提交",
        ] {
            assert_eq!(parse_browser(text, Some(&window)), None, "{text}");
        }
        assert_eq!(
            parse_browser("  SELECT   ALL！ ", Some(&window)),
            parse_browser("全选", Some(&window))
        );
        window.app = Some("Editor".into());
        for text in ["select all", "刷新", "back", "forward", "查找"] {
            assert_eq!(parse_browser(text, Some(&window)), None);
            assert_eq!(parse_browser(text, None), None);
        }
    }
}
