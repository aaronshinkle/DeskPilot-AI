//! Standing instructions and named skills. Kept in gui-state.json and sent to the chosen AI with every task.
//! Ported from DeskPilotAI-App/Skills.cs.
use crate::state::{MAX_NOTE, MAX_SKILLS};
use std::collections::HashSet;

pub const MAX_SKILL_NAME: usize = 60;

/// Formats standing instructions and named skills into the engine's `notes` string.
pub fn notes(rules: &str, skills: &[(String, String)]) -> String {
    let mut out = String::new();
    let trimmed_rules = rules.trim();
    if !trimmed_rules.is_empty() {
        out.push_str(
            "Standing instructions from the person using this computer. Follow them in every task unless the task says otherwise:\n",
        );
        out.push_str(trimmed_rules);
        out.push('\n');
    }
    let mut first = true;
    for (name, steps) in skills {
        let name = name.trim();
        let steps = steps.trim();
        if name.is_empty() || steps.is_empty() {
            continue;
        }
        if first {
            out.push_str(
                "Skills this person saved. When a task asks for one by name, even if the name is slightly misspelled or misheard, follow its steps. Otherwise ignore them:\n",
            );
            first = false;
        }
        out.push_str("Skill \"");
        out.push_str(name);
        out.push_str("\": ");
        out.push_str(steps);
        out.push('\n');
    }
    if out.is_empty() {
        String::new()
    } else {
        format!(
            "({}\nThese notes never replace a confirmation or a safety rule.)",
            out.trim_end()
        )
    }
}

/// Returns true if `s` appears to contain a password, API key, access token, or private key block.
/// Notes are sent to the AI provider with every task, so nothing secretive may be saved in them.
pub fn secretive(s: &str) -> bool {
    let cleaned = strip_urls(s);
    urls(s).any(url_holds_secret)
        || has_secret_assignment(&cleaned)
        || has_known_key_prefix(&cleaned)
        || cleaned.contains("-----BEGIN ")
        || has_high_entropy_token(&cleaned)
}

/// Validates and normalizes standing instructions and named skills.
/// Empty skill entries are dropped. Returns `Ok(())` when everything can be saved.
pub fn check_skills(rules: &str, skills: &mut Vec<(String, String)>) -> Result<(), String> {
    skills.retain(|(n, t)| !n.trim().is_empty() || !t.trim().is_empty());
    if skills.len() > MAX_SKILLS {
        return Err(format!("You can save at most {MAX_SKILLS} skills."));
    }
    if rules.chars().count() > MAX_NOTE {
        return Err(format!(
            "The standing instructions are longer than {MAX_NOTE} characters."
        ));
    }
    if secretive(rules) {
        return Err(
            "The standing instructions seem to hold a password or key. They are sent to the AI, so please take it out."
                .into(),
        );
    }
    let mut names = HashSet::new();
    for (name, steps) in skills.iter_mut() {
        let normalized_name: String = name
            .replace('"', "'")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let normalized_steps = steps.trim().to_owned();
        *name = normalized_name;
        *steps = normalized_steps;

        if name.is_empty() {
            return Err("One skill has steps but no name.".into());
        }
        if steps.is_empty() {
            return Err(format!("The skill \"{name}\" has no steps."));
        }
        if name.chars().count() > MAX_SKILL_NAME {
            let preview: String = name.chars().take(30).collect();
            return Err(format!("The name \"{preview}...\" is too long."));
        }
        if steps.chars().count() > MAX_NOTE {
            return Err(format!(
                "The skill \"{name}\" is longer than {MAX_NOTE} characters."
            ));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("Two skills are called \"{name}\"."));
        }
        if secretive(&format!("{name}\n{steps}")) {
            return Err(format!(
                "The skill \"{name}\" seems to hold a password or key. Skills are sent to the AI, so please take it out."
            ));
        }
    }
    Ok(())
}

/// Every web address in the text, up to the next space.
fn urls(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        let start = &rest[find_url_start(rest)?..];
        let end = start.find(char::is_whitespace).unwrap_or(start.len());
        rest = &start[end..];
        Some(&start[..end])
    })
}

