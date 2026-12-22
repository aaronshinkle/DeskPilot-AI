//! The saved window settings and history. Same file format as DeskPilot AI 0.6.7 and 0.7.0.
use crate::{
    catalog, file,
    stats::{number, text as field},
    text::{preset_label, slug},
};
use serde_json::{Map, Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const MAX_PROMPTS: usize = 20;
pub const MAX_PRESETS: usize = 24;
pub const MAX_MODELS: usize = 15;
pub const MAX_RUNS: usize = 60;
pub const MAX_SKILLS: usize = 20;
pub const MAX_NOTE: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunEntry {
    pub at: String,
    pub prompt: String,
    pub result: String,
    pub duration: String,
    pub summary: String,
    pub last: String,
    pub model: String,
    pub replay: String,
    pub steps: Vec<String>,
    pub voice: bool,
    /// Rounds of one repeated task share this. Runtime only, not saved.
    pub series: String,
    pub clicks: Option<i64>,
    pub landed: Option<i64>,
    pub cost: Option<f64>,
    pub frames: i64,
}

#[derive(Debug, Default)]
pub struct State {
    /// Everything in the file, including settings this version does not know.
    pub data: Map<String, Value>,
    pub prompts: Vec<String>,
    pub models: Vec<String>,
    /// Label, prompt.
    pub presets: Vec<(String, String)>,
    pub rules: String,
    /// Name, steps.
    pub skills: Vec<(String, String)>,
    pub runs: Vec<RunEntry>,
    /// Something the user should be told about loading.
    pub note: String,
}

/// Where the window keeps its settings on this system.
pub fn default_path() -> Option<PathBuf> {
    let var = |k| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let dir = if cfg!(windows) {
        var("LOCALAPPDATA")?.join("DeskPilotAI")
    } else {
        var("XDG_DATA_HOME")
            .or_else(|| Some(var("HOME")?.join(".local/share")))?
            .join("deskpilot-ai")
    };
    Some(dir.join("gui-state.json"))
}

impl State {
    /// A damaged file is kept beside the new one under another name, never thrown away.
    /// Err only when the file is there but cannot be read; saving then would lose it.
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut s = Self::default();
        match fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(bytes) => {
                let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
                match serde_json::from_slice(body) {
                    Ok(Value::Object(data)) => s.data = data,
                    _ => s.note = set_aside(path)?,
                }
            }
        }
        s.unpack();
        Ok(s)
    }
    pub fn get(&self, key: &str, other: &str) -> String {
        match self.data.get(key).and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.into(),
            _ => other.into(),
        }
    }
    pub fn flag(&self, key: &str, other: bool) -> bool {
        self.data.get(key).and_then(Value::as_bool).unwrap_or(other)
    }
    fn items(&self, key: &str) -> &[Value] {
        self.data
            .get(key)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
    fn unpack(&mut self) {
        let mut prompts: Vec<String> = vec![];
        for p in self.items("promptHistory").iter().filter_map(Value::as_str) {
            if !p.trim().is_empty()
                && prompts.len() < MAX_PROMPTS
                && !prompts.iter().any(|q| q == p)
            {
                prompts.push(p.into());
            }
        }
        let mut models: Vec<String> = vec![];
        for m in self
            .items("customModels")
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
        {
            if slug(m) && models.len() < MAX_MODELS && !models.iter().any(|q| q == m) {
                models.push(m.into());
            }
        }
        // An emptied list stays empty; only a first start gets the examples.
        let presets = if self.data.contains_key("presets") {
            self.items("presets")
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|d| {
                    let (label, prompt) = (field(d, "label"), field(d, "prompt"));
                    let (label, prompt) = (label.trim(), prompt.trim());
                    (!prompt.is_empty()).then(|| {
                        let label = if label.is_empty() {
                            preset_label(prompt)
                        } else {
                            label.into()
                        };
                        (label, prompt.into())
                    })
                })
                .take(MAX_PRESETS)
                .collect()
        } else {
            catalog::PRESETS
                .iter()
                .map(|(l, p)| (l.to_string(), p.to_string()))
                .collect()
        };
        let whole = |d: &Map<String, Value>, k: &str| number(d, k).map(|n| n as i64);
        let runs = self
            .items("runHistory")
            .iter()
            .filter_map(Value::as_object)
            .filter(|d| !field(d, "prompt").trim().is_empty())
            .take(MAX_RUNS)
            .map(|d| RunEntry {
                at: field(d, "at"),
                prompt: field(d, "prompt"),
                result: field(d, "result"),
                duration: field(d, "duration"),
                summary: field(d, "summary"),
                last: field(d, "last"),
                model: field(d, "model"),
                replay: field(d, "replay"),
                steps: d
                    .get("steps")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(Into::into))
                    .collect(),
                voice: d.get("voice").and_then(Value::as_bool).unwrap_or(false),
                series: String::new(),
                clicks: whole(d, "clicks"),
                landed: whole(d, "landed"),
                cost: number(d, "cost"),
                frames: whole(d, "frames").unwrap_or(0),
            })
            .collect();
        let rules = field(&self.data, "instructions").trim().to_owned();
        let skills: Vec<(String, String)> = self
            .items("skills")
            .iter()
            .filter_map(Value::as_object)
            .filter_map(|d| {
                let n = field(d, "name").trim().to_owned();
                let t = field(d, "steps").trim().to_owned();
                (!n.is_empty() && !t.is_empty()).then_some((n, t))
            })
            .take(MAX_SKILLS)
            .collect();
        (
            self.prompts,
            self.models,
            self.presets,
            self.rules,
            self.skills,
            self.runs,
        ) = (prompts, models, presets, rules, skills, runs);
    }
    /// `now` is the local time as text, such as `2026-12-21T19:30:00-06:00`.
    pub fn save(&mut self, path: &Path, now: &str) -> io::Result<()> {
        let presets: Vec<_> = self
            .presets
            .iter()
            .map(|(l, p)| json!({"label": l, "prompt": p}))
            .collect();
        let runs: Vec<_> = self
            .runs
            .iter()
            .map(|r| {
                json!({"at": r.at, "prompt": r.prompt, "result": r.result, "duration": r.duration, "summary": r.summary,
                    "last": r.last, "steps": r.steps, "model": r.model, "voice": r.voice, "clicks": r.clicks,
                    "landed": r.landed, "cost": r.cost, "replay": r.replay, "frames": r.frames})
            })
            .collect();
        let skills: Vec<_> = self
            .skills
            .iter()
            .map(|(n, t)| json!({"name": n, "steps": t}))
            .collect();
        for (k, v) in [
            ("version", json!(1)),
            ("savedAt", json!(now)),
            ("promptHistory", json!(self.prompts)),
            ("customModels", json!(self.models)),
            ("presets", json!(presets)),
            ("instructions", json!(self.rules)),
            ("skills", json!(skills)),
            ("runHistory", json!(runs)),
        ] {
            self.data.insert(k.into(), v);
        }
        file::write(path, &serde_json::to_vec(&self.data)?)
    }
}

