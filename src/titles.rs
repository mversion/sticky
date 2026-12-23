//! Real titles for shared links. Apps like Reddit share only the address, so phone shares used
//! to be titled with the site's name ("Reddit.com"). The helper looks those up and renames them.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

fn host(link: &str) -> Option<String> {
    let rest = link.split_once("://")?.1;
    let h = rest.split(['/', '?', '#']).next()?.split(':').next()?.to_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h);
    let h = h.strip_prefix("m.").unwrap_or(h);
    let h = h.strip_prefix("old.").unwrap_or(h);
    (!h.is_empty()).then(|| h.to_string())
}

/// The title is only the link's site name ("Reddit.com", "reddit") or "Shared".
pub fn weak(title: &str, link: &str) -> bool {
    let t = title.trim().to_lowercase();
    let t = t.strip_prefix("www.").unwrap_or(&t);
    if t.is_empty() || t == "shared" {
        return true;
    }
    let Some(h) = host(link) else { return false };
    let site = h.rsplit_once('.').map_or(h.as_str(), |(a, _)| a);
    let site = site.rsplit('.').next().unwrap_or(site);
    t == h || t == site || t.replace(' ', "") == h
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..j];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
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

fn clean(s: &str) -> String {
    let t = decode(s).split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > 200 {
        let cut: String = t.chars().take(180).collect();
        format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a))
    } else {
        t
    }
}

/// og:title, then twitter:title, then <title>
fn page_title(html: &str) -> Option<String> {
    let low = html.to_lowercase();
    for p in ["og:title", "twitter:title"] {
        let mut from = 0;
        while let Some(i) = low[from..].find("<meta").map(|i| i + from) {
            let end = low[i..].find('>').map_or(low.len(), |e| i + e);
            let tag = &low[i..end];
            if tag.contains(&format!("\"{p}\"")) || tag.contains(&format!("'{p}'")) {
                if let Some(c) = tag.find("content=") {
                    let q = html[i + c + 8..].chars().next()?;
                    if q == '"' || q == '\'' {
                        let start = i + c + 9;
                        if let Some(e) = html[start..].find(q) {
                            return Some(html[start..start + e].to_string());
                        }
                    }
                }
            }
            from = end;
        }
    }
    let a = low.find("<title")?;
    let a = a + low[a..].find('>')? + 1;
    let b = a + low[a..].find("</title")?;
    Some(html[a..b].to_string())
}

fn oembed(url: &str) -> Option<String> {
    let (_, body) = crate::net::fetch_page(url, 256 * 1024).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&body).ok()?;
    v["title"].as_str().map(str::to_string)
}

/// Look up a link's real title (a few seconds), or None.
pub fn lookup(link: &str) -> Option<String> {
    let mut url = link.to_string();
    let mut h = host(&url)?;
    // Reddit's app shares short /s/ links: follow them to the post first
    if (h.ends_with("reddit.com") && url.contains("/s/")) || h == "redd.it" {
        if let Ok((fin, _)) = crate::net::fetch_page(&url, 1) {
            url = fin;
            h = host(&url).unwrap_or(h);
        }
    }
    let t = if h.ends_with("reddit.com") {
        oembed(&format!("https://www.reddit.com/oembed?url={}", enc(&url)))
    } else if h.ends_with("youtube.com") || h == "youtu.be" {
        oembed(&format!("https://www.youtube.com/oembed?url={}&format=json", enc(&url)))
    } else {
        let (_, body) = crate::net::fetch_page(&url, 400 * 1024).ok()?;
        page_title(&String::from_utf8_lossy(&body))
    }?;
    let t = clean(&t);
    (!t.is_empty() && !weak(&t, &url)).then_some(t)
}

/// Links already tried this run, so a page with no title isn't fetched again and again.
static TRIED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Rename items titled only with their link's site name. Returns how many were renamed.
pub fn fix_items() -> usize {
    let data = crate::store::load();
    let todo: Vec<(u64, String, String)> = data
        .items
        .iter()
        .filter_map(|i| {
            // web pages only: an app link (claude://) has no page to read a title from
            let link = crate::parse::links(&format!("{} {}", i.text, i.notes)).into_iter().find(|l| !crate::parse::is_app_link(l))?;
            weak(&i.text, &link).then(|| (i.id, i.text.clone(), link))
        })
        .collect();
    let mut n = 0;
    for (id, old, link) in todo {
        {
            let mut g = TRIED.lock().unwrap();
            if !g.get_or_insert_with(HashSet::new).insert(link.clone()) {
                continue;
            }
        }
        let Some(t) = lookup(&link) else { continue };
        let changed = crate::store::update(|d| match d.get_mut(id) {
            Some(i) if i.text == old => {
                i.text = t.clone();
                true
            }
            _ => false,
        });
        if changed {
            n += 1;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    n
}

/// The helper's background job: soon after starting, then every 10 minutes (shares from the
/// phone arrive through sync).
pub fn start() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            fix_items();
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_titles() {
        let l = "https://www.reddit.com/r/ClaudeDesign/comments/1ypksfs/how_to/";
        assert!(weak("Reddit.com", l));
        assert!(weak("reddit", l));
        assert!(weak("Shared", l));
        assert!(!weak("How to get good dashboards design?", l));
        assert!(!weak("Reddit thread to read", l));
        assert!(weak("noerlabs.com", "https://noerlabs.com/atelier"));
    }

    #[test]
    fn titles_from_pages() {
        assert_eq!(page_title(r#"<head><meta property="og:title" content="A &amp; B"><title>x</title>"#).map(|t| clean(&t)), Some("A & B".into()));
        assert_eq!(page_title("<title>\n  Hello &#8211; world </title>").map(|t| clean(&t)), Some("Hello – world".into()));
        assert_eq!(enc("https://a.b/c?d=1"), "https%3A%2F%2Fa.b%2Fc%3Fd%3D1");
    }
}

#[cfg(test)]
mod live {
    /// cargo test --release -- --ignored live_lookup --nocapture
    #[test]
    #[ignore]
    fn live_lookup() {
        for l in ["https://www.reddit.com/r/ClaudeDesign/comments/1ypksfs/how_to_get_good_dashboards_design/", "https://noerlabs.com/atelier", "https://www.youtube.com/watch?v=dQw4w9WgXcQ"] {
            println!("{l} -> {:?}", super::lookup(l));
        }
    }
}
