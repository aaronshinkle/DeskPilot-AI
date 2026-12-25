//! Split live audio into bounded WAVs. Only a confirmed pause commits the
//! joined utterance. File transcription also flushes its last WAV on EOF.
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use futures::{FutureExt, StreamExt};
use tokio::time::{Duration, Instant, timeout_at};
use uuid::Uuid;

use super::{Ctx, Input, ModelError, Output, Pcm, ProfileConfig, Speech, SpeechEvent};
use crate::models::brain::transport::{Events, Transport, invalid_response, output};
use crate::models::exchange::{
    bounded::{BoundedWire, Reports},
    usage::Billing,
};

const RATE: usize = 16_000;
const BLOCK: usize = RATE / 50;
const PRE_ROLL: usize = 4 * BLOCK; // 80 ms, including the first loud block
const MIN_FLOOR: f32 = 160.0;
const MAX_FLOOR: f32 = 512.0;
// For the microphone of a task. A soft first sound, as in "Open", lies well before the first loud
// one, and a quiet microphone gives speech of 300 to 1200 only.
const MIC_PRE_ROLL: usize = RATE * 2 / 5 + BLOCK;
const MIC_MIN_FLOOR: f32 = 120.0;
const MIC_LEVELS: usize = 50; // one second
pub(super) const MAX_SAMPLES: usize = RATE * 30;
const SILENCE: usize = RATE * 2 / 5;
const PREVIEW_CHARS: usize = 512;
const PREVIEW_INTERVAL: Duration = Duration::from_millis(100);

static LOUDER: AtomicBool = AtomicBool::new(false);

/// Raises quiet sound, at most ten times, before a recognizer on this computer gets it. Parakeet
/// understands a quiet microphone better this way.
pub fn raise_quiet(on: bool) {
    LOUDER.store(on, Ordering::Relaxed);
}

fn louder(mut pcm: Pcm) -> Pcm {
    let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0).max(1);
    let gain = (22_000.0 / f32::from(peak)).min(10.0);
    if gain > 1.0 {
        pcm.iter_mut().for_each(|s| *s = (f32::from(*s) * gain) as i16);
    }
    pcm
}

static NAMES: Mutex<Option<&'static str>> = Mutex::new(None);

/// Names that a local recognizer should know, such as those of programs.
///
/// They are used for a second look at a short sentence, after the first one found words. Given them
/// at once, Whisper makes requests out of plain noise.
pub fn expect_names(names: Option<&'static str>) {
    *NAMES.lock().unwrap_or_else(|p| p.into_inner()) = names;
}

/// A short request. In a long one the other words say what was meant.
fn worth_a_second_look(text: &str) -> bool {
    let text = text.trim();
    let words = text.split_whitespace().filter(|word| word.contains(char::is_alphabetic)).count();
    (2..=9).contains(&words) && !text.starts_with(['[', '('])
}

fn stream_rejected(message: &str) -> bool {
    let status = message
        .split_once(" (")
        .map_or(message, |(status, _)| status);
    matches!(status, "HTTP 400" | "HTTP 422" | "HTTP 501")
}

#[derive(Clone)]
pub(super) struct Transcriber {
    billing: Billing,
    local: bool,
    /// OpenRouter only: ask for services that do not keep the recording.
    private: bool,
    timeout_secs: Option<u64>,
    transport: Transport,
    model: String,
    streaming: Arc<AtomicBool>,
}

impl Transcriber {
    pub fn new(
        profile: &ProfileConfig,
        key: Option<&str>,
        billing: Billing,
    ) -> Result<Self, ModelError> {
        let endpoint = profile.endpoint_url()?;
        let transport = Transport::new(endpoint, key, "authorization")?.with_http_headers(&billing);
        if transport.websocket() {
            return Err(ModelError::Config(
                "Transcription requires an HTTP endpoint".into(),
            ));
        }
        let model = profile
            .model_id()
            .ok_or_else(|| ModelError::Config("Transcription requires a model".into()))?;
        Ok(Self {
            billing,
            timeout_secs: profile.timeout_secs,
            local: url::Url::parse(endpoint)
                .ok()
                .is_some_and(|url| super::loopback(&url)),
            private: url::Url::parse(endpoint)
                .ok()
                .is_some_and(|url| url.host_str() == Some("openrouter.ai")),
            transport,
            streaming: Arc::new(AtomicBool::new(model != "whisper-1")),
            model,
        })
    }

