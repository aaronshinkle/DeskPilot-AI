//! Long text goes in through the clipboard, whose content is put back afterwards.
//! Typing it takes 15 ms a letter.
use std::{
    io,
    ptr::null_mut,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
            GetClipboardFormatNameW, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};
use windows_sys::core::w;

/// Shorter text is typed.
const FROM: usize = 60;

/// Long text, and tables: a spreadsheet puts them into its cells in one go.
pub(super) fn worth(text: &str) -> bool {
    text.contains('\t') || text.chars().count() >= FROM
}
/// Time for the program to fetch the text before the old content returns.
const RETURN_AFTER: Duration = Duration::from_millis(1500);
const MAX_KEPT: usize = 16 << 20;
const TEXT: u32 = 13;
/// Text in other encodings and its language. Windows makes these from `TEXT`.
const MADE_FROM_TEXT: [u32; 3] = [1, 7, 16];

type Content = Vec<(u32, Vec<u8>)>;
struct Kept {
    content: Content,
    /// Our text as it lies on the clipboard. The change counter is no use: it also
    /// moves when the clipboard closes.
    ours: Vec<u8>,
    at: Instant,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// Programs where pasting differs from typing: consoles and other computers' screens.
pub(super) fn suits(program: &str) -> bool {
    let name = program.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    ![
        "windowsterminal",
        "openconsole",
        "conhost",
        "cmd",
        "powershell",
        "pwsh",
        "bash",
        "wsl",
        "mintty",
        "putty",
        "alacritty",
        "kitty",
        "wezterm-gui",
        "mstsc",
        "msrdc",
        "vmware",
        "vmplayer",
        "vmconnect",
        "virtualboxvm",
        "anydesk",
        "teamviewer",
        "parsecd",
    ]
    .contains(&name)
}

struct Open;
impl Open {
    fn new() -> Option<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// Nothing when it holds something that could not be put back, such as a picture or files.
    fn read(&self) -> Option<Content> {
        let (mut content, mut format, mut size) = (Vec::new(), 0, 0);
        loop {
            format = unsafe { EnumClipboardFormats(format) };
            match format {
                0 => return Some(content),
                f if MADE_FROM_TEXT.contains(&f) => {}
                f if f == TEXT || f >= 0xc000 => {
                    if f != TEXT && belongs_to_a_program(f) {
                        continue;
                    }
                    let bytes = unsafe { bytes(GetClipboardData(f)) }?;
                    size += bytes.len();
                    if size > MAX_KEPT {
                        return None;
                    }
                    content.push((f, bytes));
                }
                _ => return None,
            }
        }
    }

    fn write(&self, content: &[(u32, Vec<u8>)]) -> io::Result<()> {
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(io::Error::last_os_error());
            }
            for (format, bytes) in content {
                put(*format, bytes)?;
            }
            // Keeps both our text and the returned content out of the clipboard history.
            let hidden =
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            if hidden != 0 && !content.is_empty() {
                put(hidden, &[0; 4])?;
            }
            Ok(())
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

/// OLE's own entries point into the program that copied and mean nothing once copied.
fn belongs_to_a_program(format: u32) -> bool {
    let mut name = [0u16; 64];
    let length = unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    ["DataObject", "Ole Private Data"].contains(&name.as_str())
}

unsafe fn bytes(memory: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let start = (!memory.is_null()).then(|| GlobalLock(memory))?;
        if start.is_null() {
            return None;
        }
        let copy = std::slice::from_raw_parts(start.cast::<u8>(), GlobalSize(memory)).to_vec();
        GlobalUnlock(memory);
        Some(copy)
    }
}

unsafe fn put(format: u32, bytes: &[u8]) -> io::Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        let start = if memory.is_null() {
            null_mut()
        } else {
            GlobalLock(memory)
        };
        if start.is_null() {
            let error = io::Error::last_os_error();
            if !memory.is_null() {
                GlobalFree(memory);
            }
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), start.cast(), bytes.len());
        GlobalUnlock(memory);
        if SetClipboardData(format, memory).is_null() {
            let error = io::Error::last_os_error();
            GlobalFree(memory);
            return Err(error);
        }
        Ok(())
    }
}

/// Puts the owner's content back, unless something else was copied in the meantime.
fn give_back(kept: &mut Option<Kept>) {
    let Some(old) = kept.as_ref() else {
        return;
    };
    let Some(open) = Open::new() else {
        return;
    };
    if unsafe { bytes(GetClipboardData(TEXT)) }.is_some_and(|now| now.starts_with(&old.ours)) {
        let _ = open.write(&old.content);
    }
    *kept = None;
}

/// Puts `text` on the clipboard and runs `press`. False when typing it is the safer way.
pub(super) fn through_clipboard<E>(
    text: &str,
    press: impl FnOnce() -> Result<(), E>,
) -> Result<bool, E> {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    give_back(&mut kept);
    if kept.is_some() {
        return Ok(false);
    }
    let ours: Vec<u8> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let at = Instant::now();
    {
        let Some(open) = Open::new() else {
            return Ok(false);
        };
        let Some(content) = open.read() else {
            return Ok(false);
        };
        if open.write(&[(TEXT, ours.clone())]).is_err() {
            let _ = open.write(&content);
            return Ok(false);
        }
        *kept = Some(Kept { content, ours, at });
    }
    let pressed = press();
    thread::spawn(move || {
        thread::sleep(RETURN_AFTER);
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_some_and(|kept| kept.at == at) {
            give_back(&mut kept);
        }
    });
    pressed.map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_goes_in_as_one_piece() {
        assert!(worth("Name\tAge\nAnn\t41"));
        assert!(!worth("Ann"));
        assert!(worth(&"a".repeat(60)));
    }

    #[test]
    fn consoles_and_remote_screens_get_typed_text() {
        for (program, pasted) in [
            ("notepad.exe", true),
            ("chrome.exe", true),
            ("Code.exe", true),
            ("WindowsTerminal.exe", false),
            ("cmd.exe", false),
            ("mstsc.exe", false),
        ] {
            assert_eq!(suits(program), pasted, "{program}");
        }
    }

    // Uses the real clipboard: cargo test --lib real_clipboard -- --ignored
    #[test]
    #[ignore]
    fn the_real_clipboard_gets_its_content_back() {
        let read = || Open::new().unwrap().read().unwrap();
        let before = read();
        // Whatever happens below, the owner's content must survive this test.
        struct Restore(Content);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = Open::new().map(|open| open.write(&self.0));
            }
        }
        let _restore = Restore(before.clone());
        let text = "One line\nand \u{1f680} another";
        assert_eq!(
            through_clipboard(text, || {
                let now = read();
                let units: Vec<u16> = now[0]
                    .1
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u16::from_le_bytes(*b))
                    .collect();
                assert_eq!(
                    String::from_utf16_lossy(&units).trim_end_matches('\0'),
                    text.replace('\n', "\r\n")
                );
                Ok::<_, ()>(())
            }),
            Ok(true)
        );
        // A second text at once must not take the first one for the owner's.
        assert_eq!(through_clipboard("second", || Ok::<_, ()>(())), Ok(true));
        thread::sleep(RETURN_AFTER + Duration::from_millis(400));
        let text_of = |content: Content| content.into_iter().find(|(format, _)| *format == TEXT);
        assert_eq!(text_of(read()), text_of(before));
    }
}
