//! Renders the bounded card Markdown dialect as escaped HTML for the offline view.
//!
//! Cards have already passed the evidence parser, so rendering reuses its link,
//! code-span and entity rules instead of defining a second dialect. Raw HTML is
//! always escaped. Links become navigation only: local paths are rebased onto
//! `.tabula/index.html`, and only http, https and mailto addresses stay absolute.
use crate::compat::is_space;
use crate::markdown::{bracket, code, destination, entities, label, lines, st};
use regex::Regex;
use std::collections::BTreeMap;

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

enum Block {
    Heading(usize, String),
    Paragraph(String),
    List(Option<String>, Vec<String>),
    Code(Option<String>, String),
    Rule,
    Definition(String, String),
}

struct Regexes {
    fence: Regex,
    heading: Regex,
    setext: Regex,
    rule: Regex,
    item: Regex,
    definition: Regex,
    autolink: Regex,
}

impl Regexes {
    fn new() -> Self {
        let re = |p: &str| Regex::new(p).unwrap();
        Regexes {
            fence: re(r"^ {0,3}(`{3,}|~{3,})(.*)$"),
            heading: re(r"^ {0,3}(#{1,6})(?:[ \t]+|$)(.*?)(?:[ \t]+#+[ \t]*)?$"),
            setext: re(r"^ {0,3}(?:=+|-+)[ \t]*$"),
            rule: re(r"^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$"),
            item: re(r"^ {0,3}(?:([-+*])|([0-9]{1,9})[.)]) +(.*)$"),
            definition: re(r"^ {0,3}\["),
            autolink: re(r"^<([A-Za-z][A-Za-z0-9+.-]*:[^<>\s]*|[^<>\s]+@[^<>\s]+)>"),
        }
    }
}

fn is_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r'
            | '\u{b}'
            | '\u{c}'
            | '\u{1c}'
            | '\u{1d}'
            | '\u{1e}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

fn indented(line: &str) -> Option<&str> {
    line.strip_prefix("    ")
        .or_else(|| line.strip_prefix('\t'))
}

