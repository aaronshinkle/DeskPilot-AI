//! Model list, services, example tasks and theme colours. Ported from Catalog.cs.
pub struct Model {
    pub slug: &'static str,
    pub note: &'static str,
}
pub struct Service {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub endpoint: &'static str,
    pub key_env: &'static str,
    pub key_url: &'static str,
    /// None when the service carries every maker's models.
    pub vendor: Option<&'static str>,
    pub default: &'static str,
    pub models: &'static [Model],
}
pub const MODELS: &[Model] = &[
    Model {
        slug: "google/gemini-3.8-flash",
        note: "Default - tested, clicks well ($0.82/$4.12)",
    },
    Model {
        slug: "openai/gpt-6.1-terra",
        note: "Fast; said to be what Skydive uses ($1/$5)",
    },
    Model {
        slug: "openai/gpt-6-luna",
        note: "OpenAI small, fast and cheap ($0.10/$0.50)",
    },
    Model {
        slug: "anthropic/claude-haiku-5.5",
        note: "Anthropic small, fast and cheap ($0.10/$0.50)",
    },
    Model {
        slug: "qwen/qwen4-max",
        note: "Tested, works with UIA off ($1.42/$4.27)",
    },
    Model {
        slug: "google/gemini-helium",
        note: "Newest Google ($1.50/$7.50)",
    },
    Model {
        slug: "google/gemini-4-hydrogen",
        note: "Google mid-range ($1.50/$7.50)",
    },
    Model {
        slug: "google/gemini-4-neon",
        note: "Google high-end ($3/$15)",
    },
    Model {
        slug: "google/gemini-4-carbon",
        note: "Google top tier ($4/$20)",
    },
    Model {
        slug: "anthropic/claude-opus-5.6",
        note: "Newest Anthropic, high-end ($4/$20)",
    },
    Model {
        slug: "anthropic/claude-sonnet-5.6",
        note: "Newest Anthropic mid-range ($2/$10)",
    },
    Model {
        slug: "anthropic/claude-fable-5.2",
        note: "Anthropic top tier ($8/$40)",
    },
    Model {
        slug: "anthropic/claude-mythos-5.2",
        note: "Anthropic top tier ($8/$40)",
    },
    Model {
        slug: "openai/gpt-6.3-astra",
        note: "Newest OpenAI, top tier ($8/$40)",
    },
    Model {
        slug: "openai/gpt-6.2-sol",
        note: "OpenAI mid-range ($2/$10)",
    },
    Model {
        slug: "openai/gpt-6.1-terra-pro",
        note: "Thinks more than Terra, so slower ($1/$5)",
    },
    Model {
        slug: "openai/gpt-5.6-luna",
        note: "OpenAI low cost ($0.20/$1.20)",
    },
    Model {
        slug: "x-ai/grok-4.7",
        note: "Newest Grok ($2/$6)",
    },
    Model {
        slug: "x-ai/grok-4.3",
        note: "Grok, cheaper ($1.25/$2.50)",
    },
    Model {
        slug: "moonshotai/kimi-k3.1-pro",
        note: "Kimi ($0.23/$8.99)",
    },
    Model {
        slug: "moonshotai/kimi-k2.5",
        note: "Kimi cheaper output ($0.60/$3.00)",
    },
    Model {
        slug: "z-ai/glm-5.4",
        note: "GLM ($1.40/$4.40)",
    },
    Model {
        slug: "minimax/minimax-m4",
        note: "MiniMax ($0.80/$3.10)",
    },
    Model {
        slug: "meta/muse-glimmer-1.5",
        note: "Meta ($0.30/$1.20)",
    },
    Model {
        slug: "deepseek/deepseek-v4.1-flash-1214",
        note: "DeepSeek, very cheap ($0.03/$0.35)",
    },
    Model {
        slug: "qwen/qwen4-35b-a3b",
        note: "Qwen small, very cheap ($0.02/$0.15)",
    },
    Model {
        slug: "mistralai/mistral-5-flash",
        note: "Mistral, very cheap ($0.08/$0.24)",
    },
];
pub const SERVICES: &[Service] = &[
    Service {
        id: "openrouter",
        label: "OpenRouter (every model, one key)",
        kind: "openai-compat",
        endpoint: "https://openrouter.ai/api/v1",
        key_env: "OPENROUTER_API_KEY",
        key_url: "https://openrouter.ai/keys",
        vendor: None,
        default: "google/gemini-3.8-flash",
        models: &[],
    },
    Service {
        id: "openai",
        label: "OpenAI (GPT)",
        kind: "openai-compat",
        endpoint: "https://api.openai.com/v1",
        key_env: "OPENAI_API_KEY",
        key_url: "https://platform.openai.com/api-keys",
        vendor: Some("openai"),
        default: "gpt-6.2-sol",
        models: &[],
    },
    Service {
        id: "anthropic",
        label: "Anthropic (Claude)",
        kind: "anthropic",
        endpoint: "https://api.anthropic.com/v1",
        key_env: "ANTHROPIC_API_KEY",
        key_url: "https://console.anthropic.com/settings/keys",
        vendor: Some("anthropic"),
        default: "claude-sonnet-5-5",
        models: &[
            Model {
                slug: "anthropic/claude-opus-5-5",
                note: "Claude Opus 5.5 (direct)",
            },
            Model {
                slug: "anthropic/claude-sonnet-5-5",
                note: "Claude Sonnet 5.5 (direct)",
            },
            Model {
                slug: "anthropic/claude-haiku-5-5",
                note: "Claude Haiku 5.5, cheapest (direct)",
            },
        ],
    },
    Service {
        id: "gemini",
        label: "Google Gemini",
        kind: "openai-compat",
        endpoint: "https://generativelanguage.googleapis.com/v1beta/openai",
        key_env: "GEMINI_API_KEY",
        key_url: "https://aistudio.google.com/apikey",
        vendor: Some("google"),
        default: "gemini-3.8-flash",
        models: &[],
    },
    Service {
        id: "xai",
        label: "xAI (Grok)",
        kind: "openai-compat",
        endpoint: "https://api.x.ai/v1",
        key_env: "XAI_API_KEY",
        key_url: "https://console.x.ai",
        vendor: Some("x-ai"),
        default: "grok-4.7",
        models: &[],
    },
    Service {
        id: "deepseek",
        label: "DeepSeek",
        kind: "openai-compat",
        endpoint: "https://api.deepseek.com/v1",
        key_env: "DEEPSEEK_API_KEY",
        key_url: "https://platform.deepseek.com/api_keys",
        vendor: Some("deepseek"),
        default: "deepseek-flash",
        models: &[
            Model {
                slug: "deepseek/deepseek-flash",
                note: "DeepSeek direct API name; reads screenshots (vision)",
            },
            Model {
                slug: "deepseek/deepseek-v4-pro",
                note: "DeepSeek direct API name; text only, cannot read screenshots",
            },
        ],
    },
    Service {
        id: "mistral",
        label: "Mistral",
        kind: "openai-compat",
        endpoint: "https://api.mistral.ai/v1",
        key_env: "MISTRAL_API_KEY",
        key_url: "https://console.mistral.ai/api-keys",
        vendor: Some("mistralai"),
        default: "mistral-5-flash",
        models: &[],
    },
    // These two last, and without a key. The engine puts the real address in when a task starts.
    Service {
        id: CHATGPT,
        label: "ChatGPT plan (through Codex)",
        kind: "openai-compat",
        endpoint: "http://127.0.0.1:1/v1",
        key_env: "",
        key_url: "https://developers.openai.com/codex/cli",
        vendor: Some("openai"),
        default: "gpt-6.1-terra",
        models: &[
            Model { slug: "openai/gpt-6.1-terra", note: "ChatGPT plan; quick" },
            Model { slug: "openai/gpt-6-luna", note: "ChatGPT plan; smallest, spares the limit" },
            Model { slug: "openai/gpt-5.6-luna", note: "ChatGPT plan; small, older" },
            Model { slug: "openai/gpt-6.1-sol", note: "ChatGPT plan; mid-range" },
            Model { slug: "openai/gpt-6.2-sol", note: "ChatGPT plan; mid-range, newer" },
            Model { slug: "openai/gpt-6-sol", note: "ChatGPT plan; mid-range, older" },
            Model { slug: "openai/gpt-6-astra", note: "ChatGPT plan; top, older" },
            Model { slug: "openai/gpt-6.2-astra", note: "ChatGPT plan; top" },
            Model { slug: "openai/gpt-6.3-astra", note: "ChatGPT plan; newest top model, uses the limit fastest" },
        ],
    },
    Service {
        id: OLLAMA,
        label: "Ollama (models on this computer)",
        kind: "ollama",
        endpoint: "http://127.0.0.1:11434",
        key_env: "",
        key_url: "https://ollama.com/download",
        vendor: Some("ollama"),
        default: "qwen3-vl:8b",
        models: &[],
    },
];
/// ChatGPT through the Codex program, with the plan it is signed in to.
pub const CHATGPT: &str = "chatgpt";
pub const OLLAMA: &str = "ollama";
/// Label, task.
pub const PRESETS: &[(&str, &str)] = &[
    (
        "Describe screen",
        "Take a screenshot and describe what is currently on my screen.",
    ),
    (
        "Open Notepad",
        "Open Notepad and type: Hello from DeskPilot AI.",
    ),
    (
        "List windows",
        "List the application windows that are currently open.",
    ),
    (
        "Weather search",
        "Open the default web browser and search for today's weather forecast.",
    ),
];
/// Model-name prefix expected for each direct service, including older section names.
pub const VENDORS: &[(&str, &str)] = &[
    ("gemini", "google"),
    ("google", "google"),
    ("anthropic", "anthropic"),
    ("claude", "anthropic"),
    ("openai", "openai"),
    ("chatgpt", "openai"),
    ("ollama", "ollama"),
    ("qwen", "qwen"),
    ("dashscope", "qwen"),
    ("xai", "x-ai"),
    ("grok", "x-ai"),
    ("deepseek", "deepseek"),
    ("mistral", "mistralai"),
];
/// Dark colour, light colour.
pub const COLOURS: &[(&str, &str)] = &[
    ("#111114", "#F5F6F8"),
    ("#1A1A1F", "#FFFFFF"),
    ("#0C0C0F", "#F7F8FA"),
    ("#2C2C34", "#E3E6EB"),
    ("#26262D", "#E8EAEE"),
    ("#16161B", "#F0F2F5"),
    ("#1C1C22", "#EEF1F5"),
    ("#52525B", "#B8BCC5"),
    ("#71717A", "#8A8F99"),
    ("#A1A1AA", "#6B7079"),
    ("#D4D4D8", "#3A3F47"),
    ("#E4E4E7", "#262A31"),
    ("#F4F4F5", "#16191F"),
    ("#FAFAFA", "#111418"),
    ("#8B7CFF", "#1E6FF1"),
    ("#A497FF", "#4A8BF5"),
    ("#7363F5", "#155BD0"),
    ("#6D5EF0", "#9CC2FB"),
    ("#2B2752", "#DCE8FD"),
    ("#1F1B3D", "#E8F0FE"),
    ("#25213F", "#E3EDFD"),
    ("#2E2A55", "#C9DCFB"),
    ("#17151F", "#F3F7FF"),
    ("#C4B5FD", "#3B63C4"),
    ("#34D399", "#00A66E"),
    ("#10B981", "#00A66E"),
    ("#A7F3D0", "#006B47"),
    ("#062A1E", "#E3F6EE"),
    ("#16261F", "#E6F6EF"),
    ("#065F46", "#E3F6EE"),
    ("#ECFDF5", "#00804F"),
    ("#064E3B", "#D2EFE3"),
    ("#0F2E2A", "#E3F6EE"),
    ("#F87171", "#E5384B"),
    ("#EF4444", "#F23645"),
    ("#FCA5A5", "#D42A3C"),
    ("#FECACA", "#B3261E"),
    ("#450A0A", "#FDE7E9"),
    ("#2A1616", "#FDECEE"),
    ("#991B1C", "#FDECEE"),
    ("#FEE2E3", "#D42A3C"),
    ("#DC2627", "#FAD4D8"),
    ("#FBBF24", "#C98A00"),
    ("#FDE68A", "#8A5A00"),
    ("#422006", "#FFF4DB"),
    ("#2A2212", "#FFF6E0"),
    ("#F59E0B", "#E39A00"),
    ("#172334", "#EAF1FB"),
    ("#12324A", "#DCE8FD"),
    ("#162A3E", "#E6EEFA"),
    ("#F2141418", "#F7FFFFFF"),
    ("#2EFFFFFF", "#1A000000"),
    ("#44FFFFFF", "#2E000000"),
    ("#3A3460", "#B4BDCC"),
    ("#3B2B0A", "#FFF4DB"),
];