    async fn transcribe(
        &self,
        ctx: &Ctx,
        pcm: Pcm,
        previews: Option<&Events<SpeechEvent>>,
        controlled: bool,
    ) -> Result<String, ModelError> {
        let pcm = if self.local && LOUDER.load(Ordering::Relaxed) { louder(pcm) } else { pcm };
        let names = NAMES.lock().unwrap_or_else(|p| p.into_inner()).filter(|_| self.local);
        let Some(names) = names else {
            return self.listen(ctx, pcm, previews, controlled, None).await;
        };
        let first = self.listen(ctx, pcm.clone(), previews, controlled, None).await?;
        if !worth_a_second_look(&first) {
            return Ok(first);
        }
        // The first one is good enough when this fails.
        match self.listen(ctx, pcm, None, controlled, Some(names)).await {
            Ok(second) if worth_a_second_look(&second) => Ok(second),
            Err(error) if ctx.cancellation_token.is_cancelled() => Err(error),
            _ => Ok(first),
        }
    }

    async fn listen(
        &self,
        ctx: &Ctx,
        pcm: Pcm,
        previews: Option<&Events<SpeechEvent>>,
        controlled: bool,
        names: Option<&str>,
    ) -> Result<String, ModelError> {
        let try_stream = self.streaming.load(Ordering::Relaxed);
        let language = super::transcription_language(&self.billing);
        let send = async |stream| {
            let boundary = Uuid::new_v4().simple().to_string();
            let request = self
                .transport
                .post("/audio/transcriptions")
                .header(
                    "content-type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(multipart(
                    &boundary,
                    &self.model,
                    language,
                    names,
                    &pcm,
                    stream,
                    self.private,
                ));
            BoundedWire::start(
                ctx,
                &self.billing,
                self.timeout_secs,
                Reports::Cumulative(None),
                || request,
            )
            .await
            .map_err(|e| e.error)
        };
        let (mut records, retried_without_streaming) = match send(try_stream).await {
            Ok(records) => (records, false),
            Err(ModelError::Transport(ref msg)) if try_stream && stream_rejected(msg) => {
                (send(false).await?, true)
            }
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        let mut due = None;
        let mut dirty = false;
        loop {
            let mut next = std::pin::pin!(records.next());
            // Coalesce each burst without cancelling the pending record read.
            let record = match (controlled, previews, due) {
                (true, Some(events), Some(at)) => match timeout_at(at, &mut next).await {
                    Ok(record) => record,
                    Err(_) => {
                        events.emit(SpeechEvent::Partial(preview(&text))).await?;
                        due = None;
                        next.await
                    }
                },
                _ => next.await,
            };
            let Some(record) = record.map_err(|e| e.error)? else {
                break;
            };
            match record["type"].as_str() {
                Some("transcript.text.delta") => {
                    let delta = record["delta"].as_str().ok_or_else(invalid_response)?;
                    if let Some(events) = previews
                        && !delta.is_empty()
                    {
                        text.push_str(delta);
                        if text.len() > PREVIEW_CHARS * 4 {
                            text = preview(&text);
                        }
                        let now = Instant::now();
                        if controlled {
                            due.get_or_insert(now + PREVIEW_INTERVAL);
                        } else if due.is_none_or(|at| now >= at) {
                            events.emit(SpeechEvent::Partial(preview(&text))).await?;
                            due = Some(now + PREVIEW_INTERVAL);
                            dirty = false;
                        } else {
                            dirty = true;
                        }
                    }
                }
                Some("transcript.text.done") | None => {
                    let final_text = record["text"].as_str().ok_or_else(invalid_response)?;
                    if retried_without_streaming {
                        self.streaming.store(false, Ordering::Relaxed);
                    }
                    if let Some(events) = previews
                        && dirty
                    {
                        events.emit(SpeechEvent::Partial(preview(&text))).await?;
                    }
                    return Ok(final_text.into());
                }
                _ => {}
            }
        }
        Err(ModelError::Protocol(
            "Transcription ended without final text".into(),
        ))
    }
}

