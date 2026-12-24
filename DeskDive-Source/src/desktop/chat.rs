//! Where a line break must not send the message.

/// Chat programs and pages, where Enter sends the message and Shift+Enter starts a new line.
pub(super) fn is_chat(program: &str, title: &str) -> bool {
    let program = program.to_ascii_lowercase();
    let program = program.strip_suffix(".exe").unwrap_or(&program);
    let programs = [
        "slack",
        "discord",
        "whatsapp",
        "whatsapp.root",
        "ms-teams",
        "teams",
        "telegram",
        "signal",
        "messenger",
        "chatgpt",
        "claude",
    ];
    // "(3) general | Slack - Google Chrome". A document about Slack has it elsewhere in its title.
    let pages = [
        "slack",
        "discord",
        "whatsapp",
        "messenger",
        "microsoft teams",
        "telegram",
        "telegram web",
        "google chat",
        "chatgpt",
        "claude",
        "google gemini",
    ];
    let title = title.to_lowercase();
    programs.contains(&program)
        || title.split(['-', '|', '\u{2013}', '\u{2014}']).any(|part| {
            let part = part.trim();
            let part = part
                .strip_prefix('(')
                .and_then(|p| p.split_once(')'))
                .map_or(part, |(_, p)| p.trim());
            pages.contains(&part)
        })
}
