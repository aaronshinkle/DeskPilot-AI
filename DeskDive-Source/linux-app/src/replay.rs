//! A small picture of the screen about once a second while a task runs, to look at it again in the
//! history. They stay on this computer. Password managers are grey in them, and the pill is not in
//! them, because they are taken the same way as the AI's own pictures.
use crate::journal::now;
use deskdive::desktop::{CaptureRequest, DesktopBackend, PointerState};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Replays of so many runs are kept.
pub const KEPT: usize = 20;

/// The name of a new folder: the date and the time to the millisecond.
pub fn new_folder(all: &Path) -> PathBuf {
    let now = now();
    let digits: String = format!("{}{}", now.date, now.time).chars().filter(char::is_ascii_digit).collect();
    all.join(format!("{}-{}-{}-linux", &digits[..8], &digits[8..14], &digits[14..]))
}

fn ours(name: &str) -> bool {
    let parts: Vec<_> = name.split('-').collect();
    let number = |n: usize, long: usize| parts[n].len() == long && parts[n].bytes().all(|b| b.is_ascii_digit());
    parts.len() == 4 && number(0, 8) && number(1, 6) && number(2, 3) && parts[3] == "linux"
}

pub fn picture(folder: &Path, n: usize) -> PathBuf {
    folder.join(format!("{n:05}.jpg"))
}

/// How many pictures there are, counted from 1 without a gap.
pub fn count(folder: &Path) -> usize {
    (1..).take_while(|&n| picture(folder, n).is_file()).count()
}

/// Takes pictures until it is dropped with the engine. A picture that fails is left out.
pub async fn record(desk: Arc<dyn DesktopBackend>, folder: PathBuf) -> Option<()> {
    fs::create_dir_all(&folder).ok()?;
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut n = 1;
    loop {
        every.tick().await;
        let request = CaptureRequest { monitor_id: None, max_size: Some((1280, 1280)) };
        let Ok(seen) = desk.observe_passive(request).await else { continue };
        let file = picture(&folder, n);
        let saved = tokio::task::spawn_blocking(move || {
            let (width, height) = seen.frame.dimensions();
            let rgb: Vec<u8> = seen.frame.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let at = seen.pointer.as_ref().map(|p| place(p, (width, height)));
            let jpeg = crate::teach::encode_frame_jpeg(&rgb, width, height, at)?;
            fs::write(file, jpeg).ok()
        });
        if matches!(saved.await, Ok(Some(()))) {
            n += 1;
        }
    }
}

/// Where the pointer is in a picture of this size.
fn place(pointer: &PointerState, (width, height): (u32, u32)) -> (i32, i32) {
    let on = |part: f64, long: u32| (part * f64::from(long)) as i32;
    (on(pointer.point.x, width), on(pointer.point.y, height))
}

/// Deletes the replays that no listed run needs any more. Only folders with a name of ours that
/// hold nothing but our pictures.
pub fn clean(all: &Path, keep: &[PathBuf]) {
    for entry in fs::read_dir(all).into_iter().flatten().flatten() {
        let folder = entry.path();
        let real = entry.file_type().is_ok_and(|t| t.is_dir());
        if !real || !ours(&entry.file_name().to_string_lossy()) || keep.contains(&folder) {
            continue;
        }
        let files: Vec<_> = fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).collect();
        if files.len() != count(&folder) {
            continue;
        }
        for file in files {
            let _ = fs::remove_file(file);
        }
        // Only works when it is empty.
        let _ = fs::remove_dir(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_old_pictures_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str, files: &[&str]| {
            let folder = dir.path().join(name);
            fs::create_dir(&folder).unwrap();
            for file in files {
                fs::write(folder.join(file), "x").unwrap();
            }
            folder
        };
        let kept = make("20261222-101500-001-linux", &["00001.jpg"]);
        let old = make("20261222-101400-001-linux", &["00001.jpg", "00002.jpg"]);
        let mixed = make("20261222-101300-001-linux", &["00001.jpg", "notes.txt"]);
        let other = make("holiday", &["00001.jpg"]);
        let windows = make("20261222-101200-1234567-0123456789abcdef0123456789abcdef", &["00001.jpg"]);
        assert_eq!(count(&old), 2);
        clean(dir.path(), &[kept.clone()]);
        assert!(!old.exists());
        assert!([kept, mixed, other, windows].iter().all(|f| f.exists()));
        let new = new_folder(dir.path());
        assert!(ours(&new.file_name().unwrap().to_string_lossy()), "{new:?}");
    }
}
