//! The internet for Studio's AI assistant (docs/ai-assistants.md): when
//! the quizmaster asks for "a quiz about this company, from its web site",
//! the model says what to look up (`local_model::research_plan`), the app
//! searches for it and reads the pages, and the model writes the questions
//! from what they say. Pure: the app fetches the pages; here is how a
//! search is asked and read (`search_address`, `read_results`), what is read
//! of a page (`read_page`), which of its links to follow (`links_to_follow`)
//! and the text the model gets (`research_text`).
//!
//! The search is DuckDuckGo's page without scripts, which takes no key or
//! account (as Open WebUI's DuckDuckGo search does,
//! https://docs.openwebui.com/features/chat-conversations/web-search/providers/ddgs).
//! A page is read as its text: no scripts run, so a site that is drawn by
//! scripts alone gives little.

use serde::Serialize;
use ts_rs::TS;
pub use url::Url;

/// Most pages read for one request, the sites named and the results found.
pub const MAX_PAGES: usize = 6;
/// Pages of a named site read besides the one named.
pub const SITE_PAGES: usize = 2;
/// Results of a search whose pages are read.
pub const RESULT_PAGES: usize = 2;
/// Most bytes read of one page.
pub const MAX_PAGE_BYTES: u64 = 3 << 20;
/// Most characters of one page the model gets.
pub const MAX_PAGE_CHARS: usize = 4_000;
/// Most characters of all that was found the model gets: it reads them
/// within its context, with the files (`local_model::MAX_TEXT_CHARS`).
pub const MAX_RESEARCH_CHARS: usize = 14_000;
/// Results of a search the model is told of.
pub const MAX_RESULTS: usize = 6;

/// A page as it was read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    /// The page's own summary (`<meta name="description">`).
    pub description: String,
    /// Its text, a line for each paragraph, heading or item.
    pub text: String,
    /// The addresses its links go to, as written.
    pub links: Vec<String>,
}

/// A page the questions were written from, which the panel names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub url: String,
    pub title: String,
}

/// A result of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/// Where the search for `query` is asked.
pub fn search_address(query: &str) -> String {
    let mut url = Url::parse("https://html.duckduckgo.com/html/").expect("a fixed address");
    url.query_pairs_mut().append_pair("q", query);
    url.into()
}

/// The results on DuckDuckGo's page of results `html`, at most
/// `MAX_RESULTS`: their titles, snippets and the addresses its links send
/// on to (`//duckduckgo.com/l/?uddg=<address>`).
pub fn read_results(html: &str) -> Vec<SearchResult> {
    let mut results: Vec<SearchResult> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("class=\"result__a\"") {
        let tag_start = rest[..at].rfind('<').unwrap_or(at);
        rest = &rest[tag_start..];
        let Some(close) = tag_end(rest) else { break };
        let href = attribute(&rest[1..close], "href").unwrap_or_default();
        let after = &rest[close + 1..];
        let title = one_line(&decoded(&strip_tags(after.split("</a>").next().unwrap_or_default())));
        // The snippet belongs to this result when it comes before the next one.
        let next = after.find("class=\"result__a\"").unwrap_or(after.len());
        let snippet = after[..next].find("class=\"result__snippet\"").and_then(|s| {
            let snippet = &after[s..next];
            let open = snippet.find('>')? + 1;
            Some(one_line(&decoded(&strip_tags(snippet[open..].split("</a>").next().unwrap_or_default()))))
        });
        rest = after;
        let Some(url) = result_address(&href) else { continue };
        if !title.is_empty() && !results.iter().any(|r| r.url == url) {
            results.push(SearchResult { title, url, snippet: snippet.unwrap_or_default() });
        }
        if results.len() == MAX_RESULTS {
            break;
        }
    }
    results
}

/// The address a result's link `href` sends on to; None for an ad or
/// another link of the search's own.
fn result_address(href: &str) -> Option<String> {
    let absolute = if href.starts_with("//") { format!("https:{href}") } else { href.to_string() };
    let url = Url::parse(&absolute).ok()?;
    let target = if url.host_str().is_some_and(|h| h.ends_with("duckduckgo.com")) {
        if url.path() != "/l/" {
            return None;
        }
        url.query_pairs().find(|(key, _)| key == "uddg").map(|(_, value)| value.into_owned())?
    } else {
        absolute
    };
    let target = Url::parse(&target).ok()?;
    (matches!(target.scheme(), "http" | "https") && !target.host_str().is_some_and(|h| h.ends_with("duckduckgo.com"))).then(|| target.into())
}