fn preview(text: &str) -> String {
    if let Some((index, ch)) = text.char_indices().rev().nth(PREVIEW_CHARS - 1)
        && index > 0
    {
        format!("…{}", &text[index + ch.len_utf8()..])
    } else {
        text.into()
    }
}

fn append_segment(text: &mut String, segment: &str) {
    if !text.is_empty()
        && !segment.is_empty()
        && !text.ends_with(char::is_whitespace)
        && !segment.starts_with(char::is_whitespace)
    {
        text.push(' ');
    }
    text.push_str(segment);
}

// Zero padding can share a block with a short clip. Keep it in the WAV
// and count the trailing samples toward the pause without diluting the RMS.
fn block_level(block: &[i16]) -> (f32, usize) {
    let Some(last) = block.iter().rposition(|&s| s != 0) else {
        return (0.0, block.len());
    };
    let first = block.iter().take_while(|&&s| s == 0).count();
    let signal = &block[first..=last];
    let energy: i64 = signal.iter().map(|&s| i64::from(s).pow(2)).sum();
    let rms = (energy as f32 / signal.len() as f32).sqrt();
    (rms, block.len() - last - 1)
}

struct VoiceGate {
    floor: f32,
    pre_roll: VecDeque<i16>,
    controlled: bool,
    /// The loudness of the last second before speech.
    levels: VecDeque<f32>,
    pending_samples: usize,
    in_speech: bool,
    quiet: usize,
    samples: Vec<i16>,
}

impl VoiceGate {
    fn new() -> Self {
        Self {
            floor: MIN_FLOOR,
            controlled: false,
            levels: VecDeque::new(),
            pre_roll: VecDeque::with_capacity(PRE_ROLL),
            pending_samples: 0,
            in_speech: false,
            quiet: 0,
            samples: Vec::new(),
        }
    }

    // A clip consisting of just one loud block can also be confirmed by
    // digital silence or EOF. A lone spike amid mic noise doesn't qualify.
    fn isolated_burst(&self) -> bool {
        self.pending_samples != 0 && self.pending_samples == self.pre_roll.len()
    }

    fn starts(&mut self, block: &[i16], level: f32) -> bool {
        let loud = level >= 3.0 * self.floor;
        if (loud && self.pending_samples != 0) || (level == 0.0 && self.isolated_burst()) {
            self.pending_samples = 0;
            return true;
        }

        self.pending_samples = if loud { block.len() } else { 0 };
        // At startup the onset threshold can be below MAX_FLOOR. Let even
        // an unconfirmed peak in the ambient range inform the next block.
        if self.controlled {
            // The middle of the last second. Following each level upward took a voice that starts
            // softly for noise: the bar rose along with it, and whole sentences were never heard.
            self.levels.push_back(level);
            if self.levels.len() > MIC_LEVELS {
                self.levels.pop_front();
            }
            let mut sorted: Vec<f32> = self.levels.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            self.floor = sorted[sorted.len() / 2].clamp(MIC_MIN_FLOOR, MAX_FLOOR);
        } else if !loud || level <= MAX_FLOOR {
            // Adapt upward quickly within the ambient cap so a short warm-up noise
            // raises the noise floor before speech starts, while decaying slowly.
            let alpha = if level > self.floor { 0.40 } else { 0.05 };
            self.floor = (self.floor + alpha * (level - self.floor)).clamp(MIN_FLOOR, MAX_FLOOR);
        }
        if level == 0.0 && !self.controlled {
            self.pre_roll.clear();
        } else {
            let excess = (self.pre_roll.len() + block.len()).saturating_sub(if self.controlled {
                MIC_PRE_ROLL
            } else {
                PRE_ROLL
            });
            self.pre_roll.drain(..excess);
            self.pre_roll.extend(block);
        }
        false
    }
}

enum Segment {
    Start,
    Early(Pcm),
    Retract,
    Upload { samples: Pcm, finish: bool },
}

