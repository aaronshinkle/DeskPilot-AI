//! Which AIs this computer can use already. Programs are only looked for, never started, and keys
//! are never read: only their names. Found.cs does the same on Windows.
use deskpilot_app_core::{catalog, text::slug};
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, time::Duration};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Codex, which has the ChatGPT sign-in.
    pub codex: bool,
    /// Ollama answers.
    pub ollama: bool,
    /// Its models that can see pictures and use tools. Without both, a model cannot work here.
    pub models: Vec<String>,
    pub claude: bool,
}

impl Found {
    /// Whether this service could be used right now.
    pub fn ready(&self, service: &catalog::Service, keys: &HashMap<String, bool>) -> bool {
        match service.id {
            catalog::CHATGPT => self.codex,
            catalog::OLLAMA => !self.models.is_empty(),
            id => keys.get(id).copied().unwrap_or(false),
        }
    }

    /// The model to begin with at this service.
    pub fn first(&self, service: &catalog::Service) -> String {
        match self.models.first() {
            Some(model) if service.id == catalog::OLLAMA => model.clone(),
            _ => service.default.into(),
        }
    }

    /// One line for the console. Empty: nothing was found.
    pub fn text(&self, keys: &HashMap<String, bool>) -> String {
        let mut parts: Vec<String> = catalog::SERVICES
            .iter()
            .filter(|s| self.ready(s, keys))
            .map(|s| match s.id {
                catalog::CHATGPT => "Codex (your ChatGPT plan)".into(),
                catalog::OLLAMA => format!("Ollama with {}", self.first(s)),
                _ => format!("a key for {}", s.label),
            })
            .collect();
        if self.claude && !keys.get("anthropic").copied().unwrap_or(false) {
            parts.push("Claude Code (needs an Anthropic key)".into());
        }
        if parts.is_empty() { String::new() } else { format!("Found on this computer: {}.", parts.join(", ")) }
    }

    /// What the API Keys window says about a service that needs no key.
    pub fn state(&self, service: &catalog::Service) -> &'static str {
        match (service.id, self.codex, self.ollama, self.models.is_empty()) {
            (catalog::CHATGPT, true, ..) | (catalog::OLLAMA, _, _, false) => "Found, no key needed",
            (catalog::CHATGPT, false, ..) => "Codex was not found",
            (_, _, true, _) => "Runs, but has no model that can see pictures",
            _ => "Not running",
        }
    }
}

