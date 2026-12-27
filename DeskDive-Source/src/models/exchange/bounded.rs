//! Bounded requests share admission, usage settlement and record framing.
//! HTTP brains also share one transcript, tool and retry lifecycle.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use futures::{FutureExt, StreamExt};
use reqwest::RequestBuilder;
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{Instant, timeout_at};

use super::usage::{Billing, gemini_usage};
use crate::{
    config::ProviderCacheConfig,
    control::{Action, Evidence, ResultMsg, Update},
    models::{
        Brain, BrainEvent, BrainInput, Ctx, Input, ModelError, Output, ProfileConfig, Target,
        Verdict,
        brain::{
            MotorMode, Usage, UsageMeter, Vision, anthropic,
            chat::Call,
            history::{HttpEpoch, declarations_for_mode},
            media, ollama,
            tools::{self, FinishOnSuccess, Scene},
            trace,
            transport::{ SILENT,
                AttemptError, Events, Records, Recovery, Transport, again_after, invalid_response,
                output, patience,
            },
        },
    },
};

pub(in crate::models) enum Reports<'a> {
    Cumulative(Option<&'a UsageMeter>),
    Gateway(Option<&'a UsageMeter>),
}

pub(in crate::models) fn request_timeout(billing: &Billing, profile_secs: Option<u64>) -> Duration {
    Duration::from_secs(
        billing
            .route()
            .map(|r| r.timeout_secs)
            .or(profile_secs)
            .unwrap_or(60),
    )
}

/// Provider counters are cumulative within one attempt. The last report
/// survives cancellation, invalid tools and rate-limited retries.
pub(in crate::models) struct BoundedWire<'a> {
    records: Records,
    deadline: Instant,
    billing: &'a Billing,
    _permit: Option<MutexGuard<'a, ()>>,
    reports: Reports<'a>,
    report: Value,
    anthropic: bool,
    /// When the last piece of the answer came.
    heard: Instant,
}

impl<'a> BoundedWire<'a> {
    pub(in crate::models) async fn start(
        ctx: &Ctx,
        billing: &'a Billing,
        timeout_secs: Option<u64>,
        reports: Reports<'a>,
        request: impl FnOnce() -> RequestBuilder,
    ) -> Result<Self, AttemptError> {
        // A fresh deadline covers admission, headers and the entire response body.
        let deadline = Instant::now()
            .checked_add(request_timeout(billing, timeout_secs))
            .unwrap_or(ctx.deadline);
        let (permit, records) = timeout_at(deadline, async {
            let permit = billing.reserve_http().await?;
            ctx.check_budget()?;
            trace::http_request();
            Ok::<_, AttemptError>((permit, Records::attempt(request()).await?))
        })
        .await
        .map_err(|_| AttemptError::silent())??;
        Ok(Self {
            records,
            deadline,
            billing,
            _permit: permit,
            reports,
            report: Value::Null,
            anthropic: false,
            heard: Instant::now(),
        })
    }

    pub(in crate::models) async fn next(&mut self) -> Result<Option<Value>, AttemptError> {
        let Some(mut event) = timeout_at(self.deadline, self.records.next_attempt())
            .await
            .map_err(|_| {
                // It stopped in the middle, so the connection is to blame. A model that is only
                // slow keeps sending.
                if self.heard.elapsed() >= SILENT {
                    AttemptError::silent()
                } else {
                    ModelError::DeadlineExceeded.into()
                }
            })??
        else {
            return Ok(None);
        };
        self.heard = Instant::now();
        if let Reports::Gateway(meter) = self.reports {
            self.billing.gateway_usage(meter, &event);
        } else if event.get("usageMetadata").is_some() {
            self.report = gemini_usage(&event["usageMetadata"]);
        } else if event.get("eval_count").is_some() || event.get("prompt_eval_count").is_some() {
            self.report = ollama::usage(&event);
        } else if event.pointer("/message/usage").is_some() || self.anthropic {
            self.anthropic = true;
            anthropic::read_usage(&mut self.report, &event);
        } else if event["response"]["usage"].is_object() {
            self.report = event["response"]["usage"].take();
        } else if event["usage"].is_object() {
            self.report = event["usage"].take();
        }
        Ok(Some(event))
    }
}

impl Drop for BoundedWire<'_> {
    fn drop(&mut self) {
        if self.report.is_object() {
            if self.anthropic {
                anthropic::usage(&mut self.report);
            }
            if let Reports::Cumulative(Some(meter)) = self.reports {
                meter.record(&self.report);
            }
            self.billing.settle_usage(&self.report);
        }
    }
}

/// A model can lose itself in words until its time is up. It gets another try this often.
const TALKED: usize = 2;
/// How often the AI is asked anew when its answers cannot be used.
const USELESS: usize = 4;

const TOO_LONG: &str = "Your last answer ran on without an end, so it was thrown away and nothing of it was done. Do not think it over again. Say at most one short sentence and take the next step now, or finish.";

/// While something moves or speaks, small copies of the newest pictures stay in the conversation, as
/// in MiniSkydive. Above the first number the oldest go, down to the second: each time they go, the
/// service has to read what follows anew.
const PICTURES: (usize, usize) = (12, 6);
const SMALL: u32 = 768;
/// For this many answers after something moved or spoke.
const LIVELY: u8 = 8;
/// More words than this without a step are too late when the screen does not wait.
const WORDY: usize = 4000;

/// How long an answer may take before the AI is asked again.
struct Bounds {
    words: usize,
    silence: std::time::Duration,
    /// Thinking without a word or a step.
    thinks: std::time::Duration,
    /// The third time it is what the user wants: the same line a hundred times.
    repeats: bool,
}

/// Now and then a service stops in the middle of an answer and sends nothing more. When this AI has
/// always been quick, waiting for the whole time limit is of no use. A slow one gets its time.
fn silence(slowest: std::time::Duration, answers: u32) -> std::time::Duration {
    const LEAST: std::time::Duration = std::time::Duration::from_secs(12);
    if answers < 3 { std::time::Duration::MAX } else { LEAST.max(slowest * 5) }
}

