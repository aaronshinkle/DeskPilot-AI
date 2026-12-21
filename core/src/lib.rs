//! Shared rules for the Windows host and cross-platform test suite.
mod bridge;
mod usage;
pub fn visible_model(slug: &str, direct_vendor: Option<&str>) -> bool {
    if slug.trim().is_empty() {
        return false;
    }
    match (direct_vendor, slug.split_once('/')) {
        (None | Some(""), prefix) => prefix.is_some(),
        (Some(v), Some((prefix, _))) => v.eq_ignore_ascii_case(prefix),
        (_, None) => true,
    }
}

/// WPF uses UTF-16 code units. Cut only at a valid character boundary.
pub fn speech_excerpt(text: &str) -> &str {
    let mut units = 0;
    for (offset, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > 400 {
            let prefix = &text[..offset];
            if let Some(dot) = prefix.rfind(". ") {
                if prefix[..dot].encode_utf16().count() >= 120 {
                    return &prefix[..=dot];
                }
            }
            return prefix.trim_end();
        }
    }
    text
}

#[derive(Debug, PartialEq)]
pub enum Action {
    EmergencyStop,
    StartVoice,
    Idle,
}
pub fn hotkey_action(stop: bool, voice: bool, busy: bool) -> Action {
    if stop {
        Action::EmergencyStop
    } else if voice && !busy {
        Action::StartVoice
    } else {
        Action::Idle
    }
}

pub struct Usage<'a> {
    pub timestamp_ms: i64,
    pub session: Option<&'a str>,
    pub source: &'a str,
    pub charge: Charge,
}
pub enum Charge {
    MicroUsd(u64),
    Tokens { input: u64, output: u64 },
}
#[derive(Debug, PartialEq)]
pub struct Cost {
    pub usd: f64,
    pub estimated: bool,
}

/// Filter by a known session when possible. Suppress mixed sources and partial totals.
pub fn run_cost(
    rows: &[Usage],
    start: i64,
    end: i64,
    session: Option<&str>,
    prices: Option<(f64, f64)>,
) -> Option<Cost> {
    let mut identity = None;
    let mut usd = 0.;
    let mut estimated = session.is_none();
    for row in rows {
        if !(start..=end).contains(&row.timestamp_ms) {
            continue;
        }
        if session.is_some() && session != row.session {
            continue;
        }
        let key = (row.source, row.session);
        if identity.is_some_and(|k| k != key) {
            return None;
        }
        identity = Some(key);
        usd += match row.charge {
            Charge::MicroUsd(m) => m as f64 / 1_000_000.,
            Charge::Tokens { input, output } => {
                let (p, c) = prices?;
                if !p.is_finite() || !c.is_finite() || p < 0. || c < 0. {
                    return None;
                }
                estimated = true;
                p * input as f64 + c * output as f64
            }
        }
    }
    (identity.is_some() && usd.is_finite()).then_some(Cost { usd, estimated })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models() {
        for (vendor, expected) in [
            (None, [false, true, true]),
            (Some("DeepSeek"), [true, true, false]),
            (Some("openai"), [true, false, true]),
        ] {
            assert_eq!(
                ["plain", "deepseek/custom", "openai/custom"].map(|s| visible_model(s, vendor)),
                expected
            )
        }
    }
    #[test]
    fn speech() {
        assert_eq!(speech_excerpt(&"x".repeat(401)).len(), 400);
        assert_eq!(speech_excerpt(&format!("{}😀", "a".repeat(399))).len(), 399);
        assert_eq!(
            speech_excerpt(&format!("{}. {}", "b".repeat(120), "a".repeat(300))).len(),
            121
        );
    }
    #[test]
    fn hotkeys() {
        for busy in [true, false] {
            assert_eq!(hotkey_action(true, true, busy), Action::EmergencyStop)
        }
        assert_eq!(hotkey_action(false, true, true), Action::Idle);
        assert_eq!(hotkey_action(false, true, false), Action::StartVoice)
    }
    fn row(t: i64, s: &str) -> Usage<'_> {
        Usage {
            timestamp_ms: t,
            session: Some(s),
            source: "fixture",
            charge: Charge::MicroUsd(10000),
        }
    }
    #[test]
    fn overlap() {
        let rows = [row(-1, "a"), row(1, "a"), row(1, "b"), row(5, "a")];
        assert_eq!(run_cost(&rows, 0, 2, None, None), None);
        assert_eq!(
            run_cost(&rows, 0, 2, Some("a"), None),
            Some(Cost {
                usd: 0.01,
                estimated: false
            })
        );
        assert_eq!(run_cost(&rows, 8, 9, None, None), None);
    }
    #[test]
    fn partial() {
        let rows = [
            row(1, "a"),
            Usage {
                charge: Charge::Tokens {
                    input: 100,
                    output: 0,
                },
                ..row(2, "a")
            },
        ];
        assert_eq!(run_cost(&rows, 0, 2, None, None), None);
        assert_eq!(
            run_cost(&rows, 0, 2, None, Some((0.0001, 0.))),
            Some(Cost {
                usd: 0.02,
                estimated: true
            })
        );
    }
}
