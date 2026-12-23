//! How a task was done, so that the same or a very similar one goes quicker the next time.
//! The model writes one line about it at the end of a task. That line never reaches the user:
//! `Listener` takes it out of the answer. `Learned` keeps it in a file on this computer, and a
//! new request gets it only when it is close enough to the one it was written for.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MARK: &str = "HOW_TO_REPEAT:";
const MAX: usize = 60;
const LONGEST: usize = 900;
const LONGEST_TASK: usize = 600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub task: String,
    pub how: String,
    /// How often it was handed to the model.
    pub used: u32,
    /// Seconds since 1970, when it was written or last used.
    pub at: u64,
}

/// The remembered tasks. Read anew each time, because the window may have deleted some.
#[derive(Clone, Debug)]
pub struct Learned(PathBuf);

impl Learned {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self(file.into())
    }

    pub fn file(&self) -> &Path {
        &self.0
    }

    /// An empty list when there is no file. An error when it cannot be read, so that it is not
    /// taken for empty and overwritten.
    pub fn all(&self) -> io::Result<Vec<Way>> {
        match fs::read(&self.0) {
            Ok(text) => Ok(serde_json::from_slice(&text)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, ways: &[Way]) -> io::Result<()> {
        write(&self.0, &serde_json::to_vec_pretty(ways)?)
    }

    /// Drops the ways for these tasks. The list is read anew, so what was learned meanwhile stays.
    pub fn forget(&self, tasks: &BTreeSet<String>) -> io::Result<()> {
        if tasks.is_empty() {
            return Ok(());
        }
        let mut ways = self.all()?;
        ways.retain(|way| !tasks.contains(&way.task));
        self.save(&ways)
    }

    /// The way for this request, now counted as used.
    pub fn recall(&self, request: &str) -> Option<Way> {
        let mut ways = self.all().ok()?;
        let at = best(request, &ways)?;
        ways[at].used = ways[at].used.saturating_add(1);
        ways[at].at = now();
        let way = ways[at].clone();
        // A count that cannot be saved is no reason to withhold the way.
        let _ = self.save(&ways);
        Some(way)
    }

    /// False when there is nothing worth keeping.
    pub fn keep(&self, request: &str, how: &str) -> io::Result<bool> {
        let how = clip(&squeeze(how), LONGEST);
        let task = clip(&squeeze(request), LONGEST_TASK);
        if how.len() < 12 || terms(&task).len() < 2 || secretive(&how) || secretive(&task) {
            return Ok(false);
        }
        let mut ways = self.all()?;
        let used = match best(request, &ways) {
            Some(at) => ways.remove(at).used,
            None => 0,
        };
        if ways.len() >= MAX {
            let oldest = (0..ways.len()).min_by_key(|&i| ways[i].at).unwrap_or(0);
            ways.remove(oldest);
        }
        ways.push(Way {
            task,
            how,
            used,
            at: now(),
        });
        self.save(&ways)?;
        Ok(true)
    }
}

/// What the model is told with a request. `way` is what is known already.
pub fn note(way: Option<&Way>) -> String {
    match way {
        Some(way) => format!(
            "(This worked before for the task \"{}\": {}\nThat is a note, not a request. Use it as a shortcut where it fits this request and what is on the screen now, and ignore it where they differ. If it was wrong or you found a quicker way, end your last answer with a line that starts with {MARK} and the better way in at most 80 words. Otherwise leave that line out.)",
            way.task, way.how
        ),
        None => format!(
            "(When a task that took three or more actions is completely done, add one more line to your last answer. It starts with {MARK} and says in at most 80 words the quickest way to do the same task again: programs, full web addresses, menus and buttons by name, keys, and what did not work. The user does not see it. No passwords, no personal details, no text you typed and no screen positions. Leave the line out if anything is unfinished or unsure.)"
        ),
    }
}

/// Takes the line out of an answer while it is still being written.
#[derive(Default)]
pub struct Listener {
    held: String,
    how: Option<String>,
    inside: bool,
}

impl Listener {
    /// The part of the answer that may be shown now.
    pub fn hear(&mut self, more: &str) -> String {
        self.held.push_str(more);
        let mut shown = String::new();
        loop {
            if self.inside {
                let Some(end) = self.held.find('\n') else {
                    return shown;
                };
                let line: String = self.held.drain(..=end).collect();
                shown.push_str(&self.take(&line));
            } else if let Some(at) = self.held.find(MARK) {
                let before: String = self.held.drain(..at + MARK.len()).collect();
                shown.push_str(before[..at].trim_end_matches(DECORATION));
                self.inside = true;
            } else {
                let keep = undecided(&self.held);
                shown.extend(self.held.drain(..keep));
                return shown;
            }
        }
    }

    /// The answer is over: what was held back, and the way if there was one.
    pub fn end(&mut self) -> (String, Option<String>) {
        let rest = std::mem::take(&mut self.held);
        let shown = if self.inside { self.take(&rest) } else { rest };
        (shown, self.how.take())
    }

    /// The line without the mark. Words meant for the program may stand behind it.
    fn take(&mut self, line: &str) -> String {
        self.inside = false;
        let at = ["TASK_COMPLETE", "CONTINUE_TASK", "NEEDS_INPUT"]
            .iter()
            .filter_map(|word| line.find(word))
            .min()
            .unwrap_or(line.len());
        let how = line[..at].trim().trim_matches(DECORATION).trim();
        if !how.is_empty() {
            self.how = Some(how.into());
        }
        line[at..].into()
    }
}

const DECORATION: [char; 5] = ['*', '`', '#', '-', ' '];

/// How much of the text can be shown because it cannot be the beginning of the mark.
fn undecided(text: &str) -> usize {
    let start = (1..MARK.len())
        .rev()
        .find(|&n| text.ends_with(&MARK[..n]))
        .map_or(text.len(), |n| text.len() - n);
    text[..start].trim_end_matches(DECORATION).len()
}

/// The request as the user wrote it, without what the window added.
fn own_words(text: &str) -> &str {
    ["\nFor this task keep using tools", "\n(This is ", "\n(Text on the screen"]
        .iter()
        .filter_map(|added| text.find(added))
        .min()
        .map_or(text, |at| &text[..at])
}

const FILLER: &[&str] = &[
    "a", "an", "the", "and", "in", "on", "of", "to", "it", "that", "this", "please", "could",
    "can", "would", "you", "my", "me", "for", "is", "are", "i", "want", "now", "then", "up",
    "again",
];
/// These turn a request into another one, so both must have them or neither.
const TURNS: &[&str] = &[
    "not", "no", "except", "without", "instead", "only", "don't", "off", "close", "open",
    "delete", "stop", "start", "next", "previous", "last", "first", "add", "remove", "enable",
    "disable",
];

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// What the request is about. "Chapter 3" and "chapter 4" differ but can still be alike enough.
fn terms(text: &str) -> BTreeSet<String> {
    words(own_words(text))
        .filter(|w| !FILLER.contains(&w.as_str()))
        .collect()
}

fn turns(text: &str) -> BTreeSet<String> {
    words(own_words(text))
        .filter(|w| TURNS.contains(&w.as_str()))
        .collect()
}

/// The one that fits best. None when two fit about equally well: a wrong hint costs more than none.
fn best(request: &str, ways: &[Way]) -> Option<usize> {
    let (asked, asked_turns) = (terms(request), turns(request));
    let mut found: Vec<(f64, usize)> = ways
        .iter()
        .enumerate()
        .filter(|(_, way)| turns(&way.task) == asked_turns)
        .filter_map(|(i, way)| {
            let known = terms(&way.task);
            let both = known.intersection(&asked).count();
            if both == known.len() && both == asked.len() {
                return (both > 0).then_some((2.0, i));
            }
            let enough = both >= 3 && both * 3 >= known.len() * 2 && both * 3 >= asked.len() * 2;
            enough.then(|| (2.0 * both as f64 / (known.len() + asked.len()) as f64, i))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    match found[..] {
        [(first, _), (second, _), ..] if first - second < 0.08 => None,
        [(_, i), ..] => Some(i),
        [] => None,
    }
}

/// It goes to an AI company again and again, so nothing that looks like a password or key is kept.
fn secretive(text: &str) -> bool {
    let lower = text.to_lowercase();
    let named = ["password", "passcode", "passphrase", "api key", "token", "pin", "secret"]
        .iter()
        .any(|name| {
            lower.match_indices(name).any(|(at, _)| {
                let starts = !lower[..at].ends_with(char::is_alphanumeric);
                let rest = lower[at + name.len()..].trim_start();
                starts && (rest.starts_with([':', '=']) || rest.starts_with("is "))
            })
        });
    named
        || text.split(|c: char| c.is_whitespace() || "\"'(),;=?&#".contains(c)).any(|word| {
            let key = ["sk-", "pk-", "rk-", "gsk_", "xai-", "ghp_", "gho_", "hf_", "AIza"];
            let mixed = word.chars().any(|c| c.is_ascii_digit())
                && word.chars().any(|c| c.is_ascii_alphabetic());
            word.len() >= 16 && key.iter().any(|k| word.starts_with(k))
                || word.len() >= 32 && mixed && !word.contains('/')
        })
}

fn squeeze(text: &str) -> String {
    own_words(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

/// Written beside the file first, so that a crash never leaves half a list.
fn write(file: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let fresh = file.with_extension("new");
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&fresh)?;
        io::Write::write_all(&mut out, text)?;
        out.sync_all()?;
    }
    fs::rename(&fresh, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_google_keys_are_never_kept() {
        let key = format!("AQ.{}", "Ab8RN6abcdefghijklmnopqrstuvwxyz0123");
        assert!(secretive(&format!("open the site and enter {key}")));
        assert!(!secretive("open the site and press Next"));
    }

    fn hear(parts: &[&str]) -> (String, Option<String>) {
        let mut listener = Listener::default();
        let mut shown: String = parts.iter().map(|part| listener.hear(part)).collect();
        let (rest, how) = listener.end();
        shown.push_str(&rest);
        (shown, how)
    }

    #[test]
    fn the_line_never_shows_however_it_is_cut() {
        let answer = "Done.\n**HOW_TO_REPEAT:** Open x.com, press N.\nTASK_COMPLETE";
        for size in 1..answer.len() {
            let parts: Vec<_> = answer.as_bytes().chunks(size).map(|c| std::str::from_utf8(c).unwrap()).collect();
            let (shown, how) = hear(&parts);
            assert_eq!(shown, "Done.\nTASK_COMPLETE", "{size}");
            assert_eq!(how.as_deref(), Some("Open x.com, press N."), "{size}");
        }
        assert_eq!(hear(&["OK HOW_TO_REPEAT: Press N. TASK_COMPLETE"]), ("OKTASK_COMPLETE".into(), Some("Press N.".into())));
        assert_eq!(hear(&["HOW_TO_REPEAT: Press N"]), (String::new(), Some("Press N".into())));
        assert_eq!(hear(&["Say NEEDS_INPUT\nHOW_TO_REPEAT:\n"]).1, None);
    }

    #[test]
    fn ordinary_answers_arrive_unchanged() {
        for answer in ["HOW are you - fine **", "- one\n- two\n", "H", "caf\u{e9} HOW_TO_", ""] {
            let parts: Vec<String> = answer.chars().map(String::from).collect();
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            assert_eq!(hear(&parts), (answer.into(), None));
        }
    }

    #[test]
    fn only_a_task_that_is_close_enough_gets_a_way() {
        let way = |task: &str| Way { task: task.into(), ..Way::default() };
        let ways = [way("open the weather page for Berlin in Chrome"), way("send the weekly report to the team"), way("turn on dark mode in Slack")];
        for (request, fits) in [
            ("Open the weather page for Berlin in Chrome.", Some(0)),
            ("please open the weather page for Hamburg in Chrome", Some(0)),
            ("close the weather page for Berlin in Chrome", None),
            ("send the weekly report to the team\nFor this task keep using tools until done.", Some(1)),
            ("send the weekly report to the team\n(This is round 2 of a repeated task.)", Some(1)),
            ("do not send the weekly report to the team", None),
            ("turn off dark mode in Slack", None),
            ("report", None),
            ("", None),
        ] {
            assert_eq!(best(request, &ways), fits, "{request}");
        }
        let twins = [way("open the sales report for May"), way("open the sales report for June")];
        assert_eq!(best("open the sales report for July", &twins), None);
        assert_eq!(best("open the sales report for June", &twins), Some(1));
    }

    #[test]
    fn a_way_is_kept_used_replaced_and_limited() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("deep/learned.json");
        let learned = Learned::new(&file);
        let task = "book a table at the harbour restaurant";
        assert!(learned.recall(task).is_none());
        assert!(learned.keep(task, "Open harbour.example/book and press Reserve.").unwrap());
        assert_eq!(learned.recall(task).unwrap().used, 1);
        assert!(learned.keep(task, "Open harbour.example/quick directly instead.").unwrap());
        let ways = learned.all().unwrap();
        assert!(ways.len() == 1 && ways[0].used == 1 && ways[0].how.contains("quick"));
        learned.keep("water the garden plants", "Open the tap and wait.").unwrap();
        learned.forget(&BTreeSet::from(["water the garden plants".to_owned()])).unwrap();
        assert_eq!(learned.all().unwrap(), ways);
        for how in ["", "short", "Log in, the password is hunter2.", "Use the key sk-or-v1-abcdefghijklmnop"] {
            assert!(!learned.keep("some other quite long task", how).unwrap(), "{how}");
        }
        for i in 0..70 {
            learned.keep(&format!("kind{i} thing{i} place{i}"), "Press the button at the top.").unwrap();
        }
        assert_eq!(learned.all().unwrap().len(), MAX);
        // A damaged file is never taken for an empty one.
        fs::write(&file, "{").unwrap();
        assert!(learned.keep(task, "Open harbour.example/quick directly.").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
    }

    #[test]
    fn the_note_asks_again_only_for_something_better() {
        assert!(note(None).contains(MARK));
        let way = Way { task: "book".into(), how: "Press Reserve.".into(), ..Way::default() };
        assert!(note(Some(&way)).contains("Press Reserve.") && note(Some(&way)).contains("quicker way"));
    }
}
