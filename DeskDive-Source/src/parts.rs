//! Numbers the parts of a long request, so that none is passed over. It takes no question to the model.

/// The parts of a request that says itself where one ends: lines, "then", semicolons. None when there
/// are fewer than three, or when the split could cut through something that is to be typed.
pub(crate) fn of(request: &str) -> Option<Vec<String>> {
    const MOST: usize = 20;
    let request = request.split("\nFor this task keep using tools").next()?.trim();
    if request.len() > 4000 || request.contains(['"', '“', '”', '`', '«', '„']) {
        return None;
    }
    let types = |text: &str| {
        let words = format!(" {} ", text.to_lowercase());
        [" type ", " write ", " say ", " send ", " reply ", " post "].iter().any(|word| words.contains(word))
    };
    let lines: Vec<&str> = request.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let pieces: Vec<String> = if lines.len() >= 3 {
        // The lines of a letter are no steps.
        if types(lines[0]) {
            return None;
        }
        lines.into_iter().map(str::to_owned).collect()
    } else {
        if types(request) {
            return None;
        }
        let mut text = request.replace('\n', " ");
        for (from, to) in [(", and then ", ";"), (" and then ", ";"), (", then ", ";"), (". Then ", ";"), (" then ", ";")] {
            text = text.replace(from, to);
        }
        text.split(';').map(str::to_owned).collect()
    };
    let parts: Vec<String> = pieces
        .iter()
        .map(|piece| {
            let piece = piece.trim().trim_start_matches(['-', '*', '•']).trim_start();
            let rest = piece.trim_start_matches(|c: char| c.is_ascii_digit());
            // "3.5 + 2" is a sum, not number 3.
            let numbered = rest.len() < piece.len() && rest.starts_with(['.', ')']) && rest[1..].starts_with(char::is_whitespace);
            let piece = if numbered { &rest[1..] } else { piece };
            piece.trim().trim_end_matches(['.', ',']).to_owned()
        })
        .filter(|piece| !piece.is_empty())
        .collect();
    (3..=MOST).contains(&parts.len()).then_some(parts)
}

pub(crate) fn note(request: &str) -> Option<String> {
    let parts = of(request)?;
    let list: Vec<String> = parts.iter().enumerate().map(|(index, part)| format!("{}) {part}", index + 1)).collect();
    Some(format!(
        "(DeskPilot counted {} parts in this request: {}. Do them in this order, and see in a picture that one is done before the next. Do not end with TASK_COMPLETE before the last one is done. If one cannot be done, go on with those that do not need it, and say in your answer which one is missing and why. Where the request itself says otherwise, it counts, not this list.)",
        parts.len(),
        list.join("; ")
    ))
}

#[test]
fn only_requests_with_clear_steps_are_split() {
    let three = ["open the calculator", "work out 2+2", "close it"];
    for request in [
        "open the calculator, then work out 2+2, then close it",
        "open the calculator and then work out 2+2; close it.\nFor this task keep using tools until done.",
        "1. open the calculator\n2) work out 2+2\n- close it",
    ] {
        assert_eq!(of(request).unwrap(), three, "{request}");
    }
    for whole in [
        "Open the calculator",
        "Open the calculator, then work out 2+2",
        "Type one, then two, then three",
        "Write this letter:\nDear Ann\nThank you\nBob",
        "Search for \"first a; then b; then c\"",
        "Find bread, milk and eggs",
        "",
    ] {
        assert_eq!(of(whole), None, "{whole}");
    }
    assert_eq!(of("open the calculator; 3.5 + 2; 1.25 * 4").unwrap()[1..], ["3.5 + 2", "1.25 * 4"]);
    assert!(note("a; b; c").unwrap().contains("counted 3 parts in this request: 1) a; 2) b; 3) c."));
}
