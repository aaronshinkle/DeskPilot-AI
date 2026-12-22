//! How long the model may think before each step.
//! The engine asks compatible services for no thinking at all, but the large ones ignore that
//! request and use the model's own default, which for some is the slowest level there is.
use deskdive::config::{AppConfig, RoleRoute};

const LEVELS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
/// Services that take `reasoning_effort` in this form.
const HOSTS: [&str; 4] = [
    "openrouter.ai",
    "api.openai.com",
    "generativelanguage.googleapis.com",
    "api.x.ai",
];

/// `level` is the window's choice for the current model. Levels in the settings file always win.
pub fn apply(app: &mut AppConfig, level: &str) {
    let (RoleRoute::Named(name) | RoleRoute::WithModel { provider: name, .. }) = &app.routing.brain;
    let Some(service) = app.providers.get_mut(name) else {
        return;
    };
    let address = service.endpoint.as_deref();
    let host = address.and_then(|e| url::Url::parse(e).ok());
    if LEVELS.contains(&level)
        && host
            .as_ref()
            .and_then(|u| u.host_str())
            .is_some_and(|h| HOSTS.contains(&h))
        && service.reasoning_effort.is_none()
        && service.thinking != Some(true)
    {
        service.reasoning_effort = Some(level.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_services_get_the_level_and_the_settings_file_wins() {
        let router = "https://openrouter.ai/api/v1";
        for (level, extra, endpoint, effort) in [
            ("none", "", router, Some("none")),
            ("low", "", router, Some("low")),
            ("low", "thinking=false", router, Some("low")),
            ("low", "", "https://api.x.ai/v1", Some("low")),
            ("", "", router, None),
            ("fastest", "", router, None),
            ("none", "reasoning_effort=\"high\"", router, Some("high")),
            ("none", "thinking=true", router, None),
            ("none", "", "https://api.example.com/v1", None),
            ("none", "", "https://openrouter.ai.example.com/v1", None),
        ] {
            for brain in ["\"one\"", "{provider=\"one\",model=\"c/d\"}"] {
                let mut app = AppConfig::from_toml_str(&format!(
                    "[providers.one]\nkind=\"openai-compat\"\nendpoint=\"{endpoint}\"\nmodel=\"a/b\"\n{extra}\n[routing]\nspeech=\"disabled\"\nbrain={brain}\n"
                ))
                .unwrap();
                apply(&mut app, level);
                let got = app.providers["one"].reasoning_effort.as_deref();
                assert_eq!(got, effort, "{level} {extra} {endpoint} {brain}");
            }
        }
    }
}
