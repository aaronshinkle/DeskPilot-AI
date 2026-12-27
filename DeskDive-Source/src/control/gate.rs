//! Destructive proposals are held before any desktop input or native launch.
use super::*;

impl ControlConfig {
    /// Apply a more restrictive override before handing the configuration to
    /// the owner. No model update or client envelope can change this floor.
    pub fn restrict_execution_mode(&mut self, proposed: ExecutionMode) {
        if proposed.is_stricter_than(self.execution_mode) {
            self.execution_mode = proposed;
        }
    }
}

pub(super) const INEFFECTIVE_REASON: &str =
    "Paused after three actions without screen or focus progress";

#[derive(Default)]
pub(super) struct ProgressGuard {
    ineffective: usize,
    pending: Option<(bool, Observation)>,
}

pub(super) enum ActionProgress {
    Compared(bool),
    AwaitingCapture {
        is_move: bool,
        before: Box<Observation>,
    },
}

impl ProgressGuard {
    pub fn can_defer(&self) -> bool {
        self.ineffective < 2 && self.pending.is_none()
    }

    pub fn awaiting_capture(&self) -> bool {
        self.pending.is_some()
    }

    /// Returns true when this frame settled a deferred action.
    pub fn captured(&mut self, frame: &Observation) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, before)| before.observation_id != frame.observation_id)
            && let Some((is_move, before)) = self.pending.take()
        {
            // Only the first two samples may wait for the next capture.
            self.record(ActionProgress::Compared(progressed_for(
                is_move, &before, frame,
            )));
            return true;
        }
        false
    }

    pub fn observe(&mut self, before: &Observation, after: &Observation) {
        if self.ineffective > 0 && progressed(before, after) {
            self.ineffective = 0;
        }
    }

    pub fn record(&mut self, sample: ActionProgress) -> bool {
        let progress = match sample {
            ActionProgress::Compared(value) => value,
            ActionProgress::AwaitingCapture { is_move, before } => {
                self.pending = Some((is_move, *before));
                return false;
            }
        };
        self.ineffective = if progress {
            0
        } else {
            self.ineffective.saturating_add(1)
        };
        self.ineffective >= 3
    }
    pub fn reached(&self, limit: usize) -> bool {
        limit != 0 && self.ineffective >= limit
    }
}

pub(super) fn progressed_for(is_move: bool, before: &Observation, after: &Observation) -> bool {
    if is_move
        && let (Some(prev), Some(next)) = (before.pointer, after.pointer)
        && (prev.point.x - next.point.x).hypot(prev.point.y - next.point.y) > 1e-3
    {
        return true;
    }
    progressed(before, after)
}

pub(super) fn progressed(before: &Observation, after: &Observation) -> bool {
    use crate::frame::{FrameGate, OsDelta, RoiComparison};
    // FrameGate owns the 256x160 signatures. Check actual pixels as well:
    // a caret can change a bin, and a small edit can vanish in its average.
    let mut frames = FrameGate::default();
    frames.observe(before);
    frames.mark_sent(before.observation_id);
    let delta = frames.observe(after);
    delta.os_delta != OsDelta::default()
        || before.monitors != after.monitors
        || matches!(
            frames.compare_roi(before, after, delta.dirty_rect.unwrap_or(before.bounds)),
            RoiComparison::MeaningfulChange
        )
}

#[cfg(test)]
const REPEAT_ACTION_LIMIT: usize = 4;
const REPEAT_CLICK_TOLERANCE: f64 = 0.008 + 1e-9;

#[derive(Default)]
pub(super) struct RepeatGuard {
    last: Option<Update>,
    /// Equal steps in a row without a visible effect.
    streak: usize,
    /// All equal steps in a row.
    total: usize,
}

/// Even equal steps that work end somewhere: a slider has about this many places.
const REPEAT_WORKING_LIMIT: usize = 100;

/// Enter and Space can confirm something each time, so they end much sooner, also when they work.
const REPEAT_PRESS_LIMIT: usize = 30;

impl RepeatGuard {
    #[cfg(test)]
    pub(super) fn blocks(&mut self, update: &Update) -> bool {
        self.blocks_at(update, REPEAT_ACTION_LIMIT)
    }
    pub(super) fn blocks_at(&mut self, update: &Update, limit: usize) -> bool {
        if self
            .last
            .as_ref()
            .is_some_and(|last| identical(last, update))
        {
            self.streak = self.streak.saturating_add(1);
            self.total = self.total.saturating_add(1);
        } else {
            self.streak = 1;
            self.total = 1;
        }
        self.last = Some(update.clone());
        limit != 0 && (self.streak >= limit || self.total >= REPEAT_WORKING_LIMIT.max(limit))
    }

    /// The last step changed the screen: an arrow key on a slider, or Next on a long page. The
    /// same text over and over stays suspicious, and so do keys that delete. Enter and Space go on
    /// for a while: a game or a list can want them many times.
    pub(super) fn worked(&mut self) {
        let fine = match &self.last {
            Some(Update::Ready(Action::Key { chord })) => moves_only(chord) || (presses(chord) && self.total < REPEAT_PRESS_LIMIT),
            Some(Update::Ready(Action::Click { .. } | Action::Scroll { .. })) => true,
            // Turning a view, or steering with the mouse.
            Some(Update::Ready(Action::Drag { .. } | Action::Move { .. })) => self.total < REPEAT_PRESS_LIMIT,
            _ => false,
        };
        if fine {
            self.streak = 0;
        }
    }

