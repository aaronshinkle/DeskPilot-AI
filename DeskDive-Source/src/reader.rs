//! Reads a public web page as text, without the browser: for "look this up" tasks.
//!
//! It sends no cookies and no sign-in, and only asks public addresses. A page that wants a real
//! browser is refused with a message, never worked around.

use std::{
    net::{IpAddr, SocketAddr},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use futures::StreamExt;
use reqwest::{Client, header, redirect::Policy};
use url::Url;

use crate::report::Reports;

const TIME: Duration = Duration::from_secs(12);
const MOST_BYTES: usize = 3 * 1024 * 1024;
const MOST_TEXT: usize = 12_000;
const MOST_LINKS: usize = 40;
const HOPS: usize = 5;

static ON: AtomicBool = AtomicBool::new(false);

pub fn allow(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn allowed() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The name of the action inside the engine.
pub const INTENT: &str = "read_page";

/// For the window's console: every page that was asked for.
static REPORTS: Reports = Reports::new();

pub(crate) async fn fetch_for_task(url: &str) -> Result<String, String> {
    if !allowed() {
        return Err("Reading pages without the browser is switched off. Use the browser.".into());
    }
    let page = read(url).await;
    let shown: String = url
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let text = match &page {
        Ok(page) => format!("{shown} ({} characters)", page.chars().count()),
        Err(reason) => format!("{shown}: {reason}"),
    };
    REPORTS.push(text);
    page
}

pub async fn next_report() -> String {
    REPORTS.next().await
}

/// Text that somebody else wrote, between marks that it cannot contain itself. Tokens that some model
/// servers take for the beginning of a new message are taken out.
pub(crate) fn outside(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("<|") {
        clean.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after.find("|>").filter(|end| *end <= 40 && !after[..*end].contains(char::is_whitespace));
        rest = end.map_or(after, |end| &after[end + 2..]);
    }
    clean.push_str(rest);
    let clean = clean.replace("<<<", "< < <").replace(">>>", "> > >");
    format!("<<<TEXT FROM OUTSIDE\n{clean}\nEND OF TEXT FROM OUTSIDE>>>")
}

/// Addresses on the internet. Not this PC, not the home network, not a router's or cloud's own pages.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_documentation()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return public(ip.into());
            }
            // 2000::/3 without documentation, Teredo and 6to4, which can carry a private address.
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a) && a != 0x2002 && !(a == 0x2001 && (b == 0 || b == 0xdb8))
        }
    }
}

fn address(text: &str) -> Result<Url, String> {
    let url = Url::parse(text.trim()).map_err(|_| "Give the full address with https://")?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
        return Err("Only http and https addresses can be read".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.as_str().len() > 1000 {
        return Err("That address cannot be read".into());
    }
    if !matches!(url.port_or_known_default(), Some(80 | 443)) {
        return Err("Only ordinary web addresses can be read".into());
    }
    Ok(url)
}

/// The page's text. The address is looked up here and kept, so it cannot change after the check.
pub async fn read(text: &str) -> Result<String, String> {
    tokio::time::timeout(TIME, fetch(address(text)?))
        .await
        .map_err(|_| "The page took too long. Use the browser.".to_owned())?
}

async fn fetch(mut url: Url) -> Result<String, String> {
    for _ in 0..HOPS {
        let host = url
            .host_str()
            .unwrap_or_default()
            .trim_matches(['[', ']'])
            .to_owned();
        let port = url.port_or_known_default().unwrap_or(443);
        let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|_| format!("{host} was not found"))?
            .collect();
        if found.is_empty() || !found.iter().all(|a| public(a.ip())) {
            return Err("That address is not on the public internet".into());
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .resolve_to_addrs(&host, &found)
            .user_agent("Mozilla/5.0 (compatible; DeskPilotAI)")
            .build()
            .map_err(|_| "The page could not be read")?;
        let reply = client
            .get(url.clone())
            .header(
                header::ACCEPT,
                "text/html,text/plain,application/json;q=0.8",
            )
            .send()
            .await
            .map_err(|_| format!("{host} could not be reached"))?;
        let status = reply.status();
        if status.is_redirection() {
            let next = reply
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok());
            let next = next
                .and_then(|v| url.join(v).ok())
                .ok_or("The page moved without an address")?;
            url = address(next.as_str())?;
            continue;
        }
        if !status.is_success() {
            return Err(format!(
                "The site answered {}. Use the browser for this page.",
                status.as_u16()
            ));
        }
        let kind = reply
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok());
        let kind = kind.unwrap_or("text/html").to_ascii_lowercase();
        if !(kind.starts_with("text/") || kind.contains("json") || kind.contains("xhtml")) {
            return Err("That is not a page of text. Use the browser.".into());
        }
        let latin = kind.contains("8859-1") || kind.contains("windows-1252");
        let mut bytes = Vec::new();
        let mut body = reply.bytes_stream();
        while let Some(part) = body.next().await {
            bytes.extend_from_slice(&part.map_err(|_| "The page broke off while loading")?);
            if bytes.len() > MOST_BYTES {
                bytes.truncate(MOST_BYTES);
                break;
            }
        }
        let source = if latin {
            bytes.iter().map(|&b| char::from(b)).collect()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let page = if kind.contains("html") {
            html(&source, &url)
        } else {
            source
        };
        if page.trim().chars().count() < 80 {
            return Err("The page has almost no text without a browser. Use the browser.".into());
        }
        return Ok(format!("{url}\n{}", cut(page.trim(), MOST_TEXT)));
    }
    Err("The page moved too many times".into())
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\n[The page goes on.]", &text[..at]),
        None => text.into(),
    }
}

