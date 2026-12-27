//! One in-flight operation. Only the owner polls this future, so cancellation
//! never leaves a detached task able to inject input into a later generation.
use std::future::Future;
use tokio_util::sync::CancellationToken;

use crate::{
    desktop::{
        FocusMatch, InterventionSource, Primitive, TextEntryEvidence, aim,
        focus::{FocusCandidate, pick_focus_window},
    },
    models::{Check, Ctx, Decider, Motor, MotorGoal, OsPredicate, Verify, motor::telemetry},
    overlay::{
        CaptureStrategy, ConfirmPreview, HudContext, HudPresentation, PillState, ReviewPrompt, Scene,
        TrustedPresentation,
    },
    reader,
};

use super::owner::session::Location;
use crate::desktop::{icons, sight::Thing};
use super::*;

pub(super) struct Work {
    pub ctx: Ctx,
    pub pacing: ActionPacing,
    pub post_action: PostAction,
    /// How long the screen may take to react before `after` takes its picture.
    pub settle: Option<super::settle::Patience>,
    /// The next step comes from the model, so it may start to think while the screen comes to rest.
    pub ahead: bool,
    /// A picture that was taken a moment ago, to see whether the screen still fits this step.
    pub fresh: Option<Observation>,
    /// The next step of the group is a click that looks for its control by name once more, both before
    /// the mouse sets out and when it has arrived. So little more than what follows at once has to be seen.
    pub sure: bool,
    /// A large part of the screen changed after the action and then came to rest.
    pub turned: bool,
    /// The screen before the mouse set out to click, and once it had arrived.
    pub looks: Vec<Observation>,
    /// The same control is clicked once more after a click that did nothing.
    pub again: bool,
    pub entry: Option<TextEntryEvidence>,
    pub enter_without_review: bool,
    /// The step had been done already, so nothing was pressed.
    pub skipped: bool,
    /// The keys mean something else outside a browser ("next tab"), unlike keys the user named.
    pub browser_keys: bool,
    pub desktop: Arc<dyn DesktopBackend>,
    pub verify: Arc<dyn Verify>,
    pub motor: Arc<dyn Motor>,
    pub decider: Arc<dyn Decider>,
    pub decider_calls_saved: u64,
    pub continuous: bool,
    pub marker: Option<OverlayShape>,
    pub location: Option<Location>,
    pub overlay: Arc<dyn Overlay>,
    pub capture_request: CaptureRequest,
    /// Client captures return to their own slot and never become Brain feedback.
    pub client_frame: bool,
    pub last: Option<Observation>,
    /// The picture that a step of a group was planned from, which may be older than `last`.
    pub planned_on: Option<Observation>,
    /// What this step takes hold of moves by itself.
    pub moves: bool,
    /// The text field that this step's click went into.
    pub field: Option<Rect>,
    /// Whether what this step typed shows where it should.
    pub shown: Option<bool>,
    /// The front window before and after this step.
    pub fronts: [Option<crate::desktop::WindowInfo>; 2],
    /// The user approved this step. Inside is what was there when they were asked.
    pub approved: Option<Vec<crate::desktop::sight::Thing>>,
}

// A sequence of inconclusive tool results must not drive an unbounded
// re-plan / re-apply loop, even if the model varies its proposed coordinates.
#[derive(Default)]
pub(super) struct VerifyBudget {
    misses: usize,
}

impl VerifyBudget {
    pub fn exhausted(&mut self, result: &Result<ResultMsg, ControlError>, limit: usize) -> bool {
        match result {
            Ok(ResultMsg::Verified(Evidence {
                verdict: Verdict::Confirmed { .. },
                ..
            })) => self.misses = 0,
            Ok(ResultMsg::Verified(_) | ResultMsg::AppliedUnverified { .. }) => {
                self.misses = self.misses.saturating_add(1)
            }
            _ => return false,
        }
        limit != 0 && self.misses >= limit
    }
}

/// Where a step presses something or drops it.
pub(super) fn places(pin: &ResolvedAction) -> Vec<(i32, i32)> {
    match &pin.step {
        ResolvedStep::Click { target, .. } | ResolvedStep::Move(target) => vec![target.point],
        ResolvedStep::Drag { from, to, .. } => vec![from.point, to.point],
        _ => vec![],
    }
}

/// The longest wait that the model may ask for after one small spoken request.
const SHORT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
/// Share of the screen that a click must change to be worth a word when it brought up none. A tick
/// box or a colour under the mouse is less.
const DRAWN: f32 = 0.01;

impl Work {
    // A short advisory call may expire independently of the enclosing action.
    pub(super) async fn decide<T>(
        &self,
        start: impl FnOnce(&dyn Decider, Ctx) -> crate::models::decider::Decision<T>,
    ) -> Result<T, ModelError> {
        let deadline = self
            .ctx
            .deadline
            .min(Instant::now() + Duration::from_millis(2500));
        let token = self.ctx.cancellation_token.child_token();
        let _cancel = token.clone().drop_guard();
        let ctx = Ctx {
            deadline,
            cancellation_token: token,
            ..self.ctx.clone()
        };
        tokio::select! {
            biased;
            _ = self.ctx.cancellation_token.cancelled() => Err(ModelError::Cancelled),
            _ = tokio::time::sleep_until(deadline) => Err(ModelError::DeadlineExceeded),
            result = start(self.decider.as_ref(), ctx) => result,
        }
    }