/// `html` without its tags.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// Endings of file names a request may name (an attached presentation,
/// `firma.pptx`): a bare word with one is no site, though a few are also
/// top-level domains (`.zip`, `.mov`), which a scheme or `www.` still name.
const FILE_ENDINGS: [&str; 35] = [
    "pptx", "ppt", "odp", "docx", "doc", "odt", "rtf", "txt", "pdf", "xlsx", "xls", "ods", "csv", "json", "xml", "quiz", "zip", "rar", "jpg", "jpeg", "png",
    "gif", "webp", "svg", "bmp", "heic", "tiff", "mp3", "wav", "ogg", "flac", "mp4", "mov", "avi", "webm",
];

/// The web addresses written in `text` (`https://firma.cz/o-nas`,
/// `www.firma.cz`, `firma.cz`): a request that names a company's site. A
/// file name (`firma.pptx`, `FILE_ENDINGS`) is none.
pub fn addresses_in(text: &str) -> Vec<Url> {
    let mut found: Vec<Url> = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '"' | '\'' | '„' | '“' | '<' | '>'));
        // A host (`firma.cz`), with a path or not (`firma.cz/o-nas`).
        let host = word.split('/').next().unwrap_or_default();
        let bare = |(name, end): (&str, &str)| {
            !name.is_empty() && (2..=6).contains(&end.len()) && end.chars().all(|c| c.is_ascii_alphabetic()) && !word.contains('@') && !FILE_ENDINGS.contains(&end.to_ascii_lowercase().as_str())
        };
        let named = word.contains("://") || word.starts_with("www.") || host.rsplit_once('.').is_some_and(bare);
        if !named {
            continue;
        }
        if let Some(url) = web_address(word).filter(|url| !found.contains(url)) {
            found.push(url);
        }
    }
    found
}

/// Whether the page at `url` may be read for a request that named the
/// sites `typed`: any on the internet, but one on this computer or the
/// local network (`names_local_network`) only when the request named its
/// host, so that a search result or a redirect cannot make the app read
/// the router's or a cloud machine's own pages. A public name can still
/// lead to a local address: whoever connects checks the addresses it
/// resolves to with `is_local_address` (`typed_host` says when not to).
pub fn may_read(url: &Url, typed: &[Url]) -> bool {
    !names_local_network(url) || typed_host(url, typed)
}

/// Whether the request named the host of `url` among its sites `typed`.
pub fn typed_host(url: &Url, typed: &[Url]) -> bool {
    typed.iter().any(|site| site.host() == url.host())
}

/// Endings of names that only a local network gives its machines.
const LOCAL_NAME_ENDINGS: [&str; 6] = [".localhost", ".local", ".lan", ".internal", ".home.arpa", ".localdomain"];

/// Whether `url` names this computer or a machine of the local network:
/// by address (`is_local_address`), or by a name without a dot (`router`)
/// or with a local ending (`nas.local`, `printer.lan`).
fn names_local_network(url: &Url) -> bool {
    use std::net::IpAddr;
    match url.host() {
        None => true,
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            !name.contains('.') || LOCAL_NAME_ENDINGS.iter().any(|ending| name.ends_with(ending))
        }
        Some(url::Host::Ipv4(ip)) => is_local_address(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => is_local_address(IpAddr::V6(ip)),
    }
}

/// Whether `ip` is this computer, the local network or no host's address
/// on the internet. IPv4: loopback, private, link-local, 0.0.0.0/8,
/// carrier NAT 100.64/10, 192.0.0.0/24, benchmarking 198.18/15, multicast
/// and 240/4 with the broadcast address (RFC 6890). IPv6: loopback,
/// unspecified, unique local fc00::/7, link-local fe80::/10, site-local
/// fec0::/10, multicast, and an address that carries a local IPv4 one:
/// IPv4-mapped, IPv4-compatible and IPv4-translated ::ffff:0:0:0/96, NAT64
/// 64:ff9b::/96 and 6to4 2002::/16. So are the prefixes no website is at:
/// a local network's own NAT64 64:ff9b:1::/48 (RFC 8215) and Teredo
/// 2001::/32 (RFC 4380).
pub fn is_local_address(ip: std::net::IpAddr) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || a == 0
                || a >= 240
                || a == 100 && (64..128).contains(&b)
                || (a, b, c) == (192, 0, 0)
                || a == 198 && (18..20).contains(&b)
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            let v4 = |high: u16, low: u16| is_local_address(IpAddr::V4(Ipv4Addr::from(u32::from(high) << 16 | u32::from(low))));
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                // IPv4-mapped (::ffff:a.b.c.d) and IPv4-compatible (::a.b.c.d).
                || s[..5] == [0; 5] && matches!(s[5], 0 | 0xffff) && v4(s[6], s[7])
                || s[..6] == [0, 0, 0, 0, 0xffff, 0] && v4(s[6], s[7])
                || s[..3] == [0x64, 0xff9b, 1]
                || s[..2] == [0x2001, 0]
                || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && v4(s[6], s[7])
                || s[0] == 0x2002 && v4(s[1], s[2])
        }
    }
}