fn blocks(text: &str, re: &Regexes) -> Vec<Block> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut paragraph: Vec<String> = vec![];
    let mut list: Option<(Option<String>, Vec<String>)> = None;
    let mut indented_code: Vec<String> = vec![];
    let mut fence: Option<(char, usize, Option<String>, Vec<String>)> = None;
    fn flush(out: &mut Vec<Block>, paragraph: &mut Vec<String>) {
        if !paragraph.is_empty() {
            out.push(Block::Paragraph(paragraph.join("\n")));
            paragraph.clear();
        }
    }
    fn flush_list(out: &mut Vec<Block>, list: &mut Option<(Option<String>, Vec<String>)>) {
        if let Some((start, items)) = list.take() {
            out.push(Block::List(start, items));
        }
    }
    fn flush_code(out: &mut Vec<Block>, code: &mut Vec<String>) {
        while code.last().is_some_and(|line| line.is_empty()) {
            code.pop();
        }
        if !code.is_empty() {
            out.push(Block::Code(None, code.join("\n")));
            code.clear();
        }
    }
    for raw in lines(&chars) {
        let owned = st(&raw);
        let line = owned.trim_end_matches(is_break);
        if let Some((ch, width, info, body)) = fence.as_mut() {
            let closes = re.fence.captures(line).is_some_and(|m| {
                m[1].starts_with(*ch)
                    && m[1].len() >= *width
                    && m[2].trim_matches(is_space).is_empty()
            });
            if closes {
                out.push(Block::Code(info.take(), body.join("\n")));
                fence = None;
            } else {
                body.push(line.into());
            }
            continue;
        }
        let blank = line.trim_matches(is_space).is_empty();
        if blank {
            flush(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            if !indented_code.is_empty() {
                indented_code.push(String::new());
            }
            continue;
        }
        if let Some(body) = indented(line) {
            if paragraph.is_empty() && list.is_none() {
                indented_code.push(body.into());
                continue;
            }
        }
        flush_code(&mut out, &mut indented_code);
        if let Some(m) = re.fence.captures(line) {
            flush(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            let info = m[2].split_whitespace().next().map(str::to_string);
            fence = Some((m[1].chars().next().unwrap(), m[1].len(), info, vec![]));
            continue;
        }
        if let Some(h) = re.heading.captures(line) {
            flush(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            out.push(Block::Heading(h[1].len(), h[2].into()));
            continue;
        }
        if !paragraph.is_empty() && re.setext.is_match(line) {
            let title = paragraph.pop().unwrap_or_default();
            flush(&mut out, &mut paragraph);
            let level = if line.contains('=') { 1 } else { 2 };
            out.push(Block::Heading(level, title.trim_matches(is_space).into()));
            continue;
        }
        if re.rule.is_match(line) {
            flush(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            out.push(Block::Rule);
            continue;
        }
        if let Some(m) = re.definition.find(line) {
            let t: Vec<char> = line.chars().collect();
            let start = line[..m.end()].chars().count() - 1;
            if let Ok(end) = bracket(&t, start) {
                if t.get(end + 1) == Some(&':') {
                    let body: Vec<char> =
                        st(&t[end + 2..]).trim_matches(is_space).chars().collect();
                    if let Ok((target, _)) = destination(&body, 0, false) {
                        flush(&mut out, &mut paragraph);
                        flush_list(&mut out, &mut list);
                        out.push(Block::Definition(label(&st(&t[start + 1..end])), target));
                        continue;
                    }
                }
            }
        }
        if let Some(m) = re.item.captures(line) {
            flush(&mut out, &mut paragraph);
            let start = m
                .get(2)
                .map(|n| n.as_str().trim_start_matches('0').to_string());
            let start = start.map(|n| if n.is_empty() { "0".into() } else { n });
            let same = list
                .as_ref()
                .is_some_and(|(kind, _)| kind.is_some() == start.is_some());
            if !same {
                flush_list(&mut out, &mut list);
                list = Some((start, vec![]));
            }
            if let Some((_, items)) = list.as_mut() {
                items.push(m[3].into());
            }
            continue;
        }
        if let Some((_, items)) = list.as_mut() {
            if let Some(last) = items.last_mut() {
                last.push('\n');
                last.push_str(line.trim_matches(is_space));
                continue;
            }
        }
        paragraph.push(line.trim_start_matches(is_space).into());
    }
    if let Some((_, _, info, body)) = fence {
        out.push(Block::Code(info, body.join("\n")));
    }
    flush_code(&mut out, &mut indented_code);
    flush(&mut out, &mut paragraph);
    flush_list(&mut out, &mut list);
    out
}

/// One registered card: its reference definitions and the directory its links resolve from.
pub(crate) struct Prose {
    definitions: BTreeMap<String, String>,
    base: String,
    local_links: bool,
    re: Regexes,
}

/// A rendered section: the heading kept apart so the view can annotate it.
pub(crate) struct Section {
    pub heading: Option<String>,
    pub body: String,
}

impl Prose {
    /// `card_text` is the whole card, so references defined in any section resolve.
    pub(crate) fn new(card_text: &str, card_path: &str, local_links: bool) -> Self {
        let re = Regexes::new();
        let mut definitions = BTreeMap::new();
        for block in blocks(card_text, &re) {
            if let Block::Definition(key, target) = block {
                definitions.entry(key).or_insert(target);
            }
        }
        let inside = card_path.strip_prefix(".tabula/").unwrap_or(card_path);
        let base = inside
            .rsplit_once('/')
            .map(|(dir, _)| format!("{dir}/"))
            .unwrap_or_default();
        Prose {
            definitions,
            base,
            local_links,
            re,
        }
    }

    pub(crate) fn section(&self, text: &str) -> Section {
        let mut heading = None;
        let mut body = String::new();
        for (index, block) in blocks(text, &self.re).into_iter().enumerate() {
            match block {
                Block::Heading(level, title) => {
                    let level = (level + 1).min(6);
                    let html = format!("<h{level}>{}</h{level}>", self.inline(&title, true));
                    if index == 0 {
                        heading = Some(html);
                    } else {
                        body.push_str(&html);
                    }
                }
                Block::Paragraph(text) => {
                    body.push_str(&format!("<p>{}</p>", self.inline(&text, true)))
                }
                Block::List(start, items) => {
                    let tag = if start.is_some() { "ol" } else { "ul" };
                    let start = match start.as_deref() {
                        Some("1") | None => String::new(),
                        Some(n) => format!(" start=\"{n}\""),
                    };
                    body.push_str(&format!("<{tag}{start}>"));
                    for item in items {
                        body.push_str(&format!("<li>{}</li>", self.inline(&item, true)));
                    }
                    body.push_str(&format!("</{tag}>"));
                }
                Block::Code(info, text) => {
                    let lang = info
                        .map(|i| format!(" data-lang=\"{}\"", escape(&i)))
                        .unwrap_or_default();
                    body.push_str(&format!(
                        "<pre class=\"example\"{lang}><code>{}</code></pre>",
                        escape(&text)
                    ));
                }
                Block::Rule => body.push_str("<hr>"),
                Block::Definition(..) => {}
            }
        }
        Section { heading, body }
    }

    fn href(&self, target: &str) -> Option<(String, bool)> {
        if target.is_empty() || target.starts_with('#') || target.starts_with("//") {
            return None;
        }
        let target = target.replace(' ', "%20");
        let scheme = target
            .split_once(':')
            .map(|(scheme, _)| scheme)
            .filter(|scheme| {
                scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                    && scheme
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            });
        match scheme.map(str::to_ascii_lowercase).as_deref() {
            Some("http" | "https" | "mailto") => Some((target, true)),
            Some(_) => None,
            None if target.starts_with('/') => Some((target, false)),
            None => Some((format!("{}{target}", self.base), false)),
        }
    }

    fn anchor(&self, target: &str, label: String) -> String {
        match self.href(target) {
            Some((href, true)) => format!(
                "<a class=\"external\" href=\"{}\" rel=\"noopener noreferrer\">{label}</a>",
                escape(&href)
            ),
            Some((href, false)) if self.local_links => format!(
                "<a class=\"source\" href=\"{}\" title=\"{}\">{label}</a>",
                escape(&href),
                escape(target)
            ),
            Some((_, false)) => format!(
                "<span class=\"link\" title=\"{}\">{label}</span>",
                escape(target)
            ),
            None => format!("<span class=\"link\">{label}</span>"),
        }
    }

    /// Returns the label range, destination and end of a link starting at `i`.
    fn link(&self, t: &[char], i: usize) -> Option<(usize, usize, String, usize)> {
        let end = bracket(t, i).ok()?;
        if t.get(end + 1) == Some(&'(') {
            let (target, stop) = destination(t, end + 2, true).ok()?;
            return Some((i + 1, end, target, stop));
        }
        let (key, stop) = if t.get(end + 1) == Some(&'[') {
            let ref_end = bracket(t, end + 1).ok()?;
            let reference = st(&t[end + 2..ref_end]);
            let key = if reference.is_empty() {
                st(&t[i + 1..end])
            } else {
                reference
            };
            (key, ref_end + 1)
        } else {
            (st(&t[i + 1..end]), end + 1)
        };
        let target = self.definitions.get(&label(&key))?.clone();
        Some((i + 1, end, target, stop))
    }

    fn inline(&self, text: &str, links: bool) -> String {
        let t: Vec<char> = text.chars().collect();
        self.inline_chars(&t, links)
    }

    fn inline_chars(&self, t: &[char], links: bool) -> String {
        let mut out = String::new();
        let mut pending = String::new();
        let flush = |out: &mut String, pending: &mut String| {
            out.push_str(&escape(&entities(pending)));
            pending.clear();
        };
        let mut i = 0;
        while i < t.len() {
            let c = t[i];
            if c == '\\' && t.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) {
                flush(&mut out, &mut pending);
                out.push_str(&escape(&t[i + 1].to_string()));
                i += 2;
                continue;
            }
            if c == '`' {
                let (stop, paired) = code(t, i);
                if paired {
                    flush(&mut out, &mut pending);
                    let ticks = t[i..].iter().take_while(|c| **c == '`').count();
                    let mut inner: String = st(&t[i + ticks..stop - ticks])
                        .chars()
                        .map(|c| if is_break(c) { ' ' } else { c })
                        .collect();
                    if inner.len() > 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && !inner.trim().is_empty()
                    {
                        inner = inner[1..inner.len() - 1].into();
                    }
                    out.push_str(&format!("<code>{}</code>", escape(&inner)));
                } else {
                    pending.push_str(&st(&t[i..stop]));
                }
                i = stop;
                continue;
            }
            if links && c == '[' {
                if let Some((from, to, target, stop)) = self.link(t, i) {
                    flush(&mut out, &mut pending);
                    let label = self.inline_chars(&t[from..to], false);
                    out.push_str(&self.anchor(&target, label));
                    i = stop;
                    continue;
                }
            }
            if links && c == '<' {
                if let Some(m) = self.re.autolink.captures(&st(&t[i..])) {
                    flush(&mut out, &mut pending);
                    let target = if m[1].contains(':') {
                        m[1].to_string()
                    } else {
                        format!("mailto:{}", &m[1])
                    };
                    out.push_str(&self.anchor(&target, escape(&m[1])));
                    i += m[0].chars().count();
                    continue;
                }
            }
            if matches!(c, '*' | '_') {
                if let Some((from, to, stop, strong)) = emphasis(t, i) {
                    flush(&mut out, &mut pending);
                    let tag = if strong { "strong" } else { "em" };
                    let inner = self.inline_chars(&t[from..to], links);
                    out.push_str(&format!("<{tag}>{inner}</{tag}>"));
                    i = stop;
                    continue;
                }
            }
            pending.push(c);
            i += 1;
        }
        flush(&mut out, &mut pending);
        out
    }
}

/// Finds a simple `*em*`, `_em_`, `**strong**` or `__strong__` span starting at `i`.
fn emphasis(t: &[char], i: usize) -> Option<(usize, usize, usize, bool)> {
    let c = t[i];
    let run = t[i..].iter().take_while(|x| **x == c).count();
    if run > 2 || (i > 0 && t[i - 1] == c) {
        return None;
    }
    let word = |x: Option<&char>| x.is_some_and(|x| x.is_alphanumeric());
    if c == '_' && i > 0 && word(t.get(i - 1)) {
        return None;
    }
    let from = i + run;
    if t.get(from).is_none_or(|x| x.is_whitespace()) {
        return None;
    }
    let mut j = from;
    while j < t.len() {
        match t[j] {
            '\\' => j += 2,
            '`' => j = code(t, j).0,
            x if x == c => {
                let close = t[j..].iter().take_while(|y| **y == c).count();
                if close == run
                    && j > from
                    && !t[j - 1].is_whitespace()
                    && (c != '_' || !word(t.get(j + run)))
                {
                    return Some((from, j, j + run, run == 2));
                }
                j += close;
            }
            _ => j += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(card: &str, path: &str) -> String {
        let prose = Prose::new(card, path, true);
        let section = prose.section(card);
        section.heading.unwrap_or_default() + &section.body
    }

    #[test]
    fn renders_the_bounded_dialect() {
        let html = render(
            "# Title\n\nSee the [parser](../src/parser.rs#L4) and [ref].\n\n- one `a<b`\n- **two** and *three*\n\n1. first\n2. second\n\n```sh\necho <hi>\n```\n\n[ref]: <../docs/a b.md> \"Doc\"\n",
            ".tabula/ENTRY.md",
        );
        assert!(html.starts_with("<h2>Title</h2>"));
        assert!(html.contains("<a class=\"source\" href=\"../src/parser.rs#L4\""));
        assert!(html.contains("href=\"../docs/a%20b.md\""));
        assert!(html.contains("<ul><li>one <code>a&lt;b</code></li>"));
        assert!(html.contains("<strong>two</strong> and <em>three</em>"));
        assert!(html.contains("<ol><li>first</li><li>second</li></ol>"));
        assert!(html.contains(
            "<pre class=\"example\" data-lang=\"sh\"><code>echo &lt;hi&gt;</code></pre>"
        ));
        assert!(!html.contains("[ref]:"));
    }

    #[test]
    fn links_are_rebased_and_unsafe_schemes_are_inert() {
        let html = render(
            "# Topic\n\n[up](../../src/a.rs) [web](https://example.org) [bad](javascript:alert(1)) [anchor](#x) <https://example.org/x>\n",
            ".tabula/topics/x.md",
        );
        assert!(html.contains("href=\"topics/../../src/a.rs\""));
        assert!(html.contains("<a class=\"external\" href=\"https://example.org\""));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("<span class=\"link\">bad</span>"));
        assert!(html.contains("<span class=\"link\">anchor</span>"));
        assert!(html.contains("href=\"https://example.org/x\""));
    }

    #[test]
    fn setext_headings_escapes_and_literals() {
        let html = render(
            "Title\n=====\n\nA \\*literal\\* a_b_c & 2 * 3 &amp; <b>x</b>\n\nSub\n---\n\n    indented <code>\n",
            ".tabula/ENTRY.md",
        );
        assert!(html.starts_with("<h2>Title</h2>"));
        assert!(html.contains("A *literal* a_b_c &amp; 2 * 3 &amp; &lt;b&gt;x&lt;/b&gt;"));
        assert!(html.contains("<h3>Sub</h3>"));
        assert!(html.contains("<pre class=\"example\"><code>indented &lt;code&gt;</code></pre>"));
    }
}
