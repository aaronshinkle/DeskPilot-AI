//! Teach: one question with pictures to the configured AI. Blocks its caller; never beside a second one.
use deskdive::{
    config::{AppConfig, EnvFileStore},
    models::DescribePart,
    telemetry::JsonlLedger,
};
use serde_json::{Value, json};
use std::{ffi::c_char, path::PathBuf, sync::Mutex};
use tokio::sync::watch;

static ANSWER: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static CANCEL: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);

fn say(value: Value) {
    *ANSWER.lock().unwrap_or_else(|p| p.into_inner()) = value.to_string().into_bytes();
}

fn parts(json: &str) -> Option<Vec<DescribePart>> {
    let list: Value = serde_json::from_str(json).ok()?;
    list.as_array()?
        .iter()
        .map(|part| {
            if let Some(text) = part["text"].as_str() {
                Some(DescribePart::Text(text.into()))
            } else {
                Some(DescribePart::Jpeg(part["jpeg"].as_str()?.into()))
            }
        })
        .collect()
}

fn ask(
    path: PathBuf,
    parts: Vec<DescribePart>,
    mut stop: watch::Receiver<bool>,
) -> crate::Result<Value> {
    let source = std::fs::read_to_string(&path).map_err(|_| "config unavailable")?;
    let mut app = AppConfig::from_toml_str(&source).map_err(|_| "invalid config")?;
    let root = path.parent().ok_or("config directory")?;
    let ledger =
        std::sync::Arc::new(JsonlLedger::new(root.join("telemetry")).map_err(|_| "telemetry")?);
    let store = EnvFileStore::new(root.join("env"));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "runtime")?;
    rt.block_on(async {
        tokio::select! {
            _ = stop.changed() => Err("cancelled".into()),
            r = async {
                let _codex = crate::codex::wire(&mut app, root, &crate::codex::told()).await?;
                deskdive::embedded::describe(&app, &store, ledger, parts).await.map_err(|e| e.to_string())
            } => {
                let (text, cost) = r?;
                Ok(json!({"text":text,"micro_usd":cost}))
            }
        }
    })
}

/// Input is a JSON list of {"text"} and {"jpeg": base64}. The result waits in dp_describe_text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dp_describe(path: *const c_char, list: *const c_char) -> i32 {
    crate::protect(|| {
        let (Some(path), Some(list)) = (unsafe { crate::string(path) }, unsafe {
            crate::string(list)
        }) else {
            say(json!({"error":"invalid request"}));
            return 0;
        };
        let (send, stop) = watch::channel(false);
        {
            let mut slot = CANCEL.lock().unwrap_or_else(|p| p.into_inner());
            if slot.is_some() {
                // The answer to the other question comes later and takes the place of this.
                say(json!({"error":"another question is still open"}));
                return 0;
            }
            *slot = Some(send);
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ask(path.into(), parts(&list).ok_or("invalid request")?, stop)
        }))
        .unwrap_or_else(|_| Err("engine panic".into()));
        CANCEL.lock().unwrap_or_else(|p| p.into_inner()).take();
        let ok = result.is_ok();
        let value = result.unwrap_or_else(|error| json!({"error":error}));
        say(value);
        i32::from(ok)
    })
}

/// Copies the last result as UTF-8 and returns its size, also when the buffer is too small.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dp_describe_text(buffer: *mut u8, size: i32) -> i32 {
    crate::protect(|| {
        let answer = ANSWER.lock().unwrap_or_else(|p| p.into_inner());
        if !buffer.is_null() && size as usize >= answer.len() && size > 0 {
            unsafe { std::ptr::copy_nonoverlapping(answer.as_ptr(), buffer, answer.len()) };
        }
        answer.len() as i32
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn dp_describe_cancel() {
    if let Some(stop) = CANCEL.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        let _ = stop.send(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_question_never_shows_the_answer_before_it() {
        let read = || String::from_utf8(ANSWER.lock().unwrap().clone()).unwrap();
        say(json!({"text":"an old lesson"}));
        assert_eq!(unsafe { dp_describe(std::ptr::null(), std::ptr::null()) }, 0);
        assert!(read().contains("invalid request"), "{}", read());
        say(json!({"text":"an old lesson"}));
        assert_eq!(unsafe { dp_describe(c"nowhere".as_ptr(), c"no list".as_ptr()) }, 0);
        assert!(read().contains("error") && !read().contains("lesson"), "{}", read());
        // While another question is open.
        *CANCEL.lock().unwrap() = Some(watch::channel(false).0);
        assert_eq!(unsafe { dp_describe(c"nowhere".as_ptr(), c"[]".as_ptr()) }, 0);
        CANCEL.lock().unwrap().take();
        assert!(read().contains("still open"), "{}", read());
    }
}
