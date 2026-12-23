//! Formatting in notes: a small part of Markdown, read one line at a time so plain notes look
//! just as they did. Headings (`# `, `## `, `### `), bullets (`- `), numbered lists (`1. `),
//! checklists (`- [ ] `), quotes (`> `), a rule (`---`), and inside a line **bold**, *italic*,
//! ~~struck~~, `code` and links. A picture sits on a line of its own as
//! `![picture](img:<name>)`, where the name is the start of its SHA-256, so the same picture is
//! the same file on every device.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Blank,
    Heading(u8),
    Bullet,
    /// The number as typed, and its mark (`.` or `)`)
    Number(u32, char),
    Check(bool),
    Quote,
    Rule,
    Picture(String),
}

#[derive(Debug, PartialEq)]
pub struct Line<'a> {
    pub kind: Kind,
    /// Nesting level (two spaces or a tab each)
    pub indent: usize,
    /// Everything before the text: the indent and the list mark
    pub prefix: &'a str,
    pub body: &'a str,
}

/// What kind of line this is, and where its text starts.
pub fn line(s: &str) -> Line<'_> {
    let t = s.trim_start_matches([' ', '\t']);
    let lead = s.len() - t.len();
    let indent = s[..lead].chars().map(|c| if c == '\t' { 2 } else { 1 }).sum::<usize>() / 2;
    let mk = |kind, n: usize| Line { kind, indent, prefix: &s[..lead + n], body: &s[lead + n..] };
    if t.trim().is_empty() {
        return mk(Kind::Blank, t.len());
    }
    if lead == 0 {
        for (h, level) in [("### ", 3), ("## ", 2), ("# ", 1)] {
            if t.starts_with(h) {
                return mk(Kind::Heading(level), h.len());
            }
        }
    }
    if let Some(name) = picture(t.trim_end()) {
        return mk(Kind::Picture(name), t.len());
    }
    if matches!(t.trim_end(), "---" | "***" | "___") {
        return mk(Kind::Rule, t.len());
    }
    for b in ["- ", "* ", "+ ", "• "] {
        if let Some(r) = t.strip_prefix(b) {
            for (c, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if r.starts_with(c) {
                    return mk(Kind::Check(done), b.len() + c.len());
                }
            }
            for (c, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if r == c {
                    return mk(Kind::Check(done), b.len() + c.len());
                }
            }
            return mk(Kind::Bullet, b.len());
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        for mark in ['.', ')'] {
            if t[digits..].starts_with(mark) && t[digits + 1..].starts_with(' ') {
                return mk(Kind::Number(t[..digits].parse().unwrap_or(1), mark), digits + 2);
            }
        }
    }
    if t.starts_with("> ") {
        return mk(Kind::Quote, 2);
    }
    if t == ">" {
        return mk(Kind::Quote, 1);
    }
    mk(Kind::Text, 0)
}

/// The picture's name, when the line is just a picture.
pub fn picture(t: &str) -> Option<String> {
    let rest = t.strip_prefix("![")?;
    let at = rest.find("](img:")?;
    let name = rest[at + 6..].strip_suffix(')')?;
    name_ok(name).then(|| name.to_string())
}

/// A picture name as Sticky makes them: lower-case hex, a dot and the type.
pub fn name_ok(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else { return false };
    (16..=64).contains(&stem.len()) && stem.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) && ["png", "jpg", "gif", "webp"].contains(&ext)
}

/// Every picture the notes use (wherever it is written).
pub fn pictures(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut rest = text;
    while let Some(at) = rest.find("](img:") {
        let tail = &rest[at + 6..];
        let end = tail.find(')').unwrap_or(tail.len());
        let name = &tail[..end];
        if name_ok(name) && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
        rest = &tail[end..];
    }
    out
}