/// The address the quizmaster typed as a web address: `https://` added
/// when it has no scheme (`firma.cz`); None for one that is not `http` or
/// `https` or has no host.
pub fn web_address(typed: &str) -> Option<Url> {
    let typed = typed.trim();
    let typed = if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") };
    let url = Url::parse(&typed).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| host.contains('.') || host == "localhost") && url.username().is_empty() && url.password().is_none())
        .then_some(url)
}

/// Elements whose content is no text of the page. Not a form: a site may
/// hold its whole page in one (ASP.NET WebForms); its controls give no text.
const SKIPPED: [&str; 10] = ["script", "style", "noscript", "svg", "template", "iframe", "nav", "button", "textarea", "select"];
/// Elements that begin a new line.
const BLOCKS: [&str; 29] = [
    "p", "div", "br", "li", "ul", "ol", "tr", "td", "th", "table", "h1", "h2", "h3", "h4", "h5", "h6", "section", "article", "header", "footer", "main", "aside",
    "blockquote", "dd", "dt", "figcaption", "address", "hr", "pre",
];

/// The title, summary, text and links of the page `html`.
pub fn read_page(html: &str) -> Page {
    // Lowercased once, to find end tags in (`end_of`); it keeps the byte offsets.
    let lower = html.to_ascii_lowercase();
    let mut page = Page::default();
    let mut text = String::new();
    let mut rest = html;
    let mut in_title = false;
    while let Some(open) = rest.find('<') {
        let before = &rest[..open];
        if in_title {
            page.title.push_str(before);
        } else {
            text.push_str(before);
        }
        rest = &rest[open..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let Some(close) = tag_end(rest) else { break };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if !closing && SKIPPED.contains(&name.as_str()) && !tag.ends_with('/') {
            // To its end, also when it holds other tags.
            let (from, to) = (html.len() - rest.len(), end_of(&lower, html.len() - rest.len(), &name));
            if name == "nav" {
                // A menu says nothing itself, but links to the pages that say most.
                links_in(&html[from..to], &mut page.links);
            }
            rest = &html[to..];
            text.push('\n');
            continue;
        }
        match name.as_str() {
            "title" => in_title = !closing,
            "meta" if attribute(tag, "name").is_some_and(|n| n.eq_ignore_ascii_case("description")) => {
                page.description = attribute(tag, "content").unwrap_or_default();
            }
            "a" if !closing && page.links.len() < MAX_LINKS => {
                if let Some(href) = attribute(tag, "href") {
                    page.links.push(href);
                }
            }
            "img" => {
                // A picture's description says what it shows.
                if let Some(alt) = attribute(tag, "alt").filter(|alt| !alt.trim().is_empty()) {
                    text.push_str(&format!(" {alt} "));
                }
            }
            _ => {}
        }
        if BLOCKS.contains(&name.as_str()) {
            text.push('\n');
        } else {
            text.push(' ');
        }
    }
    text.push_str(rest);
    page.title = one_line(&decoded(&page.title));
    page.description = one_line(&decoded(&page.description));
    page.text = lines(&decoded(&text));
    page
}

/// Adds the links of the `<a href>` tags in `html` to `links`, up to `MAX_LINKS`.
fn links_in(html: &str, links: &mut Vec<String>) {
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let Some(close) = tag_end(rest) else { break };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if name.eq_ignore_ascii_case("a") && links.len() < MAX_LINKS {
            if let Some(href) = attribute(tag, "href") {
                links.push(href);
            }
        }
    }
}

/// Where the tag that `rest` begins with ends (its `>`, outside quotes).
fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in rest.char_indices().skip(1) {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// Where the page goes on after the end tag of `name` that follows `from`,
/// found in the page `lower`cased; its end when there is none.
fn end_of(lower: &str, from: usize, name: &str) -> usize {
    let end = format!("</{name}");
    lower[from..].find(&end).map(|at| from + at).and_then(|at| lower[at..].find('>').map(|close| at + close + 1)).unwrap_or(lower.len())
}

/// The value of the attribute `name` in the tag `tag`, decoded.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let starts = at > 0 && lower.as_bytes()[at - 1].is_ascii_whitespace();
        let after = lower[from..].trim_start();
        if !starts || !after.starts_with('=') {
            continue;
        }
        let value = tag[tag.len() - after.len() + 1..].trim_start();
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or_default(),
            _ => value.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default(),
        };
        return Some(decoded(value));
    }
    None
}