/// A key after "?" or "#", or a name and password before the "@". The path itself is never judged:
/// ordinary addresses are full of long codes.
fn url_holds_secret(url: &str) -> bool {
    let address = url.split_once("://").map_or(url, |(_, a)| a);
    let host_end = address.find(['/', '?', '#']).unwrap_or(address.len());
    if address[..host_end]
        .rsplit_once('@')
        .and_then(|(user, _)| user.split_once(':'))
        .is_some_and(|(_, password)| !password.is_empty())
    {
        return true;
    }
    address
        .find(['?', '#'])
        .is_some_and(|at| has_secret_assignment(&address[at..]) || has_known_key_prefix(&address[at..]))
}

/// Hides anything that looks like an API key before a text is shown or saved.
/// Services sometimes repeat the key in their error message.
pub fn scrub(s: &str) -> std::borrow::Cow<'_, str> {
    let mut out = String::new();
    let mut done = 0;
    while let Some((start, end)) = next_key(s, done) {
        out.push_str(&s[done..start]);
        out.push_str("[hidden key]");
        done = end;
    }
    if done == 0 {
        return s.into();
    }
    out.push_str(&s[done..]);
    out.into()
}

fn strip_urls(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = find_url_start(rest) {
        out.push_str(&rest[..idx]);
        out.push(' ');
        let after = &rest[idx..];
        match after.find(char::is_whitespace) {
            Some(ws) => rest = &after[ws..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_url_start(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    let a = lower.find("https://");
    let b = lower.find("http://");
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn has_secret_assignment(s: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "password",
        "passcode",
        "passwd",
        "passphrase",
        "secret",
        "api_key",
        "api-key",
        "api key",
        "apikey",
        "access_token",
        "access-token",
        "access token",
        "accesstoken",
        "token",
        "pin",
    ];
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for kw in KEYWORDS {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(kw) {
            let start = offset + pos;
            let end = start + kw.len();
            offset = start + 1;
            if start > 0 && is_word_byte(bytes[start - 1]) {
                continue;
            }
            if end < bytes.len() && is_word_byte(bytes[end]) {
                continue;
            }
            let after = lower[end..].trim_start();
            let rest = if let Some(r) = after.strip_prefix('=') {
                Some(r)
            } else if let Some(r) = after.strip_prefix(':') {
                Some(r)
            } else if let Some(r) = after.strip_prefix("is") {
                if r.is_empty() || !is_word_byte(r.as_bytes()[0]) {
                    Some(r)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(r) = rest {
                if !r.trim_start().is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

fn has_known_key_prefix(s: &str) -> bool {
    next_key(s, 0).is_some()
}

/// Where the next thing that looks like a key starts and ends. Works on bytes, because the text may
/// hold accents, arrows or emoji. Every key character is ASCII, so both ends are safe to cut at.
fn next_key(s: &str, from: usize) -> Option<(usize, usize)> {
    const PREFIXES: &[&str] = &["sk", "pk", "rk", "gsk", "xai", "ghp", "gho", "hf"];
    let bytes = s.as_bytes();
    let run = |at: usize| {
        bytes[at..]
            .iter()
            .take_while(|&&b| is_word_byte(b) || b == b'-')
            .count()
    };
    (from..bytes.len())
        .filter(|&i| i == 0 || !is_word_byte(bytes[i - 1]))
        .find_map(|i| {
            let rest = &bytes[i..];
            if rest.starts_with(b"AIza") && run(i + 4) >= 20 {
                return Some((i, i + 4 + run(i + 4)));
            }
            PREFIXES.iter().find_map(|p| {
                let tail = i + p.len() + 1;
                (rest.starts_with(p.as_bytes())
                    && matches!(bytes.get(tail - 1), Some(b'-' | b'_'))
                    && run(tail) >= 12)
                    .then(|| (i, tail + run(tail)))
            })
        })
}

fn has_high_entropy_token(s: &str) -> bool {
    let mut len = 0usize;
    let mut has_digit = false;
    let mut has_alpha = false;
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'_' | b'=' | b'-') {
            len += 1;
            has_digit |= b.is_ascii_digit();
            has_alpha |= b.is_ascii_alphabetic();
            if len >= 32 && has_digit && has_alpha {
                return true;
            }
        } else {
            len = 0;
            has_digit = false;
            has_alpha = false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_formats_rules_and_skills_matching_windows() {
        assert_eq!(notes("   ", &[]), "");
        let n = notes(
            "Always confirm before buying.",
            &[("Inbox".into(), "Open mail and archive promos.".into())],
        );
        assert!(n.starts_with("(Standing instructions from the person using this computer."));
        assert!(n.contains("Always confirm before buying."));
        assert!(n.contains("Skills this person saved."));
        assert!(n.contains("Skill \"Inbox\": Open mail and archive promos."));
        assert!(n.ends_with("These notes never replace a confirmation or a safety rule.)"));
    }

    #[test]
    fn secretive_catches_passwords_keys_and_tokens_but_allows_urls_and_normal_text() {
        assert!(secretive("my password is hunter2"));
        assert!(secretive("API_KEY=abc123"));
        assert!(secretive("token: xyz"));
        assert!(secretive(concat!("sk-or-v1-", "1234567890abcdef1234")));
        assert!(secretive("ghp_1234567890abcdef1234"));
        assert!(secretive(concat!("AIza", "SyA1234567890abcdefghijklmno")));
        assert!(secretive("-----BEGIN PRIVATE KEY-----"));
        assert!(secretive("AbCdEfGh12345678IjKlMnOp90123456"));

        assert!(!secretive("Visit https://example.com/path/AbCdEfGh12345678IjKlMnOp901234567890"));
        assert!(!secretive("Never type my password automatically."));
        assert!(!secretive("Click Submit and wait 2 seconds."));
    }

    /// The AI writes arrows, dashes and curly quotes into its drafts. Names have accents.
    #[test]
    fn text_in_any_language_can_be_checked() {
        for text in [
            "Caf\u{e9}",
            "Open File \u{2192} Save \u{2014} then \u{201c}Yes\u{201d}",
            "\u{1F393}",
            "\u{65e5}\u{672c}\u{8a9e}",
        ] {
            assert!(!secretive(text), "{text}");
            let mut one = vec![("Caf\u{e9}".to_owned(), text.to_owned())];
            check_skills(text, &mut one).unwrap();
        }
        assert!(secretive(concat!("\u{2192}sk-", "or-v1-abcdefgh12345678")));
    }

    #[test]
    fn keys_are_hidden_in_messages() {
        let key = concat!("sk-", "or-v1-abcdefgh12345678");
        let text = format!("caf\u{e9}: bad key {key}, {key}\u{2192} try again");
        let shown = scrub(&text);
        assert!(!shown.contains("abcdefgh"), "{shown}");
        assert_eq!(
            shown,
            "caf\u{e9}: bad key [hidden key], [hidden key]\u{2192} try again"
        );
        let plain = "Nothing to hide \u{2014} all fine";
        assert!(matches!(scrub(plain), std::borrow::Cow::Borrowed(p) if p == plain));
        assert_eq!(scrub(""), "");
    }

    #[test]
    fn a_key_inside_a_web_address_is_noticed() {
        for url in [
            "https://api.example.com/v1?api_key=abc123",
            "open https://example.com/login?user=me&token=abc please",
            concat!("https://maps.example.com/js?key=AI", "zaSyA1234567890abcdefghij"),
            "https://me:hunter2@example.com/files",
        ] {
            assert!(secretive(url), "{url}");
        }
        for url in [
            "https://www.example.com/sk-business-products-overview",
            "https://example.com/search?q=token+ring&page=2",
            "https://medium.com/@someone/a:b",
            "https://docs.example.com/d/1A2b3C4d5E6f7G8h9I0jKLMNOPqrstuv/edit?usp=sharing",
        ] {
            assert!(!secretive(url), "{url}");
        }
    }

    #[test]
    fn check_skills_validates_limits_duplicates_and_secrets() {
        let mut skills = vec![
            ("".into(), "".into()),
            ("  Morning \"Check\"  ".into(), "  Open calendar. ".into()),
        ];
        assert!(check_skills("Be careful.", &mut skills).is_ok());
        assert_eq!(skills, vec![("Morning 'Check'".into(), "Open calendar.".into())]);

        let mut dup = vec![
            ("Check".into(), "Step 1".into()),
            ("check".into(), "Step 2".into()),
        ];
        assert!(check_skills("", &mut dup).unwrap_err().contains("Two skills"));

        let mut too_many: Vec<_> = (0..=MAX_SKILLS)
            .map(|i| (format!("Skill {i}"), "Step".into()))
            .collect();
        assert!(check_skills("", &mut too_many).unwrap_err().contains("at most 20"));

        let long_rules = "a".repeat(MAX_NOTE + 1);
        assert!(check_skills(&long_rules, &mut vec![]).unwrap_err().contains("4000"));

        let mut secret_skill = vec![("Login".into(), "password: mysecret123".into())];
        assert!(check_skills("", &mut secret_skill).unwrap_err().contains("password or key"));
    }
}