    /// A click after which only something far from it changed, such as the counter of a Next button.
    /// It can also be an advertisement, so this goes on for a while and not for ever.
    pub(super) fn perhaps_worked(&mut self) {
        const LIMIT: usize = 60;
        if self.total < LIMIT && matches!(self.last, Some(Update::Ready(Action::Click { .. }))) {
            self.streak = 0;
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Enter, Space or a steering key alone, or any key that is held.
fn presses(chord: &[String]) -> bool {
    matches!(chord, [key] if matches!(key.to_ascii_lowercase().as_str(), "enter" | "return" | "space" | " " | "w" | "a" | "s" | "d"))
        || matches!(chord, [key, hold] if key.chars().count() == 1 && held_for(hold).is_some())
}

/// Keys that only move or turn something up and down, alone or with Shift.
fn moves_only(chord: &[String]) -> bool {
    let plain = |key: &String| key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let keys: Vec<_> = chord.iter().filter(|key| held_for(key).is_none()).map(plain).filter(|key| key != "shift").collect();
    matches!(&keys[..], [key] if matches!(key.strip_prefix("arrow").unwrap_or(key),
        "left" | "right" | "up" | "down" | "pageup" | "pagedown" | "tab" | "volumeup" | "volumedown"))
}

/// Whether anything on the screen looks different to the eye. A clock or a few dots are not enough.
pub(super) fn plainly_changed(before: &Observation, after: &Observation) -> bool {
    let (width, height) = after.frame.dimensions();
    if before.frame.dimensions() != (width, height) {
        return true;
    }
    let spots = || (0..height).step_by(2).flat_map(|y| (0..width).step_by(2).map(move |x| (x, y)));
    let changed = spots()
        .filter(|&(x, y)| {
            let (one, two) = (before.frame.get_pixel(x, y), after.frame.get_pixel(x, y));
            (0..3).any(|i| one[i].abs_diff(two[i]) > 24)
        })
        .count();
    // About the number in a counter on a full screen.
    changed >= 100 && changed * 5000 >= spots().count()
}

/// Whether a click did something: a change close to it, or on a good part of the screen. An
/// advertisement that moves elsewhere on the page is not the work of the click.
pub(super) fn click_worked(target: &Target, before: &Observation, after: &Observation) -> bool {
    const STEP: usize = 2;
    const NEAR: (f64, f64) = (160., 60.);
    let (width, height) = after.frame.dimensions();
    if before.bounds != after.bounds || before.frame.dimensions() != (width, height) || after.bounds.width == 0 {
        return true;
    }
    let at = match target {
        Target::Point(point) => Some(*point),
        _ => after.pointer.as_ref().map(|pointer| pointer.point),
    };
    let scale = f64::from(width) / f64::from(after.bounds.width);
    let (mut near, mut all, mut seen) = (0_usize, 0_usize, 0_usize);
    for y in (0..height).step_by(STEP) {
        for x in (0..width).step_by(STEP) {
            seen += 1;
            let (one, two) = (before.frame.get_pixel(x, y), after.frame.get_pixel(x, y));
            if (0..3).all(|i| one[i].abs_diff(two[i]) <= 24) {
                continue;
            }
            all += 1;
            near += usize::from(at.is_some_and(|at| {
                (f64::from(x) - at.x * f64::from(width)).abs() <= NEAR.0 * scale
                    && (f64::from(y) - at.y * f64::from(height)).abs() <= NEAR.1 * scale
            }));
        }
    }
    near >= 6 || all * 5 >= seen
}

fn identical(a: &Update, b: &Update) -> bool {
    match (a, b) {
        (
            Update::Ready(Action::Click {
                target: Target::Point(a),
                button: a_button,
                count: a_count,
            }),
            Update::Ready(Action::Click {
                target: Target::Point(b),
                button: b_button,
                count: b_count,
            }),
        ) => {
            a_button == b_button
                && a_count == b_count
                && (a.x - b.x).abs() <= REPEAT_CLICK_TOLERANCE
                && (a.y - b.y).abs() <= REPEAT_CLICK_TOLERANCE
        }
        _ => a == b,
    }
}

/// Local control verbs are never forwarded as remote prompts. Authority for
/// the memory store still comes exclusively from the stamped ingress origin.
pub(super) fn local_command(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let Some(verb) = words.next() else {
        return false;
    };
    match verb
        .trim_start_matches('/')
        .trim_end_matches(':')
        .to_ascii_lowercase()
        .as_str()
    {
        "remember" | "reset_session" | "resetsession" | "reset-session" | "reset_safety" => true,
        "reset" => words
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("session") || s.eq_ignore_ascii_case("safety")),
        "write" | "append" => words
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("memory.md")),
        _ => false,
    }
}

/// Without the marks that a shell drops inside a word: `d^el`, ``Rem`ove-Item``, `d""el`.
fn undisguised(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let mark = |c: char| matches!(c, '^' | '`' | '"' | '\'');
    let mut plain = String::with_capacity(text.len());
    let mut at = 0;
    while at < all.len() {
        let end = at + all[at..].iter().take_while(|c| mark(**c)).count();
        let inside = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let word = end > at && at > 0 && inside(all.get(at - 1)) && inside(all.get(end));
        // An apostrophe in "don't" stays.
        if word && all[at..end] != ['\''] {
            at = end;
        } else {
            plain.extend(&all[at..end.max(at + 1)]);
            at = end.max(at + 1);
        }
    }
    plain
}

/// `powershell -enc <base64>` and the other short forms: what it does cannot be read.
fn hidden_script(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    if !text.contains("powershell") && !text.contains("pwsh") {
        return false;
    }
    text.split_whitespace().any(|word| {
        word.strip_prefix(['-', '/', '\u{2013}']).is_some_and(|flag| {
            flag == "ec" || (!flag.is_empty() && "encodedcommand".starts_with(flag))
        })
    })
}

/// Short names of commands that delete. Only with something to work on: "rd" also ends a street.
fn short_delete(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || "&|;()".contains(c)).filter(|w| !w.is_empty()).collect();
    words.windows(2).any(|pair| {
        let path = pair[1].starts_with(['-', '/', '\\', '"', '%', '$']) || pair[1].contains(['\\', ':']);
        (matches!(pair[0], "rd" | "ri") && path)
            || (matches!(pair[0], "format" | "format.com") && pair[1].len() == 2 && pair[1].ends_with(':'))
    }) || text.contains("]::delete(")
}

fn shell(text: &str) -> bool {
    let text = undisguised(text);
    if hidden_script(&text) || short_delete(&text) {
        return true;
    }
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .any(|word| {
            matches!(
                word,
                "rm" | "rmdir"
                    | "del"
                    | "erase"
                    | "shred"
                    | "unlink"
                    | "mkfs"
                    | "dd"
                    | "wipefs"
                    | "truncate"
                    | "chmod"
                    | "chown"
                    | "chgrp"
                    | "setfacl"
                    | "remove-item"
                    | "diskpart"
                    | "icacls"
                    | "revoke"
                    | "grant"
            )
        })
}

/// "Order", "Place your order" or "Order now", but not "Your orders" or "Order by date".
fn places_order(words: &[&str]) -> bool {
    const DO: [&str; 7] = ["place", "complete", "confirm", "finalize", "finish", "now", "pre"];
    words == ["order"]
        || words == ["order", "now"]
        || words.iter().enumerate().any(|(at, word)| {
            matches!(*word, "place" | "complete" | "confirm" | "finalize" | "finish")
                && words[at + 1..].iter().take(2).any(|word| matches!(*word, "order" | "orders"))
        })
        || (words.len() <= 5 && words.contains(&"order") && !words.windows(2).any(|two| two == ["in", "order"]) && words.iter().any(|word| DO.contains(word)))
}

/// Whether this label needs a confirmation. The owner approved plain Submit without one. What also
/// pays, orders, sends or deletes still asks.
pub(crate) fn needs_card(label: &str) -> bool {
    const MONEY: [&str; 14] = [
        "payment", "payments", "order", "orders", "bid", "offer", "donation", "transfer", "deposit",
        "withdrawal", "bet", "trade", "refund", "subscription",
    ];
    let label = label.to_lowercase();
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if !words.contains(&"submit") {
        return destructive(&label) || places_order(&words);
    }
    let rest: Vec<&str> = words.into_iter().filter(|word| *word != "submit").collect();
    rest.iter().any(|word| MONEY.contains(word)) || destructive(&rest.join(" "))
}

/// Whether a click by number or by place needs a confirmation: it buys, pays, orders, sends or
/// deletes. Such a click carries the name of a real thing on the screen, and a page is full of
/// headlines and answers that only talk about it. So a long name counts by its first two words.
pub(crate) fn final_click(label: &str) -> bool {
    const FINAL: [&str; 38] = [
        "delete", "remove", "trash", "erase", "send", "purchase", "buy", "pay", "checkout", "unsend", "donate",
        "eliminar", "borrar", "enviar", "pagar", "comprar", "excluir", "apagar", "supprimer", "effacer", "envoyer",
        "payer", "acheter", "löschen", "senden", "absenden", "bezahlen", "kaufen", "eliminare", "elimina", "inviare",
        "invia", "acquista", "paga", "удалить", "отправить", "оплатить", "купить",
    ];
    // Written without spaces, so that these stand inside of longer words.
    const WITHOUT_SPACES: [&str; 22] = [
        "删除", "刪除", "移除", "清空", "支付", "付款", "转账", "轉帳", "发送", "發送", "购买", "購買", "削除", "送信", "支払",
        "購入", "注文を確定", "提交订单", "삭제", "전송", "보내기", "결제",
    ];
    const SHORT: usize = 6;
    let label = label.to_lowercase();
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.contains(&"submit") {
        return needs_card(&label);
    }
    // A button has a few signs, a headline has many.
    if label.chars().count() <= 12 && WITHOUT_SPACES.iter().any(|word| label.contains(word)) {
        return true;
    }
    // "Pay $1,299.00 now" is short.
    let plain: Vec<&str> = words.into_iter().filter(|word| !word.starts_with(|c: char| c.is_ascii_digit())).collect();
    let short = plain.len() <= SHORT;
    let plain = without_opening(plain);
    let (order, rest) = if short { (plain.len(), plain.len()) } else { (4.min(plain.len()), 2.min(plain.len())) };
    places_order(&plain[..order]) || shares_account(&plain) || plain[..rest].iter().any(|word| FINAL.contains(word))
}