fn segments(
    ctx: Ctx,
    mut pcm: Input<Pcm>,
    mut policy: Option<super::CapturePolicy>,
    local: bool,
) -> Output<Segment> {
    output(ctx, move |events| async move {
        let mut gate = VoiceGate::new();
        gate.controlled = policy.is_some();
        let eot = policy.as_mut().and_then(|p| p.eot.take());
        let mut previous_tail = Vec::new();
        let mut extended = false;
        let (early, silence, minimum, check) = policy.map_or((SILENCE, SILENCE, 0, None), |cfg| {
            (cfg.early, cfg.silence, cfg.minimum, cfg.check)
        });
        let mut block = Vec::with_capacity(BLOCK);
        let mut speculative = false;
        let mut rolled = false;
        let mut voiced = 0;
        let mut frame = Vec::new().into_iter();
        loop {
            let mut eof = false;
            while block.len() < BLOCK {
                if let Some(sample) = frame.next() {
                    block.push(sample);
                    if gate.samples.len() + block.len() == MAX_SAMPLES {
                        break;
                    }
                    if gate.in_speech
                        && [
                            early,
                            if extended {
                                silence.saturating_mul(2)
                            } else {
                                silence
                            },
                        ]
                        .contains(&(gate.quiet + block.len()))
                        && block_level(&block).0 < 2.0 * gate.floor
                    {
                        break;
                    }
                } else if let Some(next) = pcm.next().await {
                    tokio::task::consume_budget().await;
                    frame = next.into_iter();
                } else {
                    eof = true;
                    break;
                }
            }
            let (level, padding) = block_level(&block);
            if !gate.in_speech {
                let pending = gate.pending_samples;
                if !gate.starts(&block, level) {
                    gate.quiet = padding;
                    block.clear();
                    if !eof {
                        continue;
                    }
                    if !gate.isolated_burst() || minimum > 0 {
                        break;
                    }
                }
                voiced = pending;
                gate.samples.extend(gate.pre_roll.drain(..));
                if voiced >= minimum {
                    events.emit(Segment::Start).await?;
                }
            }
            gate.samples.extend_from_slice(&block);
            if level < 2.0 * gate.floor {
                gate.quiet += block.len();
            } else {
                let previous = voiced;
                voiced += block.len() - padding;
                if previous < minimum && voiced >= minimum {
                    events.emit(Segment::Start).await?;
                }
                gate.quiet = padding;
                extended = false;
                if speculative {
                    events.emit(Segment::Retract).await?;
                    speculative = false;
                }
            }
            block.clear();
            let full = gate.samples.len() >= MAX_SAMPLES;
            let mut pause = gate.quiet >= silence && check.is_none_or(|test| test(&gate.samples));
            if pause
                && voiced >= minimum
                && let Some(sidecar) = &eot
            {
                // A low probability can extend this pause once, never shorten
                // the configured silence or defer an utterance indefinitely.
                if !extended {
                    extended = !sidecar.complete(&previous_tail, &gate.samples).await;
                }
                pause = !extended || gate.quiet >= silence.saturating_mul(2);
            }
            gate.in_speech = !pause;
            if gate.controlled && full && !pause {
                if eot.is_some() {
                    previous_tail =
                        gate.samples[MAX_SAMPLES - crate::models::wire::turn::WINDOW..].to_vec();
                }
                events
                    .emit(Segment::Upload {
                        samples: std::mem::take(&mut gate.samples),
                        finish: false,
                    })
                    .await?;
                rolled = true;
                speculative = false;
            } else if eof || full || pause {
                if gate.controlled && pause {
                    let keep = gate.quiet.min(RATE / 10).min(gate.samples.len());
                    gate.pre_roll
                        .extend(&gate.samples[gate.samples.len() - keep..]);
                }
                // Only a real pause can commit a live utterance. A quiet tail
                // across the WAV boundary needs no additional transcription.
                let has_voice = gate.samples.len() > gate.quiet;
                if (!gate.controlled || pause) && (rolled || has_voice) && voiced >= minimum {
                    if !has_voice {
                        gate.samples.clear();
                    }
                    events
                        .emit(Segment::Upload {
                            samples: std::mem::take(&mut gate.samples),
                            finish: true,
                        })
                        .await?;
                } else if speculative || rolled {
                    events.emit(Segment::Retract).await?;
                }
                gate.samples.clear();
                speculative = false;
                rolled = false;
                extended = false;
                previous_tail.clear();
            } else if !speculative
                && local
                && early < silence
                && gate.quiet >= early.max(1)
                && voiced >= minimum
                && gate.samples.len() > gate.quiet
            {
                speculative = true;
                events.emit(Segment::Early(gate.samples.clone())).await?;
            }
            if eof {
                break;
            }
        }
        Ok(())
    })
}