/// The text written for a picture.
pub fn picture_line(name: &str) -> String {
    format!("![picture](img:{name})")
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Fmt {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// The `**`, `*`, `~~`, backticks and link brackets themselves
    pub marker: bool,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub fmt: Fmt,
    pub url: Option<String>,
}

/// The line's text in runs of the same style, covering every byte (markers included).
pub fn spans(s: &str) -> Vec<Span> {
    fn push(out: &mut Vec<Span>, r: Range<usize>, fmt: Fmt, url: Option<String>) {
        if r.start >= r.end {
            return;
        }
        if url.is_none()
            && let Some(l) = out.last_mut()
            && l.fmt == fmt
            && l.url.is_none()
            && l.range.end == r.start
        {
            l.range.end = r.end;
            return;
        }
        out.push(Span { range: r, fmt, url });
    }
    // a mark opens a style when text follows it straight away and the same mark closes it later
    let opens = |from: usize, m: &str| {
        let rest = &s[from..];
        rest.chars().next().is_some_and(|c| !c.is_whitespace()) && rest.find(m).is_some_and(|k| k > 0 && !rest[..k].ends_with(char::is_whitespace))
    };
    let word_start = |i: usize| i == 0 || s[..i].ends_with(|c: char| c.is_whitespace() || "([{\"'<".contains(c));
    let mut out: Vec<Span> = vec![];
    let (mut bold, mut italic, mut strike) = (false, false, false);
    let mut i = 0;
    while i < s.len() {
        let at = |p: &str| s[i..].starts_with(p);
        let base = Fmt { bold, italic, strike, ..Default::default() };
        let mark = Fmt { marker: true, ..base };
        // web addresses, and the app links parse.rs lists (`claude://…`): no other scheme
        let app = at("claude://");
        if (at("https://") || at("http://") || app) && word_start(i) {
            let end = s[i..].find(char::is_whitespace).map_or(s.len(), |n| i + n);
            let url_end = i + s[i..end].trim_end_matches(['.', ',', ')', ';', ':', '!', '?', '\'', '"', '>']).len();
            if !app || crate::parse::is_app_link(&s[i..url_end]) {
                push(&mut out, i..url_end, Fmt { link: true, ..base }, Some(s[i..url_end].to_string()));
                i = url_end;
                continue;
            }
        }
        if at("`")
            && let Some(n) = s[i + 1..].find('`')
            && n > 0
        {
            let j = i + 1 + n;
            push(&mut out, i..i + 1, mark, None);
            push(&mut out, i + 1..j, Fmt { code: true, ..base }, None);
            push(&mut out, j..j + 1, mark, None);
            i = j + 1;
            continue;
        }
        if at("**") && (bold || opens(i + 2, "**")) {
            push(&mut out, i..i + 2, mark, None);
            bold = !bold;
            i += 2;
            continue;
        }
        if at("~~") && (strike || opens(i + 2, "~~")) {
            push(&mut out, i..i + 2, mark, None);
            strike = !strike;
            i += 2;
            continue;
        }
        if at("*") && !at("**") && (italic || opens(i + 1, "*")) {
            push(&mut out, i..i + 1, mark, None);
            italic = !italic;
            i += 1;
            continue;
        }
        if at("[")
            && let Some(close) = s[i..].find("](")
            && close > 1
        {
            let t_end = i + close;
            if let Some(p) = s[t_end + 2..].find(')') {
                let url = &s[t_end + 2..t_end + 2 + p];
                if (url.starts_with("http://") || url.starts_with("https://") || (url.starts_with("claude://") && crate::parse::is_app_link(url))) && !url.contains(char::is_whitespace) {
                    push(&mut out, i..i + 1, mark, None);
                    push(&mut out, i + 1..t_end, Fmt { link: true, ..base }, Some(url.to_string()));
                    push(&mut out, t_end..t_end + 3 + p, mark, None);
                    i = t_end + 3 + p;
                    continue;
                }
            }
        }
        let n = s[i..].chars().next().map_or(1, char::len_utf8);
        push(&mut out, i..i + n, base, None);
        i += n;
    }
    out
}

/// The line's text without the marks.
pub fn strip(s: &str) -> String {
    spans(s).into_iter().filter(|x| !x.fmt.marker).map(|x| &s[x.range]).collect()
}

/// Notes as plain text (list previews, the reminder pop-up): marks gone, bullets as •,
/// checklists as ☐ / ☑, pictures and rules left out.
pub fn plain(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    for l in text.lines() {
        let p = line(l);
        let pad = "  ".repeat(p.indent);
        let body = strip(p.body);
        match p.kind {
            Kind::Picture(_) | Kind::Rule => continue,
            Kind::Blank => out.push(String::new()),
            Kind::Bullet => out.push(format!("{pad}• {body}")),
            Kind::Number(n, m) => out.push(format!("{pad}{n}{m} {body}")),
            Kind::Check(d) => out.push(format!("{pad}{} {body}", if d { "☑" } else { "☐" })),
            _ => out.push(format!("{pad}{body}")),
        }
    }
    out.join("\n").trim().to_string()
}

// ---------------------------------------------------------------- editing

fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |(b, _)| b)
}
fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Bold (`**`), italic (`*`) or struck (`~~`) on the selection (character positions), or off
/// when it already is. With nothing selected it takes the word at the cursor, or leaves the
/// cursor between a fresh pair. Returns the new text and selection.
pub fn toggle_wrap(text: &str, a: usize, b: usize, m: &str) -> (String, usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let (mut ba, mut bb) = (byte_at(text, a), byte_at(text, b));
    let ml = m.len();
    if ba == bb {
        // the word round the cursor
        let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
        ba = text[..ba].rfind(|c: char| !is_word(c)).map_or(0, |k| k + text[k..].chars().next().map_or(1, char::len_utf8));
        bb += text[bb..].find(|c: char| !is_word(c)).unwrap_or(text.len() - bb);
        if ba == bb {
            let t = format!("{}{m}{m}{}", &text[..ba], &text[ba..]);
            let c = chars(&text[..ba]) + ml;
            return (t, c, c);
        }
    }
    // keep spaces at the ends outside the marks
    let sel = &text[ba..bb];
    ba += sel.len() - sel.trim_start().len();
    bb -= sel.trim_start().len() - sel.trim().len();
    if ba >= bb {
        return (text.to_string(), a, b);
    }
    let sel = &text[ba..bb];
    let solo = |t: &str| m != "*" || !t.ends_with("**");
    // already marked: just outside the selection, or the selection's own ends
    if ba >= ml && text[..ba].ends_with(m) && text[bb..].starts_with(m) && solo(&text[..ba]) {
        let t = format!("{}{}{}", &text[..ba - ml], sel, &text[bb + ml..]);
        let ca = chars(&text[..ba - ml]);
        return (t, ca, ca + chars(sel));
    }
    if sel.len() > 2 * ml && sel.starts_with(m) && sel.ends_with(m) && (m != "*" || !sel.starts_with("**")) {
        let inner = &sel[ml..sel.len() - ml];
        let t = format!("{}{}{}", &text[..ba], inner, &text[bb..]);
        let ca = chars(&text[..ba]);
        return (t, ca, ca + chars(inner));
    }
    let t = format!("{}{m}{sel}{m}{}", &text[..ba], &text[bb..]);
    let ca = chars(&text[..ba]) + ml;
    (t, ca, ca + chars(sel))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineStyle {
    /// None → # → ## → ### → none
    Heading,
    Bullet,
    Number,
    Check,
    Quote,
}

/// Turn a line style on (or off, when the first line already has it) for every line the
/// selection touches. Returns the new text and selection.
pub fn toggle_lines(text: &str, a: usize, b: usize, style: LineStyle) -> (String, usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    let start = text[..ba].rfind('\n').map_or(0, |k| k + 1);
    let end = text[bb..].find('\n').map_or(text.len(), |k| bb + k);
    let block = &text[start..end];
    let lines: Vec<&str> = block.split('\n').collect();
    let first = line(lines[0]);
    let off = match style {
        LineStyle::Heading => first.kind == Kind::Heading(3),
        LineStyle::Bullet => first.kind == Kind::Bullet,
        LineStyle::Number => matches!(first.kind, Kind::Number(..)),
        LineStyle::Check => matches!(first.kind, Kind::Check(_)),
        LineStyle::Quote => first.kind == Kind::Quote,
    };
    let mut n = 0;
    let mut first_shift: isize = 0;
    let new: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let p = line(l);
            let pad = "  ".repeat(p.indent);
            // pictures and rules have no text to style
            if matches!(p.kind, Kind::Picture(_) | Kind::Rule) {
                return l.to_string();
            }
            let body = if p.kind == Kind::Blank { "" } else { p.body };
            let prefix = if off {
                if style == LineStyle::Heading { String::new() } else { pad.clone() }
            } else {
                match style {
                    LineStyle::Heading => match first.kind {
                        Kind::Heading(1) => "## ".into(),
                        Kind::Heading(2) => "### ".into(),
                        _ => "# ".into(),
                    },
                    LineStyle::Bullet => format!("{pad}- "),
                    LineStyle::Number => {
                        n += 1;
                        format!("{pad}{n}. ")
                    }
                    LineStyle::Check => format!("{pad}- [ ] "),
                    LineStyle::Quote => "> ".into(),
                }
            };
            if k == 0 {
                first_shift = chars(&prefix) as isize - chars(p.prefix) as isize;
                if p.kind == Kind::Blank {
                    first_shift = chars(&prefix) as isize - chars(l) as isize;
                }
            }
            format!("{prefix}{body}")
        })
        .collect();
    let joined = new.join("\n");
    let t = format!("{}{}{}", &text[..start], joined, &text[end..]);
    let s0 = chars(&text[..start]);
    if lines.len() == 1 {
        // one line: the cursor stays on the same letter
        let old_prefix = chars(first.prefix);
        let pos = |c: usize| {
            let into = c as isize - s0 as isize;
            let into = if into < old_prefix as isize { old_prefix as isize } else { into };
            (s0 as isize + into + first_shift).max(s0 as isize) as usize
        };
        return (t, pos(a), pos(b));
    }
    (t, s0, s0 + chars(&joined))
}