    /// A program needs a moment until its window is there. Without this the next picture still
    /// showed the old window, and the model opened the program a second time. Returns the title of
    /// the new window. Which window is in front says nothing: it also changes when the pill lets go.
    async fn window_comes(&self, old: &[FocusCandidate], intent: &str) -> Result<Option<String>, ControlError> {
        let since = Instant::now();
        // A page or a program can come up in a window that was open already.
        let limit = Duration::from_millis(if intent == "open_url" { 2500 } else { 6000 });
        while !old.is_empty() && since.elapsed() < limit {
            let now = self.wait(self.desktop.list_windows()).await?.unwrap_or_default();
            if let Some(new) = now.into_iter().find(|new| old.iter().all(|was| was.id != new.id)) {
                crate::diary::note(format!("A new window was there after {} ms.", since.elapsed().as_millis()));
                return Ok(Some(new.title));
            }
            self.wait(async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok::<_, ControlError>(())
            })
            .await?;
        }
        crate::diary::note("The launch brought no new window.");
        Ok(None)
    }

    pub async fn wait<T, E: Into<ControlError>>(
        &self,
        future: impl Future<Output = Result<T, E>>,
    ) -> Result<T, ControlError> {
        tokio::select! {
            biased;
            _ = self.ctx.cancellation_token.cancelled() => Err(ModelError::Cancelled.into()),
            _ = tokio::time::sleep_until(self.ctx.deadline) => {
                self.ctx.cancellation_token.cancel();
                Err(ModelError::DeadlineExceeded.into())
            }
            result = future => result.map_err(Into::into),
        }
    }

    pub(super) async fn present_review(
        &self,
        mut scene: Scene,
        mut context: HudContext,
        mut prompt: ReviewPrompt,
        preview: Option<ConfirmPreview>,
        timeout: Duration,
    ) -> Result<(), ControlError> {
        scene.shapes.clear();
        self.wait(self.overlay.present_trusted(
            scene.clone(),
            context.clone(),
            TrustedPresentation::DesktopReview {
                prompt: prompt.clone(),
                preview: preview.clone(),
            },
        ))
        .await?;
        // The trusted slot has acknowledged the draw. Synchronize its immutable
        // countdown with the owner, keeping the same target and presentation ID
        // so the native 250 ms settle guard is neither bypassed nor restarted.
        prompt.deadline = Instant::now() + timeout;
        scene.pill = PillState::Reviewing(prompt.clone());
        context.presentation =
            HudPresentation::Trusted(TrustedPresentation::DesktopReview { prompt, preview });
        self.wait(self.overlay.present_hud(scene, context)).await
    }

    pub(super) async fn capture_raw(
        &self,
        request: CaptureRequest,
        stop: Option<&CancellationToken>,
    ) -> Result<Observation, ControlError> {
        if stop.is_some_and(CancellationToken::is_cancelled)
            || self.ctx.cancellation_token.is_cancelled()
        {
            return Err(ModelError::Cancelled.into());
        }
        if Instant::now() >= self.ctx.deadline {
            self.ctx.cancellation_token.cancel();
            return Err(ModelError::DeadlineExceeded.into());
        }
        let observe = async {
            self.wait(self.overlay.hide_for_capture()).await?;
            self.wait(self.desktop.observe(request)).await
        };
        let result = match stop {
            Some(local) => tokio::select! {
                biased;
                _ = local.cancelled() => Err(ModelError::Cancelled.into()),
                frame = observe => frame,
            },
            None => observe.await,
        };
        // Local playback completion must drain restoration without cancelling the command.
        let restored = self.overlay.restore_after_capture().await;
        match result {
            Ok(observation) => {
                restored?;
                Ok(observation)
            }
            Err(ControlError::Model(ModelError::Cancelled))
                if stop.is_some_and(CancellationToken::is_cancelled)
                    && !self.ctx.cancellation_token.is_cancelled() =>
            {
                restored?;
                Err(ModelError::Cancelled.into())
            }
            Err(err) => Err(err),
        }
    }

    pub async fn release_all(&self) -> Result<(), ControlError> {
        let started = Instant::now();
        let result = self.desktop.release_all_inputs().await;
        telemetry::record_release(started.elapsed());
        Ok(result?)
    }

    pub async fn capture(&mut self, request: CaptureRequest) -> Result<Observation, ControlError> {
        let observation = self.capture_raw(request.clone(), None).await?;
        self.capture_request = request;
        self.last = Some(observation.clone());
        self.desktop.look_at_controls();
        Ok(observation)
    }

    pub async fn before(&mut self) -> Result<Observation, ControlError> {
        match &self.last {
            Some(value) => Ok(value.clone()),
            None => self.capture(self.capture_request.clone()).await,
        }
    }

    // A failed refresh after an input cannot leave its original frame current.
    pub async fn after(
        &mut self,
        receipt: Receipt,
        clicked: Option<(i32, i32)>,
    ) -> Result<Observation, ResultMsg> {
        let before = self.last.take();
        // The picture that ended the wait is as good as a new one, unless our own drawing is in it.
        let settled = self.settle(before.as_ref(), receipt.completed_at, clicked).await;
        self.turned = settled.as_ref().is_some_and(|(_, turned)| *turned);
        if let Some((seen, _)) = settled
            && !self.ctx.cancellation_token.is_cancelled()
            && match self.overlay.hud_diagnostics() {
                Some((_, strategy)) => strategy == CaptureStrategy::Native,
                None => !self.overlay.supports_confirmation(),
            }
            && let Some(observation) = self.desktop.adopt(&seen, &self.capture_request)
        {
            self.last = Some(observation.clone());
            self.desktop.look_at_controls();
            return Ok(observation);
        }
        self.capture(self.capture_request.clone())
            .await
            .map_err(|err| ResultMsg::AppliedUnverified {
                receipt,
                reason: format!("Action executed. Capture failed: {err}"),
            })
    }

    pub(super) async fn apply_now(
        &self,
        id: u64,
        primitive: Primitive,
    ) -> Result<Receipt, ControlError> {
        if self.ctx.cancellation_token.is_cancelled() {
            return Err(DesktopError::Cancelled.into());
        }
        if self
            .ctx
            .execution_mode
            .is_stricter_than(ExecutionMode::StepConfirm)
        {
            return Err(ControlError::InvalidRequest(
                "Desktop input disabled".into(),
            ));
        }
        if crate::overlay::meter::voice() {
            self.wait(async {
                super::heard::until_released().await;
                Ok::<_, ModelError>(())
            })
            .await?;
        }
        let step = self.desktop.apply_paced(id, primitive, self.pacing, self.ctx.cancellation_token.clone());
        self.wait(crate::desktop::guard::again(self.again, crate::desktop::guard::step(self.approved.clone(), step))).await
    }

    pub(super) fn record_pointer(
        &mut self,
        frame: &Observation,
        from: Option<NormPoint>,
        to: NormPoint,
    ) -> Result<(), DesktopError> {
        self.location = Some(Location::new(
            frame,
            from.map(|point| point.to_pixel(frame.bounds)).transpose()?,
            to.to_pixel(frame.bounds)?,
        )?);
        Ok(())
    }

    pub async fn apply(
        &mut self,
        frame: &Observation,
        primitive: Primitive,
    ) -> Result<Receipt, ControlError> {
        match primitive {
            Primitive::Move { point }
            | Primitive::Click { point, .. }
            | Primitive::Scroll { target: point, .. } => self.record_pointer(frame, None, point)?,
            Primitive::Drag { from, to, .. } => self.record_pointer(frame, Some(from), to)?,
            _ => {}
        }
        // Even a backend returning immediately must give pending takeover events
        // a chance to preempt the next primitive in a burst.
        tokio::task::yield_now().await;
        #[cfg(target_os = "macos")]
        if let Some(focus @ TextEntryEvidence::UnknownFocus { .. }) = self.entry.take() {
            let apply = self.apply_now(frame.observation_id, primitive);
            return crate::desktop::macos::protected::with_reviewed_focus(focus, apply).await;
        }
        self.apply_now(frame.observation_id, primitive).await
    }

    pub(super) async fn resolve(
        &self,
        update: &Update,
        frame: &Observation,
        source: Rect,
    ) -> Result<ResolvedAction, ControlError> {
        let step = match update {
            Update::StillExport => ResolvedStep::StillExport,
            Update::Ready(Action::Move { target }) => {
                ResolvedStep::Move(self.locate(frame, source, target).await?)
            }
            Update::Ready(Action::Click {
                target,
                button,
                count,
            }) => ResolvedStep::Click {
                target: self.locate(frame, source, target).await?,
                button: *button,
                count: *count,
            },
            Update::Ready(Action::Scroll { target, delta }) => ResolvedStep::Scroll {
                target: self.locate(frame, source, target).await?,
                delta: *delta,
            },
            Update::Ready(Action::Drag { from, to }) => ResolvedStep::Drag {
                from: self.locate(frame, source, from).await?,
                to: self.locate(frame, source, to).await?,
            },
            Update::Ready(Action::Key { chord }) => ResolvedStep::Key {
                chord: chord.clone(),
            },
            Update::Ready(Action::Text(text)) => ResolvedStep::Text(text.clone()),
            Update::SemanticAction { intent, target, .. } => {
                match intent.to_ascii_lowercase().as_str() {
                    "open_url" => ResolvedStep::OpenUrl(target.clone()),
                    "launch_app" => ResolvedStep::LaunchApp(target.clone()),
                    "focus_window" => ResolvedStep::FocusWindow(target.clone()),
                    "clipboard_paste" if target.is_empty() => ResolvedStep::Key {
                        chord: self.desktop.paste_chord(),
                    },
                    "clipboard_paste" => ResolvedStep::Text(target.clone()),
                    name if name == "click" || gate::destructive(name) => ResolvedStep::Click {
                        target: self
                            .locate(frame, source, &Target::Query(target.clone()))
                            .await?,
                        button: MouseButton::Left,
                        count: 1,
                    },
                    _ => {
                        return Err(ControlError::InvalidRequest(
                            "Unsupported semantic action".into(),
                        ));
                    }
                }
            }
            Update::Block(_) => {
                return Err(ControlError::InvalidRequest(
                    "Action block resolution pending scheduler integration".into(),
                ));
            }
            _ => {
                return Err(ControlError::InvalidRequest(
                    "Unsupported desktop action".into(),
                ));
            }
        };
        Ok(ResolvedAction {
            observation_id: frame.observation_id,
            bounds: frame.bounds,
            step,
        })
    }

    pub(super) async fn refresh_review(
        &mut self,
        before: &Observation,
        pin: &ResolvedAction,
    ) -> Result<(), ControlError> {
        let fresh = self.capture(self.capture_request.clone()).await?;
        self.still_agreed(before, &fresh, pin).await?;
        // The page may have built the button anew. What is pressed is the one that is there now.
        let now = self.things_under(pin).await;
        if crate::desktop::guard::renew(pin.observation_id, &now) {
            return Ok(());
        }
        crate::diary::note("The confirmed step was not done: the button is not there any more.");
        Err(ControlError::ReviewRejected(ReviewRejection::TargetChanged))
    }

    /// Whether the screen still shows what the user said yes to. When the picture is another one,
    /// Windows is asked: something may only move in the background.
    pub(super) async fn still_agreed(
        &self,
        before: &Observation,
        after: &Observation,
        pin: &ResolvedAction,
    ) -> Result<(), ControlError> {
        /// For a fading button or a hint that goes away once the mouse has left it.
        const FADES: Duration = Duration::from_millis(300);
        let Err(reason) = gate::recheck(before, after, pin) else { return Ok(()) };
        let refused = Err(ControlError::ReviewRejected(reason));
        let Some(keys) = gate::readable(&pin.step).filter(|_| reason == ReviewRejection::TargetChanged) else {
            return refused;
        };
        let Some(page) = crate::desktop::guard::page(pin.observation_id) else {
            crate::diary::note(format!("The confirmed step was not done: something on the screen changed, and {} cannot tell what.", crate::desktop::sight::SYSTEM));
            return refused;
        };
        let mut why = None;
        for look in 0..2 {
            if look > 0 {
                self.wait(async { Ok::<_, ModelError>(tokio::time::sleep(FADES).await) }).await?;
            }
            let Some(now) = self.wait(async { Ok::<_, ModelError>(self.desktop.sight(places(pin)).await) }).await? else { continue };
            why = crate::desktop::sight::differs(&page, &now, keys);
            if why.is_none() {
                crate::diary::note("Something moved on the screen while the question was open. The button and all words are still the same, so your confirmation counts.");
                return Ok(());
            }
        }
        crate::diary::note(format!("The confirmed step was not done: {}.", why.unwrap_or_else(|| format!("{} did not answer in time", crate::desktop::sight::SYSTEM))));
        refused
    }

    /// Whether a click presses something final by the name that Windows gives it, whatever the model
    /// called it.
    pub(super) fn final_under(&self, update: &Update) -> bool {
        // A drag presses what it begins on.
        if let Update::Ready(Action::Drag { from: Target::Point(from), .. }) = update
            && self.final_at(from, false)
        {
            return true;
        }
        match update {
            Update::Ready(Action::Click { target: Target::Point(point), button: MouseButton::Left, .. }) => self.final_at(point, true),
            Update::Ready(Action::Drag { to: Target::Point(point), .. }) => self.final_at(point, false),
            Update::Ready(Action::Move { target: Target::Point(point) }) if crate::desktop::holding() => self.final_at(point, false),
            _ => false,
        }
    }

    fn final_at(&self, point: &NormPoint, clicks: bool) -> bool {
        let Some(bounds) = self.last.as_ref().map(|seen| seen.bounds) else {
            return false;
        };
        let Ok(at) = point.to_pixel(bounds) else {
            return false;
        };
        // The last try was refused for what is there, whether or not the list knows it.
        if crate::desktop::guard::refused(at) {
            return true;
        }
        // Such a click is not made at all.
        if clicks && aim::mode() == aim::Mode::Stop && self.misses(*point, bounds) {
            return false;
        }
        aim::on_top(at, &self.desktop.controls()).is_some_and(|control| control.is_final())
    }

    /// What a step presses or drops something on, read while its question is put together. A button
    /// that changes while the card is up is not what the user agreed to.
    pub(super) async fn things_under(&self, pin: &ResolvedAction) -> Vec<Thing> {
        let mut things = Vec::new();
        for point in places(pin) {
            let mut thing = self.desktop.thing(point).await;
            if thing.is_none() {
                // Windows may have been busy.
                thing = self.desktop.thing(point).await;
            }
            things.extend(thing.or_else(|| crate::desktop::guard::refused_thing(point)));
        }
        things
    }

    /// Whether the control that the model named is known to be somewhere else.
    fn misses(&self, point: NormPoint, bounds: Rect) -> bool {
        aim::named(point).zip(point.to_pixel(bounds).ok()).is_some_and(|(wanted, at)| {
            matches!(
                aim::check(&wanted, at, &self.desktop.controls()),
                aim::Verdict::Other { .. } | aim::Verdict::Near { .. }
            )
        })
    }

    /// What to tell the model instead of clicking, when another control is at its point.
    fn wrong_aim(&self, point: NormPoint, bounds: Rect) -> Option<String> {
        let mode = aim::mode();
        if mode == aim::Mode::Off {
            return None;
        }
        let wanted = aim::named(point)?;
        let verdict = aim::check(&wanted, point.to_pixel(bounds).ok()?, &self.desktop.controls());
        let stop = mode == aim::Mode::Stop;
        aim::report(&wanted, &verdict, stop);
        aim::message(&verdict, bounds).filter(|_| stop)
    }

    async fn drive_fresh(
        &mut self,
        before: &mut Observation,
        goal: MotorGoal,
        pin: Option<&ResolvedAction>,
    ) -> Result<(Receipt, Option<Rect>), ControlError> {
        if let Some(pin) = pin {
            let point = |(x, y)| NormPoint::from_pixel(before.bounds, x, y);
            let primitive = match pin.step {
                ResolvedStep::Move(target) => Primitive::Move {
                    point: point(target.point)?,
                },
                ResolvedStep::Click {
                    target,
                    button,
                    count,
                } => Primitive::Click {
                    point: point(target.point)?,
                    button,
                    count,
                },
                ResolvedStep::Scroll { target, delta } => Primitive::Scroll {
                    target: point(target.point)?,
                    delta,
                },
                ResolvedStep::Drag { from, to } => Primitive::Drag {
                    from: point(from.point)?,
                    to: point(to.point)?,
                    button: MouseButton::Left,
                },
                _ => {
                    return Err(ControlError::ReviewRejected(
                        ReviewRejection::EvidenceUnavailable,
                    ));
                }
            };
            let roi = match pin.step {
                ResolvedStep::Click { target, .. } | ResolvedStep::Scroll { target, .. } => {
                    motion::target_roi(before.bounds, target, None)
                }
                ResolvedStep::Drag { from, to } => {
                    motion::target_roi(before.bounds, from, Some(to))
                }
                _ => None,
            };
            let receipt = self.apply(before, primitive).await?;
            return Ok((receipt, roi));
        }
        if self.continuous
            && motion::needs_continuous_samples(&goal)
            && before.captured_at.elapsed() >= motion::FRAME_PERIOD
        {
            *before = self.capture(self.capture_request.clone()).await?;
        }
        self.drive(before, goal).await
    }

    /// Refresh the live foreground observation whenever `before` appears to
    /// match the requested window (whether `before` came from cache or from
    /// before async `list_windows()`), updating `Owner`'s progress baseline so
    /// subsequent activation compares live pre-activation against post-activation.
    async fn confirm_already_focused(
        &mut self,
        before: &mut Observation,
        before_out: Option<&mut Observation>,
        started_at: Instant,
        matches: impl Fn(&Observation) -> bool,
    ) -> Result<Option<ResultMsg>, ControlError> {
        if !matches(before) {
            return Ok(None);
        }
        *before = self.capture(self.capture_request.clone()).await?;
        if let Some(baseline) = before_out {
            *baseline = before.clone();
        }
        Ok(matches(before).then(|| {
            ResultMsg::Verified(Evidence {
                observation_id: before.observation_id,
                verdict: Verdict::Confirmed {
                    reason: "Window already focused".into(),
                },
                elapsed: started_at.elapsed(),
            })
        }))
    }

    pub(super) async fn export_still(
        &self,
        settings: crate::config::ScreenshotSettings,
        original: Option<Box<Observation>>,
        mut scene: Scene,
        mut context: HudContext,
    ) -> ResultMsg {
        use crate::i18n::MsgKey::{StillExportFailed, StillExportSaved, StillExportSaving};
        let save = async {
            let source = match original {
                Some(frame) => *frame,
                None => self
                    .capture_raw(self.capture_request.clone(), None)
                    .await
                    .ok()?,
            };
            if source.observation_id == 0
                || source.frame.len() > crate::desktop::FRAME_HISTORY_BYTES
                || !self.overlay.is_visible_surface()
            {
                return None;
            }
            scene.shapes.clear();
            context.notice = Some(StillExportSaving);
            self.wait(self.overlay.present_hud(scene.clone(), context.clone()))
                .await
                .ok()?;
            let cancel = self.ctx.cancellation_token.clone();
            let staged = tokio::task::spawn_blocking(move || {
                let mut png = std::io::Cursor::new(Vec::new());
                source
                    .frame
                    .write_to(&mut png, image::ImageFormat::Png)
                    .ok()?;
                crate::screenshots::stage_png(&settings, png.get_ref(), &cancel).ok()
            })
            .await
            .ok()??;
            // Poll any queued cancellation before allowing publication.
            tokio::task::yield_now().await;
            if self.ctx.cancellation_token.is_cancelled()
                || Instant::now() >= self.ctx.deadline
                || !self.overlay.is_visible_surface()
            {
                return None;
            }
            tokio::task::spawn_blocking(move || staged.commit())
                .await
                .ok()?
                .ok()?;
            Some(source.observation_id)
        }
        .await;
        if !self.ctx.cancellation_token.is_cancelled() {
            context.notice = Some(if save.is_some() {
                StillExportSaved
            } else {
                StillExportFailed
            });
            let _ = self.wait(self.overlay.present_hud(scene, context)).await;
        }
        save.map_or_else(
            || ResultMsg::Failed(STILL_EXPORT_UNAVAILABLE.into()),
            |observation_id| ResultMsg::StillExported { observation_id },
        )
    }

    pub async fn execute(
        &mut self,
        update: Update,
        instant: bool,
        pin: Option<&ResolvedAction>,
        before_out: Option<&mut Observation>,
    ) -> Result<ResultMsg, ControlError> {
        let step = update.clone();
        if !matches!(step, Update::Ready(Action::Wait(_))) {
            crate::desktop::motion::stepped();
        }
        self.approved = pin.map(|pin| crate::desktop::guard::approved(pin.observation_id));
        let result = telemetry::scope_motion(self.execute_inner(update, instant, pin, before_out)).await;
        if matches!(result, Ok(ResultMsg::Executed { .. } | ResultMsg::Verified(_) | ResultMsg::AppliedUnverified { .. })) {
            let window = self.last.as_ref().and_then(|o| o.active_window.as_ref()).map(|w| w.id.to_string());
            super::instant::carried_out(&step, window.as_deref());
        }
        result
    }

    async fn execute_inner(
        &mut self,
        update: Update,
        instant: bool,
        pin: Option<&ResolvedAction>,
        before_out: Option<&mut Observation>,
    ) -> Result<ResultMsg, ControlError> {
        if self.ctx.cancellation_token.is_cancelled() {
            return Err(ModelError::Cancelled.into());
        }
        if let Update::Ready(Action::Wait(delay)) = update {
            // "Hit play" was one small request. Nobody wants to be looked after for ten seconds then.
            let delay = if crate::overlay::meter::voice() && super::heard::small() { delay.min(SHORT_WAIT) } else { delay };
            let started_at = Instant::now();
            let until = started_at
                .checked_add(delay)
                .ok_or_else(|| ControlError::InvalidRequest("Invalid wait".into()))?;
            use crate::desktop::motion;
            motion::begin(self.desktop.clone(), self.capture_request.clone(), self.ctx.cancellation_token.clone());
            self.wait(async {
                tokio::select! {
                    _ = tokio::time::sleep_until(until) => {}
                    _ = crate::audio::played::news() => {}
                    _ = motion::moved(started_at), if delay <= motion::SHORT => {}
                }
                Ok::<_, ModelError>(())
            })
            .await?;
            let observation_id = self
                .last
                .as_ref()
                .map(|o| o.observation_id)
                .unwrap_or_default();
            return Ok(executed(
                Receipt {
                    observation_id,
                    started_at,
                    completed_at: Instant::now(),
                },
                None,
            ));
        }
        if let Update::SemanticAction { intent, target, .. } = &update
            && intent == reader::INTENT
        {
            let page = self
                .wait(async { Ok::<_, ModelError>(reader::fetch_for_task(target).await) })
                .await?;
            // The answer comes with a picture that is no older than the page.
            self.capture(self.capture_request.clone()).await?;
            return Ok(match page {
                Ok(text) => ResultMsg::Read(text),
                Err(reason) => ResultMsg::Failed(reason),
            });
        }
        if let Update::SemanticAction { intent, .. } = &update
            && intent == crate::models::WINDOWS
        {
            let windows = self.wait(self.desktop.list_windows()).await?;
            let front = self.capture(self.capture_request.clone()).await?.active_window;
            return Ok(match windows {
                Some(windows) => ResultMsg::Read(crate::desktop::focus::listed(&windows, front.as_ref().map(|w| w.id.as_str()))),
                None => ResultMsg::Failed("The windows cannot be listed here. Look at the taskbar.".into()),
            });
        }
        if let Some(media) = super::instant::media_of(&update) {
            let started_at = Instant::now();
            if !self.wait(self.desktop.media(media, false)).await? {
                return Ok(ResultMsg::Failed("Nothing is playing that could be paused or go on.".into()));
            }
            super::instant::done(media);
            let observation_id = self.capture(self.capture_request.clone()).await?.observation_id;
            return Ok(executed(Receipt { observation_id, started_at, completed_at: Instant::now() }, None));
        }
        // Looking closer at a point only needs a fresh picture. The model client enlarges the area.
        if matches!(
            update,
            Update::Ready(Action::Inspect {
                target: None | Some(Target::Point(_))
            })
        ) {
            let started_at = Instant::now();
            let observation_id = self
                .capture(self.capture_request.clone())
                .await?
                .observation_id;
            return Ok(executed(
                Receipt {
                    observation_id,
                    started_at,
                    completed_at: Instant::now(),
                },
                None,
            ));
        }
        match gate::effect(&update) {
            gate::Effect::ReadOnly => {}
            gate::Effect::StillExport => {
                return Ok(ResultMsg::Failed(STILL_EXPORT_UNAVAILABLE.into()));
            }
            gate::Effect::DesktopInput => {
                let permitted = if pin.is_some() {
                    ExecutionMode::StepConfirm
                } else {
                    ExecutionMode::Standard
                };
                if self.ctx.execution_mode.is_stricter_than(permitted) {
                    return Ok(ResultMsg::Failed(
                        "Desktop input not authorized in this mode".into(),
                    ));
                }
            }
        }
        let mut before = if instant && matches!(update, Update::Ready(Action::Key { .. })) {
            let fresh = if pin.is_some() {
                self.before().await?
            } else {
                self.capture(self.capture_request.clone()).await?
            };
            if self.browser_keys && !instant::is_browser(fresh.active_window.as_ref()) {
                return Ok(ResultMsg::Failed(
                    "Focused window is no longer a browser".into(),
                ));
            }
            fresh
        } else {
            self.before().await?
        };
        let mut id = before.observation_id;
        let started_at = Instant::now();
        let mut predicate = None;
        let mut resolved_window_id: Option<String> = None;
        let mut grounded = false;
        let mut opened = None;
        // The control from the list that is clicked, and whether without the mouse.
        let mut control = None;
        let mut direct = false;
        // One left click. A right or double click on the same thing means something else.
        let passive = matches!(update, Update::Ready(Action::Wait(_) | Action::Move { .. }));
        let mut effect = String::new();
        // Where a click went, in desktop pixels.
        let mut clicked = None;
        let mut aimed = None;
        // What a click by its place alone went to. Only for what the model is told afterwards.
        let mut struck = None;
        let mut scrolled = false;
        let mut listed = false;
        let mut field = false;
        let mut single = false;
        let mut slid_before = false;
        let mut list = false;
        let mut ticks = false;
        // What a click that does nothing was on.
        let mut nearby = None;
        // One click on an icon: it is highlighted and nothing more.
        let mut selected = false;
        // What a scroll that moves nothing means.
        let mut ended: Option<String> = None;
        let mut down: Option<bool> = None;
        let (receipt, target_roi) = match update {
            Update::SemanticAction {
                intent,
                target,
                expected_effect,
            } => {
                effect = expected_effect;
                match intent.to_ascii_lowercase().as_str() {
                    "clipboard_paste" => {
                        let primitive = if target.is_empty() {
                            Primitive::Key {
                                chord: self.desktop.paste_chord(),
                            }
                        } else {
                            Primitive::Text(target)
                        };
                        (self.apply(&before, primitive).await?, None)
                    }
                    "focus_window" => {
                        native::validate_focus_target(&target)?;
                        if let Some(candidates) = self.wait(self.desktop.list_windows()).await? {
                            match pick_focus_window(&candidates, &target) {
                                FocusMatch::Unique(chosen) => {
                                    if let Some(confirmed) = self
                                        .confirm_already_focused(
                                            &mut before,
                                            before_out,
                                            started_at,
                                            |obs| {
                                                obs.active_window.as_ref().is_some_and(|active| {
                                                    active.id.eq_ignore_ascii_case(&chosen.id)
                                                })
                                            },
                                        )
                                        .await?
                                    {
                                        return Ok(confirmed);
                                    }
                                    id = before.observation_id;
                                    let activated = self
                                        .wait(self.desktop.focus_window_by_id(&chosen.id))
                                        .await?;
                                    // A unique ID or app can still have a shared title.
                                    // Never retry by title if it loses that distinction.
                                    if !activated
                                        && matches!(
                                            pick_focus_window(&candidates, &chosen.title),
                                            FocusMatch::Unique(window) if window.id == chosen.id
                                        )
                                    {
                                        // The exact-ID check below reports the real
                                        // outcome, so a fallback that exits non-zero
                                        // (AppActivate sometimes does after it has
                                        // focused the window) must not end the step.
                                        // Cancellation and deadline errors still do.
                                        match self
                                            .wait(native::launch("focus_window", &chosen.title))
                                            .await
                                        {
                                            Ok(())
                                            | Err(ControlError::Desktop(DesktopError::Backend(
                                                _,
                                            ))) => {}
                                            Err(error) => return Err(error),
                                        }
                                    }
                                    resolved_window_id = Some(chosen.id.clone());
                                }
                                FocusMatch::Ambiguous(matches) => {
                                    return Ok(ResultMsg::Failed(
                                        crate::desktop::focus::format_ambiguous(&target, &matches),
                                    ));
                                }
                                FocusMatch::None => {
                                    return Err(DesktopError::Backend(format!(
                                        "focus_window failed: no window matches \"{target}\""
                                    ))
                                    .into());
                                }
                            }
                        } else {
                            if let Some(confirmed) = self
                                .confirm_already_focused(
                                    &mut before,
                                    before_out,
                                    started_at,
                                    |obs| native::focused(obs, &target),
                                )
                                .await?
                            {
                                return Ok(confirmed);
                            }
                            id = before.observation_id;
                            self.wait(native::launch("focus_window", &target)).await?;
                            predicate = Some(OsPredicate::WindowTitleContains(target));
                        }
                        let receipt = Receipt {
                            observation_id: id,
                            started_at,
                            completed_at: Instant::now(),
                        };
                        (receipt, None)
                    }
                    name @ ("open_url" | "launch_app") => {
                        let waits = cfg!(target_os = "linux") && self.settle.is_some();
                        let old = if waits { self.desktop.list_windows().await.ok().flatten().unwrap_or_default() } else { Vec::new() };
                        self.wait(native::launch(name, &target)).await?;
                        if waits {
                            opened = self.window_comes(&old, name).await?;
                        }
                        let receipt = Receipt {
                            observation_id: id,
                            started_at,
                            completed_at: Instant::now(),
                        };
                        let win32 = cfg!(windows)
                            || self.desktop.capabilities().intervention.is_some_and(|cap| {
                                cap.source == InterventionSource::Win32LowLevelHook
                            });
                        // A folder opens in a window that looks like many others: nothing to wait for.
                        if name == "launch_app" && win32 && !target.starts_with("shell:") {
                            let result = native::reconcile_foreground(self, &target, receipt).await;
                            // Without a picture the model could not go on from here.
                            if result.is_err() && !self.ctx.cancellation_token.is_cancelled() {
                                let _ = self.capture(self.capture_request.clone()).await;
                            }
                            return Ok(match result {
                                Ok(evidence) => ResultMsg::Verified(evidence),
                                Err(error) => ResultMsg::AppliedUnverified {
                                    receipt,
                                    reason: format!(
                                        "Launch dispatched. Foreground unverified: {error}"
                                    ),
                                },
                            });
                        }
                        (receipt, None)
                    }
                    name if name == "click" || gate::destructive(name) => {
                        let query = if target.trim().is_empty() {
                            intent
                        } else {
                            target
                        };
                        let goal = motion::goal(Action::Click {
                            target: Target::Query(query),
                            button: MouseButton::Left,
                            count: 1,
                        })?;
                        grounded = true;
                        self.drive_fresh(&mut before, goal, pin).await?
                    }
                    _ => return Ok(ResultMsg::Failed("Unsupported semantic action".into())),
                }
            }
            Update::Ready(Action::Key { chord }) => {
                icons::done();
                super::slide::forget();
                if super::pick::pressed(&chord) {
                    crate::diary::note("Enter was pressed already, right after the entry of the list was typed. Not pressed again.");
                    // So there is nothing to wait for.
                    self.settle = None;
                    self.skipped = true;
                    let now = Instant::now();
                    return Ok(executed(Receipt { observation_id: id, started_at: now, completed_at: now }, None));
                }
                (self.apply(&before, Primitive::Key { chord }).await?, None)
            }
            Update::Ready(Action::Text(text)) => {
                let slid = match super::slide::wanted(&text) {
                    Some(_) if let Some(why) = super::slide::unread(self.planned_on.is_some()) => return Ok(ResultMsg::Failed(why)),
                    Some(wanted) => self.slide(&before, wanted).await?,
                    None => None,
                };
                match slid {
                    Some(Ok(receipt)) => (receipt, None),
                    Some(Err(why)) => return Ok(ResultMsg::Failed(why.into())),
                    None => {
                        super::slide::forget();
                        // Only where a plain Enter needs no question.
                        let picks = super::pick::typed(&text, self.enter_without_review);
                        let entry = text.clone();
                        let mut receipt = self.apply(&before, Primitive::Text(text)).await?;
                        if picks {
                            // The list needs a moment to find the entry.
                            const FIND: Duration = Duration::from_millis(80);
                            self.wait(async {
                                tokio::time::sleep(FIND).await;
                                Ok::<_, ModelError>(())
                            })
                            .await?;
                            // The list may have closed by itself, and a message that is being
                            // written may have the keyboard now. There Enter would send it.
                            let desktop = self.desktop.clone();
                            if self.wait(async { Ok::<_, ModelError>(desktop.list_open(entry).await) }).await? {
                                receipt = self.apply(&before, Primitive::Key { chord: vec!["Enter".into()] }).await?;
                                super::pick::chosen();
                                crate::diary::note("An entry was typed into an open drop-down list. Pressed Enter to choose it.");
                            } else {
                                crate::diary::note("An entry was typed, but no open list stands at it. Enter is left to the AI.");
                            }
                        }
                        (receipt, None)
                    }
                }
            }
            Update::Ready(Action::Scroll {
                target: Target::Point(target),
                delta,
            }) if instant && pin.is_none() => (
                self.apply(&before, Primitive::Scroll { target, delta })
                    .await?,
                None,
            ),
            Update::Ready(mut action) => {
                let mut id = None;
                single = matches!(action, Action::Click { count: 1, button: MouseButton::Left, .. });
                list = matches!(&action, Action::Click { count: 1, button: MouseButton::Left, target: Target::Point(point) } if crate::desktop::listing::drop_down(*point));
                ticks = matches!(&action, Action::Click { target: Target::Point(point), .. } if crate::desktop::listing::ticks(*point));
                let grip = matches!(action, Action::Click { count: FOLLOW.., .. });
                let follows = matches!(action, Action::Click { count: FOLLOW, .. });
                // Letting go is never held back: the button would stay down.
                let lets_go = matches!(action, Action::Click { count: LET_GO, .. });
                // A quick click finds its place first. Then it gets the same care as every other click.
                if let Action::Click { target, .. } = &mut action
                    && let Target::Query(name) = &*target
                    && pin.is_none()
                    && crate::models::motor::quick::on()
                {
                    let name = name.clone();
                    let (point, _) = self.endpoint(&before, target).await?;
                    let there = point.to_pixel(before.bounds)?;
                    let own = aim::on_top(there, &self.desktop.controls()).map(|control| control.name.clone());
                    *target = crate::models::motor::quick::named_point(point, &own.unwrap_or(name));
                }
                if let Action::Click { target, .. } = &mut action
                    && let Target::Point(point) = *target
                    && pin.is_none()
                    && !lets_go
                {
                    id = crate::desktop::listing::chosen(point);
                    listed = id.is_some();
                    if listed && self.planned_on.is_some()
                        && let Some(name) = self.wait(async { Ok::<_, ModelError>(crate::desktop::listing::joined(point, before.bounds).await) }).await?
                    {
                        crate::diary::note("A second control of the same name appeared after the AI had chosen. Not clicked, asking the AI which one it means.");
                        crate::desktop::mark::forget();
                        return Ok(ResultMsg::Failed(format!(
                            "Clicked nothing, and the steps after this one were not done: since your list was made, another \"{name}\" has appeared, so this one may not be the one you mean. Look at the new list and at the words next to each of them, then choose."
                        )));
                    }
                    let last = aim::named(point).is_some_and(|name| super::gate::final_click(&name));
                    if !last && id.is_some_and(crate::desktop::listing::known_before) {
                        crate::diary::note("This control was in the list before the last step already.");
                        if self.ahead && self.planned_on.is_none() && let Some(text) = crate::pace::alone() {
                            crate::diary::note("Reminded the AI to send steps that belong together in one answer.");
                            super::follow::tell(text.into());
                        }
                    }
                    if let Some(gone) = self.follow_target(&mut before, target, &mut id, false, if follows { super::follow::Grip::Follow } else if grip { super::follow::Grip::Hold } else { super::follow::Grip::None }).await? {
                        return Ok(gone);
                    }
                }
                if self.moves
                    && let Action::Click { count, .. } = &mut action
                {
                    *count = FOLLOW;
                }
                if let Action::Drag { from, to } = &mut action
                    && pin.is_none()
                    && let Some(target) = self.drag_along(&before, from, to).await?
                {
                    action = Action::Move { target };
                }
                if let Action::Scroll { delta, .. } = &action {
                    down = Some(*delta < 0);
                    let (way, back) = if *delta < 0 { ("down", "up") } else { ("up", "down") };
                    ended = Some(format!(
                        "Nothing scrolled: the page most likely ends here. Do not scroll {way} again. Use what is visible now, or scroll {back}."
                    ));
                }
                if let Action::Click { target, .. } = &mut action
                    && let Target::Point(point) = *target
                    && aim::wanted()
                    && !lets_go
                    && let Ok(at) = point.to_pixel(before.bounds)
                    // The list is that of the window in front. It knows nothing of the taskbar.
                    && let Some(inside) = before.active_window.as_ref().and_then(|w| w.bounds)
                    && aim::contains(&inside, at)
                    && self.desktop.in_front_at(at)
                {
                    let controls = self.desktop.controls();
                    field = aim::text_field(at, &controls).is_some();
                    if pin.is_none()
                        && let Some(better) = crate::models::motor::quick::mend(point, &controls, before.bounds)
                    {
                        *target = better;
                    } else {
                        nearby = aim::nearby(at, &controls, before.bounds);
                    }
                }
                let once = matches!(action, Action::Click { button: MouseButton::Left, count: 1, .. });
                if let Action::Click { target, .. } = &mut action
                    && let Target::Point(point) = *target
                    && pin.is_none()
                    && !lets_go
                {
                    // A slider may be clicked twice. Refusing that would end a group that types the value next.
                    let slider = super::slide::is(aim::named(point).as_deref());
                    if once
                        && let Ok(at) = point.to_pixel(before.bounds)
                        && icons::under(at, &self.desktop.controls()).is_none()
                        && !grip
                        && !slider
                        && let Some(done) = super::flip::done_already(aim::named(point).as_deref(), at, listed, &before)
                    {
                        crate::diary::note("The click before it on the same thing had worked. Not clicked again.");
                        crate::desktop::mark::forget();
                        return Ok(ResultMsg::Failed(done.into()));
                    }
                    if single
                        && let Ok(at) = point.to_pixel(before.bounds)
                        && let Some(enough) = super::ready::again(aim::named(point).as_deref(), at, &before)
                    {
                        crate::diary::note(if enough == super::ready::FIELD {
                            "This text field has the cursor already. Told the AI to type instead of clicking again."
                        } else {
                            "Play was pressed a moment ago. Not pressed again, as that would pause it."
                        });
                        crate::desktop::mark::forget();
                        return Ok(ResultMsg::Failed(enough.into()));
                    }
                    // Before the mouse sets out: it must not rest on a wrong control and open its menu.
                    if let Some(text) = self.wrong_aim(point, before.bounds) {
                        // The ring would show where an earlier click landed, not this one.
                        crate::desktop::mark::forget();
                        return Ok(ResultMsg::Failed(text));
                    }
                    // Once more when it has arrived, as a page can start to slide in between.
                    if self.settle.is_some() && !grip && !super::settle::live(&self.ctx.session_id) {
                        self.apply(&before, Primitive::Move { point }).await?;
                        if let Some(gone) = self.follow_target(&mut before, target, &mut id, true, super::follow::Grip::None).await? {
                            return Ok(gone);
                        }
                    }
                }
                if let Action::Click {
                    target: Target::Point(point),
                    ..
                } = &action
                    && aim::wanted()
                    && let Ok(at) = point.to_pixel(before.bounds)
                {
                    self.field = aim::text_field(at, &self.desktop.controls())
                        .filter(|_| !self.misses(*point, before.bounds));
                }
                let mut icon = None;
                if let Action::Click { target: Target::Point(point), button: MouseButton::Left, count } = &mut action
                    && pin.is_none()
                    && !grip
                    && let Ok(at) = point.to_pixel(before.bounds)
                    && let Some(found) = icons::under(at, &self.desktop.controls())
                {
                    if *count == 1 && icons::again(found) {
                        crate::diary::note("The same icon was clicked once again, so it is double-clicked now.");
                        *count = 2;
                    }
                    icon = Some(super::clicks(*count));
                }
                if icon != Some(1) && matches!(action, Action::Click { .. } | Action::Drag { .. }) {
                    icons::done();
                }
                if icon.is_some_and(|count| count > 1) {
                    // The highlight comes at once, the program only after a while.
                    self.settle = self.settle.map(|_| super::settle::Patience::OPENS);
                }
                nearby = match icon {
                    Some(1) => Some(icons::SELECTED.into()),
                    Some(_) => Some(icons::OPENED.into()),
                    None => nearby,
                };
                selected = icon == Some(1);
                effect = match &action {
                    // Pressing or letting go often shows nothing by itself. What it did, the next picture tells.
                    _ if grip => "",
                    Action::Click { .. } => "The requested target was clicked.",
                    Action::Drag { .. } => "The item moved to its destination.",
                    Action::Scroll { .. } => "The target scrolled.",
                    _ => "",
                }
                .into();
                scrolled = matches!(action, Action::Scroll { .. });
                if grip {
                    super::flip::forget();
                    super::circle::forget();
                } else if let Action::Click { target: Target::Point(point), .. } = &action {
                    aimed = aim::named(*point);
                    clicked = point.to_pixel(before.bounds).ok();
                    struck = aimed.clone().or_else(|| {
                        let controls = self.desktop.controls();
                        let name = aim::on_top(clicked?, &controls)?.name.split_whitespace().collect::<Vec<_>>().join(" ");
                        aim::named_at_all(&name).then_some(name)
                    });
                    self.again = single && super::again::wanted(aimed.as_deref(), clicked);
                }
                grounded = true;
                single = matches!(action, Action::Click { button: MouseButton::Left, count: 1, .. });
                control = id.filter(|_| single && icon.is_none() && pin.is_none());
                direct = crate::desktop::press::arm(control);
                let driven = self.drive_fresh(&mut before, motion::goal(action)?, pin).await;
                crate::desktop::press::disarm();
                driven?
            }
            Update::Block(_) => {
                return Ok(ResultMsg::Failed(
                    "Action block execution pending scheduler integration".into(),
                ));
            }
            _ => return Ok(ResultMsg::Failed("Unsupported action".into())),
        };
        if clicked.is_none() && !scrolled {
            super::ready::typed();
        }
        if scrolled {
            super::pick::forget();
        }
        if let Some(at) = clicked {
            slid_before = super::slide::again(aimed.as_deref());
            super::slide::clicked(aimed.as_deref(), at, single && !field);
            super::pick::clicked(at, list);
        }
        if instant || effect.is_empty() || self.post_action == PostAction::ClientManaged {
            // Typing, a key or a step of a quick group: the next click on the same thing is meant.
            if !passive {
                super::next_click_is_meant();
            }
            let grounding =
                grounded.then(|| receipt.started_at.saturating_duration_since(started_at));
            return Ok(executed(receipt, grounding));
        }
        if self.settle == Some(super::settle::Patience::CLICK) && single {
            // Windows calls a drop-down list a field as well, but it has to open first.
            if list || ticks {
                self.settle = Some(super::settle::Patience::SWITCH);
            } else if field {
                self.settle = Some(super::settle::Patience::FIELD);
            }
        }
        let mut laps = Laps::new(started_at, &receipt);
        let words = match (clicked.is_some(), scrolled) {
            (true, _) => crate::desktop::listing::words().await,
            (_, true) => crate::desktop::listing::lines().await,
            _ => Vec::new(),
        };
        laps.done("text before");
        let after = match self.after(receipt, clicked).await {
            Ok(frame) => frame,
            Err(failure) => return Ok(failure),
        };
        laps.done("waiting");
        let observation_id = after.observation_id;
        if clicked.is_some() {
            self.looks.insert(0, before.clone());
            if let Some(at) = clicked
                && single
            {
                super::ready::clicked(aimed.as_deref(), at, field, &after);
            } else {
                super::ready::typed();
            }
            crate::desktop::listing::clicked(aimed.as_deref());
            if let Some(name) = &struck {
                crate::desktop::kin::clicked(name);
            }
            if clicked.is_some() {
                let name = struck.as_deref().unwrap_or("your click");
                let now = self.wait(async { Ok::<_, ModelError>(crate::desktop::listing::words().await) }).await?;
                crate::desktop::seen::clicked(name, &words, &now, super::settle::moved(&before, &after) >= DRAWN);
            }
        }
        laps.done("text after");
        let flipped = match clicked {
            Some(at) => super::flip::flipped(aimed.as_deref().filter(|_| single), at, listed, &before, &after),
            None => {
                if !scrolled {
                    super::circle::forget();
                }
                super::flip::forget();
                None
            }
        };
        // The place under the pointer can look the same after a scroll, as in an even table.
        let swung = super::swing::step(down);
        let circle = clicked.and_then(|at| super::circle::step(aimed.as_deref(), at, &after));
        let round = clicked.and_then(|_| super::circle::round(aimed.as_deref(), &after));
        let shifted = if scrolled { super::settle::moved(&before, &after) } else { 0.0 };
        let slid = shifted >= super::follow::SLID;
        // A list at the side is a small part of the screen. Its lines are lost as well once they are
        // out of sight.
        if shifted > 0.0 {
            let now = self.wait(async { Ok::<_, ModelError>(crate::desktop::listing::lines().await) }).await?;
            crate::desktop::seen::scrolled(&words, &now);
        }
        let line = clicked.map(|at| (before.clone(), after.clone(), at));
        let looked = (before.clone(), after.clone());
        let check = Check {
            target_roi,
            before,
            after,
            expected_effect: effect,
            predicate,
            stop_condition: None,
        };
        let verdict = if let Some(expected_id) = resolved_window_id.as_deref() {
            native::verify_focused_window_id(&check.after, expected_id)
        } else if let Some(OsPredicate::WindowTitleContains(target)) = &check.predicate
            && native::focused(&check.after, target)
        {
            Verdict::Confirmed {
                reason: "Window focused".into(),
            }
        } else {
            match self.wait(self.verify.assess(self.ctx.clone(), check)).await {
                Ok(verdict) => verdict,
                Err(error) => {
                    return Ok(ResultMsg::AppliedUnverified {
                        receipt,
                        reason: format!("Action executed. Verification failed: {error}"),
                    });
                }
            }
        };
        let verdict = match (verdict, line) {
            (Verdict::Uncertain { .. }, Some((before, after, at)))
                if crate::frame::mark_in_line(&before, &after, at) =>
            {
                Verdict::Confirmed { reason: "A mark changed in the line that was clicked".into() }
            }
            // Next at the bottom of a page: the button stays and everything above it is new.
            (Verdict::Uncertain { .. }, Some(_)) if self.turned => {
                Verdict::Confirmed { reason: "The page changed after the click".into() }
            }
            (Verdict::Uncertain { .. }, Some((_, after, at)))
                if super::settle::caused(&self.looks, &after, at) =>
            {
                Verdict::Confirmed { reason: "Something changed right after the click".into() }
            }
            (Verdict::Uncertain { .. }, None) if slid => Verdict::Confirmed { reason: "The page scrolled".into() },
            (verdict, _) => verdict,
        };
        let verdict = match opened {
            Some(title) => Verdict::Confirmed { reason: format!("Its window {title:?} is open. Do not open it again") },
            None => verdict,
        };
        let verdict = match verdict {
            Verdict::Confirmed { reason } if selected => Verdict::Confirmed {
                reason: format!("{reason}. {}", icons::SELECTED),
            },
            verdict => verdict,
        };
        if let Verdict::Uncertain { reason } = &verdict
            && reason.starts_with("No visible change")
        {
            nearby = nearby.or(ended);
        }
        // Also when something changed elsewhere: the first click on a window redraws its title bar.
        if matches!(verdict, Verdict::Uncertain { .. }) && !direct && crate::desktop::press::missed(control) {
            const AGAIN: &str = "If this is the right control and it should have reacted, choose the same number again: it is then pressed directly, without the mouse";
            nearby = Some(nearby.map_or(AGAIN.into(), |nearby| format!("{nearby} {AGAIN}")));
        }
        let same_screen = super::settle::moved(&looked.0, &looked.1) < 0.001;
        let still = clicked.is_some() && same_screen;
        super::again::clicked(aimed.as_deref().filter(|name| still && single && !field && !super::slide::is(Some(name))), clicked);
        let repeated = super::again::repeated(clicked.filter(|_| single && !field), still);
        // The AI gives a name to every place. What counts is whether Windows knows a control there.
        let nothing = |at: &(i32, i32)| aim::on_top(*at, &self.desktop.controls()).is_none();
        let dead = super::again::nothing_there(clicked.filter(|at| single && !listed && !field && !repeated && nothing(at)), same_screen);
        let verdict = match (verdict, nearby) {
            _ if single && super::slide::is(aimed.as_deref()) => {
                crate::diary::note("The click was on the handle of a slider. Told the AI to type the value next.");
                Verdict::Confirmed { reason: if slid_before { super::ready::SLIDE } else { super::ready::SLIDE_NOW }.to_owned() + &super::slide::unasked(aimed.as_deref()) }
            }
            (Verdict::Uncertain { .. }, _) if repeated => {
                crate::diary::note("The same place was clicked right before, and that click worked. Told the AI to go on.");
                Verdict::Uncertain { reason: super::again::DONE.into() }
            }
            (Verdict::Uncertain { .. } | Verdict::Contradicted { .. }, _) if still && clicked.is_some_and(crate::desktop::listing::locked) => {
                crate::diary::note("The click was on a control that is switched off. Told the AI to do first what the page waits for.");
                Verdict::Uncertain { reason: super::ready::LOCKED.into() }
            }
            (Verdict::Uncertain { .. } | Verdict::Contradicted { .. }, _) if let Some(dead) = &dead => {
                super::stray();
                Verdict::Uncertain { reason: dead.clone() }
            }
            // Where else it could click is no help here: it is ready.
            (Verdict::Uncertain { .. } | Verdict::Contradicted { .. }, _) if field && single && still => {
                crate::diary::note("The click was on a text field and nothing looks different. Told the AI to type next.");
                Verdict::Uncertain { reason: super::ready::TYPE_NOW.into() }
            }
            (Verdict::Uncertain { reason }, Some(nearby)) => {
                let effect = if still || reason.starts_with("No visible change") {
                    "No effect"
                } else {
                    "The screen changed, but not where the click was"
                };
                crate::diary::note(format!("{effect}. {nearby}"));
                // Otherwise the names beside it read as if the click had missed.
                let hit = if still && listed { super::again::HIT } else { "" };
                Verdict::Uncertain {
                    reason: format!("{reason}. {hit}{nearby}"),
                }
            }
            (verdict, _) => verdict,
        };
        let verdict = match verdict {
            Verdict::Confirmed { reason } | Verdict::Uncertain { reason } if let Some(round) = &round => {
                crate::diary::note(format!("The last {} clicks were the same as the ones before and showed the same. Told the AI to look elsewhere.", round.len()));
                super::stray();
                Verdict::Confirmed { reason: format!("{reason}. {}", super::circle::again(round)) }
            }
            Verdict::Confirmed { reason } if let Some(circle) = &circle => {
                match circle {
                    super::circle::Loop::Stuck(_) => {
                        crate::diary::note("Three clicks on the same control made no clear progress. Asked the AI to check the page and tabs.");
                    }
                    super::circle::Loop::SameName(_) => {
                        // Two tabs of one name are no matter of the website.
                        crate::diary::note("The last four clicks went in a circle. Told the AI so.");
                    }
                    super::circle::Loop::Two(a, b) => {
                        crate::diary::note("The last four clicks went in a circle. Told the AI so.");
                        crate::desktop::site::keep(&super::circle::lesson((a, b)));
                    }
                }
                Verdict::Confirmed { reason: format!("{reason}. {}", super::circle::warning(circle)) }
            }
            // The clicks went somewhere else, so more of them do not help either.
            Verdict::Uncertain { reason } if let Some(circle) = &circle => {
                crate::diary::note("The same clicks again and again without an effect. Told the AI to take another way.");
                super::stray();
                Verdict::Uncertain { reason: format!("{reason}. {}", super::circle::useless(circle)) }
            }
            Verdict::Confirmed { reason } if let Some(swung) = &swung => {
                crate::diary::note("The AI scrolls back and forth. Told it so.");
                Verdict::Confirmed { reason: format!("{reason}. {swung}") }
            }
            Verdict::Confirmed { reason } if let Some(flipped) = &flipped => {
                crate::diary::note("This click took back what the one before it had done.");
                Verdict::Confirmed { reason: format!("{reason}. {flipped}") }
            }
            verdict => verdict,
        };
        laps.done("comparing");
        laps.tell();
        Ok(ResultMsg::Verified(Evidence {
            observation_id,
            verdict,
            elapsed: started_at.elapsed(),
        }))
    }
}

/// Where the time of a step goes, for the log.
struct Laps {
    last: Instant,
    parts: Vec<(&'static str, Duration)>,
}

impl Laps {
    fn new(began: Instant, receipt: &Receipt) -> Self {
        let aim = receipt.started_at.saturating_duration_since(began);
        let input = receipt.completed_at.saturating_duration_since(receipt.started_at);
        Self { last: receipt.completed_at, parts: vec![("aiming", aim), ("mouse and keys", input)] }
    }

    fn done(&mut self, what: &'static str) {
        let now = Instant::now();
        self.parts.push((what, now.saturating_duration_since(self.last)));
        self.last = now;
    }

    fn tell(&self) {
        let parts: Vec<String> = self.parts.iter().map(|(what, time)| format!("{what} {} ms", time.as_millis())).collect();
        crate::diary::note(format!("Time of this step: {}.", parts.join(", ")));
    }
}

pub(super) fn executed(receipt: Receipt, grounding: Option<Duration>) -> ResultMsg {
    ResultMsg::Executed {
        timings: Timings {
            queued: Duration::ZERO,
            grounding,
            execution: receipt.completed_at.duration_since(receipt.started_at),
        },
        receipt,
    }
}