fn html(source: &str, base: &Url) -> String {
    // Same length as the source, so that positions fit both.
    let lower = source.to_ascii_lowercase();
    let (mut text, mut links) = (String::new(), Vec::<(String, String)>::new());
    let mut open: Option<(String, usize)> = None;
    // Menus come before the main part. The title is still wanted.
    let mut at = 0;
    if let Some(main) = lower.find("<main").filter(|main| source.len() - main > 400) {
        if let Some(title) = lower[..main].find("<title").map(|n| tag_end(source, n)) {
            let end = lower[title..].find('<').map_or(title, |n| title + n);
            text.push_str(&source[title..end]);
            text.push('\n');
        }
        at = main;
    }
    while at < source.len() {
        let Some(start) = source[at..].find('<').map(|n| at + n) else {
            text.push_str(&source[at..]);
            break;
        };
        text.push_str(&source[at..start]);
        if lower[start..].starts_with("<!--") {
            at = lower[start..]
                .find("-->")
                .map_or(source.len(), |n| start + n + 3);
            continue;
        }
        let rest = &lower[start + 1..];
        let closing = rest.starts_with('/');
        let name: String = rest[usize::from(closing)..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if name.is_empty() && !closing && !rest.starts_with(['!', '?']) {
            // A plain "<", as in "a < b".
            text.push('<');
            at = start + 1;
            continue;
        }
        let end = tag_end(source, start);
        at = end;
        if !closing
            && matches!(
                name.as_str(),
                "script" | "style" | "noscript" | "svg" | "template" | "iframe" | "select"
            )
        {
            let close = format!("</{name}");
            at = lower[end..]
                .find(&close)
                .map_or(source.len(), |n| tag_end(source, end + n));
            continue;
        }
        match name.as_str() {
            "a" => {
                if let Some((href, from)) = open.take() {
                    let label = tidy(&text[from..]).replace('\n', " ");
                    if label.chars().count() > 2
                        && links.len() < MOST_LINKS
                        && !links.iter().any(|link| link.0 == href)
                    {
                        links.push((href, cut_short(&label)));
                    }
                }
                if !closing
                    && let Some(href) = attribute(&source[start..end], "href")
                    && let Ok(url) = base.join(&unescape(&href))
                    && matches!(url.scheme(), "http" | "https")
                    && url.as_str().len() < 300
                {
                    open = Some((url.into(), text.len()));
                }
            }
            "td" | "th" => text.push_str(" | "),
            "li" if !closing => text.push_str("\n- "),
            "h1" | "h2" | "h3" if !closing => text.push_str("\n\n# "),
            "br" | "p" | "div" | "tr" | "ul" | "ol" | "li" | "table" | "section" | "article"
            | "header" | "footer" | "nav" | "main" | "title" | "h1" | "h2" | "h3" | "h4" | "h5"
            | "h6" | "option" | "dt" | "dd" | "pre" | "blockquote" | "form" => text.push('\n'),
            _ => {}
        }
    }
    let mut page = cut(&tidy(&text), MOST_TEXT - 3_000);
    if !links.is_empty() {
        page.push_str("\n\nLinks:");
        for (href, label) in links {
            page.push_str(&format!("\n{label}: {href}"));
        }
    }
    page
}

fn cut_short(label: &str) -> String {
    label.chars().take(80).collect()
}

/// Behind the ">" of the tag at `start`. A ">" inside quotes does not end it.
fn tag_end(source: &str, start: usize) -> usize {
    let mut quote = None;
    for (n, b) in source.bytes().enumerate().skip(start) {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (None, b'"' | b'\'') if n > 0 && source.as_bytes()[n - 1] == b'=' => quote = Some(b),
            (None, b'>') => return n + 1,
            _ => {}
        }
    }
    source.len()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.match_indices(name).find(|(at, _)| {
        lower[..*at].ends_with(char::is_whitespace)
            && lower[at + name.len()..].trim_start().starts_with('=')
    })?;
    let value = tag[at.0 + name.len()..].trim_start()[1..].trim_start();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
    Some(match quote {
        Some(q) => value[1..].split(q).next()?.into(),
        None => value.split([' ', '>', '\n', '\t']).next()?.into(),
    })
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let code = rest
            .find(';')
            .filter(|end| *end <= 10)
            .map(|end| (&rest[1..end], end));
        let found = code.and_then(|(code, end)| {
            let c = match code {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "ndash" | "mdash" => '-',
                "hellip" => '\u{2026}',
                "euro" => '\u{20ac}',
                "pound" => '\u{a3}',
                "copy" => '\u{a9}',
                "deg" => '\u{b0}',
                "rsquo" | "lsquo" => '\'',
                "ldquo" | "rdquo" => '"',
                _ => {
                    let number = code.strip_prefix('#')?;
                    let number = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(number)?
                }
            };
            Some((c, end))
        });
        let (c, end) = found.unwrap_or(('&', 0));
        out.push(c);
        rest = &rest[end + 1..];
    }
    out + rest
}

