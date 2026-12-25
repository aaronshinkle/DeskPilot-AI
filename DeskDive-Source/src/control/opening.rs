//! "Open Paint" and "open Downloads" without asking a model. Only names from these lists, and only
//! programs that are really on this computer. Everything else is for the model, as before.

use std::sync::atomic::{AtomicBool, Ordering};

use super::Update;

static ON: AtomicBool = AtomicBool::new(false);

/// Off unless the program asks for it, so that a test never opens anything.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// What people call it, and the file that Windows starts.
const PROGRAMS: [(&str, &str); 26] = [
    ("chrome", "chrome.exe"),
    ("google chrome", "chrome.exe"),
    ("edge", "msedge.exe"),
    ("microsoft edge", "msedge.exe"),
    ("firefox", "firefox.exe"),
    ("brave", "brave.exe"),
    ("paint", "mspaint.exe"),
    ("microsoft paint", "mspaint.exe"),
    ("notepad", "notepad.exe"),
    ("word", "winword.exe"),
    ("microsoft word", "winword.exe"),
    ("excel", "excel.exe"),
    ("microsoft excel", "excel.exe"),
    ("powerpoint", "powerpnt.exe"),
    ("microsoft powerpoint", "powerpnt.exe"),
    ("outlook", "outlook.exe"),
    ("microsoft outlook", "outlook.exe"),
    ("onenote", "onenote.exe"),
    ("microsoft access", "msaccess.exe"),
    ("publisher", "mspub.exe"),
    ("wordpad", "wordpad.exe"),
    ("task manager", "taskmgr.exe"),
    ("vlc", "vlc.exe"),
    ("spotify", "spotify.exe"),
    ("steam", "steam.exe"),
    ("acrobat", "acrobat.exe"),
];
/// Places that every Windows has. `win32_plan::PLACES` holds the same targets.
const PLACES: [(&str, &str); 14] = [
    ("downloads", "shell:Downloads"),
    ("documents", "shell:Personal"),
    ("pictures", "shell:My Pictures"),
    ("photos folder", "shell:My Pictures"),
    ("music folder", "shell:My Music"),
    ("videos", "shell:My Video"),
    ("desktop folder", "shell:Desktop"),
    ("recycle bin", "shell:RecycleBinFolder"),
    ("file explorer", "shell:MyComputerFolder"),
    ("this pc", "shell:MyComputerFolder"),
    ("control panel", "shell:ControlPanelFolder"),
    ("calculator", r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
    ("settings", r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
    ("windows settings", r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
];

/// The target for one thing to open, when that is all the sentence says.
fn target(text: &str, installed: impl Fn(&str) -> bool) -> Option<&'static str> {
    let lower = text.to_lowercase();
    let mut phrase = lower.trim().trim_end_matches(['.', '!', '?']).trim();
    for start in ["okay ", "ok ", "please ", "can you ", "could you ", "please "] {
        phrase = phrase.strip_prefix(start).unwrap_or(phrase);
    }
    let phrase = ["open up ", "open ", "launch ", "start up ", "start "].iter().find_map(|verb| phrase.strip_prefix(verb))?;
    let phrase = phrase.trim();
    let phrase = phrase.strip_suffix(" for me").or_else(|| phrase.strip_suffix(" please")).unwrap_or(phrase);
    let phrase = ["the ", "my ", "a "].iter().find_map(|word| phrase.strip_prefix(word)).unwrap_or(phrase);
    let find = |name: &str| {
        let name = name.trim();
        let place = PLACES.iter().find(|(known, _)| *known == name).map(|(_, target)| *target);
        place.or_else(|| {
            let (_, exe) = PROGRAMS.iter().find(|(known, _)| *known == name)?;
            installed(exe).then_some(*exe)
        })
    };
    find(phrase).or_else(|| {
        [" folder", " app", " browser", " program", " application"].iter().find_map(|kind| find(phrase.strip_suffix(kind)?))
    })
}

pub(super) fn parse(text: &str) -> Option<Update> {
    if !cfg!(windows) || !ON.load(Ordering::Relaxed) || text.chars().count() > 60 {
        return None;
    }
    target(text, crate::desktop::program_found).map(|target| Update::SemanticAction {
        intent: "launch_app".into(),
        target: target.into(),
        expected_effect: "Open the program".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_name_opens_and_anything_more_is_for_the_model() {
        let there = |exe: &str| exe != "excel.exe";
        for (text, wanted) in [
            ("open paint", "mspaint.exe"),
            ("Open up Chrome Browser.", "chrome.exe"),
            ("Open up Microsoft Word.", "winword.exe"),
            ("please open my downloads folder", "shell:Downloads"),
            ("Open Downloads", "shell:Downloads"),
            ("Can you open the desktop folder?", "shell:Desktop"),
            ("launch notepad for me", "notepad.exe"),
            ("start the task manager", "taskmgr.exe"),
        ] {
            assert_eq!(target(text, there), Some(wanted), "{text}");
        }
        for text in [
            "open paint and draw santa", "open excel", "open the door", "open", "open word document budget", "paint",
            "open chrome and go to drudgereport.com", "start", "open the second quiz", "close paint", "open a new tab",
        ] {
            assert_eq!(target(text, there), None, "{text}");
        }
    }

    #[test]
    fn every_place_is_one_that_windows_may_open() {
        for (name, target) in PLACES {
            assert!(crate::desktop::win32_plan::PLACES.contains(&target), "{name}");
        }
    }

    #[test]
    fn nothing_from_the_lists_asks_first_but_other_shell_names_do() {
        let asks = |target: &str| {
            super::super::gate::requires_review(&Update::SemanticAction {
                intent: "launch_app".into(),
                target: target.into(),
                expected_effect: "Open the program".into(),
            })
        };
        for (name, target) in PLACES.iter().chain(&PROGRAMS) {
            assert!(!asks(target), "{name}");
        }
        for target in ["shell:Startup", "shell:Downloads & del x"] {
            assert!(asks(target), "{target}");
        }
    }

    #[test]
    fn it_is_off_by_itself() {
        assert!(parse("open paint").is_none());
    }
}
