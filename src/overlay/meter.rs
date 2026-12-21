//! In-process loudness history. No PCM is retained or sent to the GUI.
use std::sync::{OnceLock,atomic::{AtomicU32,Ordering}};
static LEVEL: AtomicU32 = AtomicU32::new(0);
static MODE: OnceLock<String> = OnceLock::new();
fn mode() -> &'static str {
    MODE.get_or_init(||std::env::var("DESKPILOT_HUD").unwrap_or_default())
}
pub fn voice()->bool {mode()=="voice"}
pub fn unified()->bool {matches!(mode(),"voice"|"text")}
pub fn clear(){LEVEL.store(0,Ordering::Relaxed)}
fn level(pcm:&[i16])->u32 {
    let power = pcm.iter().map(|&n|(n as f64).powi(2)).sum::<f64>() / pcm.len().max(1) as f64;
    ((10. * (power / 1073741824.).log10() + 60.) / 4.).round().clamp(0.,15.) as u32
}
pub fn sample(pcm:&[i16]){
    if voice() {
        LEVEL.store((LEVEL.load(Ordering::Relaxed)<<4)|level(pcm),Ordering::Relaxed);
    }
}
pub fn bars()->[u32;7] {
    let v=LEVEL.load(Ordering::Relaxed);
    std::array::from_fn(|i|(v>>((6-i)*4)) & 15)
}
#[cfg(test)]
mod tests{
    #[test] fn audio_range(){
        assert_eq!(super::level(&[]),0);
        assert_eq!(super::level(&[0;320]),0);
        assert_eq!(super::level(&[i16::MIN;320]),15);
        assert!(super::level(&[200;320])<super::level(&[2000;320]));
    }
}