/// After Enter inside a list: carry the list on to the new line, or end the list when the item
/// was left empty. `c` is the cursor (character position) just after the new line.
pub fn continue_list(text: &str, c: usize) -> Option<(String, usize)> {
    let bc = byte_at(text, c);
    if bc == 0 || !text[..bc].ends_with('\n') {
        return None;
    }
    let prev_start = text[..bc - 1].rfind('\n').map_or(0, |k| k + 1);
    let prev = &text[prev_start..bc - 1];
    let p = line(prev);
    let pad = "  ".repeat(p.indent);
    let next = match p.kind {
        Kind::Bullet => format!("{pad}{} ", p.prefix.trim_start().chars().next().unwrap_or('-')),
        Kind::Check(_) => format!("{pad}- [ ] "),
        Kind::Number(n, m) => format!("{pad}{}{m} ", n + 1),
        Kind::Quote => "> ".into(),
        _ => return None,
    };
    if p.body.trim().is_empty() {
        // an empty item: the list ends here, the line goes back to plain
        let t = format!("{}{}", &text[..prev_start], &text[bc..]);
        return Some((t, chars(&text[..prev_start])));
    }
    let t = format!("{}{}{}", &text[..bc], next, &text[bc..]);
    Some((t, c + chars(&next)))
}

