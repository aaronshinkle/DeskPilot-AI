//! Speech recognition does not know the names a person uses: "Drudge Report" becomes "Fredge
//! Report". This puts a name from the person's own list back where something that sounds much like
//! it was heard. The same as Names.cs of the Windows version. Change both.
use std::collections::HashSet;

const MOST: usize = 100;

/// One name per line or between commas.
pub fn split(text: &str) -> Vec<String> {
    let mut known = HashSet::new();
    text.split(['\n', '\r', ',', ';'])
        .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|name| (3..=60).contains(&name.chars().count()) && plain(name).len() > 2)
        .filter(|name| known.insert(name.to_lowercase()))
        .take(MOST)
        .collect()
}

/// Small letters and digits without accents.
fn plain(text: &str) -> Vec<char> {
    let bare = |c: char| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    };
    text.chars().flat_map(char::to_lowercase).map(bare).filter(|c| c.is_alphanumeric()).collect()
}

/// How a word sounds, roughly: letters that sound alike become one, and vowels after the start go.
fn sound(plain: &[char]) -> Vec<char> {
    let mut text: String = plain.iter().collect();
    for (from, to) in [("ph", "f"), ("ck", "k"), ("gh", "g"), ("kn", "n"), ("wr", "r"), ("dge", "j"), ("ge", "j"), ("gi", "j")] {
        text = text.replace(from, to);
    }
    let mut out = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let c = match c {
            'c' | 'q' => 'k',
            'v' => 'b',
            'z' => 's',
            'd' => 't',
            c if "aeiouyhw".contains(c) => {
                if i > 0 {
                    continue;
                }
                'a'
            }
            c => c,
        };
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}

fn apart(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let now = (row[j + 1] + 1).min(row[j] + 1).min(last + usize::from(x != y));
            last = std::mem::replace(&mut row[j + 1], now);
        }
    }
    row[b.len()]
}

fn like(a: &[char], b: &[char]) -> f64 {
    1.0 - apart(a, b) as f64 / a.len().max(b.len()).max(1) as f64
}

/// 0 when it is not the name, else how much it is like it. 1 is the name itself.
fn matches(heard: &str, name: &str) -> f64 {
    let (h, n) = (plain(heard), plain(name));
    if h.is_empty() || n.is_empty() {
        return 0.0;
    }
    if h == n {
        return 1.0;
    }
    let (near, x, y) = (like(&h, &n), sound(&h), sound(&n));
    // Short words are easily alike by chance, so there the sound must agree as well.
    if n.len() >= 9 && near >= 0.8 || n.len() >= 6 && near >= 0.65 && x == y && x.len() > 1 {
        return near;
    }
    if x == y && x.len() >= 5 && near >= 0.4 {
        return 0.7;
    }
    if n.len() >= 5 && near >= 0.75 && like(&x, &y) >= 0.75 { near } else { 0.0 }
}

/// Where each word begins and ends. Apostrophes, dots and dashes count only inside a word.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if c.is_alphanumeric() {
            match all.last_mut().filter(|_| open) {
                Some(word) => word.1 = end,
                None => all.push((at, end)),
            }
            open = true;
        } else if !"'’.-".contains(c) {
            open = false;
        }
    }
    all
}

pub fn fix(heard: &str, names: &[String]) -> String {
    let words = words(heard);
    // A web address stays as it is.
    let address = |&(from, to): &(usize, usize)| {
        let word = &heard[from..to];
        word.find('.').is_some_and(|at| at > 0) && word.rfind('.').is_some_and(|at| word.len() - at > 2)
    };
    let mut found: Vec<(f64, usize, usize, &String)> = Vec::new();
    for name in names {
        let count = name.split(' ').count();
        for size in count.saturating_sub(1).max(1)..=count + 1 {
            for part in words.windows(size).filter(|part| !part.iter().any(address)) {
                let (from, to) = (part[0].0, part[size - 1].1);
                let score = matches(&heard[from..to], name);
                if score > if size > count { 0.85 } else { 0.0 } {
                    found.push((score - if size == count { 0.0 } else { 0.02 }, from, to, name));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut taken: Vec<(usize, usize, &String)> = Vec::new();
    for (_, from, to, name) in found {
        if !taken.iter().any(|t| from < t.1 && t.0 < to) {
            taken.push((from, to, name));
        }
    }
    taken.sort_by_key(|t| std::cmp::Reverse(t.0));
    let mut text = heard.to_owned();
    for (from, to, name) in taken {
        text.replace_range(from..to, name);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_the_list_is_put_in_where_it_was_misheard() {
        let names = split("Drudge Report, Nauvoo\nBrigham Young;  brigham  young, ab");
        assert_eq!(names, ["Drudge Report", "Nauvoo", "Brigham Young"]);
        for (heard, right) in [
            ("Open the Fredge Report.", "Open the Drudge Report."),
            ("Show me pictures of Naboo", "Show me pictures of Nauvoo"),
            ("Look up brigham young, please", "Look up Brigham Young, please"),
            ("Look up Brigam Yung.", "Look up Brigham Young."),
            // Not the name, or an address.
            ("Open the report", "Open the report"),
            ("Go to drudgereport.com", "Go to drudgereport.com"),
            ("Open calculator", "Open calculator"),
            ("", ""),
        ] {
            assert_eq!(fix(heard, &names), right);
        }
        assert_eq!(fix("Café Müller öffnen", &split("Cafe Mueller")), "Cafe Mueller öffnen");
        assert_eq!(fix("anything", &[]), "anything");
    }
}
