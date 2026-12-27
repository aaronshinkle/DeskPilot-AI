//! Skills as SKILL.md files, the plain-text form that other AI programs use as well: a few lines
//! between "---", then the steps. Ported from SkillFiles.cs.
use crate::skills::secretive;
use std::{collections::HashSet, fs, path::Path};

pub const MOST_FILES: usize = 60;
pub const MOST_STEPS: usize = 12_000;
pub const MOST_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillFile {
    pub name: String,
    pub description: String,
    pub apps: String,
    pub steps: String,
    /// Why it cannot be used. Empty: it can.
    pub problem: String,
    /// The name of its folder.
    pub folder: String,
}

fn single(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A value without its quotes, or without the comment behind it.
fn plain(value: &str) -> String {
    let v = value.trim();
    let within = |q: char| v.len() > 1 && v.starts_with(q) && v.ends_with(q);
    if within('"') {
        let mut out = String::new();
        let mut rest = v[1..v.len() - 1].chars().peekable();
        while let Some(c) = rest.next() {
            match (c, rest.peek()) {
                ('\\', Some(&next @ ('"' | '\\'))) => {
                    out.push(next);
                    rest.next();
                }
                _ => out.push(c),
            }
        }
        return out;
    }
    if within('\'') {
        return v[1..v.len() - 1].replace("''", "'");
    }
    let comment = v.match_indices('#').map(|(at, _)| at).find(|at| v[..*at].ends_with(char::is_whitespace));
    comment.map_or(v, |at| v[..at].trim_end()).into()
}

/// The lines between the two "---", and what comes after them.
fn head(text: &str) -> Option<(Vec<&str>, &str)> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" || !first.ends_with('\n') {
        return None;
    }
    let mut at = first.len();
    let mut inside = vec![];
    for line in lines {
        at += line.len();
        if line.trim_end() == "---" {
            return Some((inside, &text[at..]));
        }
        inside.push(line.trim_end_matches('\n'));
    }
    None
}

pub fn parse(text: &str) -> SkillFile {
    let mut s = SkillFile::default();
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let Some((lines, steps)) = head(&text) else {
        s.problem = "It does not begin with a name between two lines of ---.".into();
        return s;
    };
    s.steps = steps.trim().into();
    let mut lines = lines.into_iter().peekable();
    while let Some(line) = lines.next() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let key = key.trim_end_matches([' ', '\t']);
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'-')) {
            continue;
        }
        let value = value.trim();
        // "|" and ">": the text stands in the indented lines below. So does a value that simply goes on.
        let block = matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+");
        let mut parts = vec![if block { "" } else { value }];
        while let Some(more) = lines.next_if(|l| l.starts_with([' ', '\t']) || l.trim().is_empty()) {
            parts.push(more.trim());
        }
        parts.retain(|p| !p.is_empty());
        let joined = parts.join(" ");
        let value = if block { joined } else { plain(&joined) };
        match &*key.to_ascii_lowercase() {
            "name" => s.name = single(&value),
            "description" => s.description = value.trim().into(),
            "apps" => s.apps = value.trim().into(),
            _ => {}
        }
    }
    s.problem = if s.name.is_empty() {
        "It has no name.".into()
    } else if s.name.chars().count() > crate::skills::MAX_SKILL_NAME {
        "Its name is too long.".into()
    } else if s.steps.is_empty() {
        "It has no steps.".into()
    } else if s.steps.chars().count() > MOST_STEPS {
        format!("It is longer than {MOST_STEPS} characters.")
    } else if secretive(&format!("{}\n{}\n{}", s.name, s.description, s.steps)) {
        "It seems to hold a password or key. Skills are sent to the AI.".into()
    } else {
        String::new()
    };
    s
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", single(text).replace('\\', "\\\\").replace('"', "\\\""))
}

/// A skill as the text of such a file.
pub fn write(name: &str, steps: &str, apps: &str) -> String {
    let mut about = single(steps);
    if about.chars().count() > 160 {
        about = about.chars().take(160).collect::<String>().trim_end().to_owned() + "...";
    }
    let about = quoted(&format!("Use when asked for \"{name}\". {about}"));
    let apps = if apps.is_empty() { String::new() } else { format!("apps: {}\n", quoted(apps)) };
    format!("---\nname: {}\ndescription: {about}\n{apps}---\n\n{}\n", quoted(name), steps.replace("\r\n", "\n").trim())
}

pub fn read(path: &Path) -> SkillFile {
    let bad = |problem: String| SkillFile { problem, ..Default::default() };
    match fs::metadata(path) {
        Err(e) => bad(e.to_string()),
        Ok(m) if m.len() > MOST_BYTES => bad("It is too large.".into()),
        Ok(_) => fs::read(path).map_or_else(|e| bad(e.to_string()), |b| parse(&String::from_utf8_lossy(&b))),
    }
}