/// After steps without progress the AI may think harder for one answer. Now and then it then thinks
/// until its time is up, a whole minute, and asked again it answers in two seconds. A careful answer
/// took up to ten seconds in the everyday tasks. An AI that is slow anyway gets its time. Measured by
/// all answers together: one that was slow had stretched the limit to 46 seconds.
/// `other`: another model has taken over, which those answers say nothing about.
fn thinks(all: std::time::Duration, answers: u32, other: bool) -> std::time::Duration {
    if answers < 3 { std::time::Duration::MAX } else { std::time::Duration::from_secs(if other { 45 } else { 15 }).max(all * 8 / answers) }
}

/// The end of a step is written again and again: the same few signs, or the same piece.
fn runs_on(written: &str) -> bool {
    const TAIL: usize = 1200;
    let all = written.as_bytes();
    let Some(tail) = all.len().checked_sub(TAIL).map(|from| &all[from..]) else { return false };
    (1..=TAIL / 6).any(|round| tail[round..] == tail[..TAIL - round])
}

/// A second look in the background while the first goes on without waiting, as in MiniSkydive. The
/// quick one acts without thinking. This one may think and leaves a note for a later answer.
#[derive(Clone, Default)]
struct Planner {
    note: Arc<std::sync::Mutex<Option<String>>>,
    busy: Arc<std::sync::atomic::AtomicBool>,
    failed: Arc<std::sync::atomic::AtomicU8>,
}

/// Answers between two looks, unless something was said.
const LOOK_EVERY: u32 = 4;
const PLAN: &str = "This is not a step. It is a second look in the background while the task goes on, so use no tools. In at most 70 words write down what the one who acts must not lose: each spoken instruction or change of mind together with what was on the screen at that second; for something that moved, its way through the pictures from the first place to the last; and any wrong belief or click so far, with what to do instead. No timing, no waiting and no \"now\": the screen has gone on when this is read. If there is nothing of that kind, answer only: -";

/// What a step was, to notice when the same ones come again and again.
#[derive(Clone, Debug, PartialEq)]
struct Did {
    what: String,
    at: Option<(f64, f64)>,
}

impl Did {
    /// Nothing for steps that only look or wait. Those may repeat.
    fn of(call: &Call) -> Option<Self> {
        if ["wait", "inspect", "zoom"].contains(&call.name.as_str()) {
            return None;
        }
        let mut args: Value = serde_json::from_str(&call.arguments).ok()?;
        if let Ok(Some(read)) = tools::from_zoom(&call.name, &args) {
            args = read;
        }
        let fields = args.as_object_mut()?;
        fields.remove("note");
        let point = fields.get_mut("target").and_then(Value::as_object_mut).and_then(|target| target.remove("point"));
        let at = point.and_then(|point| Some((point["x"].as_f64()?, point["y"].as_f64()?)));
        Some(Self { what: format!("{} {args}", call.name), at })
    }

    /// An AI that repeats itself never gives exactly the same place.
    fn same(&self, other: &Self) -> bool {
        const NEAR: f64 = 0.012;
        self.what == other.what
            && match (self.at, other.at) {
                (Some(a), Some(b)) => (a.0 - b.0).abs() <= NEAR && (a.1 - b.1).abs() <= NEAR,
                (a, b) => a == b,
            }
    }
}

/// How many of the newest steps make one round of a circle, as in MiniSkydive: one step again and
/// again, or two or three in turn.
fn circle(done: &[Did]) -> Option<usize> {
    (1..=3).find(|&round| {
        let turns = match round {
            // Several times "+", or down a long page.
            1 if done.last().is_some_and(|last| last.what.starts_with("scroll") || last.what.contains("key")) => 9,
            1 => 5,
            _ => 3,
        };
        let all = round * turns;
        done.len() >= all && {
            let last = &done[done.len() - all..];
            // Eight times down a page is not four times "twice down".
            (round == 1 || last[1..round].iter().any(|step| !step.same(&last[0]))) && (round..all).all(|at| last[at].same(&last[at - round]))
        }
    })
}

const ROUND: &str = "This is not a step, so use no tools. The last steps went round in a circle or had no effect, and the task did not get further. So something that was believed is wrong. Look at the newest picture as if for the first time and compare it with what the task asks. In at most 90 words: what those steps really did (for example the click landed on another row, or each click undid the one before), what is true on the screen now, and one clearly different way to go on: another control or its number in the list, the exact place, the keyboard, scrolling, or leaving this part and doing the rest of the task first.";
const STUCK: &str = "Your last steps went round in a circle or had no effect, and the task did not get further. Do not repeat them. Look at the newest picture as if for the first time and take a clearly different way: another control or its number in the list, the keyboard, scrolling, or the rest of the task first.";

/// When the picture was taken and, while things move, how late the answer comes.
fn taken(now: f32, lag: Option<std::time::Duration>) -> String {
    let mut text = format!("The picture above was taken at second {now:.1}.");
    if let Some(lag) = lag {
        text += &format!(
            " Your step happens about {:.1} seconds after it. For something that moves, aim at where it will be then, not at where it is in the picture. Steps you already know, such as keys to hold one after the other, belong into one group.",
            lag.as_secs_f64()
        );
    }
    text
}

/// It repeats lines that say nothing, as in "Go." and "." over and over.
fn going_round(text: &str) -> bool {
    const LINES: usize = 40;
    let empty = |line: &&str| !line.chars().any(char::is_alphanumeric);
    let last = || text.lines().rev().filter(|line| !line.trim().is_empty()).take(LINES);
    last().count() == LINES && last().filter(empty).count() * 2 >= LINES
}

/// It says the same few sentences over and over. One such answer went on for a whole minute and
/// 180,000 characters. Of 13,600 recorded answers the longest other one had 3,400.
fn says_again(text: &str) -> bool {
    const LONG: usize = 6000;
    const LAST: usize = 24;
    if text.len() < LONG {
        return false;
    }
    let mut said = std::collections::HashSet::new();
    let again: Vec<bool> = text
        .split_inclusive(['.', '!', '?', '\n'])
        .map(|part| part.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase())
        .filter(|part| part.len() >= 4)
        .map(|part| !said.insert(part))
        .collect();
    again.len() >= LAST && again[again.len() - LAST..].iter().filter(|again| **again).count() * 4 >= LAST
}

