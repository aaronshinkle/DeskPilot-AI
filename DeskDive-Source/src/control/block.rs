//! Bounded proposals. Each elementary step still needs its own admission decision.

use std::{ops::ControlFlow, time::Duration};

use serde::{Deserialize, Serialize};

use super::{Action, ControlError, ControlValidation, Reason, ResultMsg, SessionState};
use crate::{
    desktop::{MouseButton, Rect, WindowInfo},
    models::Target,
    overlay::PreviewGeometry,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<ActionBlockStep>")]
pub struct ActionBlock(Vec<ActionBlockStep>);

impl ActionBlock {
    const FEW: usize = 3;
    /// A control from the numbered list is looked for again before it is clicked.
    const LISTED: usize = 6;
    pub(crate) const MANY: usize = 10;

    /// Longer groups only make sense while later clicks can be found by name.
    pub fn most() -> usize {
        if crate::models::motor::quick::on() {
            Self::MANY
        } else if crate::desktop::listing::on() {
            Self::LISTED
        } else {
            Self::FEW
        }
    }

    /// Clicks into fields, each followed by its text. The fields stay where they are, and every
    /// step is checked, so such a group may be longer than others.
    fn form(&self) -> bool {
        use ActionBlockStep as Step;
        let enters = |step: &Step| matches!(step, Step::Click { .. } | Step::PressKey { .. });
        self.0.iter().all(|step| enters(step) || matches!(step, Step::TypeText { .. }))
            && self.0.windows(2).all(|two| enters(&two[0]) || enters(&two[1]))
            && self.0.windows(2).any(|two| matches!(two, [Step::Click { .. }, Step::TypeText { .. }]))
    }

    pub(super) fn fits(&self) -> bool {
        let most = if self.form() { Self::MANY } else { Self::most() };
        (1..=most).contains(&self.0.len())
    }

    pub fn new(steps: Vec<ActionBlockStep>) -> Result<Self, ControlError> {
        let block = Self(steps);
        ControlValidation::action_block(&block)?;
        Ok(block)
    }

    pub fn steps(&self) -> &[ActionBlockStep] {
        &self.0
    }

    pub fn into_steps(self) -> Vec<ActionBlockStep> {
        self.0
    }
}

impl TryFrom<Vec<ActionBlockStep>> for ActionBlock {
    type Error = ControlError;

    fn try_from(steps: Vec<ActionBlockStep>) -> Result<Self, Self::Error> {
        Self::new(steps)
    }
}

fn default_mouse_button() -> MouseButton {
    MouseButton::Left
}

fn default_click_count() -> u8 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionBlockStep {
    Move {
        target: Target,
    },
    Click {
        target: Target,
        #[serde(default = "default_mouse_button")]
        button: MouseButton,
        #[serde(default = "default_click_count")]
        count: u8,
    },
    TypeText {
        text: String,
    },
    PressKey {
        chord: Vec<String>,
    },
    Scroll {
        target: Target,
        delta: i32,
    },
    Wait {
        ms: u64,
    },
}

impl From<ActionBlockStep> for Action {
    fn from(step: ActionBlockStep) -> Self {
        match step {
            ActionBlockStep::Move { target } => Self::Move { target },
            ActionBlockStep::Click {
                target,
                button,
                count,
            } => Self::Click {
                target,
                button,
                count,
            },
            ActionBlockStep::TypeText { text } => Self::Text(text),
            ActionBlockStep::PressKey { chord } => Self::Key { chord },
            ActionBlockStep::Scroll { target, delta } => Self::Scroll { target, delta },
            ActionBlockStep::Wait { ms } => Self::Wait(Duration::from_millis(ms)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlockOutcome {
    Planned {
        planned_steps: usize,
    },
    Completed {
        completed_steps: usize,
    },
    Aborted {
        completed_steps: usize,
        planned_steps: usize,
        state: SessionState,
        reason: Reason,
    },
}

/// The owner holds exactly one cursor while an elementary job is in flight.
/// Removing it discards the tail, including when a step enters review.
pub(super) struct BlockRun {
    remaining: std::vec::IntoIter<ActionBlockStep>,
    observation_id: Option<u64>,
    /// The picture that all steps were planned from.
    pub planned_on: Option<crate::desktop::Observation>,
    total: usize,
    completed: usize,
    previews: Vec<super::ConfirmPreview>,
    /// The step that is being done.
    now: ActionBlockStep,
    /// The text field that the last click went into.
    field: Option<Rect>,
    /// That click showed no effect, so the text has to show in here before anything follows it.
    unproven: Option<Rect>,
    shown: Option<bool>,
    /// The window that has to be in front when the next step begins. None: any.
    front: Option<String>,
}

/// These come and go while one types into the Start menu.
fn search(window: &WindowInfo) -> bool {
    let app = window.app.as_deref().unwrap_or_default().to_ascii_lowercase();
    ["searchhost", "searchapp", "searchui", "startmenuexperiencehost", "shellexperiencehost"]
        .iter()
        .any(|name| app.starts_with(name))
}

/// Why the next step must not be done: another window has come to the front.
pub(super) fn covered(front: Option<&str>, now: Option<&WindowInfo>) -> Option<String> {
    let (front, now) = (front?, now?);
    (front != now.id && !search(now)).then(|| {
        "Another window came to the front between two steps, so nothing more was typed or clicked. Look at the new picture first".into()
    })
}

impl BlockRun {
    pub fn start(block: ActionBlock, observation_id: Option<u64>) -> (Self, super::Update) {
        let mut remaining = block.into_steps().into_iter();
        let total = remaining.len();
        let first = remaining.next().expect("validated nonempty block");
        let now = first.clone();
        (
            Self {
                remaining,
                observation_id,
                planned_on: None,
                total,
                completed: 0,
                previews: Vec::new(),
                now,
                field: None,
                unproven: None,
                shown: None,
                front: None,
            },
            super::Update::Ready(first.into()),
        )
    }

    pub fn observation_id(&self) -> Option<u64> {
        self.observation_id
    }

    pub fn next(&mut self) -> Option<super::Update> {
        let step = self.remaining.next()?;
        self.now = step.clone();
        Some(super::Update::Ready(step.into()))
    }

    /// Whether nothing follows the step that is being done.
    pub fn last(&self) -> bool {
        self.remaining.as_slice().is_empty()
    }

    /// Whether the next step is a click on a control of the numbered list. What sends, pays or deletes
    /// waits until everything has shown.
    pub fn finds_next(&self) -> bool {
        matches!(self.remaining.as_slice().first(), Some(ActionBlockStep::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 })
            if crate::desktop::listing::chosen(*point).is_some()
                && !crate::desktop::aim::named(*point).is_some_and(|name| super::gate::final_click(&name)))
    }

    /// Where the text of this step has to show.
    pub fn unproven(&self) -> Option<Rect> {
        self.unproven
    }

    pub fn front(&self) -> Option<String> {
        self.front.clone()
    }

    /// Typing does not open windows, and a click into a text field at most brings its own window
    /// forward. After anything else a new window may be just what was wanted.
    pub fn watch(&mut self, field: Option<Rect>, before: &WindowInfo, after: Option<&WindowInfo>) {
        if matches!(self.now, ActionBlockStep::Move { .. }) {
            // Nothing was done that could have brought another window.
            return;
        }
        let stays = match (&self.now, field) {
            (ActionBlockStep::TypeText { text }, _) => !text.contains(['\r', '\n']),
            (ActionBlockStep::Click { .. }, Some(field)) => {
                let (x, y) = (field.x + field.width as i32 / 2, field.y + field.height as i32 / 2);
                if let Some(after) = after.filter(|w| w.bounds.is_some_and(|b| b.contains(x, y))) {
                    self.front = (!search(after)).then(|| after.id.clone());
                    return;
                }
                true
            }
            _ => false,
        };
        self.front = (stays && !search(before)).then(|| before.id.clone());
    }

    /// What the step that was just done has to say besides its result.
    pub fn learn(&mut self, field: Option<Rect>, shown: Option<bool>) {
        (self.field, self.shown) = (field, shown);
    }

    /// A click into a field may leave no trace but the caret. Typing is then the way to find out,
    /// as long as it is only typing: an Enter could send something from the wrong place.
    fn may_type(&mut self) -> bool {
        let next = self.remaining.as_slice().first();
        let types = matches!(next, Some(ActionBlockStep::TypeText { text }) if !text.contains(['\r', '\n', '\t']));
        if types && matches!(self.now, ActionBlockStep::Click { count: 1, button: MouseButton::Left, .. }) {
            self.unproven = self.field.take();
        }
        self.unproven.is_some()
    }

    pub fn preview(
        &mut self,
        preview: Option<super::ConfirmPreview>,
        monitors: &[crate::desktop::MonitorInfo],
    ) {
        if let Some(mut preview) = preview {
            // Draw a path between successive spatial steps without adding a
            // badge for the connector or renumbering intervening waits/keys.
            if let Some(last) = self.previews.last()
                && let PreviewGeometry::Target(target) = preview.geometry
            {
                let from = match last.geometry {
                    PreviewGeometry::Target(previous) => previous.point,
                    PreviewGeometry::Drag { to, .. } => to,
                };
                let to = target.point;
                if from != to
                    && (monitors.is_empty()
                        || monitors.iter().any(|m| {
                            m.bounds.contains(from.0, from.1) && m.bounds.contains(to.0, to.1)
                        }))
                {
                    preview.geometry = PreviewGeometry::Drag { from, to };
                }
            }
            preview.step_index = std::num::NonZeroUsize::new(self.total - self.remaining.len());
            self.previews.push(preview);
        }
    }

    pub fn take_previews(&mut self) -> Vec<super::ConfirmPreview> {
        std::mem::take(&mut self.previews)
    }

    pub fn discard_tail(&mut self) {
        self.remaining = Default::default();
    }

    fn abort(&self, state: SessionState, reason: Reason) -> ResultMsg {
        ResultMsg::Block(BlockOutcome::Aborted {
            completed_steps: self.completed,
            planned_steps: self.total - self.completed,
            state,
            reason,
        })
    }

    pub fn advance(
        &mut self,
        result: Result<ResultMsg, ControlError>,
        state: SessionState,
    ) -> ControlFlow<ResultMsg, super::Update> {
        match result {
            Ok(ResultMsg::Planned { .. }) => {
                return ControlFlow::Break(ResultMsg::Block(BlockOutcome::Planned {
                    planned_steps: self.total,
                }));
            }
            Ok(ResultMsg::Executed { .. }) => {
                self.completed += 1;
                if self.unproven.take().is_some()
                    && self.shown != Some(true)
                    && self.completed < self.total
                {
                    return ControlFlow::Break(self.abort(
                        state,
                        "The text does not show in the field that was clicked".into(),
                    ));
                }
            }
            Ok(ResultMsg::Verified(evidence)) => {
                self.completed += 1;
                match evidence.verdict {
                    crate::models::Verdict::Confirmed { .. } => {}
                    crate::models::Verdict::Uncertain { .. } if self.may_type() => {}
                    crate::models::Verdict::Contradicted { reason }
                    | crate::models::Verdict::Uncertain { reason } => {
                        return ControlFlow::Break(self.abort(state, reason));
                    }
                }
            }
            Ok(ResultMsg::AppliedUnverified { reason, .. }) => {
                self.completed += 1;
                return ControlFlow::Break(self.abort(state, reason));
            }
            Ok(ResultMsg::Failed(reason) | ResultMsg::Nack { reason, .. }) => {
                return ControlFlow::Break(self.abort(state, reason));
            }
            Err(error) => return ControlFlow::Break(self.abort(state, error.to_string())),
            Ok(ResultMsg::Block(_) | ResultMsg::StillExported { .. } | ResultMsg::Read(_)) => {
                unreachable!("invalid elementary result")
            }
        }
        if state == SessionState::Paused {
            return ControlFlow::Break(self.abort(state, super::gate::INEFFECTIVE_REASON.into()));
        }
        if self.completed == self.total {
            return ControlFlow::Break(ResultMsg::Block(BlockOutcome::Completed {
                completed_steps: self.completed,
            }));
        }
        match self.next() {
            Some(next) => ControlFlow::Continue(next),
            None => {
                ControlFlow::Break(self.abort(state, "Remaining steps cancelled for review".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{control::Evidence, desktop::Receipt, models::Verdict};
    use tokio::time::Instant;

    const FIELD: Rect = Rect { x: 0, y: 0, width: 200, height: 30 };

    fn uncertain() -> Result<ResultMsg, ControlError> {
        Ok(ResultMsg::Verified(Evidence {
            observation_id: 1,
            verdict: Verdict::Uncertain { reason: "No visible change".into() },
            elapsed: Duration::ZERO,
        }))
    }

    fn executed() -> Result<ResultMsg, ControlError> {
        let now = Instant::now();
        let receipt = Receipt { observation_id: 1, started_at: now, completed_at: now };
        Ok(super::super::work::executed(receipt, None))
    }

    fn click() -> ActionBlockStep {
        serde_json::from_value(serde_json::json!({"click":{"target":{"query":"Search"}}})).unwrap()
    }

    fn text(text: &str) -> ActionBlockStep {
        ActionBlockStep::TypeText { text: text.into() }
    }

    fn enter() -> ActionBlockStep {
        ActionBlockStep::PressKey { chord: vec!["Enter".into()] }
    }

    /// How many steps were done before it stopped or was through.
    fn done(steps: Vec<ActionBlockStep>, results: Vec<(Option<Rect>, Option<bool>, Result<ResultMsg, ControlError>)>) -> (usize, bool) {
        let (mut run, _) = BlockRun::start(ActionBlock::new(steps).unwrap(), None);
        for (field, shown, result) in results {
            run.learn(field, shown);
            match run.advance(result, SessionState::Running) {
                ControlFlow::Continue(_) => {}
                ControlFlow::Break(ResultMsg::Block(BlockOutcome::Completed { completed_steps })) => return (completed_steps, true),
                ControlFlow::Break(ResultMsg::Block(BlockOutcome::Aborted { completed_steps, .. })) => return (completed_steps, false),
                ControlFlow::Break(other) => panic!("{other:?}"),
            }
        }
        panic!("too few results")
    }

    #[test]
    fn typing_goes_on_after_a_silent_click_only_where_it_is_safe() {
        let group = || vec![click(), text("lighthouse"), enter()];
        // Into a known text field, and the text shows there.
        let good = vec![(Some(FIELD), None, uncertain()), (None, Some(true), executed()), (None, None, executed())];
        assert_eq!(done(group(), good), (3, true));
        // The text does not show, or nobody can tell: no Enter.
        for shown in [Some(false), None] {
            let results = vec![(Some(FIELD), None, uncertain()), (None, shown, executed())];
            assert_eq!(done(group(), results), (2, false), "{shown:?}");
        }
        // Not known to be a text field.
        assert_eq!(done(group(), vec![(None, None, uncertain())]), (1, false));
        // Something else follows than plain typing.
        for steps in [vec![click(), enter()], vec![click(), text("send\n"), enter()], vec![click(), click(), text("a")]] {
            assert_eq!(done(steps, vec![(Some(FIELD), None, uncertain())]), (1, false));
        }
        // A click that did show an effect needs no proof afterwards.
        let clear = Ok(ResultMsg::Verified(Evidence {
            observation_id: 1,
            verdict: Verdict::Confirmed { reason: "Region changed".into() },
            elapsed: Duration::ZERO,
        }));
        let results = vec![(Some(FIELD), None, clear), (None, None, executed()), (None, None, executed())];
        assert_eq!(done(group(), results), (3, true));
    }
}
