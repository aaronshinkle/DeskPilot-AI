//! The volume of Windows, as the volume keys change it, but by an exact amount.

use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
};

use crate::desktop::Media;

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: COM is initialized on this thread by `set`. All objects stay on it.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

fn change(media: Media, only_ask: bool) -> windows::core::Result<bool> {
    let volume = endpoint()?;
    if only_ask {
        return Ok(true);
    }
    // SAFETY: Plain calls on a live interface. No event context is passed.
    unsafe {
        let level = match media {
            Media::Mute(mute) => {
                volume.SetMute(mute, std::ptr::null())?;
                return Ok(true);
            }
            Media::Louder(by) => volume.GetMasterVolumeLevelScalar()? + f32::from(by) / 100.0,
            Media::Level(level) => f32::from(level) / 100.0,
            Media::Pause | Media::Play => return Ok(false),
        };
        volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null())?;
        // Louder, but still muted, would look as if nothing had happened.
        if !matches!(media, Media::Louder(..0)) {
            volume.SetMute(false, std::ptr::null())?;
        }
    }
    Ok(true)
}

pub(super) fn set(media: Media, only_ask: bool) -> windows::core::Result<bool> {
    // SAFETY: Balanced below, and only if it succeeded. Another mode on this thread works as well.
    let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let done = change(media, only_ask);
    if ours {
        // SAFETY: See above. `change` has dropped its interfaces.
        unsafe { CoUninitialize() };
    }
    done
}

/// Turns the volume of this PC down a little and back.
#[test]
#[ignore = "changes the volume for a moment"]
fn the_volume_changes_and_comes_back() {
    // SAFETY: As in `set`.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let volume = endpoint().unwrap();
    // SAFETY: Plain reads.
    let now = || unsafe { (volume.GetMasterVolumeLevelScalar().unwrap(), volume.GetMute().unwrap().as_bool()) };
    let (level, muted) = now();
    let to = if level > 0.5 { 40 } else { 60 };
    assert!(set(Media::Level(to), false).unwrap());
    let there = now();
    assert!(set(Media::Louder(-10), false).unwrap());
    let less = now();
    assert!(set(Media::Mute(true), false).unwrap());
    let silent = now();
    assert!(set(Media::Louder(10), false).unwrap());
    let back = now();
    // SAFETY: Puts back what was there.
    unsafe {
        volume.SetMasterVolumeLevelScalar(level, std::ptr::null()).unwrap();
        volume.SetMute(muted, std::ptr::null()).unwrap();
    }
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    assert!(near(there.0, f32::from(to) / 100.0) && !there.1, "{there:?}");
    assert!(near(less.0, there.0 - 0.1), "{less:?}");
    assert!(silent.1 && !back.1 && near(back.0, there.0), "{silent:?} {back:?}");
}
