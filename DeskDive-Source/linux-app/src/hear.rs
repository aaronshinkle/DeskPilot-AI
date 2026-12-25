//! Makes a noisy microphone fit for the recognizer. A laptop microphone at full gain can hum so
//! loudly that the engine never notices a pause, and then nothing said is ever acted on. This takes
//! out the rumble, learns the steady noise at every pitch and takes that out too, and turns the
//! sound down until what is left of the noise counts as silence. A quiet microphone keeps its
//! loudness.
use std::collections::VecDeque;

const RATE: f32 = 16_000.0;
/// 20 ms, the engine's own measure.
const BLOCK: usize = 320;
/// Everybody pauses for a moment within this time, so its quietest part is the noise.
const WINDOW: usize = 150;
/// The noise the engine expects at most in a quiet room.
const QUIET: f32 = 150.0;

/// Second-order high-pass. Speech starts above 100 Hz, rumble and hum end below.
struct HighPass {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl HighPass {
    fn new(cut: f32, q: f32) -> Self {
        let w = std::f32::consts::TAU * cut / RATE;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + cos) / 2.0 / a0, -(1.0 + cos) / a0, (1.0 + cos) / 2.0 / a0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }
    fn next(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// One picture of the sound: 32 ms, every 16 ms.
const FRAME: usize = 512;
const HOP: usize = FRAME / 2;
const PITCHES: usize = FRAME / 2 + 1;
/// The steady noise is the quietest of this many parts of 25 pictures, about 3 seconds.
const PARTS: usize = 8;
/// What is left of the noise at least. Nothing at all sounds worse to the recognizer.
const LEFT: f32 = 0.2;

/// In place, both ways. The way back is not divided by the length.
fn fourier(v: &mut [(f32, f32); FRAME], back: bool) {
    let mut j = 0;
    for i in 1..FRAME {
        let mut bit = FRAME / 2;
        while j & bit != 0 {
            j ^= bit;
            bit /= 2;
        }
        j |= bit;
        if i < j {
            v.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= FRAME {
        let turn = std::f32::consts::TAU / len as f32 * if back { 1.0 } else { -1.0 };
        for k in 0..len / 2 {
            let (sin, cos) = (turn * k as f32).sin_cos();
            for i in (k..FRAME).step_by(len) {
                let (a, b) = (v[i], v[i + len / 2]);
                let b = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                v[i] = (a.0 + b.0, a.1 + b.1);
                v[i + len / 2] = (a.0 - b.0, a.1 - b.1);
            }
        }
        len *= 2;
    }
}

/// Takes out noise that does not change, like a fan. Speech changes all the time and stays.
struct Steady {
    window: [f32; FRAME],
    input: Vec<f32>,
    tail: [f32; HOP],
    smooth: [f32; PITCHES],
    lows: VecDeque<[f32; PITCHES]>,
    count: usize,
    /// Speech over noise in the last picture.
    before: [f32; PITCHES],
}

impl Steady {
    fn new() -> Self {
        let wave = |i: usize| (std::f32::consts::PI * (i as f32 + 0.5) / FRAME as f32).sin();
        Self {
            window: std::array::from_fn(wave),
            input: vec![0.0; HOP],
            tail: [0.0; HOP],
            smooth: [0.0; PITCHES],
            lows: VecDeque::new(),
            count: 0,
            before: [0.0; PITCHES],
        }
    }

    fn push(&mut self, sample: f32, out: &mut Vec<f32>) {
        self.input.push(sample);
        if self.input.len() == FRAME {
            self.picture(out);
            self.input.drain(..HOP);
        }
    }

    fn picture(&mut self, out: &mut Vec<f32>) {
        let mut v = std::array::from_fn(|i| (self.input[i] * self.window[i], 0.0));
        // A device that is just waking up sends nothing at all. That is not a quiet room.
        if v.iter().all(|(x, _)| x.abs() < 0.5) {
            out.extend(self.tail);
            self.tail = [0.0; HOP];
            return;
        }
        fourier(&mut v, false);
        let first = self.lows.is_empty();
        if self.count.is_multiple_of(25) {
            self.lows.push_back([f32::MAX; PITCHES]);
            if self.lows.len() > PARTS {
                self.lows.pop_front();
            }
        }
        self.count += 1;
        for k in 0..PITCHES {
            let power = v[k].0 * v[k].0 + v[k].1 * v[k].1;
            self.smooth[k] = if first { power } else { 0.85 * self.smooth[k] + 0.15 * power };
            let newest = self.lows.back_mut().expect("just added");
            newest[k] = newest[k].min(self.smooth[k]);
            // The lowest value of something that wavers is below its average.
            let noise = 1.8 * self.lows.iter().map(|low| low[k]).fold(f32::MAX, f32::min) + 1e-3;
            let over = (power / noise - 1.0).max(0.0);
            let speech = 0.94 * self.before[k] + 0.06 * over;
            let keep = (speech / (1.0 + speech)).max(LEFT);
            self.before[k] = keep * keep * power / noise;
            v[k] = (v[k].0 * keep, v[k].1 * keep);
            if k > 0 && k < FRAME / 2 {
                v[FRAME - k] = (v[k].0, -v[k].1);
            }
        }
        fourier(&mut v, true);
        let part = |i: usize| v[i].0 * self.window[i] / FRAME as f32;
        out.extend((0..HOP).map(|i| self.tail[i] + part(i)));
        self.tail = std::array::from_fn(|i| part(HOP + i));
    }
}

pub struct Cleaner {
    filters: [HighPass; 2],
    steady: Steady,
    /// Loudness of the microphone itself, before anything is taken out.
    raw: f32,
    block: Vec<f32>,
    levels: VecDeque<f32>,
    gain: f32,
    /// Blocks without any sound at all before the first one with sound.
    mute: usize,
}

impl Default for Cleaner {
    fn default() -> Self {
        // Together a fourth-order Butterworth filter.
        let filters = [HighPass::new(130.0, 0.541), HighPass::new(130.0, 1.307)];
        Self { filters, steady: Steady::new(), raw: 0.0, block: Vec::with_capacity(BLOCK), levels: VecDeque::new(), gain: 0.0, mute: 0 }
    }
}

impl Cleaner {
    pub fn clean(&mut self, pcm: &[i16]) -> Vec<i16> {
        let mut out = Vec::with_capacity(pcm.len() + BLOCK);
        let mut calm = Vec::new();
        let level = (pcm.iter().map(|v| f32::from(*v).powi(2)).sum::<f32>() / pcm.len().max(1) as f32).sqrt();
        self.raw += 0.05 * (level - self.raw);
        for &sample in pcm {
            let mut v = f32::from(sample);
            for filter in &mut self.filters {
                v = filter.next(v);
            }
            self.steady.push(v, &mut calm);
        }
        for v in calm {
            self.block.push(v);
            if self.block.len() == BLOCK {
                self.flush(&mut out);
            }
        }
        out
    }

    /// How loud the microphone has been lately.
    pub fn raw(&self) -> f32 {
        self.raw
    }

    /// Nothing at all came first: the device was waking up, or it cuts out everything but a voice, as
    /// many headsets do. Then the first sound may be the first word.
    fn gated(&self) -> bool {
        self.mute >= 10
    }

    /// What is left of the noise, once a few blocks were heard.
    fn noise(&self) -> Option<f32> {
        let mut sorted: Vec<_> = self.levels.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        // Not the very lowest: noise wavers, and one lucky block must not count.
        (sorted.len() >= if self.gated() { 20 } else { 10 }).then(|| sorted[sorted.len() / 10])
    }

    fn flush(&mut self, out: &mut Vec<i16>) {
        let level = (self.block.iter().map(|v| v * v).sum::<f32>() / BLOCK as f32).sqrt();
        // A device that is just waking up sends nothing at all. That is not a quiet room. Later it is.
        if level <= 1.0 && self.levels.is_empty() {
            self.mute += 1;
        } else {
            self.levels.push_back(level);
            if self.levels.len() > WINDOW {
                self.levels.pop_front();
            }
        }
        let gain = self.noise().map_or(if self.gated() { 1.0 } else { 0.0 }, |noise| (QUIET / noise).min(1.0));
        let from = self.gain;
        for (i, v) in self.block.drain(..).enumerate() {
            let gain = from + (gain - from) * i as f32 / BLOCK as f32;
            out.push((v * gain).clamp(-32_768.0, 32_767.0) as i16);
        }
        self.gain = gain;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(x: &[i16]) -> f32 {
        (x.iter().map(|v| f32::from(*v).powi(2)).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Rumble, hum and hiss like the laptop this was found on: about 5000 before and 1900 after a
    /// simple filter. A voice of 300 and 700 Hz speaks from second 2 to 4.
    fn noisy(hiss: f32, rumble: f32) -> Vec<i16> {
        let mut seed = 7u32;
        (0..16_000 * 7)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let t = i as f32 / RATE;
                let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let tone = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
                let voice = if (2.0..4.0).contains(&t) { 7000.0 * (tone(300.0) + tone(700.0)) } else { 0.0 };
                (-600.0 + rumble * tone(40.0) + noise * hiss * 1.73 + voice).clamp(-32_768.0, 32_767.0) as i16
            })
            .collect()
    }

    #[test]
    fn constant_noise_counts_as_silence_and_a_voice_stands_out() {
        let input = noisy(1500.0, 6500.0);
        assert!(rms(&input[..16_000]) > 4500.0);
        let mut cleaner = Cleaner::default();
        let out: Vec<i16> = input.chunks(777).flat_map(|c| cleaner.clean(c)).collect();
        // The engine calls a block quiet below 320, and speech from 480.
        for (name, from, to) in [("before", 1.0, 2.0), ("after", 4.1, 7.0)] {
            let part = &out[(from * RATE) as usize..((to * RATE) as usize).min(out.len())];
            let loudest = part.chunks_exact(BLOCK).map(rms).fold(0.0, f32::max);
            assert!(loudest < 320.0, "{name}: {loudest}");
        }
        assert!(out[(2.1 * RATE) as usize..(3.9 * RATE) as usize].chunks_exact(BLOCK).all(|b| rms(b) > 480.0));
    }

    #[test]
    fn a_quiet_microphone_keeps_its_loudness() {
        let input = noisy(60.0, 0.0);
        let out = Cleaner::default().clean(&input);
        let voice = 40_000..60_000;
        let ratio = rms(&out[voice.clone()]) / rms(&input[voice]);
        assert!((0.9..1.1).contains(&ratio), "{ratio}");
    }

    #[test]
    fn a_headset_that_is_silent_between_words_keeps_the_first_one() {
        let word = |from: usize| (0..6400).map(move |i| {
            let tone = |hz: f32| (std::f32::consts::TAU * hz * (from + i) as f32 / RATE).sin();
            (3000.0 * (tone(300.0) + tone(700.0))) as i16
        });
        let mut input = vec![0; 16_000];
        for n in 0..4 {
            input.extend(word(n * 9600));
            input.extend(vec![0; 3200]);
        }
        let out = Cleaner::default().clean(&input);
        // The engine takes 480 for speech.
        let loud = |from: usize| out[from..from + 6400].chunks_exact(BLOCK).filter(|b| rms(b) > 480.0).count();
        for n in 0..4 {
            assert!(loud(16_000 + n * 9600) >= 14, "word {n}: {}", loud(16_000 + n * 9600));
        }
    }

    #[test]
    fn silence_from_a_waking_device_does_not_hide_the_noise_that_follows() {
        let mut input = vec![0; 24_000];
        input.extend(noisy(1500.0, 6500.0));
        let out = Cleaner::default().clean(&input);
        let loudest = out[32_000..52_000].chunks_exact(BLOCK).map(rms).fold(0.0, f32::max);
        assert!(loudest < 320.0, "{loudest}");
    }
}