pub fn service(id: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|s| s.id == id)
}
pub fn vendor(service: &str) -> Option<&'static str> {
    VENDORS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(service))
        .map(|(_, v)| *v)
}
/// Whether a model name can be used with a service.
pub fn fits(slug: &str, service: Option<&Service>) -> bool {
    match (slug.split_once('/'), service.and_then(|s| s.vendor)) {
        (maker, None) => maker.is_some(),
        (None, Some(_)) => true,
        (Some((maker, _)), Some(v)) => maker.eq_ignore_ascii_case(v),
    }
}
impl Service {
    /// It works without an API key.
    pub fn keyless(&self) -> bool {
        self.key_env.is_empty()
    }
}
/// The name a service itself uses for a model of the list. Only OpenRouter knows "maker/model".
pub fn direct_name(slug: &str, service: &Service) -> String {
    let slug = slug.trim();
    let Some(maker) = service.vendor.filter(|_| service.id != OLLAMA) else {
        return slug.into();
    };
    let name = match slug.split_once('/') {
        Some((front, name)) if front.eq_ignore_ascii_case(maker) => name,
        _ => slug,
    };
    // Anthropic itself writes claude-opus-5-5.
    if service.id == "anthropic" { name.replace('.', "-") } else { name.into() }
}
/// The colour to show for a dark-theme colour.
pub fn colour(dark: &str, light: bool) -> &str {
    if !light {
        return dark;
    }
    COLOURS
        .iter()
        .find(|(d, _)| d.eq_ignore_ascii_case(dark))
        .map_or(dark, |(_, l)| l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::slug;
    #[test]
    fn every_entry_is_usable() {
        assert!(
            MODELS
                .iter()
                .all(|m| slug(m.slug) && fits(m.slug, service("openrouter")))
        );
        assert_eq!((MODELS.len(), SERVICES.len(), PRESETS.len()), (27, 9, 4));
        for s in SERVICES {
            let here = s.endpoint.starts_with("http://127.0.0.1:");
            assert_eq!(here, s.keyless(), "{}", s.id);
            assert!(
                (here || s.endpoint.starts_with("https://")) && s.key_url.starts_with("https://"),
                "{}",
                s.id
            );
            assert!(
                slug(s.default) && s.models.iter().all(|m| fits(m.slug, Some(s))),
                "{}",
                s.id
            );
            assert_eq!(s.vendor, vendor(s.id), "{}", s.id);
        }
    }
    #[test]
    fn models_only_go_where_they_work() {
        let xai = service("xai");
        assert!(fits("X-AI/grok-4.7", xai) && fits("grok-4.7", xai));
        assert!(!fits("google/gemini-3.8-flash", xai) && !fits("grok-4.7", None));
    }
    #[test]
    fn a_direct_service_gets_its_own_names() {
        for (slug, id, name) in [
            ("openai/gpt-6.1-terra", "openrouter", "openai/gpt-6.1-terra"),
            ("openai/gpt-6.1-terra", "openai", "gpt-6.1-terra"),
            ("gpt-6.1-terra", "openai", "gpt-6.1-terra"),
            ("OpenAI/gpt-6.1-terra", CHATGPT, "gpt-6.1-terra"),
            ("anthropic/claude-opus-5.6", "anthropic", "claude-opus-5-6"),
            ("claude-haiku-5-5", "anthropic", "claude-haiku-5-5"),
            ("google/gemini-3.8-flash", "gemini", "gemini-3.8-flash"),
            ("someone/model:8b", OLLAMA, "someone/model:8b"),
            ("qwen3-vl:8b", OLLAMA, "qwen3-vl:8b"),
        ] {
            assert_eq!(direct_name(slug, service(id).unwrap()), name, "{slug} {id}");
        }
    }
    #[test]
    fn colours() {
        assert_eq!(colour("#111114", false), "#111114");
        assert_eq!(colour("#8b7cff", true), "#1E6FF1");
        assert_eq!(colour("#123456", true), "#123456");
    }
    #[test]
    fn gpt_6_1_terra_models_present_in_catalog() {
        for slug in ["openai/gpt-6.1-terra", "openai/gpt-6.1-terra-pro"] {
            assert_eq!(MODELS.iter().filter(|m| m.slug == slug).count(), 1, "{slug}");
            assert!(fits(slug, service("openrouter")));
            assert!(fits(slug, service("openai")));
        }
    }
}