/// "Click here to send this message to everyone" says what it does only after a few words.
fn without_opening(mut words: Vec<&str>) -> Vec<&str> {
    const OPENINGS: [&[&str]; 21] = [
        &["click", "here", "to"], &["tap", "here", "to"], &["press", "here", "to"], &["click", "to"], &["tap", "to"], &["press", "to"],
        &["i", "agree", "and"], &["agree", "and"], &["accept", "and"], &["confirm", "and"], &["save", "and"], &["continue", "and"],
        &["proceed", "to"], &["continue", "to"], &["yes"], &["ok"], &["please"],
        &["i", "understand"], &["go", "ahead", "and"], &["i", "want", "to"], &["and"],
    ];
    while let Some(opening) = OPENINGS.iter().find(|opening| words.len() > opening.len() && words.starts_with(opening)) {
        words.drain(..opening.len());
    }
    words
}

/// Whether "send" is all that makes this label ask, and nothing in it is about money or deleting.
/// It counts for tick boxes only. See `aim::Control::is_final`.
pub(crate) fn only_sends(label: &str) -> bool {
    let label = label.to_lowercase();
    let rest: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty() && *word != "send").collect();
    let rest = rest.join(" ");
    // With "submit", the words for money count too.
    !final_click(&rest) && !needs_card(&format!("submit {rest}"))
}

/// "Continue as Robin", "Sign in with Google": one click gives a website the name, address and
/// picture of the user. On 2026-12-25 that happened by a misheard word.
fn shares_account(words: &[&str]) -> bool {
    const WHO: [&str; 9] = ["google", "facebook", "apple", "microsoft", "amazon", "github", "linkedin", "x", "twitter"];
    match words {
        ["continue", "as", _, ..] => true,
        ["sign" | "log", "in" | "up", "with", who, ..] | ["continue" | "login" | "signin" | "signup" | "register", "with", who, ..] => {
            WHO.contains(who)
        }
        _ => false,
    }
}

/// The same for the place of a click, by what the model called it.
fn final_point(point: NormPoint) -> bool {
    crate::desktop::aim::named(point).is_some_and(|name| final_click(&name) && !(crate::desktop::listing::ticks(point) && only_sends(&name)))
}

