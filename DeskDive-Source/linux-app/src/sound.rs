//! The click sound, the soft swing when the mouse moves, and the reply read aloud.
//! All of it goes through small programs that nearly every Linux desktop has. A thread of its own
//! runs them, so a slow sound system never holds up a task.
use crate::session::HUSH;
use std::{
    f64::consts::TAU,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

const RATE: usize = 44_100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    Click,
    Swing,
    Say(String),
    /// Stop talking.
    Quiet,
}

/// Two falling tones that are gone after 25 ms, then silence so that no player cuts them off.
fn click() -> Vec<i16> {
    let long = RATE / 40;
    let wave = |i: usize| {
        let t = i as f64 / RATE as f64;
        let fade = if i < long { (-t * 220.0).exp() * (1.0 - i as f64 / long as f64) } else { 0.0 };
        let tone = 0.7 * (TAU * 1800.0 * t).sin() + 0.3 * (TAU * 3400.0 * t).sin();
        (18_000.0 * fade * tone) as i16
    };
    (0..RATE / 10).map(wave).collect()
}

/// Made here from a few waves, not taken from a film. Three that differ a little, so that a long
/// task does not sound like a stuck record.
fn swing(which: usize) -> Vec<i16> {
    let pitch = [1.0, 0.94, 1.06][which];
    let (mut a, mut b, mut low, mut lower, mut rumble) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut seed = 0x2545_F491_u32.wrapping_add(which as u32);
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
    };
    let long = RATE / 2;
    (0..long)
        .map(|i| {
            // Comes up slowly, is nearest at 42 percent, and fades out. No hard edge anywhere.
            let t = i as f64 / long as f64;
            let x = if t < 0.42 { t / 0.42 } else { (1.0 - t) / 0.58 };
            let near = x * x * (3.0 - 2.0 * x);
            let f = 196.0 * pitch * (1.0 + 0.14 * near) / RATE as f64;
            a += f;
            b += f * 1.006;
            let tone: f64 = (1..=4)
                .map(|k| {
                    let k = f64::from(k);
                    let weight = if k < 3.0 { 1.0 } else { 0.35 + 0.65 * near };
                    k.powf(-1.25) * weight * ((TAU * k * a).sin() + (TAU * k * b).sin())
                })
                .sum();
            let cut = 0.02 + 0.10 * near;
            low += cut * (noise() - low);
            lower += cut * (low - lower);
            rumble += 0.012 * (lower - rumble);
            (7200.0 * near * (0.22 * tone + 0.25 * (lower - rumble) / f64::sqrt(cut))) as i16
        })
        .collect()
}