/// `text` with its character references (`&amp;`, `&#233;`) as the characters they stand for.
fn decoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // A reference is at most ten bytes long: only those are looked at,
        // so a page of many '&' is read in linear time. The ';' is one
        // byte, so it ends on a character boundary.
        let Some(end) = rest.as_bytes().iter().take(11).skip(1).position(|&b| b == b';').map(|e| e + 1) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let character = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "hellip" => Some('…'),
            "bdquo" => Some('„'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "copy" => Some('©'),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| name.strip_prefix('#').map(str::parse::<u32>))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match character {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` as lines with single spaces, without empty ones.
fn lines(text: &str) -> String {
    text.lines().map(one_line).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Words in the addresses of the pages that say most about a company,
/// in Czech and English, best first.
const TELLING: [&str; 24] = [
    "o-nas", "onas", "about", "o-firme", "o-spolecnosti", "spolecnost", "company", "historie", "history", "pribeh", "story", "sluzby", "services", "produkty",
    "products", "nabidka", "tym", "team", "reference", "kariera", "careers", "kontakt", "contact", "aktuality",
];

/// Words in the address of a page that says nothing about a company: its
/// legal pages, cookies, sign-in, cart.
const NOT_TELLING: [&str; 14] = ["gdpr", "privacy", "soukromi", "ochrana-osobnich", "osobni-udaje", "cookie", "obchodni-podminky", "terms", "login", "prihlaseni", "kosik", "cart", "registrace", "podminky"];

/// Whether the page at `url` is one of those (`NOT_TELLING`), so that it
/// is not read: by its path and query, not by the site's name (`kosik.cz`,
/// `cartier.com`).
pub fn says_nothing(url: &str) -> bool {
    let page = match Url::parse(url) {
        Ok(parsed) => format!("{}?{}", parsed.path(), parsed.query().unwrap_or_default()),
        Err(_) => url.to_string(),
    };
    let lower = page.to_ascii_lowercase();
    NOT_TELLING.iter().any(|word| lower.contains(word))
}

/// The links of a page that are kept (`read_page`) and considered for
/// following (`links_to_follow`): a site's menu and footer have far fewer,
/// and a page of millions would otherwise take long to sort out.
pub const MAX_LINKS: usize = 2_000;

/// File types a link to which is no page.
const NOT_PAGES: [&str; 16] = ["pdf", "jpg", "jpeg", "png", "gif", "webp", "svg", "zip", "doc", "docx", "xls", "xlsx", "mp4", "mp3", "css", "js"];

/// Of `links` on the page at `base` (the first `MAX_LINKS`), at most `max`
/// other pages of the same site worth reading, those whose address says most about the company
/// first (`TELLING`), then the shortest.
pub fn links_to_follow(base: &Url, links: &[String], max: usize) -> Vec<Url> {
    let host = base.host_str().map(|h| h.trim_start_matches("www.").to_ascii_lowercase());
    let mut found: Vec<(usize, Url)> = Vec::new();
    // The paths found, without a trailing '/': each page is followed once.
    let mut paths = std::collections::HashSet::new();
    for link in links.iter().take(MAX_LINKS) {
        let Ok(mut url) = base.join(link.trim()) else { continue };
        url.set_fragment(None);
        let same_site = url.host_str().map(|h| h.trim_start_matches("www.").to_ascii_lowercase()) == host;
        let extension = url.path().rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        let path = url.path().trim_end_matches('/');
        if !matches!(url.scheme(), "http" | "https") || !same_site || NOT_PAGES.contains(&extension.as_str()) || path == base.path().trim_end_matches('/') || path.is_empty() {
            continue;
        }
        if says_nothing(url.as_str()) || !paths.insert(path.to_string()) {
            continue;
        }
        let lower = url.path().to_ascii_lowercase();
        let rank = TELLING.iter().position(|word| lower.contains(word)).unwrap_or(TELLING.len());
        found.push((rank, url));
    }
    found.sort_by_key(|(rank, url)| (*rank, url.path().len()));
    found.into_iter().map(|(_, url)| url).take(max).collect()
}

/// What was found for the model, at most `max_chars` (`MAX_RESEARCH_CHARS`
/// for a model with room enough): the searches' `results` in at most a
/// quarter of it, then the `pages` read (address and page), each in its
/// share of the rest and at most `MAX_PAGE_CHARS`, under its address and
/// title, without a line an earlier page had (a menu, a footer).
pub fn research_text(results: &[(String, Vec<SearchResult>)], pages: &[(String, Page)], max_chars: usize) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = Counted::default();
    'searches: for (query, found) in results {
        out.push(&format!("Search \"{query}\":\n"));
        for result in found {
            let line = format!("- {} ({}): {}\n", result.title, result.url, result.snippet);
            if out.chars + line.chars().count() > max_chars / 4 {
                break 'searches;
            }
            out.push(&line);
        }
        out.push("\n");
    }
    let page_chars = (max_chars.saturating_sub(out.chars) / pages.len().max(1)).min(MAX_PAGE_CHARS);
    for (url, page) in pages {
        let start = out.chars;
        out.push(&format!("Page {url}"));
        if !page.title.is_empty() {
            out.push(&format!(" — {}", page.title));
        }
        out.push("\n");
        if !page.description.is_empty() && seen.insert(page.description.clone()) {
            out.push(&page.description);
            out.push("\n");
        }
        for line in page.text.lines() {
            if out.chars - start >= page_chars {
                break;
            }
            if seen.insert(line.to_string()) {
                out.push(line);
                out.push("\n");
            }
        }
        out.push("\n");
    }
    let text = out.text.trim_end();
    text.chars().take(max_chars).collect()
}

/// Text and how many characters it has, counted as it grows.
#[derive(Default)]
struct Counted {
    text: String,
    chars: usize,
}

impl Counted {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.chars += text.chars().count();
    }
}

/// `url` as compared with the pages read before: without its scheme,
/// `www.`, fragment and closing slash, so one page is read once.
pub fn page_key(url: &str) -> String {
    let Ok(mut parsed) = Url::parse(url) else { return url.to_string() };
    parsed.set_fragment(None);
    let host = parsed.host_str().unwrap_or_default().trim_start_matches("www.").to_lowercase();
    let rest = &parsed[url::Position::BeforePath..];
    format!("{host}{}", rest.trim_end_matches('/'))
}

/// The page `bytes` as text, in the character set its `content_type` or
/// its own `<meta charset>` names, UTF-8 when none does.
pub fn page_html(bytes: &[u8], content_type: Option<&str>) -> String {
    let named = |text: &str| -> Option<&'static encoding_rs::Encoding> {
        let lower = text.to_ascii_lowercase();
        let at = lower.find("charset=")? + "charset=".len();
        let name: String = lower[at..].trim_start_matches(['"', '\'']).chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        encoding_rs::Encoding::for_label(name.as_bytes())
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let encoding = content_type.and_then(named).or_else(|| named(&head)).unwrap_or(encoding_rs::UTF_8);
    encoding.decode(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8"><TITLE>Pekárna Novák &amp; syn</TITLE>
        <meta name="description" content="Pečeme od roku 1921 v&nbsp;Brně.">
        <style>p { color: red }</style><script>var x = "<p>not text</p>";</script></head>
        <body><nav><a href="/">Domů</a> <a href="/o-nas/">O nás</a></nav>
        <h1>Naše pekárna</h1><p>Chléb pečeme v peci na dřevo.<br>Denně 2&#160;000 bochníků &#x2013; už 100 let.</p>
        <!-- <p>hidden</p> --><img src="pec.jpg" alt="Pec z roku 1921"><ul><li>Kváskový chléb</li><li>Rohlíky</li></ul>
        <a href='kontakt.html'>Kontakt</a> <a href="https://jinde.cz/x">Jinde</a> <a href="/cenik.pdf">Ceník</a>
        <a href="/produkty#chleb">Produkty</a> <a href="mailto:info@example.com">E-mail</a></body></html>"#;

    #[test]
    fn a_page_gives_its_title_summary_text_and_links() {
        let page = read_page(HTML);
        assert_eq!(page.title, "Pekárna Novák & syn");
        assert_eq!(page.description, "Pečeme od roku 1921 v Brně.");
        assert_eq!(page.text, "Naše pekárna\nChléb pečeme v peci na dřevo.\nDenně 2 000 bochníků – už 100 let.\nPec z roku 1921\nKváskový chléb\nRohlíky\nKontakt Jinde Ceník\nProdukty E-mail");
        // The menu's text is skipped but its links are kept, all as written.
        assert_eq!(page.links, ["/", "/o-nas/", "kontakt.html", "https://jinde.cz/x", "/cenik.pdf", "/produkty#chleb", "mailto:info@example.com"]);
    }

    #[test]
    fn a_page_whose_content_is_in_a_form_gives_its_text_and_links() {
        // As an ASP.NET WebForms site wraps its whole body; the form's own controls give no text.
        let page = read_page(r#"<html><head><title>Pekárna Novák s.r.o.</title></head><body><form method="post" action="./Default.aspx" id="form1">
            <input type="hidden" name="__VIEWSTATE" value="abc"><div><h1>O nás</h1><p>Pekárnu založil Jan Novák v roce 1921 v Brně.</p>
            <a href="/historie.aspx">Historie</a><textarea name="q">napište nám</textarea><select name="s"><option>Brno</option></select>
            <button>Odeslat</button></div></form></body></html>"#);
        assert_eq!(page.text, "O nás\nPekárnu založil Jan Novák v roce 1921 v Brně.\nHistorie");
        assert_eq!(page.links, ["/historie.aspx"]);
    }

    #[test]
    fn the_pages_that_tell_most_about_the_company_are_followed_first() {
        let base = Url::parse("https://www.pekarna.cz/").unwrap();
        let links: Vec<String> = ["kontakt.html", "https://jinde.cz/o-nas", "/cenik.pdf", "/produkty#chleb", "/produkty", "mailto:a@b.cz", "/o-nas/", "https://pekarna.cz/blog/2024/clanek", "/", "#top"]
            .map(String::from)
            .to_vec();
        let followed: Vec<String> = links_to_follow(&base, &links, 3).iter().map(Url::to_string).collect();
        assert_eq!(followed, ["https://www.pekarna.cz/o-nas/", "https://www.pekarna.cz/produkty", "https://www.pekarna.cz/kontakt.html"]);
    }

    #[test]
    fn the_pages_a_sites_menu_links_to_are_followed_before_its_articles() {
        let page = read_page(r#"<header><nav><a href="/o-nas/">O nás</a><a href="/historie/">Historie</a><a href="/produkty/">Produkty</a><a href="/kontakt/">Kontakt</a></nav></header>
            <main><a href="/aktuality/novy-chleb-2026">Nový chléb</a><a href="/blog/recept-na-babovku">Bábovka</a></main><footer><a href="/ochrana-osobnich-udaju">GDPR</a></footer>"#);
        let base = Url::parse("https://pekarna.cz/").unwrap();
        let followed: Vec<String> = links_to_follow(&base, &page.links, 2).iter().map(Url::to_string).collect();
        assert_eq!(followed, ["https://pekarna.cz/o-nas/", "https://pekarna.cz/historie/"]);
    }

    #[test]
    fn a_page_of_very_many_links_is_followed_in_linear_time() {
        let base = Url::parse("https://firma.cz/").unwrap();
        let links: Vec<String> = (0..200_000).map(|n| format!("/{n}")).collect();
        let started = std::time::Instant::now();
        assert_eq!(links_to_follow(&base, &links, 2).len(), 2);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        // A page keeps its first MAX_LINKS links.
        let html: String = links.iter().map(|link| format!("<a href={link}>")).collect();
        assert_eq!(read_page(&html).links, links[..MAX_LINKS]);
        // The same page however its link is written is followed once.
        let same = ["/o-nas", "/o-nas/", "https://www.firma.cz/o-nas#tym", "/kontakt", "/kontakt/"].map(String::from);
        let followed: Vec<String> = links_to_follow(&base, &same, 5).iter().map(Url::to_string).collect();
        assert_eq!(followed, ["https://firma.cz/o-nas", "https://firma.cz/kontakt"]);
    }

    #[test]
    fn what_was_found_has_each_line_once_and_limits() {
        let page = |title: &str, text: &str| Page { title: title.into(), description: String::new(), text: text.into(), links: vec![] };
        let pages = vec![("https://a.cz/".to_string(), page("Úvod", "Menu\nPečeme chléb.")), ("https://a.cz/o-nas".to_string(), page("O nás", "Menu\nZaloženo 1921."))];
        let results = vec![("pekárna a".to_string(), vec![SearchResult { title: "Pekárna A".into(), url: "https://a.cz/".into(), snippet: "Chléb od 1921.".into() }])];
        assert_eq!(
            research_text(&results, &pages, MAX_RESEARCH_CHARS),
            "Search \"pekárna a\":\n- Pekárna A (https://a.cz/): Chléb od 1921.\n\nPage https://a.cz/ — Úvod\nMenu\nPečeme chléb.\n\nPage https://a.cz/o-nas — O nás\nZaloženo 1921."
        );
        let lines = "Věta o firmě, která se neopakuje.\n".repeat(1000).lines().enumerate().map(|(i, l)| format!("{i} {l}")).collect::<Vec<_>>().join("\n");
        let long: Vec<(String, Page)> = (0..5).map(|i| (format!("https://a.cz/{i}"), page("", &lines))).collect();
        let text = research_text(&[], &long, MAX_RESEARCH_CHARS);
        assert!(text.chars().count() <= MAX_RESEARCH_CHARS);
        // Each page gets its share, not the first all of it.
        assert!(text.contains("Page https://a.cz/3"));
        // A model with a small context gets less, every page still in it.
        let small = research_text(&results, &long, 3_000);
        assert!(small.chars().count() <= 3_000);
        assert!(small.contains("Page https://a.cz/4") && small.contains("Pekárna A"));
    }

    #[test]
    fn a_page_of_many_skipped_elements_is_read_in_linear_time() {
        let html = format!("<p>Pekárna</p>{}<p>Brno</p>", "<svg><path/></SVG>".repeat(150_000));
        let started = std::time::Instant::now();
        let page = read_page(&html);
        assert_eq!(page.text, "Pekárna\nBrno");
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    }

    #[test]
    fn a_page_of_many_ampersands_is_read_in_linear_time() {
        let amps = "&".repeat(1_000_000);
        let started = std::time::Instant::now();
        assert_eq!(decoded(&amps), amps);
        assert_eq!(read_page(&format!("<p>{amps}</p>")).text, amps);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        // A reference still ends at its ';' within ten bytes, also after letters of several bytes.
        assert_eq!(decoded("&#x10FFFF;&amp;ž&#382;&ž;&123456789;&nbsp"), "\u{10FFFF}&žž&ž;&123456789;&nbsp");
    }

    #[test]
    fn a_page_on_the_local_network_is_read_only_when_the_request_named_it() {
        let url = |text: &str| Url::parse(text).unwrap();
        for local in ["http://localhost:8080/", "http://127.0.0.1/", "http://192.168.1.1/admin", "http://10.0.0.5/", "http://172.16.0.1/", "http://169.254.169.254/latest/meta-data", "http://[::1]/", "http://[fd00::1]/", "http://[fe80::1]/", "http://[::ffff:192.168.1.1]/", "http://router.local/", "http://0.0.0.0/"] {
            assert!(!may_read(&url(local), &[]), "{local}");
        }
        for public in ["https://bakerini.cz/kontakt", "http://8.8.8.8/", "https://[2001:db8::1]/", "https://172.32.0.1/"] {
            assert!(may_read(&url(public), &[]), "{public}");
        }
        assert!(may_read(&url("http://192.168.1.10/menu"), &[url("http://192.168.1.10/")]));
        assert!(!may_read(&url("http://192.168.1.11/"), &[url("http://192.168.1.10/")]));
    }

    #[test]
    fn a_name_or_an_address_that_only_a_local_network_has_is_local() {
        let url = |text: &str| Url::parse(text).unwrap();
        for local in [
            "http://router/",
            "http://nas.lan/",
            "http://printer.internal/",
            "http://box.home.arpa/",
            "http://ROUTER.LOCAL./",
            "http://0.1.2.3/",
            "http://192.0.0.8/",
            "http://198.18.0.1/",
            "http://224.0.0.1/",
            "http://255.255.255.255/",
            "http://[::7f00:1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://[2002:c0a8:101::1]/",
            // IPv4-translated, NAT64 of a local network, and Teredo.
            "http://[::ffff:0:c0a8:101]/",
            "http://[64:ff9b:1::7f00:1]/",
            "http://[2001:0:808:808::1]/",
            "http://[fec0::1]/",
            "http://[ff02::1]/",
        ] {
            assert!(!may_read(&url(local), &[]), "{local}");
        }
        for public in ["https://internal.example.com/", "https://lan.cz/", "https://[64:ff9b::808:808]/", "https://[2002:808:808::1]/", "https://[::ffff:0:808:808]/", "https://[2001:4860:4860::8888]/", "http://198.20.0.1/", "http://192.0.2.1/"] {
            assert!(may_read(&url(public), &[]), "{public}");
        }
        // What a public name resolves to is checked by its address.
        let ip = |text: &str| text.parse::<std::net::IpAddr>().unwrap();
        assert!(is_local_address(ip("127.0.0.1")) && is_local_address(ip("192.168.1.1")) && is_local_address(ip("169.254.169.254")) && is_local_address(ip("::ffff:10.0.0.1")));
        assert!(!is_local_address(ip("93.184.216.34")) && !is_local_address(ip("2606:2800:220:1::1")));
        assert!(typed_host(&url("http://nas.lan/a"), &[url("http://nas.lan/")]) && !typed_host(&url("http://nas.lan/"), &[url("http://firma.cz/")]));
    }

    #[test]
    fn legal_pages_are_not_read() {
        assert!(says_nothing("https://bakchus.cz/ochrana-osobnich-udaju") && says_nothing("https://a.cz/en/privacy-policy") && says_nothing("https://a.cz/cookies"));
        assert!(!says_nothing("https://a.cz/o-nas") && !says_nothing("https://a.cz/nase-nabidka"));
        // A site's own name says nothing of its pages.
        assert!(!says_nothing("https://kosik.cz/") && !says_nothing("https://www.cartier.com/historie") && !says_nothing("https://cookie-bakery.cz/o-nas"));
        assert!(says_nothing("https://kosik.cz/login"));
        let base = Url::parse("https://a.cz/").unwrap();
        assert_eq!(links_to_follow(&base, &["/gdpr".to_string(), "/o-nas".to_string()], 3), [Url::parse("https://a.cz/o-nas").unwrap()]);
    }

    #[test]
    fn a_page_is_the_same_page_however_its_address_is_written() {
        assert_eq!(page_key("https://www.bakerini.cz/kontakt/"), page_key("http://bakerini.cz/kontakt#mapa"));
        assert_ne!(page_key("https://bakerini.cz/kontakt"), page_key("https://bakerini.cz/produkty"));
        assert_ne!(page_key("https://a.cz/?p=1"), page_key("https://a.cz/?p=2"));
    }

    #[test]
    fn search_results_are_read_with_the_addresses_they_send_on_to() {
        let block = |title: &str, target: &str, snippet: &str| {
            format!(
                r#"<div class="result results_links results_links_deep web-result "><div class="links_main links_deep result__body"><h2 class="result__title">
                <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg={target}&amp;rut=272f">{title}</a></h2>
                <div class="result__extras"><a class="result__url" href="//duckduckgo.com/l/?uddg={target}&amp;rut=272f">www.bakerini.cz</a></div>
                <a class="result__snippet" href="//duckduckgo.com/l/?uddg={target}&amp;rut=272f">{snippet}</a><div class="clear"></div></div></div>"#
            )
        };
        let html = [
            block("Bakerini · Pekárna v Hybešově ulici, Brno", "https%3A%2F%2Fwww.bakerini.cz%2F", "Čerstvé pečivo v srdci Brna, na <b>Hybešově</b> 35."),
            block("CROCUS &amp; syn | Brno", "https%3A%2F%2Fwww.crocus.cz%2F", "Lahodné pekařské výrobky."),
            block("Again", "https%3A%2F%2Fwww.crocus.cz%2F", "Same address."),
            r#"<a class="result__a" href="https://duckduckgo.com/y.js?ad_provider=x">Ad</a>"#.to_string(),
        ]
        .concat();
        let results = read_results(&html);
        assert_eq!(
            results,
            vec![
                SearchResult { title: "Bakerini · Pekárna v Hybešově ulici, Brno".into(), url: "https://www.bakerini.cz/".into(), snippet: "Čerstvé pečivo v srdci Brna, na Hybešově 35.".into() },
                SearchResult { title: "CROCUS & syn | Brno".into(), url: "https://www.crocus.cz/".into(), snippet: "Lahodné pekařské výrobky.".into() },
            ]
        );
        assert_eq!(search_address("pekárna brno"), "https://html.duckduckgo.com/html/?q=pek%C3%A1rna+brno");
    }

    #[test]
    fn addresses_are_found_in_a_request() {
        let found: Vec<String> = addresses_in("Udělej kvíz o firmě podle webu www.pekarna.cz a https://pekarna.cz/o-nas. Piš na info@pekarna.cz, cca 10 otázek.").iter().map(Url::to_string).collect();
        assert_eq!(found, ["https://www.pekarna.cz/", "https://pekarna.cz/o-nas"]);
        assert!(addresses_in("Kvíz o Praze, 10 otázek.").is_empty());
        assert_eq!(addresses_in("podle webu pekarna.cz/o-nas").iter().map(Url::to_string).collect::<Vec<_>>(), ["https://pekarna.cz/o-nas"]);
        // A date or a number with a slash is no address.
        assert!(addresses_in("Kolo 1.5/3 a datum 12.3/2024").is_empty());
    }

    #[test]
    fn a_file_name_in_a_request_is_no_site() {
        let found = |text: &str| addresses_in(text).iter().map(Url::to_string).collect::<Vec<_>>();
        assert!(found("Udělej kvíz z prezentace firma.pptx").is_empty());
        assert_eq!(found("podle quiz.json a otazky.docx a foto.JPG, final.quiz pak pekarna.cz"), ["https://pekarna.cz/"]);
        // A scheme or www. makes one a site whatever its ending.
        assert_eq!(found("viz https://example.zip a www.firma.mov"), ["https://example.zip/", "https://www.firma.mov/"]);
    }

    #[test]
    fn typed_addresses_become_web_addresses() {
        assert_eq!(web_address(" pekarna.cz ").unwrap().as_str(), "https://pekarna.cz/");
        assert_eq!(web_address("http://www.pekarna.cz/o-nas").unwrap().as_str(), "http://www.pekarna.cz/o-nas");
        for bad in ["", "ftp://pekarna.cz", "file:///etc/passwd", "https://user:pw@pekarna.cz", "pekarna", "javascript:alert(1)"] {
            assert!(web_address(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_pages_character_set_is_followed() {
        let cp1250 = [0x50, 0xf8, 0xed, 0x6c, 0x69, 0x9a];
        assert_eq!(page_html(&cp1250, Some("text/html; charset=windows-1250")), "Příliš");
        let declared = [b"<meta charset=\"windows-1250\">".as_slice(), &cp1250].concat();
        assert!(page_html(&declared, Some("text/html")).ends_with("Příliš"));
        assert_eq!(page_html("Příliš".as_bytes(), None), "Příliš");
    }
}