pub(in crate::models) struct Assistant {
    pub text: String,
    pub calls: Vec<Call>,
    pub items: Vec<Value>,
}

pub(in crate::models) trait Codec: Clone + Send + Sync + 'static {
    type Reply: Default + Send;
    const CHAT: bool = false;
    fn drain_usage(&self) -> bool {
        true
    }

    /// Whether another model than the chosen one answers now.
    fn other(&self) -> bool {
        false
    }

    /// Learns how an action went before the next request is made.
    fn note(&self, _result: &ResultMsg) {}

    /// A refused request may be sent again when the codec can ask for less.
    fn adapt(&self, _error: &ModelError) -> bool {
        false
    }

    /// The model that answers now, when it is not the chosen one.
    fn model(&self) -> Option<String> {
        None
    }

    /// The service had trouble. True when another model takes over and is to be asked at once.
    fn fall_back(&self, _error: &ModelError, _passing: bool) -> bool {
        false
    }

    fn user(&self, text: &str) -> Value;
    fn attach_image(
        &self,
        turn: &mut Vec<Value>,
        data: String,
        detail: &str,
    ) -> Result<(), ModelError>;
    /// Words that go with the picture that was attached last, and away with it.
    fn attach_list(&self, _turn: &mut [Value], _text: String) {}
    fn prune_images(&self, turn: &mut [Value]);
    /// Puts small copies, each with its label, in the place of the pictures that were taken out.
    fn remember(&self, _turn: &mut [Value], _kept: Vec<(String, String)>) {}
    fn has_picture(&self, _message: &Value) -> bool {
        false
    }
    /// The same request for a slower answer that may think and must not act.
    fn slower(&self, _request: RequestBuilder) -> Option<RequestBuilder> {
        None
    }
    fn answer(&self, call: &Call, result: &Value) -> Value;
    fn answers(&self, items: Vec<Value>) -> Vec<Value> {
        items
    }
    fn merge_user(&self, _last: &Value, _next: &mut Value) -> Result<bool, ModelError> {
        Ok(false)
    }
    fn request(
        &self,
        config: &Settings,
        tools: Vec<Value>,
        epoch: &HttpEpoch,
        messages: &[Value],
        turn: &[Value],
    ) -> RequestBuilder;
    fn absorb(&self, reply: &mut Self::Reply, record: Value) -> Result<bool, AttemptError>;
    fn text(reply: &Self::Reply) -> &str;
    /// The step that is being written.
    fn step(_reply: &Self::Reply) -> &str {
        ""
    }
    fn finish(
        &self,
        reply: Self::Reply,
        completed: bool,
        done: bool,
    ) -> Result<Assistant, ModelError>;
}

#[derive(Clone)]
pub(in crate::models) struct Settings {
    pub transport: Transport,
    pub model: Option<String>,
    pub motor: MotorMode,
    pub cache: ProviderCacheConfig,
    vision: Vision,
    timeout_secs: Option<u64>,
    blocks: bool,
    still: bool,
    billing: Billing,
    usage: UsageMeter,
}

type Sessions = Mutex<HashMap<String, Arc<Mutex<Transcript>>>>;

#[derive(Clone)]
pub(in crate::models) struct Client<C> {
    config: Settings,
    codec: C,
    sessions: Arc<Sessions>,
}

#[derive(Default)]
struct Transcript {
    epoch: HttpEpoch,
    messages: Vec<Value>,
    pending: Vec<Call>,
    finish_rule: FinishOnSuccess,
    results: Vec<Value>,
    scene: Scene,
    seq: u64,
    generation: Option<u64>,
    completed: usize,
    merged: Option<Value>,
    /// Answers left for which pictures are kept.
    lively: u8,
    /// The service refused a request with several pictures.
    plain: bool,
    began: Option<Instant>,
    planner: Planner,
    since_look: u32,
    /// The newest steps.
    done: Vec<Did>,
    /// How long this AI has needed at most, and for how many answers.
    slowest: std::time::Duration,
    /// The time of all answers together.
    all: std::time::Duration,
    answers: u32,
}

enum AfterTools {
    Pending,
    Respond(Vec<Value>),
    Finished,
}

impl Transcript {
    /// The time of a picture in seconds since the first one.
    fn second(&mut self, at: Instant) -> f32 {
        let began = *self.began.get_or_insert(at);
        at.saturating_duration_since(began).as_secs_f32()
    }

    fn thin_out(&mut self, codec: &impl Codec) {
        let all: Vec<usize> = (0..self.messages.len())
            .filter(|&at| codec.has_picture(&self.messages[at]))
            .collect();
        let gone = if self.lively == 0 || self.plain {
            all.len()
        } else if all.len() > PICTURES.0 {
            all.len() - PICTURES.1
        } else {
            0
        };
        for &at in &all[..gone] {
            codec.prune_images(&mut self.messages[at..=at]);
        }
    }

    fn enter(&mut self, generation: u64) -> Result<(), ModelError> {
        if self.generation.is_some_and(|last| last > generation) {
            return Err(ModelError::Cancelled);
        }
        if self.generation != Some(generation) {
            // Never replay unanswered tools on a new generation.
            self.messages.truncate(self.completed);
            if let Some(original) = self.merged.take() {
                self.messages.push(original);
                self.completed += 1;
            }
            self.epoch.abort_staged();
            self.pending.clear();
            self.finish_rule = FinishOnSuccess::Never;
            self.results.clear();
            self.generation = Some(generation);
            self.scene = Scene::default();
        }
        Ok(())
    }

