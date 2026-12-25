//! Films the screen into ~/.config/deskdive/recordings, without sound. ffmpeg does the work: the one of
//! the system, or a copy in the person's own data that needs no administrator.
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant, SystemTime},
};

const KINDS: [&str; 6] = ["mp4", "mkv", "webm", "mov", "avi", "gif"];

fn own() -> PathBuf {
    crate::whisper::data().join("tools/ffmpeg")
}

fn ffmpeg() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let system = std::env::split_paths(&paths).map(|dir| dir.join("ffmpeg"));
    system.chain([own()]).find(|file| file.is_file())
}

/// Gets ffmpeg from the software source of Linux Mint, Ubuntu or Debian into the person's own data.
/// Nothing is installed, so no password is needed. Takes a few seconds.
fn fetch() -> Result<PathBuf, String> {
    let to = own();
    let folder = to.parent().ok_or("No place for ffmpeg.")?;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let work = folder.join(format!("get-{}", std::process::id()));
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let done = (|| {
        let run = |command: &mut Command| command.current_dir(&work).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        let file = || fs::read_dir(&work).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "deb"));
        if !run(Command::new("apt-get").args(["download", "ffmpeg"])) {
            return None;
        }
        if !run(Command::new("dpkg-deb").arg("-x").arg(file()?).arg("out")) {
            return None;
        }
        let new = work.join("out/usr/bin/ffmpeg");
        // It needs libraries that most desktops have. Try it before it is kept.
        run(Command::new(&new).arg("-version")).then(|| fs::rename(&new, &to).ok()).flatten()
    })();
    let _ = fs::remove_dir_all(&work);
    done.map(|()| to).ok_or_else(|| "Screen recording needs ffmpeg, and it could not be downloaded. Install it once with: sudo apt install ffmpeg".into())
}

pub struct Recorder {
    pid: i32,
    input: Option<ChildStdin>,
    /// What ffmpeg had to say, once it has ended.
    ended: Arc<Mutex<Option<String>>>,
    pub since: Instant,
    pub file: PathBuf,
}

impl Recorder {
    /// Takes a moment, and longer the very first time. Call it off the window.
    pub fn start(folder: &Path) -> Result<Self, String> {
        let program = match ffmpeg() {
            Some(program) => program,
            None => fetch()?,
        };
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let name = crate::model::local_time().get(..19).unwrap_or("recording").replace(':', "-").replace('T', "_");
        let file = folder.join(format!("DeskPilot_{name}.mp4"));
        let display = std::env::var("DISPLAY").map_err(|_| "No screen to record.")?;
        let mut command = Command::new(program);
        command
            .args(["-loglevel", "error", "-y", "-f", "x11grab", "-framerate", "15", "-i", &display])
            // Even sizes only, and colors that every player knows.
            .args(["-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "26", "-threads", "2"])
            // Playable even when the computer goes off in the middle.
            .args(["-movflags", "+frag_keyframe+empty_moov"])
            .arg(&file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // Linux ends the film when the thread that started it ends, so this one waits for ffmpeg.
        // Without that, a crash of DeskPilot would leave a film running until the disk is full.
        #[cfg(target_os = "linux")]
        unsafe {
            use std::os::unix::process::CommandExt;
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let ended = Arc::new(Mutex::new(None));
        let (tell, told) = mpsc::channel();
        let end = ended.clone();
        std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                let mut child = match command.spawn() {
                    Ok(child) => child,
                    Err(why) => return drop(tell.send(Err(why.to_string()))),
                };
                let _ = tell.send(Ok((child.id() as i32, child.stdin.take())));
                let mut why = String::new();
                if let Some(mut out) = child.stderr.take() {
                    let _ = out.read_to_string(&mut why);
                }
                // Held while it is reaped, so that nobody signals a number that is free again.
                let mut end = end.lock().unwrap_or_else(|e| e.into_inner());
                let _ = child.wait();
                *end = Some(why);
            })
            .map_err(|e| e.to_string())?;
        let started = told.recv().map_err(|e| e.to_string())?;
        let (pid, input) = started.map_err(|e| format!("Recording could not start: {e}"))?;
        let recorder = Self { pid, input, ended, since: Instant::now(), file };
        std::thread::sleep(Duration::from_millis(700));
        let why = recorder.ended.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(why) = why {
            let _ = fs::remove_file(&recorder.file);
            return Err(format!("Recording could not start: {}", why.lines().next().unwrap_or("ffmpeg ended")));
        }
        Ok(recorder)
    }

    pub fn runs(&self) -> bool {
        // Busy means that it is ending right now.
        self.ended.try_lock().is_ok_and(|ended| ended.is_none())
    }

    /// Finishes the film. Up to three seconds.
    pub fn stop(mut self) -> PathBuf {
        self.end();
        self.file.clone()
    }

    fn end(&mut self) {
        if let Some(mut input) = self.input.take() {
            let _ = input.write_all(b"q");
        }
        let limit = Instant::now() + Duration::from_secs(3);
        let over = || self.ended.try_lock().is_ok_and(|ended| ended.is_some());
        while !over() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(30));
        }
        #[cfg(target_os = "linux")]
        if let Ok(ended) = self.ended.try_lock()
            && ended.is_none()
        {
            unsafe { libc::kill(self.pid, libc::SIGKILL) };
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}

/// The newest film, its size and how many there are.
pub fn latest(folder: &Path) -> Option<(PathBuf, u64, usize)> {
    let films: Vec<(SystemTime, PathBuf, u64)> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| KINDS.iter().any(|kind| x.eq_ignore_ascii_case(kind))))
        .filter_map(|e| {
            let about = e.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((about.modified().ok()?, e.path(), about.len()))
        })
        .collect();
    let count = films.len();
    films.into_iter().max().map(|(_, file, size)| (file, size, count))
}

/// To the trash, never for good.
pub fn recycle(file: &Path) -> Result<(), String> {
    let done = Command::new("gio").arg("trash").arg(file).output().map_err(|e| e.to_string())?;
    if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()) }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.2} GB", b as f64 / 1_073_741_824.0),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / 1_048_576.0),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_film_is_found_and_other_files_are_not() {
        let folder = tempfile::tempdir().unwrap();
        assert!(latest(folder.path()).is_none() && latest(&folder.path().join("none")).is_none());
        fs::write(folder.path().join("notes.txt"), "x").unwrap();
        fs::write(folder.path().join("a.mp4"), "xx").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(folder.path().join("b.MKV"), "xxx").unwrap();
        let (file, bytes, count) = latest(folder.path()).unwrap();
        assert_eq!((file.file_name().unwrap().to_str().unwrap(), bytes, count), ("b.MKV", 3, 2));
        assert_eq!((size(3), size(5 << 20)), ("1 KB".into(), "5.0 MB".into()));
    }

    /// By hand, on a hidden desktop. Films two seconds.
    #[test]
    #[ignore = "needs a screen and ffmpeg"]
    fn a_real_screen_is_filmed() {
        let folder = std::env::var("DESKPILOT_TRY_FILM").unwrap();
        let recorder = Recorder::start(Path::new(&folder)).unwrap();
        println!("films");
        std::thread::sleep(Duration::from_secs(2));
        let file = recorder.stop();
        println!("{file:?} {}", size(fs::metadata(&file).unwrap().len()));
    }
}