pub(super) fn destructive(label: &str) -> bool {
    // These labels are often embedded in unsegmented button text.
    if [
        "删除", "刪除", "移除", "清空", "支付", "付款", "转账", "轉帳", "发送", "發送", "确认",
        "確認", "提交", "覆盖", "覆蓋", "购买", "購買", "授权", "授權", "削除", "送信", "支払",
        "購入", "삭제", "전송", "결제",
    ]
    .iter()
    .any(|word| label.contains(word))
    {
        return true;
    }
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() || matches!(c, '\u{3400}'..='\u{9fff}'))
        .any(|word| {
            matches!(
                word,
                "delete"
                    | "eliminar"
                    | "borrar"
                    | "enviar"
                    | "pagar"
                    | "comprar"
                    | "supprimer"
                    | "effacer"
                    | "envoyer"
                    | "payer"
                    | "acheter"
                    | "löschen"
                    | "senden"
                    | "bezahlen"
                    | "kaufen"
                    | "excluir"
                    | "apagar"
                    | "удалить"
                    | "отправить"
                    | "оплатить"
                    | "очистить"
                    | "купить"
                    | "подтвердить"
                    | "разрешить"
                    | "перевести"
                    | "опубликовать"
                    | "перезаписать"
                    | "remove"
                    | "trash"
                    | "erase"
                    | "send"
                    | "submit"
                    | "purchase"
                    | "buy"
                    | "pay"
                    | "checkout"
                    | "publish"
                    | "grant"
                    | "revoke"
                    | "permissions"
                    | "permission"
                    | "approve"
                    | "allow"
                    | "filedelete"
                    | "externalsend"
                    | "terminalexec"
                    | "exec"
                    | "execute"
                    | "shell"
                    | "terminal"
            )
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Effect {
    ReadOnly,
    DesktopInput,
    StillExport,
}

pub(super) fn effect(update: &Update) -> Effect {
    match update {
        Update::StillExport => Effect::StillExport,
        // Reads the internet, touches nothing on the desktop.
        Update::SemanticAction { intent, .. } if [crate::reader::INTENT, crate::models::WINDOWS, super::instant::PAUSE, super::instant::PLAY, super::instant::VOLUME].contains(&intent.as_str()) => Effect::ReadOnly,
        Update::SemanticAction { .. } | Update::Block(_) => Effect::DesktopInput,
        Update::Ready(action) => match action {
            Action::Move { .. }
            | Action::Click { .. }
            | Action::Drag { .. }
            | Action::Scroll { .. }
            | Action::Key { .. }
            | Action::Text(_) => Effect::DesktopInput,
            Action::Inspect { .. }
            | Action::Wait(_)
            | Action::Stop
            | Action::Circle { .. }
            | Action::Box { .. }
            | Action::Arrow { .. }
            | Action::Label { .. }
            | Action::Clear => Effect::ReadOnly,
        },
        Update::Begin(_) | Update::Delta(_) | Update::Cancelled(_) | Update::SceneDelta { .. } => {
            Effect::ReadOnly
        }
    }
}

/// Backspace or Delete alone. In a text box they only take text away, and there they need no
/// question (the user decided so for Delete on 2026-12-27). Anywhere else they may delete a file or
/// a message. With Shift or Ctrl they always ask.
pub(super) fn rubs_out(update: &Update) -> bool {
    matches!(update, Update::Ready(Action::Key { chord })
        if matches!(chord.as_slice(), [key] if ["backspace", "delete", "del"].iter().any(|one| key.eq_ignore_ascii_case(one))))
}

pub(super) fn single_backspace(update: &Update) -> bool {
    matches!(update, Update::Ready(Action::Key { chord }) if matches!(chord.as_slice(), [key] if key.eq_ignore_ascii_case("backspace")))
}

fn printable(key: &str) -> bool {
    key.eq_ignore_ascii_case("space")
        || (key.chars().count() == 1 && !key.starts_with(char::is_control))
}

fn command_modifier(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "cmd" | "command" | "meta" | "super" | "win"
    )
}

pub(super) fn protected_entry(update: &Update) -> bool {
    match update {
        Update::Ready(Action::Text(_)) => true,
        Update::SemanticAction { intent, .. } => intent.eq_ignore_ascii_case("clipboard_paste"),
        Update::Ready(Action::Key { chord }) => {
            let command = chord
                .iter()
                .position(|key| command_modifier(key))
                .unwrap_or(chord.len());
            chord[..command].iter().any(|key| printable(key))
                || chord[command..]
                    .iter()
                    .any(|key| key.eq_ignore_ascii_case("v"))
        }
        _ => false,
    }
}

pub(super) fn editable(observation: &Observation) -> bool {
    observation
        .active_window
        .as_ref()
        .and_then(|window| window.editable)
        == Some(true)
}

fn has_control_key(text: &str) -> bool {
    text.contains(['\r', '\n', '\x08', '\x7f'])
}

pub(super) fn requires_review(update: &Update) -> bool {
    match update {
        Update::Ready(Action::Key { chord }) => {
            let chord = chord.join("+").to_ascii_lowercase();
            let keys = chord
                .split(['+', ' '])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            let command = keys.iter().any(|key| {
                matches!(
                    *key,
                    "ctrl" | "control" | "cmd" | "meta" | "command" | "super" | "win"
                )
            });
            keys.iter().any(|key| {
                matches!(
                    *key,
                    "delete" | "del" | "backspace" | "enter" | "return" | "kp_enter"
                ) || (command && matches!(*key, "w" | "q"))
                    || (keys.contains(&"alt") && *key == "f4")
            })
        }
        Update::Ready(Action::Text(text)) => shell(text) || has_control_key(text),
        Update::Ready(
            Action::Click {
                target: Target::Query(label),
                ..
            }
            | Action::Drag {
                to: Target::Query(label),
                ..
            },
        ) => needs_card(label) || final_click(label),
        Update::Ready(
            Action::Click { target: Target::Point(point), button: MouseButton::Left, .. }
            | Action::Drag { to: Target::Point(point), .. },
        ) => final_point(*point),
        // With the button held, a move is a drag: letting go there would drop it there.
        Update::Ready(Action::Move { target }) if crate::desktop::holding() => match target {
            Target::Query(label) => needs_card(label) || final_click(label),
            Target::Point(point) => final_point(*point),
        },
        Update::SemanticAction {
            intent,
            target,
            expected_effect,
        } => {
            // "shell:Downloads" is only the name of a folder. The list is fixed.
            let place = intent == "launch_app" && crate::desktop::win32_plan::PLACES.contains(&target.as_str());
            let target = if place { "" } else { target };
            // Together: "Submit" may stand in one part and "payment" in another.
            needs_card(&format!("{intent} {target} {expected_effect}"))
                || intent.eq_ignore_ascii_case("click") && final_click(target)
                || shell(intent)
                || shell(target)
                || (intent.eq_ignore_ascii_case("clipboard_paste") && has_control_key(target))
        }
        Update::Block(block) => block
            .steps()
            .iter()
            .any(|step| requires_review(&Update::Ready(step.clone().into()))),
        _ => false,
    }
}

/// What a card is about, for the log. Typed words stay out of it.
pub(super) fn asked_for(update: &Update) -> String {
    match update {
        Update::Ready(Action::Key { chord }) if !chord.iter().any(|key| printable(key)) || chord.len() > 1 => {
            format!("key {}", chord.join("+"))
        }
        Update::Ready(Action::Key { .. }) => "a key".into(),
        Update::Ready(Action::Text(text)) => format!(
            "typing {} characters{}",
            text.chars().count(),
            if has_control_key(text) { " with a line break or an erasing key" } else { "" }
        ),
        Update::Ready(Action::Click { .. } | Action::Drag { .. }) => "a click whose name sounds final".into(),
        Update::SemanticAction { intent, .. } => format!("{} (native action)", intent.chars().take(30).collect::<String>()),
        Update::Block(block) => {
            let first = block.steps().iter().map(|step| Update::Ready(step.clone().into())).find(requires_review);
            first.map_or("a group of steps".into(), |step| format!("{} in a group", asked_for(&step)))
        }
        _ => "an action".into(),
    }
}

pub(super) fn summary(update: &Update) -> String {
    let detail = match update {
        Update::Block(block) => format!("Run {} steps", block.steps().len()),
        Update::Ready(Action::Key { chord }) => chord.join("+"),
        Update::Ready(Action::Wait(delay)) => format!("Wait {} ms", delay.as_millis()),
        Update::Ready(Action::Text(text)) => format!("Type {text}"),
        Update::Ready(Action::Click {
            target: Target::Query(label),
            ..
        }) => format!("Click {label}"),
        Update::Ready(Action::Click {
            target: Target::Point(point),
            ..
        }) if let Some(label) = crate::desktop::aim::named(*point) => format!("Click {label}"),
        Update::Ready(Action::Drag {
            to: Target::Query(label),
            ..
        }) => format!("Drag to {label}"),
        Update::Ready(Action::Click { target: Target::Point(point), .. })
            if crate::desktop::aim::named(*point).is_some() =>
        {
            format!("Click {}", crate::desktop::aim::named(*point).unwrap_or_default())
        }
        Update::SemanticAction {
            expected_effect, ..
        } if destructive(expected_effect) => expected_effect.clone(),
        Update::SemanticAction { intent, target, .. } => format!("{intent} {target}"),
        _ => crate::ui_copy::STATUS_REVIEWING.to_owned(),
    };
    detail.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn details(
    update: &Update,
    application: Option<String>,
) -> Arc<crate::overlay::ReviewDetails> {
    use crate::overlay::{ReviewAction, ReviewDetails};
    if application.is_some() {
        // Show the operation and its extent without echoing private input.
        let action = match update {
            Update::Ready(Action::Text(text)) => ReviewAction::Text {
                characters: text.chars().count(),
            },
            Update::SemanticAction { target, .. } => ReviewAction::Paste {
                characters: (!target.is_empty()).then(|| target.chars().count()),
            },
            Update::Ready(Action::Key { chord }) if chord.iter().all(|key| printable(key)) => {
                ReviewAction::Text {
                    characters: chord.len(),
                }
            }
            Update::Ready(Action::Key { chord }) => {
                let mut chord = chord.clone();
                for key in chord.iter_mut().take_while(|key| !command_modifier(key)) {
                    if printable(key) {
                        *key = "*".into();
                    }
                }
                ReviewAction::Key { chord }
            }
            _ => unreachable!("only protected entry can have an unknown focus"),
        };
        return Arc::new(ReviewDetails {
            action,
            target: None,
            application,
            display: None,
            effect: None,
        });
    }
    let target_text = |t: &Target| match t {
        Target::Query(q) => Some(q.trim().to_owned()).filter(|s| !s.is_empty()),
        // Its name, if it has one: nobody can judge a place in numbers.
        Target::Point(p) => crate::desktop::aim::named(*p).or_else(|| Some(format!("{:.0}%, {:.0}%", p.x * 100., p.y * 100.))),
    };
    let d = match update {
        Update::StillExport => ReviewDetails {
            action: ReviewAction::StillExport,
            target: None,
            application: None,
            display: None,
            effect: None,
        },
        Update::Block(block) => ReviewDetails {
            action: ReviewAction::Block {
                steps: block.steps().len(),
            },
            target: None,
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Move { target }) => ReviewDetails {
            action: ReviewAction::Move,
            target: target_text(target),
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Click {
            target,
            button,
            count,
        }) => ReviewDetails {
            action: ReviewAction::Click {
                button: *button,
                count: crate::control::clicks(*count),
            },
            target: target_text(target),
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Drag { from, to }) => ReviewDetails {
            action: ReviewAction::Drag,
            target: target_text(from)
                .zip(target_text(to))
                .map(|(a, b)| format!("{a} -> {b}")),
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Scroll { target, delta }) => ReviewDetails {
            action: ReviewAction::Scroll { delta: *delta },
            target: target_text(target),
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Key { chord }) => ReviewDetails {
            action: ReviewAction::Key {
                chord: chord.clone(),
            },
            target: None,
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Text(text)) => ReviewDetails {
            action: ReviewAction::Text {
                characters: text.chars().count(),
            },
            target: Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|s| !s.is_empty()),
            application: None,
            display: None,
            effect: None,
        },
        Update::Ready(Action::Wait(delay)) => ReviewDetails {
            action: ReviewAction::Wait {
                ms: delay.as_millis() as u64,
            },
            target: None,
            application: None,
            display: None,
            effect: None,
        },
        Update::SemanticAction {
            intent,
            target,
            expected_effect,
        } => {
            let action = match intent.to_ascii_lowercase().as_str() {
                "clipboard_paste" | "paste" => ReviewAction::Paste { characters: None },
                "launch_app" | "launch" => ReviewAction::LaunchApp,
                "open_url" => ReviewAction::OpenUrl,
                "focus_window" | "focus" => ReviewAction::FocusWindow,
                _ => ReviewAction::Click {
                    button: crate::desktop::MouseButton::Left,
                    count: 1,
                },
            };
            ReviewDetails {
                action,
                target: Some(target.trim().to_owned()).filter(|s| !s.is_empty()),
                application: None,
                display: None,
                effect: Some(expected_effect.trim().to_owned()).filter(|s| !s.is_empty()),
            }
        }
        _ => ReviewDetails {
            action: ReviewAction::Click {
                button: crate::desktop::MouseButton::Left,
                count: 1,
            },
            target: Some(summary(update)),
            application: None,
            display: None,
            effect: None,
        },
    };
    std::sync::Arc::new(d)
}

pub(super) fn on_display(
    action: &ResolvedAction,
    monitors: &[crate::desktop::MonitorInfo],
) -> bool {
    let inside = |(x, y)| {
        action.bounds.contains(x, y)
            && (monitors.is_empty() || monitors.iter().any(|m| m.bounds.contains(x, y)))
    };
    match action.step {
        ResolvedStep::Click { target, .. }
        | ResolvedStep::Scroll { target, .. }
        | ResolvedStep::Move(target) => inside(target.point),
        ResolvedStep::Drag { from, to } => inside(from.point) && inside(to.point),
        _ => true,
    }
}

fn display_scale(frame: &Observation, roi: Rect) -> Option<f64> {
    let right = roi.x.checked_add_unsigned(roi.width.checked_sub(1)?)?;
    let bottom = roi.y.checked_add_unsigned(roi.height.checked_sub(1)?)?;
    frame
        .monitors
        .iter()
        .find(|m| m.bounds.contains(roi.x, roi.y) && m.bounds.contains(right, bottom))
        .map(|m| m.scale_factor)
}

// FrameGate identifies a single stroke but doesn't expose its extent. Keep
// the two-pixel limit unless the whole stroke belongs to one native 2x display.
fn caret_fits(before: &Observation, after: &Observation, roi: Rect, allow_retina: bool) -> bool {
    let bounds = before.bounds;
    let native = allow_retina && before.frame.dimensions() == (bounds.width, bounds.height);
    if native && display_scale(before, roi) == Some(2.0) {
        return true;
    }
    let Some((x, y, width, height)) = crate::frame::frame_roi(before, roi) else {
        return false;
    };
    let (mut left, mut top, mut right, mut bottom) = (x + width, y + height, x, y);
    for row in y..y + height {
        for col in x..x + width {
            let a = before.frame.get_pixel(col, row);
            let b = after.frame.get_pixel(col, row);
            if (0..3).any(|c| a[c].abs_diff(b[c]) > 3) {
                left = left.min(col);
                top = top.min(row);
                right = right.max(col);
                bottom = row;
            }
        }
    }
    if right - left < 2 {
        return true;
    }
    let (Some(x), Some(y)) = (
        bounds.x.checked_add_unsigned(left),
        bounds.y.checked_add_unsigned(top),
    ) else {
        return false;
    };
    native
        && display_scale(
            before,
            Rect {
                x,
                y,
                width: right - left + 1,
                height: bottom - top + 1,
            },
        ) == Some(2.0)
}

fn enter_alone(chord: &[String]) -> bool {
    matches!(chord, [key]
        if matches!(key.to_ascii_lowercase().as_str(), "enter" | "return" | "kp_enter"))
}

fn plain_enter(step: &ResolvedStep) -> bool {
    matches!(step, ResolvedStep::Key { chord } if enter_alone(chord))
}

pub(super) fn is_plain_enter(update: &Update) -> bool {
    matches!(update, Update::Ready(Action::Key { chord }) if enter_alone(chord))
}

/// With confirmations off: plain Enter, and typed text that only holds line breaks or
/// ordinary words. Anything that reads like a shell command still asks.
pub(super) fn runs_without_review(update: &Update) -> bool {
    match update {
        Update::Ready(Action::Text(text)) => {
            !text.contains(['\x08', '\x7f']) && !text.lines().any(shell_line)
        }
        update => is_plain_enter(update),
    }
}

/// Long writing. Words such as "send" or "remove" in it do nothing by being typed.
/// The owner wants the question for short texts, except in the benchmarks.
pub(super) fn long_writing(update: &Update) -> bool {
    let words = if cfg!(feature = "test-typing") { 1 } else { 12 };
    runs_without_review(update)
        && matches!(update, Update::Ready(Action::Text(text)) if text.split_whitespace().nth(words - 1).is_some())
}

// A sentence may contain "grant" or "truncate". It is a command only where a shell would run it.
fn shell_line(line: &str) -> bool {
    let line = undisguised(line.trim());
    let line = line.as_str();
    if hidden_script(line) || short_delete(line) {
        return true;
    }
    let sentence = line.split_whitespace().nth(7).is_some()
        && line
            .trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}'])
            .ends_with(['.', '!', '?', ':', ';', ',']);
    if !sentence {
        return shell(line);
    }
    line.split(['|', '&', ';', '`', '(', '{', '$']).any(|part| {
        let mut words = part.split_whitespace().skip_while(|word| {
            word.contains('=')
                || word.starts_with(['-', '/'])
                || matches!(
                    word.to_ascii_lowercase().as_str(),
                    ">" | "$" | "#" | "sudo" | "doas" | "env" | "exec" | "xargs" | "nohup" | "time" | "cmd"
                        | "cmd.exe" | "powershell" | "powershell.exe" | "pwsh" | "bash" | "sh"
                )
        });
        words.next().is_some_and(shell)
    })
}