    fn tool_results(
        &mut self,
        codec: &impl Codec,
        id: &str,
        result: &ResultMsg,
    ) -> Result<AfterTools, ModelError> {
        let next = self
            .pending
            .get(self.results.len())
            .filter(|call| call.id == id)
            .ok_or_else(|| ModelError::Protocol("Unexpected tool result".into()))?;
        let finish = self.pending.len() == 1
            && matches!(
                (self.finish_rule, result),
                (FinishOnSuccess::OnExecuted, ResultMsg::Executed { .. })
                    | (
                        FinishOnSuccess::OnConfirmed,
                        ResultMsg::Verified(Evidence {
                            verdict: Verdict::Confirmed { .. },
                            ..
                        })
                    )
            );
        codec.note(result);
        let answer = codec.answer(next, &result.wire_payload());
        if self.results.len() + 1 < self.pending.len() {
            self.results.push(answer);
            return Ok(AfterTools::Pending);
        }
        // Keep the final output staged until the server accepts it.
        let mut answers = self.results.clone();
        answers.push(answer);
        let answers = codec.answers(answers);
        if finish {
            self.messages.extend(answers);
            self.pending.clear();
            self.results.clear();
            self.finish_rule = FinishOnSuccess::Never;
            self.merged = None;
            self.completed = self.messages.len();
            return Ok(AfterTools::Finished);
        }
        Ok(AfterTools::Respond(answers))
    }
}

impl<C: Codec> Client<C> {
    pub(in crate::models) fn create(
        codec: C,
        transport: Transport,
        profile: &ProfileConfig,
        motor: MotorMode,
        mut vision: Vision,
    ) -> Result<Self, ModelError> {
        if transport.websocket() {
            return Err(ModelError::Config("Expected an HTTP model endpoint".into()));
        }
        if let Some(edge) = profile.vision_max_edge {
            vision.vision_max_edge = edge;
        }
        Ok(Self {
            config: Settings {
                transport,
                model: profile.model_id(),
                motor,
                cache: profile.cache.clone().unwrap_or_default(),
                vision: vision.validate()?,
                timeout_secs: profile.timeout_secs,
                blocks: false,
                still: false,
                billing: Billing::default(),
                usage: UsageMeter::default(),
            },
            codec,
            sessions: Arc::default(),
        })
    }

    pub(in crate::models) fn routed(mut self, billing: Billing, blocks: bool) -> Self {
        let config = &mut self.config;
        // A local engine without a model selector must stay unnamed even
        // when it speaks a protocol whose hosted preset has a default.
        if let Some(route) = billing.route() {
            config.model.clone_from(&route.model);
            if let Some(edge) = route.vision_max_edge {
                config.vision.vision_max_edge = edge;
            }
        }
        config.billing = billing;
        config.blocks = blocks;
        self
    }

    async fn complete(
        &self,
        ctx: &Ctx,
        epoch: &HttpEpoch,
        retry: bool,
        prior: &[Value],
        turn: &[Value],
        bounds: Bounds,
        events: &Events<BrainEvent>,
    ) -> Result<Assistant, AttemptError> {
        let cfg = &self.config;
        let mut tools = declarations_for_mode(cfg.motor, epoch.mode(), cfg.blocks, cfg.still);
        // Here the second picture can be added. A model that names its targets gives no places.
        if cfg.motor != MotorMode::Grounded {
            tools.push(tools::zoom());
        }
        if C::CHAT
            && epoch.mode() != crate::control::ExecutionMode::Guide
            && crate::ending::one_action_may_end_it()
        {
            tools::allow_finish_on_success(&mut tools);
        }

        let other = self.codec.model().map(|model| cfg.billing.for_model(&model));
        let mut wire = BoundedWire::start(
            ctx,
            other.as_ref().unwrap_or(&cfg.billing),
            cfg.timeout_secs,
            Reports::Cumulative(Some(&cfg.usage)),
            || {
                if retry {
                    cfg.usage.record_retry();
                }
                epoch.count_upload(&cfg.usage);
                self.codec.request(cfg, tools, epoch, prior, turn)
            },
        )
        .await?;
        let mut reply = C::Reply::default();
        let mut completed = false;
        let mut looked = 0;
        let mut read = 0;
        let mut asked = None;
        while let Some(record) = tokio::time::timeout(bounds.silence, wire.next()).await.unwrap_or_else(|_| {
            crate::diary::network(format!("The AI service sent nothing for {} s in the middle of an answer.", bounds.silence.as_secs()));
            Err(ModelError::DeadlineExceeded.into())
        }).map_err(|e| {
            if C::text(&reply).is_empty() {
                e
            } else {
                e.non_retryable()
            }
        })? {
            if completed {
                continue;
            }
            let offset = C::text(&reply).len();
            completed = self
                .codec
                .absorb(&mut reply, record)
                .map_err(|e| if offset == 0 { e } else { e.non_retryable() })?;
            let delta = &C::text(&reply)[offset..];
            if !delta.is_empty() {
                events.emit(BrainEvent::TextDelta(delta.into())).await?;
                if !completed && (C::text(&reply).len() > bounds.words || going_round(C::text(&reply))) {
                    return Err(ModelError::DeadlineExceeded.into());
                }
            }
            let said = C::text(&reply);
            if !completed && !bounds.repeats && said.len() > read + 400 {
                read = said.len();
                if says_again(said) {
                    crate::diary::note(format!("The AI says the same sentences again and again, after {read} characters."));
                    return Err(ModelError::DeadlineExceeded.into());
                }
            }
            let step = C::step(&reply);
            let since = *asked.get_or_insert_with(Instant::now);
            // Only here a step can be seen while it is written, and a long text takes its time.
            if C::CHAT && !completed && step.is_empty() && C::text(&reply).is_empty() && since.elapsed() >= bounds.thinks {
                crate::diary::note(format!("The AI only thought for {} s, without a word or a step.", bounds.thinks.as_secs()));
                return Err(ModelError::DeadlineExceeded.into());
            }
            if !completed && step.len() > looked + 400 {
                looked = step.len();
                if !bounds.repeats && runs_on(step) {
                    crate::diary::note(format!("The AI repeats itself without an end inside a step, after {looked} characters."));
                    return Err(ModelError::DeadlineExceeded.into());
                }
            }
            if completed && !self.codec.drain_usage() {
                break;
            }
        }
        Ok(self.codec.finish(reply, completed, wire.records.done)?)
    }

