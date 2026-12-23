//! In-process loudness history. No PCM is retained or sent to the GUI.
use std::sync::{
    OnceLock,
    atomic::{AtomicU32, Ordering},
};
static LEVEL: AtomicU32 = AtomicU32::new(0);
static MODE: OnceLock<String> = OnceLock::new();
static CLICK: tokio::sync::Notify = tokio::sync::Notify::const_new();
static SWING: tokio::sync::Notify = tokio::sync::Notify::const_new();
// Exactly one embedded runtime owns this lease. Drop only after runtime shutdown.
static EMBEDDED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub struct ModeLease(());
impl ModeLease {
    pub fn acquire(voice: bool) -> Option<Self> {
        EMBEDDED
            .compare_exchange(
                0,
                if voice { 2 } else { 1 },
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .ok()?;
        clear();
        Some(Self(()))
    }
}
impl Drop for ModeLease {
    fn drop(&mut self) {
        clear();
        EMBEDDED.store(0, Ordering::Release);
    }
}
pub fn embedded() -> bool {
    EMBEDDED.load(Ordering::Acquire) != 0
}
fn mode() -> &'static str {
    match EMBEDDED.load(Ordering::Acquire) {
        1 => return "text",
        2 => return "voice",
        _ => {}
    }
    MODE.get_or_init(|| std::env::var("DESKPILOT_HUD").unwrap_or_default())
}
pub fn voice() -> bool {
    mode() == "voice"
}
pub fn unified() -> bool {
    matches!(mode(), "voice" | "text")
}
/// The model has just clicked, for a window that plays a sound with it.
pub(crate) fn clicked() {
    if unified() {
        CLICK.notify_one();
    }
}
/// Returns at the next click. Clicks in very quick succession count as one.
pub async fn next_click() {
    CLICK.notified().await
}
/// The model has just begun to move the mouse over a distance that is worth a sound.
pub(crate) fn swung(pixels: f64) {
    if unified() && pixels >= 80. {
        SWING.notify_one();
    }
}
/// Returns when the next longer mouse movement begins.
pub async fn next_swing() {
    SWING.notified().await
}
pub fn clear() {
    LEVEL.store(0, Ordering::Relaxed)
}
fn level(pcm: &[i16]) -> u32 {
    let power = pcm.iter().map(|&n| (n as f64).powi(2)).sum::<f64>() / pcm.len().max(1) as f64;
    ((10. * (power / 1073741824.).log10() + 60.) / 4.)
        .round()
        .clamp(0., 15.) as u32
}
pub fn sample(pcm: &[i16]) {
    if voice() {
        LEVEL.store(
            (LEVEL.load(Ordering::Relaxed) << 4) | level(pcm),
            Ordering::Relaxed,
        );
    }
}
pub fn bars() -> [u32; 7] {
    let v = LEVEL.load(Ordering::Relaxed);
    std::array::from_fn(|i| (v >> ((6 - i) * 4)) & 15)
}
#[cfg(test)]
mod tests {
    #[test]
    fn audio_range() {
        assert_eq!(super::level(&[]), 0);
        assert_eq!(super::level(&[0; 320]), 0);
        assert_eq!(super::level(&[i16::MIN; 320]), 15);
        assert!(super::level(&[200; 320]) < super::level(&[2000; 320]));
    }
}