// Keep the microphone draining even while a committed upload or a Decider
// is pending. Bound the queue by utterance events, not by tiny PCM packets.
fn continuous(mut segments: Output<Segment>) -> Output<Segment> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = tx.closed() => break,
                next = segments.next() => {
                    let Some(event) = next else { break };
                    if tx.send(event).await.is_err() { break; }
                }
            }
        }
    });
    futures::stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed()
}

impl Speech for Transcriber {
    fn open(&self, ctx: Ctx, pcm: Input<Pcm>) -> Output<SpeechEvent> {
        super::capture(ctx, pcm, self.local, |ctx, pcm, policy| {
            self.recognize(ctx, pcm, policy)
        })
    }
}

impl Transcriber {
    fn recognize(
        &self,
        ctx: Ctx,
        pcm: Input<Pcm>,
        policy: Option<super::CapturePolicy>,
    ) -> Output<SpeechEvent> {
        let controlled = policy.is_some();
        let free = self.local
            && self
                .billing
                .route()
                .is_none_or(|r| matches!(r.tariff, None | Some(crate::models::Tariff::FreeLocal)));
        let chunks = segments(ctx.clone(), pcm, policy, free);
        let mut chunks = if controlled {
            continuous(chunks)
        } else {
            chunks
        };
        let client = self.clone();
        output(ctx.clone(), move |events| async move {
            let request = |samples, preview: bool| {
                client
                    .transcribe(&ctx, samples, preview.then_some(&events), controlled)
                    .boxed()
            };
            // Dropping this single speculative future cancels its HTTP request.
            let mut active = None;
            let mut text: Option<String> = None;
            let mut prefix = String::new();
            let mut discard = false;
            loop {
                tokio::select! {
                    biased;
                    chunk = chunks.next() => match chunk.transpose()? {
                        None => return Ok(()),
                        Some(Segment::Start) => events.emit(SpeechEvent::SpeechStarted).await?,
                        Some(Segment::Early(samples)) => {
                            if !discard { active = Some(request(samples, prefix.is_empty())); }
                        }
                        Some(Segment::Retract) => {
                            active = None;
                            text = None;
                            events.emit(SpeechEvent::Partial(String::new())).await?;
                        }
                        Some(Segment::Upload { samples, finish }) => {
                            if let Some(done) = text.take() {
                                append_segment(&mut prefix, &done);
                            } else if !discard && !samples.is_empty() {
                                let show_preview = finish && prefix.is_empty();
                                let upload = active.take().unwrap_or_else(|| request(samples, show_preview));
                                match upload.await {
                                    Ok(done) => append_segment(&mut prefix, &done),
                                    Err(ModelError::DeadlineExceeded) if controlled => {
                                        // A missing segment invalidates the whole command.
                                        // Keep draining the same mic through its next pause.
                                        tracing::warn!("Speech upload timed out, dropping incomplete utterance");
                                        prefix.clear();
                                        discard = true;
                                    }
                                    Err(error) => return Err(error),
                                }
                            }
                            if finish {
                                if !discard {
                                    events.emit(SpeechEvent::Final(std::mem::take(&mut prefix))).await?;
                                }
                                discard = false;
                                events.emit(SpeechEvent::SpeechEnded).await?;
                            }
                        }
                    },
                    result = async { active.as_mut().unwrap().await }, if active.is_some() => {
                        active = None;
                        // Retry a failed speculative upload only at commit.
                        if let Ok(done) = result {
                            let mut hypothesis = preview(&prefix);
                            append_segment(&mut hypothesis, &done);
                            events.emit(SpeechEvent::Partial(preview(&hypothesis))).await?;
                            text = Some(done);
                        }
                    }
                }
            }
        })
    }
}