    /// A request that may think and gives words, no steps. None: this service has no such way.
    fn thoughtful(&self, history: &Transcript, turn: &[Value], question: &str) -> Option<RequestBuilder> {
        let cfg = &self.config;
        let mut asked = turn.to_vec();
        let mut plan = self.codec.user(question);
        let mut prior = history.messages.clone();
        let joined = match (prior.last(), asked.first_mut()) {
            (Some(last), Some(first)) => self.codec.merge_user(last, first).unwrap_or(false),
            _ => false,
        };
        if joined {
            prior.pop();
        }
        if let Some(last) = asked.last()
            && self.codec.merge_user(last, &mut plan).unwrap_or(false)
        {
            asked.pop();
        }
        asked.push(plan);
        let mut tools = declarations_for_mode(cfg.motor, history.epoch.mode(), cfg.blocks, cfg.still);
        if cfg.motor != MotorMode::Grounded {
            tools.push(tools::zoom());
        }
        if C::CHAT && crate::ending::one_action_may_end_it() {
            tools::allow_finish_on_success(&mut tools);
        }
        self.codec.slower(self.codec.request(cfg, tools, &history.epoch, &prior, &asked))
    }

    async fn thoughts(&self, ctx: &Ctx, request: RequestBuilder) -> Result<String, AttemptError> {
        let cfg = &self.config;
        let reports = Reports::Cumulative(Some(&cfg.usage));
        let mut wire = BoundedWire::start(ctx, &cfg.billing, Some(20), reports, move || request).await?;
        let mut reply = C::Reply::default();
        while let Some(record) = wire.next().await? {
            if self.codec.absorb(&mut reply, record)? && !self.codec.drain_usage() {
                break;
            }
        }
        Ok(C::text(&reply).trim().to_owned())
    }

    /// The steps go round in a circle. One careful look before the next step, or at least a warning.
    async fn out_of_the_circle(&self, ctx: &Ctx, history: &Transcript, turn: &[Value], events: &Events<BrainEvent>) -> Result<String, ModelError> {
        crate::diary::note("The last steps went round in a circle. Looking at the screen once more before the next one.");
        let Some(request) = self.thoughtful(history, turn, ROUND) else {
            return Ok(STUCK.into());
        };
        events.emit(BrainEvent::Waiting).await?;
        let answer = tokio::select! {
            () = ctx.cancellation_token.cancelled() => return Err(ModelError::Cancelled),
            answer = self.thoughts(ctx, request) => answer,
        };
        events.emit(BrainEvent::Waiting).await?;
        Ok(match answer {
            Ok(text) if text.chars().filter(|one| one.is_alphanumeric()).count() > 10 => {
                let text: String = text.chars().take(900).collect();
                crate::diary::note(format!("The careful look says: {text}"));
                format!("{STUCK}\nA careful look at this picture found:\n{text}")
            }
            Ok(_) => STUCK.into(),
            Err(error) => {
                crate::diary::note(format!("The careful look failed: {}", error.error));
                STUCK.into()
            }
        })
    }

    /// Starts the second look at what the next request shows. It never delays that request.
    fn look_again(&self, ctx: &Ctx, history: &Transcript, turn: &[Value], second: f32) {
        use std::sync::atomic::Ordering::Relaxed;
        let planner = history.planner.clone();
        // With a spending limit, one request waits for the other.
        if ctx.budget.is_some() || planner.failed.load(Relaxed) >= 2 || planner.busy.swap(true, Relaxed) {
            return;
        }
        let Some(request) = self.thoughtful(history, turn, PLAN) else {
            planner.failed.store(2, Relaxed);
            planner.busy.store(false, Relaxed);
            return;
        };
        let (client, ctx) = (self.clone(), ctx.clone());
        tokio::spawn(async move {
            let answer = tokio::select! {
                () = ctx.cancellation_token.cancelled() => None,
                answer = client.thoughts(&ctx, request) => Some(answer),
            };
            match answer {
                Some(Ok(text)) => {
                    planner.failed.store(0, Relaxed);
                    if text.chars().filter(|one| one.is_alphanumeric()).count() > 2 {
                        let text: String = text.chars().take(700).collect();
                        crate::diary::note(format!("Second look at second {second:.1}: {text}"));
                        let note = format!("Notes of a second look that began at second {second:.1}. The screen has gone on since then, so they help with what was seen and said, not with places or timing:\n{text}");
                        *planner.note.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(note);
                    }
                }
                Some(Err(error)) => {
                    planner.failed.fetch_add(1, Relaxed);
                    crate::diary::note(format!("The second look failed: {}", error.error));
                }
                None => {}
            }
            planner.busy.store(false, Relaxed);
        });
    }