/// Every skills/<name>/SKILL.md, good or not.
pub fn all(folder: &Path) -> Vec<SkillFile> {
    let mut dirs: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let mut found: Vec<SkillFile> = vec![];
    for dir in dirs.into_iter().take(MOST_FILES) {
        let path = dir.join("SKILL.md");
        if !path.is_file() {
            continue;
        }
        let mut s = read(&path);
        s.folder = dir.file_name().unwrap_or_default().to_string_lossy().into();
        if s.name.is_empty() {
            s.name.clone_from(&s.folder);
        }
        if s.problem.is_empty() && found.iter().any(|x| x.name.to_lowercase() == s.name.to_lowercase()) {
            s.problem = "Another skill has the same name.".into();
        }
        found.push(s);
    }
    found
}

const SMALL: &str = "this that with from when what will your have about into then them they task tasks user users asks asked skill skills using used use open page file files make need needs want wants should would could computer deskpilot";

fn words(text: &str, least: usize) -> HashSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| w.chars().count() >= least && !SMALL.split(' ').any(|s| s == *w))
        .map(Into::into)
        .collect()
}

/// The task names it, or shares at least two telling words with its description.
pub fn wanted(skill: &SkillFile, task: &str) -> bool {
    let said = words(task, 3);
    let name = words(&skill.name.replace(['-', '_'], " "), 3);
    if !name.is_empty() && name.is_subset(&said) || task.to_lowercase().contains(&skill.name.to_lowercase()) {
        return true;
    }
    words(&skill.description, 4).intersection(&said).count() >= 2
}

/// For one task, as name and steps. A spoken session does not begin with a task, so there the short
/// ones go along until it gets too much.
pub fn choose(all: &[SkillFile], own: &[(String, String)], task: &str, spoken: bool) -> Vec<(String, String)> {
    let named = |s: &SkillFile| own.iter().any(|(name, _)| name.to_lowercase() == s.name.to_lowercase());
    let mut fit: Vec<_> = all.iter().filter(|s| s.problem.is_empty() && !named(s) && (spoken || wanted(s, task))).collect();
    if spoken {
        fit.sort_by_key(|s| s.steps.len());
    }
    let mut left = 2 * MOST_STEPS;
    let mut take = vec![];
    for s in fit {
        let long = s.steps.chars().count();
        if long <= left {
            left -= long;
            take.push((s.name.clone(), s.steps.clone()));
        }
    }
    take
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_from_another_program_is_understood() {
        let f = parse("\u{feff}---\r\nname: weekly-report\r\ndescription: >\r\n  Build the weekly sales\r\n  report in Excel.\r\nlicense: MIT\r\n---\r\n\r\n# Steps\r\n1. Open Excel\r\n---\r\n2. Save\r\n");
        assert_eq!(f.problem, "");
        assert_eq!((f.name.as_str(), f.description.as_str()), ("weekly-report", "Build the weekly sales report in Excel."));
        assert_eq!(f.steps, "# Steps\n1. Open Excel\n---\n2. Save");
        assert!(wanted(&f, "do my weekly report"));
        assert!(wanted(&f, "Build something with sales in it"));
        assert!(!wanted(&f, "open the report"));
        assert!(!wanted(&f, "write a letter"));
    }

    #[test]
    fn what_is_written_reads_back() {
        let back = parse(&write("My \"best\" \\ skill: x", "One\r\nTwo # not a comment", "excel, word"));
        assert_eq!(back.problem, "");
        assert_eq!(back.name, "My \"best\" \\ skill: x");
        assert_eq!(back.steps, "One\nTwo # not a comment");
        assert_eq!(back.apps, "excel, word");
        assert!(back.description.starts_with("Use when asked for \"My \"best\""));
    }

    #[test]
    fn values_lose_quotes_and_comments() {
        assert_eq!(plain("a b # note"), "a b");
        assert_eq!(plain("a#b"), "a#b");
        assert_eq!(plain("'it''s'"), "it's");
        assert_eq!(plain("\""), "\"");
    }

    #[test]
    fn a_bad_file_says_why() {
        let long = format!("---\nname: a\n---\n{}", "x".repeat(MOST_STEPS + 1));
        for bad in ["no front", "---\nname: a\n---\n", "---\ndescription: a\n---\nx", "---\nname: a\n---\npassword: hunter2", &long, "", "---\nname: a\nx"] {
            assert_ne!(parse(bad).problem, "", "{bad:.40}");
        }
    }

    #[test]
    fn a_folder_gives_what_a_task_needs() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| {
            fs::create_dir_all(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("SKILL.md"), text).unwrap();
        };
        put("a", "---\nname: Alpha Tidy\n---\nTidy it");
        put("b", "---\nname: alpha tidy\n---\nAnother");
        put("c", "nothing");
        fs::create_dir_all(dir.path().join("empty")).unwrap();
        let all = all(dir.path());
        assert_eq!(all.len(), 3);
        assert_eq!(all.iter().filter(|s| s.problem.is_empty()).count(), 1);
        assert_eq!(all[2].name, "c");
        assert_eq!(choose(&all, &[], "alpha tidy please", false), [("Alpha Tidy".to_owned(), "Tidy it".to_owned())]);
        assert!(choose(&all, &[], "something else", false).is_empty());
        assert_eq!(choose(&all, &[], "", true).len(), 1);
        // The person's own skill of the same name goes first.
        assert!(choose(&all, &[("ALPHA TIDY".into(), "Mine".into())], "alpha tidy please", false).is_empty());
        assert!(super::all(&dir.path().join("none")).is_empty());
    }
}