fn set_aside(path: &Path) -> io::Result<String> {
    for n in 1.. {
        let mut name = path.as_os_str().to_os_string();
        name.push(format!(".corrupt-{n}"));
        let bad = PathBuf::from(name);
        if !bad.exists() {
            fs::rename(path, &bad)?;
            return Ok(format!(
                "The saved settings could not be read. The old file is kept as {}",
                bad.display()
            ));
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(body: &str) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("gui-state.json");
        fs::write(&p, body).unwrap();
        (d, p)
    }
    #[test]
    fn a_first_start_has_the_examples_but_an_emptied_list_stays_empty() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            State::load(&d.path().join("none.json"))
                .unwrap()
                .presets
                .len(),
            4
        );
        let (_d, p) = at(r#"{"presets":[]}"#);
        assert!(State::load(&p).unwrap().presets.is_empty());
    }
    #[test]
    fn unknown_settings_and_history_survive_a_save() {
        let (_d, p) = at(
            "\u{FEFF}{\"theme\":\"light\",\"future\":{\"x\":[1,2]},\"speakReplies\":false,\"runHistory\":[{\"prompt\":\"hi\",\"clicks\":3,\"cost\":0.012,\"voice\":true,\"steps\":[\"a\"]},{\"prompt\":\" \"}]}",
        );
        let mut s = State::load(&p).unwrap();
        assert_eq!(
            (s.runs.len(), s.runs[0].clicks, s.runs[0].landed),
            (1, Some(3), None)
        );
        s.save(&p, "now").unwrap();
        let t = State::load(&p).unwrap();
        assert_eq!(t.runs, s.runs);
        assert_eq!(t.data["future"], json!({"x": [1, 2]}));
        assert_eq!(
            (t.get("theme", "dark"), t.flag("speakReplies", true)),
            ("light".into(), false)
        );
        assert_eq!(t.data["savedAt"], "now");
    }
    #[test]
    fn a_damaged_file_is_kept() {
        let (d, p) = at("{\"theme\":");
        let s = State::load(&p).unwrap();
        assert!(s.note.contains("corrupt-1"));
        assert_eq!(
            fs::read_to_string(d.path().join("gui-state.json.corrupt-1")).unwrap(),
            "{\"theme\":"
        );
        assert!(!p.exists());
    }
    #[test]
    fn a_file_that_cannot_be_read_is_an_error_not_a_fresh_start() {
        let d = tempfile::tempdir().unwrap();
        assert!(State::load(d.path()).is_err());
    }
    #[test]
    fn lists_have_limits_and_no_repeats() {
        let many: Vec<_> = (0..40).map(|n| format!("p{}", n / 2)).collect();
        let runs: Vec<_> = (0..70)
            .map(|n| json!({"prompt": format!("r{n}")}))
            .collect();
        let (_d, p) = at(&json!({"promptHistory": many, "runHistory": runs, "customModels": ["a/b", " a/b ", "bad name"]}).to_string());
        let s = State::load(&p).unwrap();
        assert_eq!(
            (s.prompts.len(), s.runs.len(), s.models),
            (20, MAX_RUNS, vec!["a/b".to_string()])
        );
    }
    /// Set DP_STATE to a copy of a real settings file to check nothing in it changes. Prints counts only.
    #[test]
    fn a_real_file_survives() {
        let Some(from) = std::env::var_os("DP_STATE") else {
            return;
        };
        let before: Value = serde_json::from_slice(&fs::read(&from).unwrap()).unwrap();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        let mut s = State::load(Path::new(&from)).unwrap();
        s.save(&p, before["savedAt"].as_str().unwrap()).unwrap();
        let after: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        let differs: Vec<_> = before
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, v)| after[k.as_str()] != **v)
            .map(|(k, _)| k.clone())
            .collect();
        println!(
            "{} runs, {} presets, {} prompts",
            s.runs.len(),
            s.presets.len(),
            s.prompts.len()
        );
        assert!(differs.is_empty(), "changed: {differs:?}");
    }

    #[test]
    fn rules_and_skills_roundtrip_preserving_unknown_fields() {
        let (_d, p) = at(r#"{"theme":"dark","extraFlag":42,"instructions":"  Be concise.  ","skills":[{"name":"Inbox","steps":"Check mail"},{"name":"","steps":"ignored"}]}"#);
        let mut s = State::load(&p).unwrap();
        assert_eq!(s.rules, "Be concise.");
        assert_eq!(s.skills, vec![("Inbox".into(), "Check mail".into())]);
        s.skills.push(("Weather".into(), "Check radar".into()));
        s.save(&p, "now").unwrap();
        let t = State::load(&p).unwrap();
        assert_eq!(t.rules, "Be concise.");
        assert_eq!(t.skills.len(), 2);
        assert_eq!(t.data["extraFlag"], json!(42));
    }
}