    async fn respond(
        &self,
        ctx: &Ctx,
        history: &mut Transcript,
        mut turn: Vec<Value>,
        scene: Scene,
        item: &BrainInput,
        kept: Vec<(String, String)>,
        events: &Events<BrainEvent>,
    ) -> Result<(), ModelError> {
        let config = &self.config;
        // A new request of the user is no circle, whatever came before.
        if matches!(item, BrainInput::Text(_)) {
            history.done.clear();
            crate::control::strayed();
        }
        if circle(&history.done).is_some() | crate::control::strayed() {
            history.done.clear();
            let text = self.out_of_the_circle(ctx, history, &turn, events).await?;
            let mut note = self.codec.user(&text);
            if let Some(last) = turn.last()
                && self.codec.merge_user(last, &mut note)?
            {
                turn.pop();
            }
            turn.push(note);
        }
        let mut prior = history.messages.as_slice();
        if let Some((last, rest)) = prior.split_last()
            && let Some(first) = turn.first_mut()
            && self.codec.merge_user(last, first)?
        {
            prior = rest;
        }
        let prior_len = prior.len();
        let mut recovery = Recovery::default();
        let mut adapted = false;
        let mut dropped = 0;
        let mut talked = 0;
        let (began_with, mut useless) = (turn.len(), 0);
        let bare = std::sync::OnceLock::new();
        let mut trouble = None;
        let limit = request_timeout(&config.billing, config.timeout_secs);
        let (calls, updates, finish_rule, text) = loop {
            let began = Instant::now();
            let answer = {
                let asking = self.complete(
                    ctx,
                    &history.epoch,
                    adapted || dropped > 0 || recovery.attempts() > 0,
                    prior,
                    &turn,
                    Bounds {
                        repeats: talked >= TALKED,
                        words: if history.lively > 0 && talked == 0 { WORDY } else { usize::MAX },
                        silence: if talked < TALKED && !history.messages.is_empty() { silence(history.slowest, history.answers) } else { std::time::Duration::MAX },
                        thinks: if talked < TALKED && !history.messages.is_empty() { thinks(history.all, history.answers, self.codec.other()) } else { std::time::Duration::MAX },
                    },
                    events,
                );
                tokio::pin!(asking);
                // The request has its own limit. Without a sign of life the owner's would run out
                // at the same moment and pause the task before the request can be sent again.
                loop {
                    tokio::select! {
                        answer = &mut asking => break answer,
                        () = tokio::time::sleep(limit / 2) => events.emit(BrainEvent::Waiting).await?,
                    }
                }
            };
            let reply = match answer {
                Ok(reply) => reply,
                // Some services take only one picture.
                Err(e)
                    if bare.get().is_none()
                        && matches!(&e.error, ModelError::Transport(why) if ["HTTP 400", "HTTP 413", "HTTP 422"].iter().any(|code| why.starts_with(code)))
                        && prior.iter().any(|message| self.codec.has_picture(message)) =>
                {
                    crate::diary::note("The AI service refused the request. Trying again without the earlier pictures.");
                    prior = bare.get_or_init(|| {
                        let mut all = prior.to_vec();
                        self.codec.prune_images(&mut all);
                        all
                    });
                    continue;
                }
                Err(e) if self.codec.adapt(&e.error) => {
                    adapted = true;
                    continue;
                }
                Err(e) if self.codec.fall_back(&e.error, e.dropped || e.limited) => {
                    trouble.get_or_insert(began);
                    dropped += 1;
                    events.emit(BrainEvent::Waiting).await?;
                    continue;
                }
                // Nothing was done with the lost answer, so asking again is safe.
                // "Too many requests" ends by itself too, but not within a second.
                Err(e) if e.dropped || e.limited => {
                    let since = *trouble.get_or_insert(began);
                    let wait = again_after(dropped);
                    if since.elapsed() + wait >= patience(limit) {
                        return Err(match e.error {
                            ModelError::DeadlineExceeded => {
                                ModelError::Transport("HTTP request failed".into())
                            }
                            error => error,
                        });
                    }
                    dropped += 1;
                    crate::diary::network(format!(
                        "The AI service {}. Trying again, number {dropped}, for up to {} s in all. ({})",
                        if e.limited { "has too many requests" } else { "did not answer properly" },
                        patience(limit).as_secs(),
                        e.error
                    ));
                    events.emit(BrainEvent::Waiting).await?;
                    tokio::time::sleep(wait).await;
                    continue;
                }
                // In the middle of a task that would end it. Nothing of the answer was done.
                Err(e)
                    if matches!(e.error, ModelError::DeadlineExceeded)
                        && !history.messages.is_empty()
                        && talked < TALKED =>
                {
                    talked += 1;
                    crate::diary::note(format!(
                        "The AI's answer had no end. It was thrown away and the AI is asked again, number {talked} of {TALKED}."
                    ));
                    if talked == 1 {
                        let mut note = self.codec.user(TOO_LONG);
                        if let Some(last) = turn.last()
                            && self.codec.merge_user(last, &mut note)?
                        {
                            turn.pop();
                        }
                        turn.push(note);
                    }
                    events.emit(BrainEvent::Waiting).await?;
                    continue;
                }
                Err(e) => return Err(e.error),
            };
            (dropped, trouble) = (0, None);
            history.slowest = history.slowest.max(began.elapsed());
            history.all += began.elapsed();
            history.answers += 1;
            let mut ids = HashSet::new();
            if reply
                .calls
                .iter()
                .any(|c| c.id.trim().is_empty() || !ids.insert(&c.id))
            {
                return Err(invalid_response());
            }
            turn.extend(reply.items);
            crate::desktop::listing::says(&reply.text);
            match history.epoch.batch(
                config.motor,
                reply.calls.iter(),
                C::CHAT,
                config.blocks,
                config.still,
            ) {
                Ok((updates, finish)) => break (reply.calls, updates, finish, reply.text),
                Err(batch) => {
                    // A malformed export may contain a path. Never echo or persist
                    // its raw arguments in a correction request.
                    if reply
                        .calls
                        .iter()
                        .any(|call| call.name == "save_screenshot")
                    {
                        return Err(batch.error);
                    }
                    crate::diary::note(format!(
                        "The AI's answer could not be used, so it is asked again. {}: {}",
                        tools::declared(&reply.calls),
                        batch.error
                    ));
                    if let Err(error) = recovery.retry(batch.error) {
                        // The wrong answers in the conversation bring the same one again. In the
                        // middle of a task they are taken out, and the AI starts from the picture.
                        if history.messages.is_empty() || useless == USELESS {
                            return Err(error);
                        }
                        useless += 1;
                        crate::diary::note(format!("The AI is asked anew without those answers, number {useless} of {USELESS}."));
                        turn.truncate(began_with);
                        let mut note = self.codec.user(&format!("Your last answers could not be used, and nothing of them was done ({error}). Take only one single step now, with one tool call."));
                        if let Some(last) = turn.last()
                            && self.codec.merge_user(last, &mut note)?
                        {
                            turn.pop();
                        }
                        turn.push(note);
                        recovery = Recovery::default();
                        events.emit(BrainEvent::Waiting).await?;
                        continue;
                    }
                    let answers = reply
                        .calls
                        .iter()
                        .zip(batch.responses)
                        .map(|(call, feedback)| self.codec.answer(call, &feedback))
                        .collect();
                    turn.extend(self.codec.answers(answers));
                }
            }
        };
        if history.epoch.sending_image() {
            self.codec.prune_images(&mut turn);
            if !kept.is_empty() {
                self.codec.remember(&mut turn, kept);
            }
        }
        history.plain |= bare.get().is_some();
        history.epoch.accepted(events).await?;
        history.epoch.stage(item, &text);
        history.scene = scene;
        // If a takeover aborts a turn merged with a previous user message,
        // preserve the last committed tool results.
        if prior_len < history.completed && !calls.is_empty() {
            history.completed = prior_len;
            history.merged = history.messages.pop();
        }
        history.messages.truncate(prior_len);
        history.messages.extend(turn);
        history.thin_out(&self.codec);
        history.done.extend(calls.iter().filter_map(Did::of));
        let old = history.done.len().saturating_sub(9);
        history.done.drain(..old);
        history.pending = calls;
        // Some models set the flag without having been offered it.
        history.finish_rule = if crate::ending::one_action_may_end_it() {
            finish_rule
        } else {
            FinishOnSuccess::Never
        };
        history.results.clear();
        if history.pending.is_empty() {
            history.merged = None;
            history.completed = history.messages.len();
            history.epoch.commit_staged();
            history.epoch.finished(events).await?;
        } else {
            for (call, update) in history.pending.iter().zip(updates) {
                events
                    .emit(scene.event(ctx, &mut history.seq, call.id.clone(), update))
                    .await?;
            }
        }
        Ok(())
    }
}

