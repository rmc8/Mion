//! Minimal HTML head scanner for icon discovery (`<link>`, `<meta>`, JSON-LD `<script>`).

use serde_json::Value;
use url::Url;

/// Best declared icon in an HTML page: `apple-touch-icon`, JSON-LD logo, `og:image`,
/// then the largest `<link rel="icon">`.
pub(super) fn find_icon(html: &str, base: &Url) -> Option<String> {
    let mut best: Option<(u8, u32, String)> = None;
    let mut offer = |rank: u8, size: u32, href: &str| {
        let Some(url) = absolute(href, base) else {
            return;
        };
        let better = match &best {
            None => true,
            Some((current_rank, current_size, _)) => {
                rank < *current_rank || (rank == *current_rank && size > *current_size)
            }
        };
        if better {
            best = Some((rank, size, url));
        }
    };

    for tag in Tags::new(html) {
        match tag.name.as_str() {
            "link" => {
                let rel = tag.attr("rel").unwrap_or_default().to_ascii_lowercase();
                let Some(href) = tag.attr("href") else {
                    continue;
                };
                let size = largest_size(&tag.attr("sizes").unwrap_or_default());
                if rel.split_whitespace().any(|r| r.starts_with("apple-touch-icon")) {
                    offer(0, size, &href);
                } else if rel.split_whitespace().any(|r| r == "icon") {
                    offer(3, size, &href);
                }
            }
            "meta" => {
                let key = tag
                    .attr("property")
                    .or_else(|| tag.attr("name"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(key.as_str(), "og:image" | "og:image:url" | "og:image:secure_url")
                    && let Some(content) = tag.attr("content")
                {
                    offer(2, 0, &content);
                }
            }
            "script" => {
                let is_json_ld = tag
                    .attr("type")
                    .is_some_and(|value| value.to_ascii_lowercase().contains("ld+json"));
                if is_json_ld
                    && let Ok(json) = serde_json::from_str::<Value>(tag.body)
                    && let Some(logo) = json_ld_logo(&json, 0)
                {
                    offer(1, 0, &logo);
                }
            }
            _ => {}
        }
    }
    best.map(|(_, _, url)| url)
}

fn absolute(href: &str, base: &Url) -> Option<String> {
    let url = base.join(href.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn largest_size(sizes: &str) -> u32 {
    sizes
        .split_whitespace()
        .filter_map(|size| {
            if size.eq_ignore_ascii_case("any") {
                return Some(512);
            }
            let lower = size.to_ascii_lowercase();
            let (width, height) = lower.split_once('x')?;
            Some(width.parse::<u32>().ok()?.max(height.parse::<u32>().ok()?))
        })
        .max()
        .unwrap_or(0)
}

fn json_ld_logo(value: &Value, depth: u8) -> Option<String> {
    fn url_of(value: &Value) -> Option<String> {
        match value {
            Value::String(text) => Some(text.clone()),
            Value::Object(map) => map.get("url").and_then(Value::as_str).map(String::from),
            Value::Array(items) => items.iter().find_map(url_of),
            _ => None,
        }
    }
    if depth > 8 {
        return None;
    }
    match value {
        Value::Object(map) => map
            .get("logo")
            .and_then(url_of)
            .or_else(|| map.values().find_map(|item| json_ld_logo(item, depth + 1))),
        Value::Array(items) => items.iter().find_map(|item| json_ld_logo(item, depth + 1)),
        _ => None,
    }
}

struct Tag<'a> {
    name: String,
    attrs: Vec<(String, String)>,
    body: &'a str,
}

impl Tag<'_> {
    fn attr(&self, name: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| decode_entities(value))
    }
}

struct Tags<'a> {
    html: &'a str,
    pos: usize,
}