/// Put a picture on a line of its own at the cursor. Returns the new text and cursor.
pub fn insert_picture(text: &str, c: usize, name: &str) -> (String, usize) {
    let bc = byte_at(text, c);
    let before = &text[..bc];
    let after = &text[bc..];
    let lead = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
    let trail = if after.starts_with('\n') { "" } else { "\n" };
    let ins = format!("{lead}{}{trail}", picture_line(name));
    let t = format!("{before}{ins}{after}");
    (t, c + chars(&ins))
}

/// Tick or untick the checklist item on line `n`.
pub fn toggle_check(text: &str, n: usize) -> String {
    let mut out: Vec<String> = vec![];
    for (k, l) in text.split('\n').enumerate() {
        if k == n
            && let Kind::Check(done) = line(l).kind
        {
            let (from, to) = if done { ("[x]", "[ ]") } else { ("[ ]", "[x]") };
            let from = if done && !l.contains(from) { "[X]" } else { from };
            out.push(l.replacen(from, to, 1));
            continue;
        }
        out.push(l.to_string());
    }
    out.join("\n")
}

// ---------------------------------------------------------------- pictures while typing
//
// In the notes box a picture is drawn over its own line, and acts like one block: the cursor
// sits before it (the start of its line) or after it (the start of the next line), never inside
// its text, and deleting into it removes the whole picture.

/// Each picture line: its character range (without the line break) and the picture's name.
pub fn picture_spans(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = vec![];
    let mut at = 0;
    for l in text.split('\n') {
        let n = chars(l);
        if let Kind::Picture(name) = line(l).kind {
            out.push((at..at + n, name));
        }
        at += n + 1;
    }
    out
}

