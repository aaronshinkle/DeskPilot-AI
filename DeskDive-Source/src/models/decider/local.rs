use crate::{
    control::{Action, ActionBlockStep},
    frame::FrameSignature,
    models::Target,
};

use futures::future::ready;

use super::*;

/// Inert route for existing four-role configurations.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopDecider;

impl Decider for NoopDecider {
    fn looks_itself(&self) -> bool {
        false
    }
    fn addressability(&self, _: Ctx, _: String) -> Decision<AddressabilityVerdict> {
        Box::pin(ready(Ok(AddressabilityVerdict::Uncertain)))
    }

    fn verify_frames(&self, _: Ctx, _: VerifyFramesInput) -> Decision<Verdict> {
        Box::pin(ready(Ok(Verdict::Uncertain {
            reason: "Decider disabled".into(),
        })))
    }

    fn risk_escalation(&self, _: Ctx, _: RiskInput) -> Decision<RiskEscalation> {
        Box::pin(ready(Ok(RiskEscalation::Allow)))
    }

    fn rerank_candidates(&self, _: Ctx, _: RerankInput) -> Decision<RerankVerdict> {
        Box::pin(ready(Ok(RerankVerdict::Uncertain)))
    }
}

#[derive(Clone, Default, Debug)]
pub struct LocalDecider {
    pub wake_words: Vec<String>,
}