/// Without markup leftovers: single spaces, no hidden characters, at most one empty line.
fn tidy(text: &str) -> String {
    let text = unescape(text);
    let mut out = String::new();
    let mut empty = 0;
    for line in text.lines() {
        let line: String = line
            .chars()
            .filter(|c| !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{ad}'))
            .collect();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() || matches!(line.as_str(), "-" | "#" | "|") {
            empty += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if empty > 1 { "\n\n" } else { "\n" });
        }
        empty = 0;
        out.push_str(&line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_becomes_plain_text_with_its_links() {
        let base = Url::parse("https://x.example/shop/").unwrap();
        let page = html(
            "<html><head><title>Pots &amp; Pans</title><style>p{a:b}</style><script>if(a<b){'</p>'}</script></head>\
             <body><!-- <p>no</p> --><h1>Our  pots</h1><p title=\"a>b\">From 5 &lt; 6 &#8364;&nbsp;each, a < b.</p>\
             <ul><li>Iron<li>Steel</ul><table><tr><td>Size</td><td>20 cm</td></tr></table>\
             <a href='pot?id=1&amp;b=2'>Iron <b>pot</b></a> <a href=\"javascript:x()\">No link</a>\
             <a href=/top>Top</a><p>hid\u{200b}den</p></body></html>",
            &base,
        );
        for part in [
            "Pots & Pans",
            "# Our pots",
            "From 5 < 6 \u{20ac} each, a < b.",
            "- Iron\n- Steel",
            "Size | | 20 cm",
            "Iron pot: https://x.example/shop/pot?id=1&b=2",
            "Top: https://x.example/top",
            "hidden",
        ] {
            assert!(page.contains(part), "{part} in {page}");
        }
        for part in ["p{", "if(", "no\n", "javascript"] {
            assert!(!page.contains(part), "{part} in {page}");
        }
    }

    #[test]
    fn menus_before_the_main_part_are_left_out() {
        let base = Url::parse("https://x.example/").unwrap();
        let page = html(
            &format!(
                "<title>Harbor</title><ul><li>Menu</ul><main id=m><p>{}</p></main>",
                "Ships. ".repeat(80)
            ),
            &base,
        );
        assert!(
            page.starts_with("Harbor\n\nShips.") && !page.contains("Menu"),
            "{page}"
        );
    }

    #[test]
    fn broken_pages_do_no_harm() {
        let base = Url::parse("https://x.example/").unwrap();
        for source in [
            "<",
            "<a href=",
            "<a href=\"x",
            "a &",
            "&#xZZ; &#1114112; &unknownthing;",
            "<script>",
            "<!--",
            "</",
            "\u{e9}<\u{e9}>\u{e9}",
            "<title><main>",
            "<main",
            "<a href='\u{e9}'>\u{e9}\u{e9}\u{e9}</a>",
        ] {
            html(source, &base);
        }
        assert!(cut(&"\u{e9}".repeat(20), 10).starts_with(&"\u{e9}".repeat(10)));
    }

    #[test]
    fn only_public_web_addresses_are_read() {
        for bad in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.20.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.1",
            "2002:c0a8:101::1",
        ] {
            assert!(!public(bad.parse().unwrap()), "{bad}");
        }
        for good in ["1.1.1.1", "142.250.1.1", "2606:4700::1111"] {
            assert!(public(good.parse().unwrap()), "{good}");
        }
        for bad in [
            "file:///c:/x",
            "x.example",
            "ftp://x.example",
            "https://a:b@x.example",
            "http://x.example:8080/",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
        assert!(address(" https://x.example/a?b=c ").is_ok());
    }

    #[tokio::test]
    async fn this_pc_is_never_asked() {
        for url in ["http://localhost/", "http://127.0.0.1/", "http://[::1]/"] {
            assert!(read(url).await.unwrap_err().contains("public"), "{url}");
        }
    }

    /// Needs the internet. Run by hand.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn a_real_page_is_read() {
        for url in [
            "https://example.com/",
            "https://en.wikipedia.org/wiki/Harbor",
            "http://github.com/aceparam/hover",
        ] {
            let start = std::time::Instant::now();
            let page = read(url).await;
            println!(
                "{url}: {:?} in {} ms",
                page.as_ref().map(|p| p.chars().count()),
                start.elapsed().as_millis()
            );
            println!(
                "{}",
                page.unwrap_or_default()
                    .chars()
                    .take(500)
                    .collect::<String>()
            );
        }
    }
}