/// Put every picture on a line of its own, with a line after it. Returns the new text and the
/// cursor (character position), or None when nothing needed changing.
pub fn tidy_pictures(text: &str, c: usize) -> Option<(String, usize)> {
    if !text.contains("](img:") {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut nc = c;
    let mut at = 0; // character position in the old text
    let lines: Vec<&str> = text.split('\n').collect();
    let mut changed = false;
    for (k, l) in lines.iter().enumerate() {
        let last = k + 1 == lines.len();
        // a picture with text either side of it on the same line
        let found = l.find("![").and_then(|i| {
            let rest = &l[i..];
            let end = rest.find(')')? + 1;
            picture(&rest[..end]).map(|_| (i, i + end))
        });
        match found {
            Some((a, b)) if a > 0 || b < l.len() => {
                changed = true;
                let (pre, tok, post) = (&l[..a], &l[a..b], &l[b..]);
                let (pc, tc) = (chars(pre), chars(tok));
                // a line break goes in before the picture (when text is there) and after it
                if !pre.is_empty() {
                    out.push_str(pre);
                    out.push('\n');
                    if c > at + pc {
                        nc += 1;
                    }
                }
                out.push_str(tok);
                // and a line break after it, unless the line already ends there
                if !post.is_empty() || last {
                    out.push('\n');
                    if c >= at + pc + tc {
                        nc += 1;
                    }
                }
                out.push_str(post);
            }
            _ => out.push_str(l),
        }
        if !last {
            out.push('\n');
        } else if matches!(line(l).kind, Kind::Picture(_)) {
            // the last line is a picture: a line after it to type on
            out.push('\n');
            changed = true;
        }
        at += chars(l) + 1;
    }
    changed.then_some((out, nc))
}

/// After an edit: when it cut into a picture's text (or the line break after it), the whole
/// picture goes instead. Returns the fixed text and cursor, or None when no picture was touched.
pub fn guard_pictures(old: &str, new: &str) -> Option<(String, usize)> {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let mut p = 0;
    while p < o.len() && p < n.len() && o[p] == n[p] {
        p += 1;
    }
    let mut s = 0;
    while s < o.len() - p && s < n.len() - p && o[o.len() - 1 - s] == n[n.len() - 1 - s] {
        s += 1;
    }
    let (mut ra, mut rb) = (p, o.len() - s);
    if ra == rb {
        return None; // only typed, nothing removed
    }
    let mut hit = false;
    for (r, _) in picture_spans(old) {
        // the picture's line with its line break
        let (la, lb) = (r.start, (r.end + 1).min(o.len()));
        if ra < lb && rb > la {
            hit = true;
            ra = ra.min(la);
            rb = rb.max(lb);
        }
    }
    if !hit {
        return None;
    }
    let ins: String = n[p..n.len() - s].iter().collect();
    let text: String = o[..ra].iter().collect::<String>() + &ins + &o[rb..].iter().collect::<String>();
    Some((text, ra + chars(&ins)))
}

/// A cursor that landed inside a picture's text moves to just before or after the picture,
/// whichever way it was going (`prev` is where it was).
pub fn snap_cursor(text: &str, prev: Option<usize>, c: usize) -> Option<usize> {
    for (r, _) in picture_spans(text) {
        if c > r.start && c <= r.end {
            let total = chars(text);
            let after = (r.end + 1).min(total);
            return Some(if prev.is_some_and(|p| p <= r.start) || prev.is_none() { after } else { r.start });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "![picture](img:0123456789abcdef01.png)";

    #[test]
    fn pictures_keep_their_own_line() {
        // pasted into the middle of a line: text, picture, text on three lines
        let t = format!("ab{P}cd");
        let (t2, c) = tidy_pictures(&t, 2 + chars(P)).unwrap();
        assert_eq!(t2, format!("ab\n{P}\ncd"));
        assert_eq!(c, 3 + chars(P) + 1); // just after the picture, on the "cd" line
        // a picture last gets a line after it
        assert_eq!(tidy_pictures(&format!("x\n{P}"), 0).unwrap().0, format!("x\n{P}\n"));
        assert_eq!(tidy_pictures(&format!("x\n{P}\ny"), 1), None);
        // typing at the very start of a picture line
        let (t3, c3) = tidy_pictures(&format!("hi{P}\n"), 2).unwrap();
        assert_eq!(t3, format!("hi\n{P}\n"));
        assert_eq!(c3, 2);
    }

    #[test]
    fn pictures_go_whole() {
        let old = format!("a\n{P}\nb");
        let after = 2 + chars(P) + 1; // start of the "b" line
        // Backspace just after the picture
        let mut v: Vec<char> = old.chars().collect();
        v.remove(after - 1);
        let new: String = v.into_iter().collect();
        assert_eq!(guard_pictures(&old, &new), Some(("a\nb".into(), 2)));
        // Delete just before it
        let new = format!("a\n{}\nb", &P[1..]);
        assert_eq!(guard_pictures(&old, &new), Some(("a\nb".into(), 2)));
        // ordinary typing elsewhere is left alone
        assert_eq!(guard_pictures(&old, &format!("ax\n{P}\nb")), None);
        assert_eq!(guard_pictures(&old, &format!("\n{P}\nb")), None);
    }

    #[test]
    fn cursor_steps_over_pictures() {
        let t = format!("a\n{P}\nb");
        let start = 2;
        let end = 2 + chars(P);
        // right arrow from before the picture: after it
        assert_eq!(snap_cursor(&t, Some(start), start + 1), Some(end + 1));
        // left arrow from after it: before it
        assert_eq!(snap_cursor(&t, Some(end + 1), end), Some(start));
        // before and after are fine as they are
        assert_eq!(snap_cursor(&t, None, start), None);
        assert_eq!(snap_cursor(&t, None, end + 1), None);
    }

    #[test]
    fn lines() {
        assert_eq!(line("# Title").kind, Kind::Heading(1));
        assert_eq!(line("### Small").body, "Small");
        assert_eq!(line("- milk").kind, Kind::Bullet);
        assert_eq!(line("  - nested").indent, 1);
        assert_eq!(line("- [ ] buy").kind, Kind::Check(false));
        assert_eq!(line("- [x] bought").body, "bought");
        assert_eq!(line("12. twelfth").kind, Kind::Number(12, '.'));
        assert_eq!(line("> said").kind, Kind::Quote);
        assert_eq!(line("---").kind, Kind::Rule);
        assert_eq!(line("plain words").kind, Kind::Text);
        assert_eq!(line("#hashtag").kind, Kind::Text);
        assert_eq!(line("2026 was good").kind, Kind::Text);
        assert_eq!(line("![picture](img:0123456789abcdef01.png)").kind, Kind::Picture("0123456789abcdef01.png".into()));
        assert_eq!(line("![picture](img:../../evil.png)").kind, Kind::Text);
    }

    #[test]
    fn inline_styles() {
        let s = "a **bold** and *it* ~~gone~~ `x` https://e.com/a.";
        let v: Vec<(String, Fmt)> = spans(s).into_iter().map(|x| (s[x.range].to_string(), x.fmt)).collect();
        assert!(v.iter().any(|(t, f)| t == "bold" && f.bold && !f.marker));
        assert!(v.iter().any(|(t, f)| t == "it" && f.italic));
        assert!(v.iter().any(|(t, f)| t == "gone" && f.strike));
        assert!(v.iter().any(|(t, f)| t == "x" && f.code));
        assert!(v.iter().any(|(t, f)| t == "https://e.com/a" && f.link));
        // every byte is covered
        assert_eq!(spans(s).iter().map(|x| x.range.len()).sum::<usize>(), s.len());
        assert_eq!(strip(s), "a bold and it gone x https://e.com/a.");
        // lone marks stay as they are
        assert_eq!(strip("5 * 3 = 15 and 2*x"), "5 * 3 = 15 and 2*x");
        assert_eq!(strip("[Docs](https://d.com) here"), "Docs here");
        assert_eq!(strip("snake_case_name stays"), "snake_case_name stays");
    }

    #[test]
    fn claude_links() {
        let l = "claude://claude.ai/epitaxy/local_a9d21be1-0aee-450c-858f-458a2ee58408";
        let link_urls = |s: &str| -> Vec<(String, String)> { spans(s).into_iter().filter(|x| x.fmt.link).map(|x| (s[x.range].to_string(), x.url.unwrap_or_default())).collect() };
        // bare, on its own line or in a sentence
        assert_eq!(link_urls(l), vec![(l.to_string(), l.to_string())]);
        let s = format!("Open ({l}). Then https://e.com/a");
        assert_eq!(link_urls(&s), vec![(l.to_string(), l.to_string()), ("https://e.com/a".into(), "https://e.com/a".into())]);
        assert_eq!(spans(&s).iter().map(|x| x.range.len()).sum::<usize>(), s.len());
        // as a Markdown link
        let s = format!("[the session]({l}) is pinned");
        assert_eq!(link_urls(&s), vec![("the session".to_string(), l.to_string())]);
        assert_eq!(strip(&s), "the session is pinned");
        // no other scheme becomes a link, bare or in brackets
        for other in ["file:///C:/Windows/System32/calc.exe", "ms-settings://privacy", "rustdesk://123456789", "javascript://alert(1)", "claudex://claude.ai/a", "claude:/claude.ai/a"] {
            assert!(link_urls(other).is_empty(), "{other}");
            let s = format!("[click]({other})");
            assert!(link_urls(&s).is_empty(), "{other}");
            assert_eq!(strip(&s), s);
        }
        // nor a Claude address with quotes or other marks in it
        assert!(link_urls("claude://claude.ai/a\"b").is_empty());
        assert!(link_urls("[x](claude://claude.ai/a\"--flag)").is_empty());
        assert!(link_urls("notclaude://claude.ai/a").is_empty());
    }

    #[test]
    fn plain_previews() {
        let n = "# Plan\n- **one**\n- [x] done\n![picture](img:0123456789abcdef01.png)\nend";
        assert_eq!(plain(n), "Plan\n• one\n☑ done\nend");
    }

    #[test]
    fn bold_toggles() {
        // a selection
        assert_eq!(toggle_wrap("make this bold", 5, 9, "**"), ("make **this** bold".into(), 7, 11));
        // and back
        assert_eq!(toggle_wrap("make **this** bold", 7, 11, "**"), ("make this bold".into(), 5, 9));
        // the word at the cursor
        assert_eq!(toggle_wrap("make this bold", 6, 6, "**").0, "make **this** bold");
        // nothing there: a pair with the cursor inside
        assert_eq!(toggle_wrap("a  b", 2, 2, "*"), ("a ** b".into(), 3, 3));
        // trailing space kept outside
        assert_eq!(toggle_wrap("word next", 0, 5, "*").0, "*word* next");
        // italic doesn't eat bold
        assert_eq!(toggle_wrap("**x**", 2, 3, "*").0, "***x***");
    }

    #[test]
    fn line_styles() {
        assert_eq!(toggle_lines("milk\neggs", 0, 9, LineStyle::Bullet).0, "- milk\n- eggs");
        assert_eq!(toggle_lines("- milk\n- eggs", 0, 3, LineStyle::Bullet).0, "milk\n- eggs");
        assert_eq!(toggle_lines("a\nb\nc", 0, 5, LineStyle::Number).0, "1. a\n2. b\n3. c");
        assert_eq!(toggle_lines("Title", 2, 2, LineStyle::Heading), ("# Title".into(), 4, 4));
        assert_eq!(toggle_lines("# Title", 4, 4, LineStyle::Heading).0, "## Title");
        assert_eq!(toggle_lines("### Title", 4, 4, LineStyle::Heading).0, "Title");
        assert_eq!(toggle_lines("- milk", 3, 3, LineStyle::Check).0, "- [ ] milk");
        assert_eq!(toggle_lines("x\n\ny", 2, 2, LineStyle::Bullet), ("x\n- \ny".into(), 4, 4));
    }

    #[test]
    fn lists_carry_on() {
        assert_eq!(continue_list("- milk\n", 7), Some(("- milk\n- ".into(), 9)));
        assert_eq!(continue_list("3. c\n", 5), Some(("3. c\n4. ".into(), 8)));
        assert_eq!(continue_list("- [x] a\n", 8), Some(("- [x] a\n- [ ] ".into(), 14)));
        // an empty item ends the list
        assert_eq!(continue_list("- a\n- \n", 7), Some(("- a\n".into(), 4)));
        assert_eq!(continue_list("plain\n", 6), None);
    }

    #[test]
    fn pictures_in_text() {
        let (t, c) = insert_picture("ab", 1, "0123456789abcdef01.png");
        assert_eq!(t, "a\n![picture](img:0123456789abcdef01.png)\nb");
        assert_eq!(c, 41);
        assert_eq!(pictures(&t), vec!["0123456789abcdef01.png".to_string()]);
        assert_eq!(toggle_check("- [ ] a\n- [x] b", 1), "- [ ] a\n- [ ] b");
        assert_eq!(toggle_check("- [ ] a", 0), "- [x] a");
    }
}