/// Where people's own programs are, besides the folders in PATH. A program that is started from the
/// menu often does not know the ones that a terminal knows.
fn program(name: &str) -> Option<PathBuf> {
    if cfg!(test) || cfg!(windows) {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let own = [".local/bin", ".npm-global/bin", ".npm/bin", ".bun/bin", ".volta/bin", ".cargo/bin", "bin"];
    let mut folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    if let Some(home) = home {
        folders.extend(own.iter().map(|dir| home.join(dir)));
        // Each version of Node has its own folder there. The newest goes first.
        let mut nodes: Vec<_> = std::fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        nodes.sort_by_key(|p| std::cmp::Reverse(version(&p.file_name().unwrap_or_default().to_string_lossy())));
        folders.extend(nodes.into_iter().map(|p| p.join("bin")));
    }
    folders.extend(["/usr/local/bin", "/opt/homebrew/bin", "/home/linuxbrew/.linuxbrew/bin", "/snap/bin"].map(Into::into));
    folders.into_iter().filter(|dir| dir.is_absolute()).map(|dir| dir.join(name)).find(|file| runs(file))
}

/// "v22.9.0" as numbers.
fn version(name: &str) -> Vec<u32> {
    name.trim_start_matches('v').split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

#[cfg(unix)]
fn runs(file: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn runs(file: &std::path::Path) -> bool {
    file.is_file()
}

/// The Codex program, which the person installed and signed in to.
pub fn codex() -> Option<PathBuf> {
    program("codex")
}

/// Ollama on this computer: does it answer, and which of its models fit.
async fn ollama(address: &str) -> (bool, Vec<String>) {
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).redirect(reqwest::redirect::Policy::none());
    let Ok(client) = client.build() else { return (false, vec![]) };
    let list = async { client.get(format!("{address}/api/tags")).send().await.ok()?.json::<Value>().await.ok() };
    let Some(list) = list.await else { return (false, vec![]) };
    let names = list["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).filter(|n| slug(n));
    let mut fit = vec![];
    for name in names.take(30) {
        let one = async { client.post(format!("{address}/api/show")).json(&json!({"model":name})).send().await.ok()?.json::<Value>().await.ok() };
        let can = one.await.unwrap_or_default();
        let can = |what: &str| can["capabilities"].as_array().is_some_and(|c| c.iter().any(|c| c == what));
        if can("vision") && can("tools") {
            fit.push(name.to_owned());
        }
    }
    (true, fit)
}

/// Takes up to two seconds for each answer of Ollama, so not on the window's own thread.
pub fn look() -> Found {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let address = catalog::service(catalog::OLLAMA).map_or("", |s| s.endpoint);
    let (ollama, models) = rt.map_or((false, vec![]), |rt| rt.block_on(ollama(address)));
    Found { codex: codex().is_some(), ollama, models, claude: program("claude").is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn only_models_that_see_and_use_tools_are_offered() {
        let web = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", web.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = web.accept().await {
                let mut ask = String::new();
                let mut part = [0; 2048];
                // The body may come after the head.
                while !(ask.starts_with("GET") && ask.contains("\r\n\r\n") || ask.contains("\"model\"")) {
                    let n = stream.read(&mut part).await.unwrap();
                    ask.push_str(&String::from_utf8_lossy(&part[..n]));
                }
                let body = if ask.starts_with("GET /api/tags") {
                    json!({"models":[{"name":"blind:7b"},{"name":"eyes:8b"},{"name":"bad name"},{"name":"handless:3b"}]})
                } else if ask.contains("eyes:8b") {
                    json!({"capabilities":["completion","vision","tools"]})
                } else if ask.contains("handless:3b") {
                    json!({"capabilities":["completion","vision"]})
                } else {
                    json!({"capabilities":["completion","tools"]})
                }
                .to_string();
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                stream.write_all((head + &body).as_bytes()).await.unwrap();
            }
        });
        assert_eq!(ollama(&address).await, (true, vec!["eyes:8b".to_owned()]));
        assert_eq!(ollama("http://127.0.0.1:1").await, (false, vec![]));
    }

    #[test]
    fn what_was_found_is_said() {
        let keys = HashMap::from([("gemini".to_owned(), true), ("openai".to_owned(), false)]);
        let mut found = Found::default();
        assert_eq!(found.text(&HashMap::new()), "");
        assert_eq!(found.text(&keys), "Found on this computer: a key for Google Gemini.");
        found = Found { codex: true, ollama: true, models: vec!["eyes:8b".into()], claude: true };
        let text = found.text(&keys);
        for part in ["ChatGPT plan", "Ollama with eyes:8b", "needs an Anthropic key"] {
            assert!(text.contains(part), "{text}");
        }
        let service = |id| catalog::service(id).unwrap();
        assert_eq!(found.first(service(catalog::OLLAMA)), "eyes:8b");
        assert_eq!(found.first(service("xai")), "grok-4.7");
        assert!(found.ready(service(catalog::CHATGPT), &keys) && !found.ready(service("openai"), &keys));
        assert_eq!(found.state(service(catalog::OLLAMA)), "Found, no key needed");
        assert_eq!(Found { ollama: true, ..Default::default() }.state(service(catalog::OLLAMA)), "Runs, but has no model that can see pictures");
        assert_eq!(Found::default().state(service(catalog::CHATGPT)), "Codex was not found");
    }

    #[test]
    fn the_newest_node_goes_first() {
        assert!(version("v22.9.0") > version("v9.11.2") && version("v22.10.0") > version("v22.9.0"));
    }
}