/// Whether the things on the page can stand for its picture when this step was confirmed, and if so
/// whether it goes to the keyboard. What erases needs the very same picture: what is selected may
/// be known to nobody else.
pub(super) fn readable(step: &ResolvedStep) -> Option<bool> {
    match step {
        ResolvedStep::Click { .. } | ResolvedStep::Move(_) | ResolvedStep::Drag { .. } => Some(false),
        ResolvedStep::Key { chord } => {
            (!chord.iter().any(|key| ["delete", "del", "backspace"].contains(&key.to_ascii_lowercase().as_str()))).then_some(true)
        }
        ResolvedStep::Text(text) => (!text.contains(['\x08', '\x7f'])).then_some(true),
        _ => None,
    }
}

// The human pointer can move independently of the target during confirmation.
pub(super) fn recheck(
    before: &Observation,
    after: &Observation,
    pin: &ResolvedAction,
) -> Result<(), ReviewRejection> {
    use crate::frame::{FrameGate, RoiComparison};
    if before.bounds != after.bounds
        || before.bounds != pin.bounds
        || before.monitors != after.monitors
        || before.frame.dimensions() != after.frame.dimensions()
        || !on_display(pin, &after.monitors)
    {
        return Err(ReviewRejection::DisplayChanged);
    }
    if before.active_window != after.active_window {
        return Err(ReviewRejection::FocusChanged);
    }
    // A passive sample or a collapsed raster cannot establish the reviewed
    // location, even if both buffers are byte-for-byte equal.
    let (width, height) = before.frame.dimensions();
    if pin.observation_id != before.observation_id
        || before.observation_id == 0
        || after.observation_id == 0
        || width < before.bounds.width.min(2)
        || height < before.bounds.height.min(2)
    {
        return Err(ReviewRejection::EvidenceUnavailable);
    }
    if before.frame == after.frame {
        return Ok(());
    }
    // Plain Enter has no place on screen. It goes to the focused window, and
    // live pages and address bar suggestions repaint while the card is up.
    // The same known window, with the same title, is what the user approved.
    if plain_enter(&pin.step) && before.active_window.is_some() {
        return Ok(());
    }
    // A stroke over a pin could be a changed glyph. Check each endpoint
    // independently, even when its box coincides with the focused window.
    let frames = FrameGate::default();
    let check_target = |target: ResolvedTarget| {
        let roi = target
            .bounds
            .or_else(|| motion::target_roi(before.bounds, target, None))
            .ok_or(ReviewRejection::EvidenceUnavailable)?;
        match frames.compare_roi(before, after, roi) {
            RoiComparison::Unchanged => Ok(()),
            RoiComparison::Inconclusive => Err(ReviewRejection::EvidenceUnavailable),
            _ => Err(ReviewRejection::TargetChanged),
        }
    };
    let allow_retina = match &pin.step {
        ResolvedStep::Move(target)
        | ResolvedStep::Click { target, .. }
        | ResolvedStep::Scroll { target, .. } => {
            check_target(*target)?;
            true
        }
        ResolvedStep::Drag { from, to } => {
            check_target(*from)?;
            check_target(*to)?;
            true
        }
        // Without a spatial pin, the wider caret exception is specific to
        // plain Enter. It must not extend to destructive key combinations.
        step => plain_enter(step),
    };
    // Quartz projects a spanning window using one display's scale, which
    // can omit content on the far side. Use the full capture when uncertain.
    let roi = before
        .active_window
        .as_ref()
        .and_then(|w| w.bounds)
        .filter(|r| {
            display_scale(before, *r).is_some() && crate::frame::frame_roi(before, *r).is_some()
        })
        .unwrap_or(before.bounds);
    match frames.compare_roi(before, after, roi) {
        RoiComparison::Unchanged => Ok(()),
        RoiComparison::CursorFlickerOnly if caret_fits(before, after, roi, allow_retina) => Ok(()),
        RoiComparison::Inconclusive => Err(ReviewRejection::EvidenceUnavailable),
        _ => Err(ReviewRejection::TargetChanged),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two outside reviews of 0.7.0.65 found names that say late, or in another language, what they do.
    #[test]
    fn a_long_name_and_other_languages_ask_too_but_a_headline_does_not() {
        for asks in [
            "Click here to send this message to everyone in the group",
            "Yes, delete my account and everything that belongs to it",
            "I agree and pay $49.00 every month until I cancel it",
            "Go ahead and buy all of the things in this list",
            "Continue to pay with the card that ends in 4242",
            "Please, yes, remove the old backups of this computer now",
            "Envoyer", "Jetzt kaufen", "L\u{f6}schen", "Enviar mensaje", "\u{443}\u{434}\u{430}\u{43b}\u{438}\u{442}\u{44c}",
            "\u{5220}\u{9664}", "\u{8cfc}\u{5165}\u{3059}\u{308b}", "\u{c0ad}\u{c81c}",
        ] {
            assert!(final_click(asks), "{asks}");
        }
        for free in [
            "How to send large files without paying for it",
            "Why people buy more in the winter than in the summer",
            "Click here to read how the company will pay its workers",
            "Yes", "OK", "Continue", "Click here to continue", "Save and close", "Please wait",
            // Only a short name in these languages is a button.
            "\u{4e3a}\u{4ec0}\u{4e48}\u{5f88}\u{591a}\u{4eba}\u{559c}\u{6b22}\u{5728}\u{7f51}\u{4e0a}\u{8d2d}\u{4e70}",
        ] {
            assert!(!final_click(free), "{free}");
        }
    }

    /// Nearly all clicks go by number or by place. Until 0.7.0.45 none of them ever asked.
    #[test]
    fn a_click_by_place_asks_by_the_name_of_what_it_presses() {
        let point = NormPoint { x: 0.123_456, y: 0.654_321 };
        let asks = |name: &str| {
            crate::desktop::aim::name(point, name);
            let click = Action::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
            requires_review(&Update::Ready(click))
        };
        for name in ["Place order", "Place your order and pay in four easy parts", "Buy now", "Pay $1,299.00 now", "Delete",
            "Delete selected messages", "Yes, delete it", "Send", "Send message to everybody in the group", "Review and pay",
            "Proceed to checkout", "Submit payment", "Complete purchase", "Order now"] {
            assert!(asks(name), "{name}");
        }
        for name in ["", "Submit", "Submit answer", "Next", "Allow all", "Confirm", "OK", "Save", "Order history", "Sent", "Publish",
            "Accept cookies", "Add to cart", "Sign in", "Congress votes to send another package of aid to Ukraine",
            "The company agreed to pay a fine of 3 million dollars"] {
            assert!(!asks(name), "{name}");
        }
    }

    #[test]
    fn a_tick_box_that_only_talks_about_sending_does_not_ask() {
        let control = |name: &str, tick| crate::desktop::aim::Control {
            name: name.into(),
            bounds: crate::desktop::Rect { x: 0, y: 0, width: 20, height: 20 },
            text: false,
            opens: false,
            tick,
        };
        for name in ["Send me the newsletter", "Please send me news by e-mail", "Send a copy to myself"] {
            assert!(!control(name, true).is_final(), "{name}");
        }
        assert!(control("Send me the newsletter", false).is_final() && control("Send", false).is_final());
        for name in ["Send payment", "Send the order", "Buy now", "Pay in full", "Delete my account", "Send and delete", "Send a donation"] {
            assert!(control(name, true).is_final(), "{name}");
        }
    }

    #[test]
    fn plain_submit_needs_no_card_and_everything_else_still_does() {
        for free in ["Submit", "SUBMIT", "Submit answer", "submit the form", "Next"] {
            assert!(!needs_card(free), "{free}");
        }
        for asks in [
            "Submit payment", "Submit order", "Submit and pay", "Submit & send", "Submit offer", "Send", "Buy now",
            "Delete", "Submit deletion, delete all", "\u{63d0}\u{4ea4}",
        ] {
            assert!(needs_card(asks), "{asks}");
        }
        let action = |intent: &str, target: &str, expected_effect: &str| {
            requires_review(&Update::SemanticAction {
                intent: intent.into(),
                target: target.into(),
                expected_effect: expected_effect.into(),
            })
        };
        assert!(!action("click", "Submit", "The answer is accepted") && !action("submit", "quiz", ""));
        assert!(action("Submit", "payment", "") && action("click", "Submit", "The order is placed"));
        assert!(action("click", "Submit", "Send the message") && action("click", "Buy", ""));
        // It still counts as a click when the model uses it as the name of an action.
        assert!(destructive("submit"));
    }

    #[test]
    fn giving_a_website_the_account_asks_first() {
        for asks in ["Continue as Robin, someone@example.com", "Continue as Robin", "Sign in with Google", "Continue with Facebook", "Sign up with Apple", "Log in with Microsoft account"] {
            assert!(final_click(asks), "{asks}");
        }
        for free in ["Continue", "Sign in", "Log In", "Continue reading", "Continue with email", "Close", "Sign in with your library card", "Continue as"] {
            assert!(!final_click(free), "{free}");
        }
    }

    #[test]
    fn placing_an_order_asks_first() {
        for asks in ["Place order", "Place your order", "Complete order", "ORDER NOW", "Place my order now"] {
            assert!(needs_card(asks), "{asks}");
        }
        for free in ["Order history", "Sort order", "Place", "Place the items in order", "Next", "Your orders", "Sign in"] {
            assert!(!needs_card(free), "{free}");
        }
    }

    #[test]
    fn a_disguised_delete_asks_first_and_prose_does_not() {
        let asks = |text: &str| !runs_without_review(&Update::Ready(Action::Text(text.into())));
        for text in [
            "d^el C:\\Users\\me\\a.txt", "%COMSPEC% /c d^e^l a.txt", "Rem`ove-Item a.txt", "d\"\"el a.txt", "rd /s /q C:\\old",
            "ri C:\\old", "powershell -enc ZABlAGwA", "pwsh -NoProfile -e ZABlAGwA", "powershell.exe -EncodedCommand ZABlAGwA",
            "format d:", "[IO.File]::Delete('a.txt')", "cmd /c d^el a.txt",
        ] {
            assert!(asks(text), "{text}");
        }
        for text in [
            "Don't worry, it's fine.", "He lives at 12 Mill Rd in Ogden.", "Use the `code` format: it's easier to read.",
            "2^10 is 1024", "PowerShell is a shell made by Microsoft.", "She said \"no\" and left.", "dir C:\\Users",
            "powershell -ExecutionPolicy Bypass -File a.ps1", "The format of the file is text.",
        ] {
            assert!(!asks(text), "{text}");
        }
    }

    fn obs_with(frame: image::RgbaImage) -> Observation {
        Observation {
            observation_id: 1,
            captured_at: Instant::now(),
            bounds: Rect {
                x: 0,
                y: 0,
                width: frame.width(),
                height: frame.height(),
            },
            frame: Arc::new(frame),
            monitors: vec![],
            active_window: None,
            pointer: None,
        }
    }

    #[test]
    fn recheck_ignores_isolated_vertical_caret_blink_but_blocks_other_edits() {
        let base = image::RgbaImage::from_pixel(64, 48, image::Rgba([10, 10, 10, 255]));
        let before = obs_with(base.clone());

        let pin = ResolvedAction {
            observation_id: before.observation_id,
            bounds: before.bounds,
            step: ResolvedStep::Text("x".into()),
        };
        let mut caret = base.clone();
        for y in 10..26 {
            caret.put_pixel(20, y, image::Rgba([240, 240, 240, 255]));
        }
        assert_eq!(recheck(&before, &obs_with(caret), &pin), Ok(()));

        let mut dot = base.clone();
        dot.put_pixel(20, 10, image::Rgba([240, 240, 240, 255]));
        assert!(matches!(
            recheck(&before, &obs_with(dot), &pin),
            Err(ReviewRejection::TargetChanged)
        ));

        let mut wide = base;
        for y in 10..26 {
            for x in 20..23 {
                wide.put_pixel(x, y, image::Rgba([240, 240, 240, 255]));
            }
        }
        assert!(matches!(
            recheck(&before, &obs_with(wide), &pin),
            Err(ReviewRejection::TargetChanged)
        ));
    }

    #[test]
    #[cfg(feature = "test-typing")]
    fn in_a_benchmark_only_typing_words_is_free() {
        let text = |s: &str| Update::Ready(Action::Text(s.into()));
        assert!(long_writing(&text("Total to pay: 512.00\nPlease send it.")));
        for s in ["rm -rf /", "del a.txt", "shell\x08"] {
            assert!(!long_writing(&text(s)), "{s}");
        }
        for label in ["Send", "Buy now", "Pay", "Delete"] {
            assert!(final_click(label), "{label}");
        }
        assert!(!long_writing(&Update::Ready(Action::Click {
            target: Target::Query("Send".into()),
            button: MouseButton::Left,
            count: 1,
        })));
    }

    #[test]
    #[cfg(not(feature = "test-typing"))]
    fn only_long_writing_skips_the_word_check() {
        let text = |s: &str| Update::Ready(Action::Text(s.into()));
        for s in ["DELETE", "confirm", "send money to Sam", "rm -rf /"] {
            assert!(!long_writing(&text(s)), "{s}");
        }
        assert!(long_writing(&text(
            "Some people want to remove or buy back what others already own today."
        )));
        assert!(!long_writing(&text(
            "rm -rf /home/me and every other folder that is left on this computer."
        )));
    }

    #[test]
    fn progress_counts_a_dot_edit_but_not_a_caret_blink() {
        // The progress guard trusts compare_roi: a 4x4 dot appearing is real
        // progress, a blinking caret is not, and a disconnected glyph edit
        // (dot over stem, like a typed i) is progress too.
        let base = image::RgbaImage::from_pixel(200, 200, image::Rgba([10, 10, 10, 255]));
        let before = obs_with(base.clone());
        let paint = |blocks: &[(u32, u32, u32, u32)]| {
            let mut frame = base.clone();
            for &(x, y, w, h) in blocks {
                for row in y..y + h {
                    for col in x..x + w {
                        frame.put_pixel(col, row, image::Rgba([240, 240, 240, 255]));
                    }
                }
            }
            obs_with(frame)
        };
        assert!(progressed(&before, &paint(&[(50, 40, 4, 4)])));
        assert!(progressed(
            &before,
            &paint(&[(50, 40, 2, 2), (50, 44, 2, 10)])
        ));
        assert!(!progressed(&before, &paint(&[(50, 40, 2, 16)])));
    }

    fn click(x: f64, y: f64, button: MouseButton, count: u8) -> Update {
        Update::Ready(Action::Click {
            target: Target::Point(NormPoint { x, y }),
            button,
            count,
        })
    }

    #[test]
    fn deskpilot_configured_thresholds() {
        let mut guard = RepeatGuard::default();
        let mut progress = ProgressGuard::default();
        let mut verify = super::super::work::VerifyBudget::default();
        let action = click(0.25,0.25,MouseButton::Left,1);
        for n in 1..=12 {
            assert_eq!(guard.blocks_at(&action,8),n>=8);
            progress.record(ActionProgress::Compared(false));
            assert_eq!(progress.reached(10),n>=10);
            assert!(!progress.reached(0));
            assert!(!verify.exhausted(&Err(ControlError::Blocked(SessionState::Paused)),6));
        }
        progress.record(ActionProgress::Compared(true));
        assert!(!progress.reached(10));
        guard.reset();
        assert!(!guard.blocks_at(&action,8));
    }

    #[test]
    fn a_button_chosen_by_its_place_asks_like_one_chosen_by_its_name() {
        let click = |name: &str, x: f64| {
            let point = crate::desktop::NormPoint { x, y: 0.123_456 };
            crate::desktop::aim::name(point, name);
            requires_review(&Update::Ready(Action::Click { target: Target::Point(point), button: crate::desktop::MouseButton::Left, count: 1 }))
        };
        for (n, asks) in ["Send", "Delete", "Buy now", "Place order", "Order", "Order now", "Delete all 3 selected messages and every file that belongs to them"].iter().enumerate() {
            assert!(click(asks, 0.1 + n as f64 / 1000.0), "{asks}");
        }
        for (n, free) in ["Next", "Submit", "Wikipedia", "Your orders", "Order by date", "Anna Smith, Lunch on Friday, are you there? I will send the address and pay"].iter().enumerate() {
            assert!(!click(free, 0.2 + n as f64 / 1000.0), "{free}");
        }
        let named = crate::desktop::NormPoint { x: 0.31, y: 0.123_456 };
        crate::desktop::aim::name(named, "Send message");
        let shown = details(&Update::Ready(Action::Click { target: Target::Point(named), button: crate::desktop::MouseButton::Left, count: 1 }), None);
        assert!(shown.fallback_summary().contains("Send message"), "{}", shown.fallback_summary());
        let nameless = crate::desktop::NormPoint { x: 0.3, y: 0.123_456 };
        assert!(!requires_review(&Update::Ready(Action::Click { target: Target::Point(nameless), button: crate::desktop::MouseButton::Left, count: 1 })));
    }

    #[test]
    fn dragging_and_steering_may_repeat_while_they_work() {
        let point = |x| Target::Point(NormPoint { x, y: 0.5 });
        for step in [
            Action::Drag { from: point(0.4), to: point(0.6) },
            Action::Move { target: point(0.4) },
            Action::Key { chord: vec!["w".into()] },
        ] {
            let step = Update::Ready(step);
            let mut guard = RepeatGuard::default();
            let stopped = (1..200).find(|_| {
                let stop = guard.blocks_at(&step, 8);
                guard.worked();
                stop
            });
            assert_eq!(stopped, Some(37), "{step:?}");
            let mut idle = RepeatGuard::default();
            assert_eq!((1..20).find(|_| idle.blocks_at(&step, 8)), Some(8));
        }
        let mut typed = RepeatGuard::default();
        let x = Update::Ready(Action::Key { chord: vec!["x".into()] });
        assert_eq!((1..20).find(|_| { let stop = typed.blocks_at(&x, 8); typed.worked(); stop }), Some(8));
    }

    #[test]
    fn equal_steps_that_work_go_on_and_others_do_not() {
        let key = Update::Ready(Action::Key { chord: vec!["ArrowRight".into()] });
        let mut guard = RepeatGuard::default();
        for n in 1..=120 {
            assert_eq!(guard.blocks_at(&key, 8), n >= 100, "working key {n}");
            guard.worked();
        }
        // At the end of the slider nothing changes any more.
        let mut guard = RepeatGuard::default();
        for _ in 0..20 {
            assert!(!guard.blocks_at(&key, 8));
            guard.worked();
        }
        for n in 1..=8 {
            assert_eq!(guard.blocks_at(&key, 8), n == 8, "key without effect {n}");
        }
        let chord = |keys: &[&str]| Update::Ready(Action::Key { chord: keys.iter().map(|k| (*k).into()).collect() });
        for step in [
            Update::Ready(Action::Text("again".into())),
            chord(&["Delete"]),
            chord(&["Shift", "Delete"]),
            chord(&["Backspace"]),
            chord(&["Ctrl", "Enter"]),
            chord(&["Alt", "Left"]),
            chord(&["Ctrl", "Right"]),
        ] {
            let mut guard = RepeatGuard::default();
            for n in 1..=8 {
                assert_eq!(guard.blocks_at(&step, 8), n == 8, "{step:?} {n}");
                guard.worked();
            }
        }
        for key in ["Enter", "Space"] {
            let mut guard = RepeatGuard::default();
            let stops = (1..60).find(|_| {
                let stop = guard.blocks_at(&chord(&[key]), 8);
                guard.worked();
                stop
            });
            assert_eq!(stops, Some(37), "{key} that works");
            let mut guard = RepeatGuard::default();
            assert_eq!((1..60).find(|_| guard.blocks_at(&chord(&[key]), 8)), Some(8), "{key} without effect");
        }
        for keys in [&["Right"][..], &["Shift", "ArrowDown"], &["Page_Down"], &["Tab"]] {
            let mut guard = RepeatGuard::default();
            for _ in 0..20 {
                assert!(!guard.blocks_at(&chord(keys), 8), "{keys:?}");
                guard.worked();
            }
        }
    }

    #[test]
    fn holding_needs_the_same_card_as_a_click_or_a_key() {
        for count in [1, HOLD, crate::control::FOLLOW, LET_GO] {
            for (name, card) in [("Place order", true), ("Delete", true), ("Next", false)] {
                let click = Update::Ready(Action::Click { target: Target::Query(name.into()), button: MouseButton::Left, count });
                assert_eq!(requires_review(&click), card, "{name} {count}");
            }
        }
        let key = |key: &str| Update::Ready(Action::Key { chord: vec![key.into(), hold_for(500)] });
        assert!(requires_review(&key("Enter")) && requires_review(&key("Delete")));
        assert!(!requires_review(&key("s")) && !is_plain_enter(&key("Enter")));
    }

    #[test]
    fn a_click_with_a_change_far_from_it_may_repeat_for_a_while() {
        let click = Update::Ready(Action::Click {
            target: Target::Point(NormPoint { x: 0.5, y: 0.5 }),
            button: MouseButton::Left,
            count: 1,
        });
        let mut guard = RepeatGuard::default();
        let done = (1..100).find(|_| {
            let stop = guard.blocks_at(&click, 8);
            guard.perhaps_worked();
            stop
        });
        assert_eq!(done, Some(67));
    }

    #[test]
    fn a_click_worked_only_if_something_changed_near_it_or_nearly_everywhere() {
        let bounds = crate::desktop::Rect { x: 0, y: 0, width: 1000, height: 800 };
        let screen = |boxes: &[(u32, u32, u32, u32)]| {
            let mut frame = image::RgbaImage::from_pixel(1000, 800, image::Rgba([30, 60, 90, 255]));
            for &(left, top, w, h) in boxes {
                for (x, y) in (left..left + w).flat_map(|x| (top..top + h).map(move |y| (x, y))) {
                    frame.put_pixel(x, y, image::Rgba([240, 240, 240, 255]));
                }
            }
            Observation {
                observation_id: 1,
                captured_at: tokio::time::Instant::now(),
                bounds,
                frame: std::sync::Arc::new(frame),
                monitors: vec![],
                active_window: None,
                pointer: None,
            }
        };
        let plus = Target::Point(crate::desktop::NormPoint { x: 0.3, y: 0.5 });
        let before = screen(&[]);
        for (what, after, worked) in [
            ("nothing", screen(&[]), false),
            ("an advertisement", screen(&[(700, 100, 250, 250)]), false),
            ("the number beside the button", screen(&[(340, 390, 12, 16)]), true),
            ("the next page", screen(&[(0, 100, 1000, 600)]), true),
        ] {
            assert_eq!(click_worked(&plus, &before, &after), worked, "{what}");
        }
    }

    #[test]
    fn neighboring_point_clicks_keep_the_streak_even_after_a_block() {
        let mut guard = RepeatGuard::default();
        for step in 0..5 {
            let offset = f64::from(step) * 0.004;
            let update = click(0.25 + offset, 0.5 - offset, MouseButton::Left, 1);
            assert_eq!(guard.blocks(&update), step >= 3);
        }

        let mut boundary = RepeatGuard::default();
        for step in 0..4 {
            let x = if step < 3 { 0.25 } else { 0.258 };
            assert_eq!(
                boundary.blocks(&click(x, 0.5, MouseButton::Left, 1)),
                step == 3
            );
        }
    }

    #[test]
    fn either_axis_button_or_count_can_break_a_point_click_streak() {
        let original = click(0.25, 0.5, MouseButton::Left, 1);
        for different in [
            click(0.259, 0.5, MouseButton::Left, 1),
            click(0.25, 0.509, MouseButton::Left, 1),
            click(0.25, 0.5, MouseButton::Right, 1),
            click(0.25, 0.5, MouseButton::Left, 2),
        ] {
            let mut guard = RepeatGuard::default();
            for _ in 0..3 {
                assert!(!guard.blocks(&original));
            }
            assert!(!guard.blocks(&different));
            assert!(!guard.blocks(&original));
        }
    }
}