/// Off with DESKPILOT_PLANNER=0, to measure what it brings.
fn second_look() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("DESKPILOT_PLANNER").as_deref() != Ok("0"));
    *ON
}

/// The same for the pictures, with DESKPILOT_PICTURES=0.
fn keeps_pictures() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("DESKPILOT_PICTURES").as_deref() != Ok("0"));
    *ON
}

/// The area a model asked to see enlarged: left, top, width, height.
fn looked_at(call: &Call) -> Option<(f64, f64, f64, f64)> {
    if call.name == "zoom" {
        return tools::area(&serde_json::from_str(&call.arguments).ok()?).ok();
    }
    let args = (call.name == "inspect").then(|| serde_json::from_str(&call.arguments).ok())??;
    match tools::update(&call.name, args) {
        Ok(Update::Ready(Action::Inspect {
            target: Some(Target::Point(point)),
        })) => {
            // A quarter of the picture wide and high.
            const PART: f64 = 0.25;
            let start = |at: f64| (at - PART / 2.0).clamp(0.0, 1.0 - PART);
            Some((start(point.x.into()), start(point.y.into()), PART, PART))
        }
        _ => None,
    }
}

impl<C: Codec> Brain for Client<C> {
    fn retire_session<'a>(&'a self, session_id: &'a str) -> futures::future::BoxFuture<'a, ()> {
        Box::pin(async move {
            self.sessions.lock().await.remove(session_id);
        })
    }
    fn usage(&self) -> Usage {
        self.config.usage.snapshot()
    }