impl<'a> Tags<'a> {
    fn new(html: &'a str) -> Self {
        Self { html, pos: 0 }
    }
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        let bytes = self.html.as_bytes();
        loop {
            let start = self.pos + self.html.get(self.pos..)?.find('<')?;
            let rest = &self.html[start..];
            if rest.starts_with("<!--") {
                self.pos = start + rest.find("-->").map_or(rest.len(), |end| end + 3);
                continue;
            }
            let mut i = start + 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            if i == start + 1 {
                self.pos = start + 1;
                continue;
            }
            let name = self.html[start + 1..i].to_ascii_lowercase();
            let (attrs, end) = parse_attrs(self.html, i);
            let end = end.min(self.html.len());
            self.pos = end;
            let mut body = "";
            if name == "script" {
                let rest = &self.html[end..];
                let close = find_ascii_ci(rest, "</script").unwrap_or(rest.len());
                body = &rest[..close];
                self.pos = end + close;
            }
            return Some(Tag { name, attrs, body });
        }
    }
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn parse_attrs(html: &str, mut pos: usize) -> (Vec<(String, String)>, usize) {
    let bytes = html.as_bytes();
    let mut attrs = Vec::new();
    loop {
        while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b'/') {
            pos += 1;
        }
        if pos >= bytes.len() {
            return (attrs, pos);
        }
        if bytes[pos] == b'>' {
            return (attrs, pos + 1);
        }
        let key_start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && !matches!(bytes[pos], b'=' | b'>' | b'/') {
            pos += 1;
        }
        let key = html[key_start..pos].to_ascii_lowercase();
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let mut value = String::new();
        if pos < bytes.len() && bytes[pos] == b'=' {
            pos += 1;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && matches!(bytes[pos], b'"' | b'\'') {
                let quote = bytes[pos];
                let value_start = pos + 1;
                let value_end = bytes[value_start..]
                    .iter()
                    .position(|&byte| byte == quote)
                    .map_or(bytes.len(), |end| value_start + end);
                value = html[value_start..value_end].to_string();
                pos = (value_end + 1).min(bytes.len());
            } else {
                let value_start = pos;
                while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'>' {
                    pos += 1;
                }
                value = html[value_start..pos].to_string();
            }
        }
        if !key.is_empty() {
            attrs.push((key, value));
        }
    }
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x2F;", "/")
        .replace("&#47;", "/")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://www.example.it/").unwrap()
    }

    #[test]
    fn icon_priority_prefers_apple_touch_then_json_ld_logo_then_og_image() {
        let html = r#"<html><head>
            <link rel="icon" href="/favicon.ico" sizes="32x32">
            <meta property="og:image" content="https://cdn.example.it/share.jpg">
            <link rel="apple-touch-icon" sizes="180x180" href="/apple.png">
        </head></html>"#;
        assert_eq!(
            find_icon(html, &base()).as_deref(),
            Some("https://www.example.it/apple.png")
        );

        let html = r#"<head>
            <link rel="icon" href="https://www.capital.it/favicon.ico" />
            <meta content="https://www.capital.it/share.jpg" property="og:image">
            <SCRIPT type="application/ld+json">
            {"@context":"https://schema.org","logo":{"@type":"ImageObject","url":"https://www.capital.it/img/logo.png"}}
            </script>
        </head>"#;
        assert_eq!(
            find_icon(html, &base()).as_deref(),
            Some("https://www.capital.it/img/logo.png")
        );
    }

    #[test]
    fn largest_declared_icon_wins_and_entities_decode() {
        let html = r#"<link rel="shortcut icon" href="/i16.png" sizes="16x16">
            <link rel=icon href="/i?s=192&amp;v=2" sizes="192x192">
            <link rel="apple-touch-icon" href="/commented.png">"#;
        assert_eq!(
            find_icon(html, &base()).as_deref(),
            Some("https://www.example.it/commented.png")
        );
        let html = r#"<link rel="shortcut icon" href="/i16.png" sizes="16x16">
            <link rel=icon href="/i?s=192&amp;v=2" sizes="192x192">"#;
        assert_eq!(
            find_icon(html, &base()).as_deref(),
            Some("https://www.example.it/i?s=192&v=2")
        );
    }

    #[test]
    fn malformed_markup_never_panics() {
        for html in [
            "<link =\"x\"é rel=icon href=/a.png>",
            "<script =",
            "<!-- unterminated",
            "<<<>>",
        ] {
            let _ = find_icon(html, &base());
        }
    }

    #[test]
    fn nothing_usable() {
        let html =
            r#"<link rel="stylesheet" href="/a.css"><meta property="og:image" content="data:image/png;base64,AAA">"#;
        assert_eq!(find_icon(html, &base()), None);
        assert_eq!(find_icon("", &base()), None);
        assert_eq!(find_icon("<", &base()), None);
    }
}
