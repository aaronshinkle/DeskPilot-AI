//! Narrow, stateless ABI. The caller owns the buffers for the entire call.
//! Lengths are bytes, except for speech results which index .NET UTF-16 strings.
use crate::{hotkey_action, speech_excerpt, usage, visible_model, Action};
use std::panic::catch_unwind;

#[no_mangle]
pub extern "C" fn dp_abi() -> i32 {
    500
}

unsafe fn text<'a>(ptr: *const u8, len: u32) -> Option<&'a str> {
    if len == 0 {
        return Some("");
    }
    if ptr.is_null() || len > 4_194_304 {
        return None;
    }
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len as usize) }).ok()
}

// A Ready message may acknowledge resume, finish an active turn, or reflect startup.
// Paused and confirmation messages take precedence over trailing completion text.
fn event(line: &str, flags: i32) -> i32 {
    let line = line.trim();
    let starts = |prefix: &str| {
        line.get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            && !line[prefix.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
    };
    if starts("Running") {
        return 1;
    }
    if starts("Paused") {
        return 2;
    }
    if starts("Confirm action") {
        return 3;
    }
    if starts("Ready") {
        if flags & 4 != 0 {
            return 4;
        }
        if flags & 3 != 0 {
            return 5;
        }
        return 0;
    }
    if line
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|s| s.eq_ignore_ascii_case("TASK_COMPLETE"))
    {
        return 6;
    }
    0
}

// The recorder names its frames sequentially, with at least five digits.
// Only seal directories fully accounted for by successful recorder writes.
fn frames(names: &str, expected: i32) -> bool {
    if expected <= 0 || expected > 300_000 {
        return false;
    }
    let mut ids = std::collections::HashSet::new();
    for name in names.split('\n') {
        let Some(id) = name
            .strip_suffix(".jpg")
            .and_then(|s| s.parse::<i32>().ok())
        else {
            return false;
        };
        if id < 1 || id > expected || format!("{id:05}.jpg") != name || !ids.insert(id) {
            return false;
        }
    }
    ids.len() == expected as usize
}

/// # Safety
/// Nonempty buffers must be valid, readable and stable for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn dp_rule(
    op: i32,
    a: *const u8,
    n: u32,
    b: *const u8,
    m: u32,
    flags: i32,
) -> i32 {
    catch_unwind(|| {
        let Some(a) = (unsafe { text(a, n) }) else {
            return -1;
        };
        let Some(b) = (unsafe { text(b, m) }) else {
            return -1;
        };
        match op {
            1 => visible_model(a, Some(b)) as i32,
            2 => speech_excerpt(a).encode_utf16().count() as i32,
            3 => event(a, flags),
            4 => match hotkey_action(flags & 1 != 0, flags & 2 != 0, flags & 4 != 0) {
                Action::EmergencyStop => 1,
                Action::StartVoice => 2,
                Action::Idle => 0,
            },
            5 => frames(a, flags) as i32,
            _ => -1,
        }
    })
    .unwrap_or(-1)
}

/// # Safety
/// The input must point to n readable bytes of a UTF-8 JSON request.
/// Negative sentinel values distinguish unavailable cost, missing prices and ABI failure.
#[no_mangle]
pub unsafe extern "C" fn dp_cost(a: *const u8, n: u32) -> f64 {
    catch_unwind(|| match unsafe { text(a, n) } {
        Some(s) => usage::scan(s).unwrap_or(-1.),
        None => -3.,
    })
    .unwrap_or(-3.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns() {
        for (s, f, result) in [
            ("Ready", 0, 0),
            ("Running...", 0, 1),
            ("Paused (you have control)", 1, 2),
            ("Confirm action", 1, 3),
            ("Ready", 5, 4),
            ("Ready", 1, 5),
            ("TASK_COMPLETE", 1, 6),
            ("Ready", 2, 5),
            ("ReadyToRun", 1, 0),
            ("another_TASK_COMPLETE", 0, 0),
            ("☀", 1, 0),
        ] {
            assert_eq!(event(s, f), result)
        }
    }
    #[test]
    fn ownership() {
        assert!(frames("00002.jpg\n00001.jpg", 2));
        for s in [
            "00001.jpg\nfamily.jpg",
            "00001.jpg\n00001.jpg",
            "00001.jpg\n00003.jpg",
            "../00001.jpg\n00002.jpg",
            "",
        ] {
            assert!(!frames(s, 2))
        }
    }
    #[test]
    fn rejects_bad_buffer() {
        unsafe {
            assert_eq!(dp_rule(1, std::ptr::null(), 1, std::ptr::null(), 0, 0), -1);
            assert_eq!(dp_rule(2, [255].as_ptr(), 1, std::ptr::null(), 0, 0), -1);
            assert_eq!(dp_cost(std::ptr::null(), 5000000), -3.);
        }
    }
    #[test]
    fn hotkey_matrix() {
        for flags in 0..8 {
            let r = unsafe { dp_rule(4, std::ptr::null(), 0, std::ptr::null(), 0, flags) };
            assert_eq!(
                r,
                if flags & 1 != 0 {
                    1
                } else if flags == 2 {
                    2
                } else {
                    0
                }
            );
        }
    }
}

/// # Safety
/// Request and response must be nonoverlapping buffers valid for n and capacity bytes.
/// Returns the UTF-8 result length, zero if unavailable, or a negative error.
#[no_mangle]
pub unsafe extern "C" fn dp_history(a: *const u8, n: u32, out: *mut u8, capacity: u32) -> i32 {
    catch_unwind(|| {
        let Some(request) = (unsafe { text(a, n) }) else {
            return -1;
        };
        let Some(result) = usage::history(request) else {
            return 0;
        };
        if out.is_null() || result.len() > capacity as usize {
            return -1;
        }
        unsafe { std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len()) }
        result.len() as i32
    })
    .unwrap_or(-1)
}