    fn open(&self, mut ctx: Ctx, input: Input<BrainInput>) -> Output<BrainEvent> {
        let mut client = self.clone();
        client.config.still = crate::models::brain::still_enabled();
        output(ctx.clone(), move |events| async move {
            let session = client
                .sessions
                .lock()
                .await
                .entry(ctx.session_id.clone())
                .or_default()
                .clone();
            let mut input = Box::pin(input.peekable());
            let mut screen = None;
            let mut after_finish = false;
            while let Some(item) = input.next().await {
                tokio::task::consume_budget().await;
                let mut history = session.lock().await;
                history.enter(ctx.generation_id)?;
                let idle = history.pending.is_empty();
                if history
                    .epoch
                    .prepare(&ctx, &item, idle, &client.config.usage, &events)
                    .await?
                {
                    history.messages.clear();
                    history.completed = 0;
                    history.scene = Scene::default();
                    if matches!(item, BrainInput::RotateEpoch(_)) {
                        screen = None;
                    }
                }
                ctx.memory.snapshot = None;
                let area = history.pending.last().and_then(looked_at);
                let mut turn = match item {
                    BrainInput::FlushEpoch { .. }
                    | BrainInput::RotateEpoch(_)
                    | BrainInput::Pointing { .. } => continue,
                    BrainInput::Observation {
                        observation,
                        scene_revision,
                    } => {
                        screen = Some((observation, scene_revision));
                        continue;
                    }
                    BrainInput::Text(ref text) => {
                        if !idle {
                            return Err(ModelError::Protocol("Missing tool results".into()));
                        }
                        vec![client.codec.user(text)]
                    }
                    BrainInput::ToolResult {
                        ref command_id,
                        ref result,
                    } => match history.tool_results(&client.codec, command_id, result)? {
                        AfterTools::Pending => {
                            history.epoch.stage(&item, "");
                            continue;
                        }
                        AfterTools::Respond(answers) => answers,
                        AfterTools::Finished => {
                            screen = None;
                            after_finish = true;
                            history.epoch.stage(&item, "");
                            history.epoch.commit_staged();
                            history.epoch.finished(&events).await?;
                            continue;
                        }
                    },
                    BrainInput::Audio(_) => {
                        return Err(ModelError::Config(
                            "Transcribe audio before sending it to a chat model".into(),
                        ));
                    }
                };
                let finished = std::mem::take(&mut after_finish);
                if screen.is_none() || history.pending.len() > 1 || finished || (!C::CHAT && !idle)
                {
                    for _ in 0..64 {
                        let Some(Some(BrainInput::Observation { .. })) =
                            input.as_mut().peek().now_or_never()
                        else {
                            break;
                        };
                        if let Some(BrainInput::Observation {
                            observation,
                            scene_revision,
                        }) = input.next().await
                        {
                            screen = Some((observation, scene_revision));
                        }
                    }
                }
                let mut scene = history.scene;
                let mut kept = Vec::new();
                if let Some((o, revision)) = screen.take() {
                    history.epoch.offer(&o, revision, &mut scene);
                    let vision = &client.config.vision;
                    let click = crate::desktop::mark::take(o.captured_at, o.bounds);
                    let image =
                        media::marked(o.frame.clone(), vision.vision_max_edge, click).await?;
                    client
                        .codec
                        .attach_image(&mut turn, image, &vision.image_detail)?;
                    let moving = crate::desktop::motion::take(o.captured_at);
                    let played = crate::audio::played::take();
                    let spoke = played.is_some();
                    let mut look = None;
                    history.lively = if moving.is_empty() && played.is_none() && !crate::control::live_screen() {
                        history.lively.saturating_sub(1)
                    } else {
                        LIVELY
                    };
                    if let Some(told) = crate::control::told() {
                        client.codec.attach_list(&mut turn, told);
                    }
                    if history.lively > 0 && !history.plain {
                        let now = history.second(o.captured_at);
                        client.codec.attach_list(&mut turn, taken(now, crate::control::live_screen().then(crate::steps::lag).flatten()));
                        history.since_look += 1;
                        if spoke || history.since_look >= LOOK_EVERY {
                            look = Some(now);
                        }
                        let note = history.planner.note.lock().unwrap_or_else(|broken| broken.into_inner()).take();
                        if let Some(note) = note {
                            client.codec.attach_list(&mut turn, note);
                        }
                        for cue in moving.iter().filter(|one| one.cue && keeps_pictures()) {
                            let label = format!("[picture of second {:.1}, when a voice began]", (now - cue.age).max(0.0));
                            kept.push((label, media::jpeg(cue.frame.clone(), SMALL).await?));
                        }
                        if keeps_pictures() {
                            kept.push((format!("[picture of second {now:.1}]"), media::jpeg(o.frame.clone(), SMALL).await?));
                        }
                    }
                    if !moving.is_empty() {
                        client.codec.attach_list(&mut turn, crate::desktop::motion::told(&moving));
                        for earlier in moving {
                            let image = media::jpeg(earlier.frame, vision.vision_max_edge).await?;
                            client.codec.attach_image(&mut turn, image, &vision.image_detail)?;
                        }
                    }
                    if let Some(words) = crate::desktop::seen::take() {
                        client.codec.attach_list(&mut turn, words);
                    }
                    if let Some(words) = played {
                        client.codec.attach_list(&mut turn, words);
                    }
                    if let Some(list) = crate::desktop::listing::text(o.bounds).await {
                        client.codec.attach_list(&mut turn, list);
                    }
                    if let Some(words) = tools::enlarged(area.map(|area| media::shown(&o.frame, area))) {
                        client.codec.attach_list(&mut turn, words);
                    }
                    if let Some(area) = area {
                        let image = media::closer(o.frame, area).await?;
                        client
                            .codec
                            .attach_image(&mut turn, image, &vision.image_detail)?;
                    }
                    if let Some(second) = look
                        && second_look()
                    {
                        history.since_look = 0;
                        client.look_again(&ctx, &history, &turn, second);
                    }
                }
                client
                    .respond(&ctx, &mut history, turn, scene, &item, kept, &events)
                    .await?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn did(name: &str, args: &Value) -> Option<Did> {
        Did::of(&Call { id: "1".into(), name: name.into(), arguments: args.to_string(), extra_content: None })
    }

    #[test]
    fn an_answer_without_an_end_is_noticed() {
        assert!(runs_on(&format!("{{\"x\":0.{}", "3".repeat(1300))));
        assert!(runs_on(&"{\"wait\":{\"ms\":10}},".repeat(90)));
        let text: String = (0..900).map(|n| format!("{n} ")).collect();
        assert!(!runs_on(&text) && !runs_on("aaaa"));
        // The same few sentences, among others that are new. A long answer, a list and a table are fine.
        let round = |n: usize| format!("Let me look at message {n} once more. Let me do it. I'll scroll down over the list. OK. ");
        assert!(says_again(&(0..90).map(round).collect::<String>()));
        assert!(!says_again(&(0..20).map(round).collect::<String>()), "too short to tell");
        let essay: String = (0..400).map(|n| format!("Sentence number {n} says something new. ")).collect();
        let table: String = (0..400).map(|n| format!("Row {n} | yes | 12.50 |\n")).collect();
        assert!(!says_again(&essay) && !says_again(&table));
        let secs = std::time::Duration::from_secs;
        assert_eq!(silence(secs(1), 2), std::time::Duration::MAX);
        assert_eq!((silence(secs(1), 3), silence(secs(20), 9)), (secs(12), secs(100)));
        assert_eq!(thinks(secs(1), 2, false), std::time::Duration::MAX);
        // A quick AI with one slow answer among them, and one that always needs ten seconds.
        assert_eq!((thinks(secs(35), 20, false), thinks(secs(90), 9, false), thinks(secs(35), 20, true)), (secs(15), secs(80), secs(45)));
    }

    #[test]
    fn steps_that_go_round_are_noticed() {
        let click = |x: f64, y: f64| did("click", &json!({"target": {"point": {"x": x, "y": y}}, "note": format!("{x}")})).unwrap();
        // The same row again and again, never exactly the same place.
        let row: Vec<_> = (0..5).map(|i| click(0.4, 0.37 + f64::from(i % 2) * 0.004)).collect();
        assert_eq!(circle(&row), Some(1));
        assert_eq!(circle(&row[..4]), None);
        // To and fro between two or three places.
        let fro: Vec<_> = (0..6).map(|i| click(0.2 + 0.3 * f64::from(i % 2), 0.5)).collect();
        assert_eq!(circle(&fro), Some(2));
        let three: Vec<_> = (0..9).map(|i| click(0.2 + 0.2 * f64::from(i % 3), 0.5)).collect();
        assert_eq!(circle(&three), Some(3));
        // One after another down a list is work.
        let list: Vec<_> = (0..9).map(|i| click(0.4, 0.1 + 0.05 * f64::from(i))).collect();
        assert_eq!(circle(&list), None);
        // A long page and a key may take more of the same.
        let page: Vec<_> = (0..9).map(|_| did("scroll", &json!({"down": 5})).unwrap()).collect();
        assert_eq!(circle(&page[..8]), None);
        assert_eq!(circle(&page), Some(1));
        // Looking and waiting are no steps.
        assert!(did("wait", &json!({"seconds": 2})).is_none());
        assert!(did("zoom", &json!({"x": 0.1})).is_none());
    }
}