/// A sound file: 16 bit, one channel.
fn wav(samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let rate = RATE as u32;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// The first of these programs that is installed.
fn run(programs: &[(&str, &[&str])], last: &str) -> Option<Child> {
    programs.iter().find_map(|(name, args)| {
        Command::new(name)
            .args(*args)
            .arg(last)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

/// The natural voice, if it is installed.
fn natural(text: &str) -> Option<Child> {
    crate::whisper::speaker(text)?
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

const PLAYERS: [(&str, &[&str]); 3] = [("paplay", &[]), ("pw-play", &[]), ("aplay", &["-q"])];
const VOICES: [(&str, &[&str]); 3] =
    [("spd-say", &["--wait", "--"]), ("espeak-ng", &["--"]), ("espeak", &["--"])];

pub struct Player {
    tx: mpsc::Sender<Sound>,
}

impl Player {
    /// `problem` is told once when there is no program for a sound or for speech.
    pub fn start(folder: PathBuf, problem: Arc<dyn Fn(String) + Send + Sync>) -> Self {
        let (tx, rx) = mpsc::channel();
        if !cfg!(test) {
            let _ = std::thread::Builder::new()
                .name("deskpilot-sound".into())
                .spawn(move || work(&rx, &folder, &*problem));
        }
        Self { tx }
    }
    pub fn play(&self, sound: Sound) {
        let _ = self.tx.send(sound);
    }
}

fn done(child: &mut Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

fn end(child: &mut Option<Child>) {
    if let Some(mut child) = child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn work(rx: &mpsc::Receiver<Sound>, folder: &std::path::Path, problem: &dyn Fn(String)) {
    let files: Vec<_> = (0..4).map(|n| folder.join(format!("sound-{n}.wav"))).collect();
    let mut ready = false;
    let (mut ticks, mut swinging, mut talking) = (Vec::<Child>::new(), None, None);
    let (mut turn, mut no_player, mut no_voice) = (0, false, false);
    // What the natural voice is reading.
    let mut spoken: Option<(String, Instant)> = None;
    loop {
        // Looks after what is playing about ten times a second, and sleeps when nothing is.
        let busy = !ticks.is_empty() || swinging.is_some() || talking.is_some();
        let sound = if busy {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(sound) => Some(sound),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(sound) => Some(sound),
                Err(_) => break,
            }
        };
        ticks.retain_mut(|c| !done(c));
        if swinging.as_mut().is_some_and(done) {
            swinging = None;
        }
        if let Some(end) = talking.as_mut().and_then(|child: &mut Child| child.try_wait().transpose()) {
            let failed = !end.is_ok_and(|end| end.success());
            talking = None;
            // The natural voice started and then could not speak. The other one says it.
            if let Some((text, _)) = spoken.take().filter(|(_, since)| failed && since.elapsed() < Duration::from_secs(4)) {
                talking = run(&VOICES, &text);
                if talking.is_none() && !no_voice {
                    no_voice = true;
                    problem("The natural voice could not speak, and there is no other (spd-say or espeak-ng). Run get-speech.sh from the DeskPilot folder to repair it.".into());
                }
            }
        }
        if talking.is_none() && HUSH.load(Ordering::Acquire) {
            HUSH.store(false, Ordering::Release);
        }
        if !ready && matches!(sound, Some(Sound::Click | Sound::Swing)) {
            ready = true;
            for (n, file) in files.iter().enumerate() {
                let samples = if n == 0 { click() } else { swing(n - 1) };
                let _ = deskpilot_app_core::file::write(file, &wav(&samples));
            }
        }
        let mut play = |n: usize| {
            let child = run(&PLAYERS, &files[n].to_string_lossy());
            if child.is_none() && !no_player {
                no_player = true;
                problem("No program for sounds was found (paplay, pw-play or aplay), so clicks stay silent.".into());
            }
            child
        };
        match sound {
            // Several clicks in a row may overlap, but never pile up.
            Some(Sound::Click) if ticks.len() < 4 => ticks.extend(play(0)),
            Some(Sound::Swing) => {
                end(&mut swinging);
                turn += 1;
                swinging = play(1 + turn % 3);
            }
            Some(Sound::Say(text)) => {
                end(&mut talking);
                HUSH.store(true, Ordering::Release);
                talking = natural(&text);
                spoken = talking.is_some().then(|| (text.clone(), Instant::now()));
                if talking.is_none() {
                    talking = run(&VOICES, &text);
                }
                if talking.is_none() {
                    HUSH.store(false, Ordering::Release);
                    if !no_voice {
                        no_voice = true;
                        problem("No program for speech was found (spd-say or espeak-ng), so answers are not read aloud.".into());
                    }
                }
            }
            Some(Sound::Quiet) if talking.is_some() => {
                // The speech service goes on without the small program that asked it.
                let _ = Command::new("spd-say").arg("--cancel").stderr(Stdio::null()).status();
                end(&mut talking);
                HUSH.store(false, Ordering::Release);
            }
            _ => {}
        }
    }
    end(&mut swinging);
    end(&mut talking);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sounds_are_short_soft_and_start_and_end_in_silence() {
        let tick = click();
        let loudest = |s: &[i16]| s.iter().map(|v| i32::from(*v).abs()).max().unwrap();
        assert_eq!(tick.len(), 4410);
        assert!((4000..18_000).contains(&loudest(&tick)) && loudest(&tick[1103..]) == 0);
        for which in 0..3 {
            let hum = swing(which);
            assert_eq!(hum.len(), 22_050);
            assert!((3000..6500).contains(&loudest(&hum)), "{which}: {}", loudest(&hum));
            assert!(hum[0].abs() < 50 && hum[22_049].abs() < 50);
        }
        let file = wav(&tick);
        assert_eq!((file.len(), &file[..4], &file[36..40]), (44 + 8820, &b"RIFF"[..], &b"data"[..]));
    }
}