// The frozen reqwest feature set omits multipart. Each upload has a fresh
// boundary, model, optional language and stream fields, and a little-endian PCM WAV.
fn multipart(
    boundary: &str,
    model: &str,
    language: Option<&str>,
    names: Option<&str>,
    pcm: &[i16],
    stream: bool,
    private: bool,
) -> Vec<u8> {
    let field =
        |name: &str| format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"");
    let mut bytes = format!("{}\r\n\r\n{model}\r\n", field("model")).into_bytes();
    if let Some(language) = language {
        bytes.extend(format!("{}\r\n\r\n{language}\r\n", field("language")).bytes());
    }
    if let Some(names) = names {
        bytes.extend(format!("{}\r\n\r\n{names}\r\n", field("prompt")).bytes());
    }
    if stream {
        bytes.extend(format!("{}\r\n\r\ntrue\r\n", field("stream")).bytes());
    }
    if private {
        bytes.extend(
            format!(
                "{}\r\n\r\n{{\"zdr\":true,\"data_collection\":\"deny\"}}\r\n",
                field("provider")
            )
            .bytes(),
        );
    }
    bytes.extend(
        format!(
            "{}; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
            field("file")
        )
        .bytes(),
    );

    let size = (pcm.len() * 2) as u32;
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes()); // PCM
    bytes.extend(1_u16.to_le_bytes()); // mono
    bytes.extend((RATE as u32).to_le_bytes());
    bytes.extend((RATE as u32 * 2).to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    bytes.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    bytes.extend(format!("\r\n--{boundary}--\r\n").bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::{multipart, stream_rejected, worth_a_second_look};
    use futures::StreamExt;

    #[test]
    fn a_quiet_voice_is_raised_and_a_loud_one_is_left() {
        assert_eq!(super::louder(vec![100, -200, 0]), [1000, -2000, 0]);
        assert_eq!(super::louder(vec![11_000, -5_500]), [22_000, -11_000]);
        assert_eq!(super::louder(vec![i16::MIN, 5]), [i16::MIN, 5]);
        assert!(super::louder(vec![]).is_empty());
    }

    #[test]
    fn only_a_short_request_is_looked_at_again_and_never_noise() {
        for text in ["Open up the World Crown.", "Open 5X and search for pizza.", "Open calculator."] {
            assert!(worth_a_second_look(text), "{text}");
        }
        let long = "Write a letter to my brother and tell him that we will arrive on Friday";
        for text in ["", "[BLANK_AUDIO]", "(wind blowing)", "Stop.", "...", long] {
            assert!(!worth_a_second_look(text), "{text}");
        }
        let body = |names| String::from_utf8_lossy(&multipart("b", "m", None, names, &[0; 4], false, false)).into_owned();
        assert!(body(Some("Firefox")).contains("name=\"prompt\"\r\n\r\nFirefox\r\n--b"));
        assert!(!body(None).contains("prompt"));
    }

    /// What a live microphone task would upload: each part, and how much of the start is missing.
    async fn heard(pcm: Vec<i16>) -> Vec<Vec<i16>> {
        let config = crate::control::ControlConfig::default();
        let policy = super::super::CapturePolicy {
            eot: None,
            early: 1400 * 16,
            silence: 1400 * 16,
            minimum: config.min_speech_ms as usize * 16,
            check: None,
            local_only: None,
        };
        let ctx = crate::models::Ctx {
            budget: None,
            execution_mode: Default::default(),
            command_origin: None,
            memory: Default::default(),
            session_id: "mic".into(),
            generation_id: 1,
            deadline: tokio::time::Instant::now() + std::time::Duration::from_secs(60),
            cancellation_token: Default::default(),
        };
        let frames: Vec<_> = pcm.chunks(320).map(<[i16]>::to_vec).collect();
        let mut parts = super::segments(ctx, futures::stream::iter(frames).boxed(), Some(policy), true);
        let mut all = vec![];
        while let Some(part) = parts.next().await {
            if let super::Segment::Upload { samples, .. } = part.unwrap() {
                all.push(samples);
            }
        }
        all
    }

    /// A tone whose loudness (RMS) changes every 20 ms.
    fn tone(levels: &[f32]) -> Vec<i16> {
        levels
            .iter()
            .flat_map(|level| (0..320).map(move |i| (level * 1.414 * (std::f32::consts::TAU * i as f32 / 40.).sin()) as i16))
            .collect()
    }

    #[tokio::test]
    async fn a_quiet_voice_that_starts_softly_is_heard_from_its_first_sound() {
        // As measured with a quiet built-in microphone: silence, then a voice that swells slowly.
        let swell: Vec<f32> = [90., 150., 210., 280., 340., 390., 430., 470., 500., 620., 800., 1100., 900., 700.].iter().flat_map(|&l| [l, l]).collect();
        let voice = tone(&[swell, vec![600.; 40]].concat());
        for room in [0., 60.] {
            let pcm = [tone(&[room; 100]), voice.clone(), tone(&[room; 100])].concat();
            let parts = heard(pcm).await;
            assert_eq!(parts.len(), 1, "room {room}");
            let whole = parts[0].windows(voice.len()).any(|part| part == voice);
            assert!(whole, "room {room}: the start is missing, {} of {} samples", parts[0].len(), voice.len());
        }
    }

    #[tokio::test]
    async fn steady_noise_and_clicks_are_not_a_voice() {
        for level in [100., 300., 500.] {
            assert!(heard(tone(&[level; 300])).await.is_empty(), "steady {level}");
        }
        let mut clicks = vec![30.; 300];
        for at in (10..300).step_by(25) {
            clicks[at] = 3000.;
        }
        assert!(heard(tone(&clicks)).await.is_empty(), "clicks");
        // Louder than a room usually is, but a clear voice still stands out.
        let parts = heard(tone(&[vec![400.; 100], vec![2500.; 30], vec![400.; 100]].concat())).await;
        assert_eq!(parts.len(), 1);
    }

    /// Cuts real recordings (16 kHz, mono) the way a voice task does: DESKPILOT_WAVS=<folder>.
    #[tokio::test]
    #[ignore = "needs recordings"]
    async fn cut_recordings() {
        let folder = std::path::PathBuf::from(std::env::var("DESKPILOT_WAVS").unwrap());
        let out = folder.join("heard");
        std::fs::create_dir_all(&out).unwrap();
        for n in 0..10 {
            let Ok(bytes) = std::fs::read(folder.join(format!("s{n}.wav"))) else { continue };
            let at = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
            let pcm: Vec<i16> = bytes[at..].as_chunks::<2>().0.iter().map(|&s| i16::from_le_bytes(s)).collect();
            let first = pcm.iter().position(|s| s.unsigned_abs() > 100).unwrap_or(0);
            let around = |v: &[i16]| [vec![0; 16_000], v.to_vec(), vec![0; 32_000]].concat();
            let parts = heard(around(&pcm)).await;
            let all = around(&pcm);
            let starts: Vec<_> = parts
                .iter()
                .map(|p| {
                    let probe = p.iter().position(|&s| s != 0).unwrap_or(0);
                    let probe = &p[probe..(probe + 400).min(p.len())];
                    let from = all.windows(probe.len()).position(|w| w == probe).unwrap_or(0) as i64;
                    (from - 16_000 - first as i64) / 16
                })
                .collect();
            println!("s{n}: {} parts, start after the first sound in ms: {starts:?}, lengths in ms {:?}", parts.len(), parts.iter().map(|p| p.len() / 16).collect::<Vec<_>>());
            if let Some(part) = parts.iter().max_by_key(|p| p.len()) {
                let body = multipart("b", "m", None, None, part, false, false);
                let riff = body.windows(4).position(|w| w == b"RIFF").unwrap();
                std::fs::write(out.join(format!("s{n}.wav")), &body[riff..body.len() - 9]).unwrap();
            }
        }
    }

    #[test]
    fn only_private_uploads_ask_for_no_retention() {
        let body = |private| {
            String::from_utf8_lossy(&multipart("b", "m", None, None, &[0; 4], false, private))
                .into_owned()
        };
        assert!(body(true).contains(
            "name=\"provider\"\r\n\r\n{\"zdr\":true,\"data_collection\":\"deny\"}\r\n--b\r\n"
        ));
        assert!(!body(false).contains("provider"));
    }

    #[test]
    fn retry_only_recognized_http_statuses_with_or_without_details() {
        for status in ["HTTP 400", "HTTP 422", "HTTP 501"] {
            assert!(stream_rejected(status));
            assert!(stream_rejected(&format!("{status} (unsupported stream)")));
        }
        for other in [
            "HTTP 4000",
            "HTTP 401",
            "HTTP 503 (HTTP 422)",
            "HTTP request failed",
        ] {
            assert!(!stream_rejected(other));
        }
    }
}
