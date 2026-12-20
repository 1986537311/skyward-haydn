//! A page of the web, read and shown as text: the recovery has no browser
//! engine, so the browser page takes a page's words and its links, and the
//! words an image is named by in its place.

use anyhow::{bail, Context, Result};
use std::io::Read;

/// The most of a page that is read: a page's text is what matters, and a
/// page larger than this is cut off rather than held whole.
pub const MOST: u64 = 8 * 1024 * 1024;

/// A link on the page: the words it is written on and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub text: String,
    pub href: String,
}

/// A page, as its words and its links.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    /// The page's `<title>`, where it has one.
    pub title: Option<String>,
    /// The page's words, one line per block.
    pub text: String,
    /// The links on the page, in the order they are written.
    pub links: Vec<Link>,
}

/// Read the page at `url` and take its words. The server's answer is taken
/// whatever its status: the caller says what a status means.
pub fn fetch(agent: &ureq::Agent, url: &str) -> Result<Page> {
    let mut response = agent
        .get(url)
        .header("User-Agent", "Skyward")
        .header("Accept", "text/html, */*")
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .take(MOST + 1)
        .read_to_string(&mut body)
        .with_context(|| format!("read the answer of {url}"))?;
    if !status.is_success() {
        bail!("{url} answered {status}");
    }
    Ok(parse(&body))
}

/// Take a page's words out of its HTML: the title, the text of each block
/// on its own line, and the links with the words they are written on.
pub fn parse(html: &str) -> Page {
    let mut page = Page::default();
    let lower = html.to_ascii_lowercase();
    page.title = between(html, &lower, "title").map(|t| decode(t).trim().to_string());
    let mut text = String::new();
    let mut skip = 0usize;
    let mut in_anchor = false;
    let mut anchor_text = String::new();
    let mut anchor_href = String::new();
    for part in html.split('<') {
        if part.is_empty() {
            continue;
        }
        // Everything up to the first '>' is the tag; the rest is text.
        let (tag, rest) = match part.split_once('>') {
            Some((tag, rest)) => (tag, rest),
            None => (part, ""),
        };
        let tag_lower = tag.to_ascii_lowercase();
        let name = tag_lower.split_whitespace().next().unwrap_or("");
        if name == "script" || name == "style" || name == "title" || name == "head" {
            skip += 1;
        } else if name.starts_with("/script") || name.starts_with("/style") || name.starts_with("/title") || name.starts_with("/head") {
            skip = skip.saturating_sub(1);
        }
        if skip > 0 {
            continue;
        }
        if name == "a" || name.starts_with("a ") {
            in_anchor = true;
            anchor_text.clear();
            anchor_href = attribute(tag, "href").map(decode).unwrap_or_default();
        } else if name == "/a" {
            if in_anchor {
                let text = collapse(&decode(&anchor_text));
                let href = anchor_href.trim().to_string();
                if !href.is_empty() && !text.is_empty() {
                    page.links.push(Link { text, href });
                }
            }
            in_anchor = false;
        } else if name == "img" {
            let alt = attribute(tag, "alt").map(|a| decode(a).trim().to_string()).unwrap_or_default();
            if !alt.is_empty() {
                if !text.ends_with(' ') {
                    text.push(' ');
                }
                text.push('[');
                text.push_str(&alt);
                text.push(']');
            }
            if in_anchor && anchor_text.is_empty() {
                anchor_text = attribute(tag, "alt").map(|a| decode(a).trim().to_string()).unwrap_or_default();
            }
        } else if BLOCK.contains(&name) {
            if !text.trim().is_empty() {
                text.push('\n');
            }
        }
        if !rest.is_empty() {
            text.push_str(rest);
            if in_anchor {
                anchor_text.push_str(rest);
            }
        }
    }
    page.text = text.lines().map(|line| collapse(line)).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    page
}

/// The tags that end a line of text.
const BLOCK: &[&str] = &["p", "/p", "br", "br/", "h1", "/h1", "h2", "/h2", "h3", "/h3", "h4", "/h4", "h5", "/h5", "h6", "/h6", "div", "/div", "li", "/li", "tr", "/tr", "table", "/table", "section", "/section", "article", "/article"];

/// The value of `name` in a tag's attributes, by its place.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{}=", name.to_ascii_lowercase());
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&needle) {
        let at = from + pos;
        let before = &tag[..at];
        // A whole attribute name: the tag begins or whitespace is before it.
        if before.is_empty() || before.chars().last().is_some_and(|c| c.is_whitespace() || c == '/') {
            return Some(value(&tag[at + needle.len()..]));
        }
        from = at + needle.len();
    }
    None
}

/// The value after `name=`, its quotes off and its end at whitespace.
fn value(rest: &str) -> &str {
    let rest = rest.trim_start();
    if let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
        rest[1..].split(q).next().unwrap_or("")
    } else {
        rest.split(char::is_whitespace).next().unwrap_or("")
    }
}

/// The text between `<name>` and `</name>`, by the lower-cased source.
fn between<'a>(html: &'a str, lower: &str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let start = lower.find(&open)?;
    let start = start + open.len();
    let after = lower[start..].find('>')? + start + 1;
    let close = format!("</{name}");
    let end = lower[after..].find(&close)? + after;
    Some(&html[after..end])
}

/// The entities a page writes as their characters.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some(end) = after.find(';') {
            let name = &after[..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "39" => Some('\''),
                "nbsp" => Some(' '),
                _ => name.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32))
                    .or_else(|| name.strip_prefix('#').and_then(|d| d.parse::<u32>().ok().and_then(char::from_u32))),
            };
            if let Some(c) = c {
                out.push(c);
                rest = &after[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// One space between words, and none at the ends.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reads_its_title_text_and_links() {
        let html = "<html><head><title>Hello &amp; hi</title></head><body><h1>Head</h1><p>A <a href=\"/one\">first</a> link and an <img src=\"x.png\" alt=\"a picture\">.</p><p>Second <b>bold</b> line.</p></body></html>";
        let page = parse(html);
        assert_eq!(page.title.as_deref(), Some("Hello & hi"));
        assert_eq!(page.text, "Head\nA first link and an [a picture].\nSecond bold line.");
        assert_eq!(page.links, vec![Link { text: "first".into(), href: "/one".into() }]);
    }

    #[test]
    fn entities_become_their_characters() {
        assert_eq!(decode("a&amp;b &lt; c&#39;d&#x20;e&nbsp;f"), "a&b < c'd e f");
    }

    #[test]
    fn scripts_and_styles_are_left_out() {
        let html = "<p>Keep</p><script>var x = '<p>Drop</p>';</script><style>p{}</style><p>Also keep</p>";
        assert_eq!(parse(html).text, "Keep\nAlso keep");
    }

    #[test]
    fn an_attribute_reads_with_or_without_quotes() {
        assert_eq!(attribute("a href=\"/x\"", "href"), Some("/x"));
        assert_eq!(attribute("a href='/y'", "href"), Some("/y"));
        assert_eq!(attribute("a href=/z", "href"), Some("/z"));
        assert_eq!(attribute("a href=\"\"", "href"), Some(""));
    }
}