fn normalized(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl LocalDecider {
    fn classify(&self, transcript: &str, lines: &[String]) -> AddressabilityVerdict {
        use AddressabilityVerdict::*;
        let text = normalized(transcript);
        let mut phrase = text.as_str();
        if !self.wake_words.is_empty() {
            let Some(rest) = self.wake_words.iter().find_map(|word| {
                let word = normalized(word);
                let rest = text.strip_prefix(&word)?;
                (!word.is_empty() && (rest.is_empty() || rest.starts_with(' ') || !word.is_ascii()))
                    .then_some(rest.trim_start())
            }) else {
                return Ignore;
            };
            phrase = rest;
        }
        for prefix in [
            "could you ",
            "can you ",
            "please ",
            "请",
            "帮我",
            "можешь ",
            "пожалуйста ",
        ] {
            phrase = phrase.strip_prefix(prefix).unwrap_or(phrase).trim_start();
        }
        if chatter(phrase) {
            return Ignore;
        }
        if instruction(phrase)
            || (phrase == "again"
                && lines
                    .last()
                    .is_some_and(|line| instruction(&normalized(line))))
        {
            return Command;
        }
        Uncertain
    }
}

fn chatter(phrase: &str) -> bool {
    matches!(
        phrase,
        "" | "uh"
            | "um"
            | "hmm"
            | "ok"
            | "okay"
            | "thanks"
            | "thank you"
            | "hello"
            | "yeah"
            | "嗯"
            | "好的"
            | "谢谢"
            | "привет"
            | "спасибо"
            | "хорошо"
            | "ладно"
            | "угу"
    ) || [
        "i ",
        "we ",
        "he ",
        "she ",
        "they ",
        "did you ",
        "background ",
        "hey guys",
        "how are you",
        "good morning",
        "nice weather",
        "the weather ",
        "我在",
        "他说",
        "她说",
    ]
    .iter()
    .any(|prefix| phrase.starts_with(prefix))
}

fn instruction(phrase: &str) -> bool {
    let verbs = [
        "click",
        "open",
        "close",
        "launch",
        "scroll",
        "type",
        "press",
        "paste",
        "copy",
        "select",
        "switch",
        "drag",
        "move",
        "save",
        "delete",
        "stop",
        "cancel",
        "minimize",
        "maximize",
        "focus",
        "navigate",
        "visit",
        "search",
        "write",
        "draw",
        "read",
        "нажми",
        "кликни",
        "открой",
        "закрой",
        "введи",
        "напечатай",
        "прокрути",
        "переключи",
        "сохрани",
        "удали",
        "стоп",
        "отмени",
        "скопируй",
        "вставь",
        "перетащи",
    ];
    phrase
        .split_whitespace()
        .next()
        .is_some_and(|verb| verbs.contains(&verb))
        || [
            "double click ",
            "right click ",
            "go to ",
            "go back",
            "take me to ",
            "look up ",
            "show me ",
            "点击",
            "打开",
            "关闭",
            "输入",
            "按下",
            "滚动",
            "切换",
            "保存",
            "删除",
            "停止",
            "复制",
            "粘贴",
        ]
        .iter()
        .any(|v| phrase.starts_with(v))
}

impl Decider for LocalDecider {
    /// It only notices a picture that is one flat colour.
    fn looks_itself(&self) -> bool {
        false
    }
    fn addressability(&self, ctx: Ctx, transcript: String) -> Decision<AddressabilityVerdict> {
        self.addressability_with_context(ctx, transcript, Vec::new())
    }
    fn addressability_with_context(
        &self,
        ctx: Ctx,
        transcript: String,
        lines: Vec<String>,
    ) -> Decision<AddressabilityVerdict> {
        let local = self.clone();
        Box::pin(async move {
            cancellable(&ctx, async {
                Ok(local.classify(&transcript, &recent(lines)))
            })
            .await
        })
    }
    fn assess_condition(&self, _: Ctx, _: ConditionInput) -> Decision<ConditionVerdict> {
        Box::pin(ready(Ok(ConditionVerdict::Uncertain {
            reason: "Local frame comparison cannot evaluate a visual condition".into(),
        })))
    }
    fn verify_frames(&self, ctx: Ctx, input: VerifyFramesInput) -> Decision<Verdict> {
        Box::pin(async move {
            cancellable(&ctx, async {
                tokio::task::spawn_blocking(move || compare(&input.before, &input.after))
                    .await
                    .map_err(|_| ModelError::Unavailable("Frame comparison stopped".into()))
            })
            .await
        })
    }
    fn risk_escalation(&self, ctx: Ctx, input: RiskInput) -> Decision<RiskEscalation> {
        Box::pin(async move {
            cancellable(&ctx, async {
                ctx.check_budget()?;
                Ok(if risky(&input) {
                    RiskEscalation::Review
                } else {
                    RiskEscalation::Allow
                })
            })
            .await
        })
    }
    fn rerank_candidates(&self, ctx: Ctx, input: RerankInput) -> Decision<RerankVerdict> {
        Box::pin(async move { cancellable(&ctx, async { Ok(rank(&input)) }).await })
    }
}

fn rank(input: &RerankInput) -> RerankVerdict {
    let query = normalized(&input.query);
    let subject = query.strip_prefix("the ").unwrap_or(&query);
    let subject = subject.strip_suffix(" button").unwrap_or(subject);
    let mut best = 0;
    let mut winner = RerankVerdict::Uncertain;
    for (index, label) in input.candidates.iter().enumerate() {
        let label = normalized(label);
        if label.is_empty() {
            continue;
        }
        let score = if label == query {
            2
        } else if label == subject {
            1
        } else {
            continue;
        };
        if score > best {
            best = score;
            winner = RerankVerdict::Selected { index };
        } else if score == best {
            winner = RerankVerdict::Uncertain;
        }
    }
    winner
}

fn compare(before: &RgbaImage, after: &RgbaImage) -> Verdict {
    if before.dimensions() != after.dimensions() || before.is_empty() {
        return Verdict::Uncertain {
            reason: "Incompatible frame geometry".into(),
        };
    }
    let a = FrameSignature::new(before);
    let b = FrameSignature::new(after);
    let delta: u64 = a
        .luma
        .iter()
        .zip(b.luma.iter())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let mean = delta as f64 / a.luma.len() as f64;
    let reason = format!("Mean luminance change {mean:.2}");
    // Reserve a positive local verdict for a large transition on the 0..255 scale.
    if mean >= 96.0 {
        Verdict::Confirmed { reason }
    } else if delta == 0 {
        Verdict::Contradicted { reason }
    } else {
        Verdict::Uncertain { reason }
    }
}

fn sensitive(text: &str) -> bool {
    let text = normalized(text);
    let terms = [
        "delete",
        "del",
        "erase",
        "remove",
        "wipe",
        "format",
        "send",
        "submit",
        "transfer",
        "pay",
        "purchase",
        "buy",
        "confirm",
        "password",
        "overwrite",
        "uninstall",
        "shutdown",
        "unknown",
        "rm",
        "payment",
        "checkout",
        "authorize",
        "discard",
        "destroy",
        "publish",
        "trash",
        "reset",
        "удалить",
        "отправить",
        "оплатить",
        "очистить",
        "купить",
        "подтвердить",
        "разрешить",
        "перевести",
        "опубликовать",
        "перезаписать",
    ];
    text.split_whitespace().any(|word| terms.contains(&word))
        || [
            "删除", "清空", "支付", "转账", "发送", "确认", "提交", "覆盖",
        ]
        .iter()
        .any(|word| text.contains(word))
}

/// What a click is meant to press. A plain Submit is free, as in `needs_card`; the words around it
/// are judged by both lists.
fn risky_label(label: &str) -> bool {
    let label = normalized(label);
    let words: Vec<&str> = label.split_whitespace().collect();
    if !words.contains(&"submit") {
        return sensitive(&label);
    }
    let rest: Vec<&str> = words.into_iter().filter(|word| *word != "submit").collect();
    sensitive(&rest.join(" ")) || crate::control::needs_card(&label)
}

fn risky(input: &RiskInput) -> bool {
    let target_risk = |target: &Target| match target {
        Target::Query(q) => q.trim().is_empty() || risky_label(q),
        Target::Point(p) => !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y),
    };
    let blank = || {
        input.frame.as_ref().is_some_and(|frame| {
            let luma = FrameSignature::new(frame).luma;
            luma.iter().all(|v| *v == luma[0])
        })
    };
    match &input.update {
        Update::SemanticAction {
            intent,
            target,
            expected_effect,
        } => {
            target.trim().is_empty()
                || risky_label(&format!("{intent} {target} {expected_effect}"))
                || blank()
        }
        Update::Ready(action @ (Action::Move { target } | Action::Scroll { target, .. })) => {
            target_risk(target) || crate::control::ControlValidation::action(action).is_err()
        }
        Update::Ready(Action::Click { target, .. }) => target_risk(target) || blank(),
        Update::Ready(Action::Drag { from, to }) => target_risk(from) || target_risk(to) || blank(),
        Update::Ready(Action::Key { chord }) => chord.iter().any(|key| sensitive(key)),
        Update::Ready(Action::Text(text)) => sensitive(text),
        Update::Block(block) => match block.steps() {
            [ActionBlockStep::Click { target, .. }] => target_risk(target) || blank(),
            [ActionBlockStep::PressKey { chord }] => chord.iter().any(|key| sensitive(key)),
            [ActionBlockStep::TypeText { text }] => sensitive(text),
            [_] => false,
            _ => true,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What was said during tasks on 2026-12-24: instructions, and talk in the room.
    #[test]
    fn instructions_are_told_from_talk_in_the_room() {
        let local = LocalDecider::default();
        for text in [
            "Navigate to RealClearpolitics dot com",
            "Go to the article Advances",
            "Can you read this article out loud to me?",
            "Write six paragraphs about gun control.",
        ] {
            assert_eq!(local.classify(text, &[]), AddressabilityVerdict::Command, "{text}");
        }
        for text in [
            "It says want to speed things up, connect both devices using each other.",
            "You were the most interesting child.",
            "Just a water.",
            "How did you go again?",
            "Alright.",
            "Yeah.",
        ] {
            assert_ne!(local.classify(text, &[]), AddressabilityVerdict::Command, "{text}");
        }
    }

    /// The engine asks here after `gate::requires_review`, so both have to agree about Submit.
    #[test]
    fn plain_submit_passes_the_second_check_too() {
        let click = |label: &str| {
            risky(&RiskInput {
                update: Update::Ready(Action::Click {
                    target: Target::Query(label.into()),
                    button: crate::desktop::MouseButton::Left,
                    count: 1,
                }),
                frame: None,
            })
        };
        for free in ["SUBMIT", "Submit answer", "Next"] {
            assert!(!click(free), "{free}");
        }
        for asks in ["Submit payment", "Submit order", "Submit and confirm", "Send", "Buy", "Delete", " "] {
            assert!(click(asks), "{asks}");
        }
        let action = |target: &str| {
            risky(&RiskInput {
                update: Update::SemanticAction {
                    intent: "click".into(),
                    target: target.into(),
                    expected_effect: "The next question appears".into(),
                },
                frame: None,
            })
        };
        assert!(!action("Submit") && action("Submit payment") && action(""));
    }
}
