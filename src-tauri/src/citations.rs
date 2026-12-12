//! References and citations.
//!
//! A presentation carries its references in [`Bibliography`]. Text cites
//! them the way Pandoc does, and the stored text keeps that plain source:
//!
//! * `[@key]`, `[@a; @b]` — a citation in brackets or parentheses
//! * `[see @key, p. 5]` — with text before and after it
//! * `[-@key]` — without the authors' names
//! * `@key` — in running text: the authors, then the year or the number
//!
//! At render time each citation is replaced by what the style gives it (see
//! [`CiteIndex::wrap`]), in the editor, the presentation and exports alike,
//! and a text box marked as a reference list shows the works cited (see
//! [`ReferenceList`]). Numbers follow the order of first citation.
//!
//! Citations are read only while the presentation has references: without
//! any, `[@name]` is text like any other.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::model::{Content, Deck, Element, Slide};
use crate::util::esc;

/// The most references a presentation keeps.
pub const MAX_ENTRIES: usize = crate::bibtex::MAX_ENTRIES;
/// The longest text of one field.
const MAX_FIELD: usize = 2000;
const MAX_AUTHORS: usize = 300;
/// A citation in brackets is at most this long.
const MAX_CITATION: usize = 400;

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Person {
    /// For an organization, its whole name.
    pub family: String,
    pub given: String,
}

/// One work: an article, a book, a web page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Reference {
    /// What citations call it: `[@key]`.
    pub key: String,
    /// BibTeX entry type: "article", "inproceedings", "book", "misc"…
    pub kind: String,
    /// A person named "others" stands for "et al.", as in BibTeX.
    pub authors: Vec<Person>,
    pub title: String,
    pub year: String,
    /// The journal, proceedings or book the work appeared in.
    pub container: String,
    pub volume: String,
    pub number: String,
    pub pages: String,
    pub publisher: String,
    /// Without "https://doi.org/".
    pub doi: String,
    pub url: String,
    /// Other BibTeX fields (eprint, school, note…), kept for the reference
    /// list and for exporting a `.bib` file.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Bibliography {
    /// "numeric" (`[1]`) or "author-year" (`(Vaswani et al., 2017)`).
    pub style: String,
    pub entries: Vec<Reference>,
}

impl Default for Bibliography {
    fn default() -> Self {
        Bibliography {
            style: "numeric".into(),
            entries: Vec::new(),
        }
    }
}

/// A text box that lists references instead of holding text of its own. It
/// keeps the font, color and spacing of the text box.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ReferenceList {
    /// "cited" (the works the presentation cites) or "all".
    pub scope: String,
    /// The first entry shown, counted from 1, and how many (0 = the rest):
    /// a long list goes on in another box, perhaps on another slide.
    pub first: u32,
    pub count: u32,
}

impl Default for ReferenceList {
    fn default() -> Self {
        ReferenceList {
            scope: "cited".into(),
            first: 1,
            count: 0,
        }
    }
}

fn key_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '+' | '/' | '-')
}

fn key_edge(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A citation key from any text: what `[@key]` can name.
pub fn clean_key(raw: &str) -> String {
    let kept: String = raw.trim().chars().filter(|c| key_char(*c)).take(120).collect();
    kept.trim_matches(|c| !key_edge(c)).to_string()
}

fn clip(s: &mut String, max: usize) {
    let trimmed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    *s = trimmed.chars().take(max).collect();
}

impl Reference {
    /// Tidies the fields; the key is left to [`Bibliography::normalize`].
    fn normalize(&mut self) {
        self.kind = self.kind.to_ascii_lowercase();
        if self.kind.is_empty() || !self.kind.chars().all(|c| c.is_ascii_alphabetic()) {
            self.kind = "misc".into();
        }
        for field in [
            &mut self.title,
            &mut self.year,
            &mut self.container,
            &mut self.volume,
            &mut self.number,
            &mut self.pages,
            &mut self.publisher,
            &mut self.url,
        ] {
            clip(field, MAX_FIELD);
        }
        self.doi = crate::bibtex::bare_doi(&self.doi);
        clip(&mut self.doi, MAX_FIELD);
        self.authors.truncate(MAX_AUTHORS);
        for p in &mut self.authors {
            clip(&mut p.family, 300);
            clip(&mut p.given, 300);
        }
        self.authors.retain(|p| !p.family.is_empty() || !p.given.is_empty());
        self.extra
            .retain(|name, _| !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        for value in self.extra.values_mut() {
            clip(value, MAX_FIELD);
        }
        self.extra.retain(|_, value| !value.is_empty());
        while self.extra.len() > 40 {
            self.extra.pop_last();
        }
    }

    /// The authors named, without the "others" that stands for more.
    fn named(&self) -> impl Iterator<Item = &Person> {
        self.authors.iter().filter(|p| !is_others(p))
    }

    /// A key made from the first author and the year: "vaswani2017".
    pub fn suggested_key(&self) -> String {
        let name = self
            .named()
            .next()
            .map(|p| if p.family.is_empty() { p.given.as_str() } else { p.family.as_str() })
            .or_else(|| self.title.split_whitespace().next())
            .unwrap_or("ref");
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        let year: String = self.year.chars().filter(char::is_ascii_digit).take(4).collect();
        let key = clean_key(&format!("{name}{year}"));
        if key.is_empty() { "ref".into() } else { key }
    }
}

fn is_others(p: &Person) -> bool {
    p.given.is_empty() && p.family.eq_ignore_ascii_case("others")
}

impl Bibliography {
    pub fn is_default(&self) -> bool {
        self.entries.is_empty() && self.style == "numeric"
    }

    pub fn author_year(&self) -> bool {
        self.style == "author-year"
    }

    pub fn find(&self, key: &str) -> Option<&Reference> {
        self.entries.iter().find(|e| e.key == key)
    }

    /// A key no entry has yet: `wanted`, or `wanted` with a letter after it.
    pub fn free_key(&self, wanted: &str) -> String {
        if self.find(wanted).is_none() {
            return wanted.to_string();
        }
        ('a'..='z')
            .map(|c| format!("{wanted}{c}"))
            .chain((2..).map(|n| format!("{wanted}-{n}")))
            .find(|k| self.find(k).is_none())
            .expect("an unused key")
    }

    /// Valid style, tidy fields, and a key of its own for every entry.
    pub fn normalize(&mut self) {
        if self.style != "author-year" {
            self.style = "numeric".into();
        }
        self.entries.truncate(MAX_ENTRIES);
        let mut seen = BTreeSet::new();
        for i in 0..self.entries.len() {
            self.entries[i].normalize();
            let mut key = clean_key(&self.entries[i].key);
            if key.is_empty() {
                key = self.entries[i].suggested_key();
            }
            if !seen.insert(key.clone()) {
                let base = key;
                key = ('a'..='z')
                    .map(|c| format!("{base}{c}"))
                    .chain((2..).map(|n| format!("{base}-{n}")))
                    .find(|k| !seen.contains(k))
                    .expect("an unused key");
                seen.insert(key.clone());
            }
            self.entries[i].key = key;
        }
    }

    /// Adds an entry, or replaces the one that has its key.
    pub fn upsert(&mut self, entry: Reference) {
        match self.entries.iter_mut().find(|e| e.key == entry.key) {
            Some(existing) => *existing = entry,
            None => self.entries.push(entry),
        }
    }
}

// ---------------------------------------------------------------------------
// Reading citations in text
// ---------------------------------------------------------------------------

/// One work in a citation, with what is written around its key. `prefix`
/// and `suffix` are HTML text as stored.
#[derive(Debug, PartialEq)]
struct Item<'a> {
    key: &'a str,
    /// Where the key starts in the HTML.
    at: usize,
    prefix: &'a str,
    suffix: &'a str,
    suppress_author: bool,
}

#[derive(Debug, PartialEq)]
struct Cluster<'a> {
    start: usize,
    end: usize,
    items: Vec<Item<'a>>,
    /// `@key` in running text rather than in brackets.
    narrative: bool,
}

/// Length of the citation key at the start of `s` (0: none). Punctuation
/// may stand inside a key, never at its end: "@smith2020." ends a sentence.
fn key_len(s: &str) -> usize {
    if !s.chars().next().is_some_and(key_edge) {
        return 0;
    }
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if !key_char(c) {
            break;
        }
        if key_edge(c) {
            end = i + c.len_utf8();
        }
    }
    end
}

/// The works of a citation: what stands between its ";". The one that ends
/// a character reference ("&amp;") separates nothing.
fn pieces(inner: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, _) in inner.match_indices(';') {
        let before = &inner[start..i];
        let reference = before.rfind('&').is_some_and(|amp| {
            let name = &before[amp + 1..];
            !name.is_empty() && name.len() <= 10 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        });
        if !reference {
            out.push(before);
            start = i + 1;
        }
    }
    out.push(&inner[start..]);
    out
}

/// Length of what separates a key from its locator: ", " as the editor may
/// have written it.
fn lead_len(s: &str) -> usize {
    let mut rest = s;
    loop {
        let next = rest.trim_start_matches([',', ' ', '\u{a0}']);
        let next = next.strip_prefix("&nbsp;").unwrap_or(next);
        if next.len() == rest.len() {
            return s.len() - rest.len();
        }
        rest = next;
    }
}

/// A `[…]` citation at the start of `text` (which begins with `[`).
/// `offset` is where `text` starts in the HTML.
fn bracketed(text: &str, offset: usize) -> Option<Cluster<'_>> {
    // No further than a citation reaches: a text of "[" is read once, not
    // once for each of them.
    let close = text.as_bytes().iter().take(MAX_CITATION + 1).position(|&b| b == b']')?;
    let inner = &text[1..close];
    if inner.contains('[') || !inner.contains('@') {
        return None;
    }
    let mut items: Vec<Item> = Vec::new();
    let mut piece_start = 1;
    for piece in pieces(inner) {
        let piece_at = piece_start;
        piece_start += piece.len() + 1;
        // The "@" of a key: not the one of an e-mail address.
        let at = piece
            .char_indices()
            .find(|&(i, c)| c == '@' && !piece[..i].chars().next_back().is_some_and(char::is_alphanumeric));
        let Some((at, _)) = at else {
            // More of the text after the previous key (it has a ";" of its
            // own, as in "&amp;").
            let last = items.last_mut()?;
            let from = last.suffix.as_ptr() as usize - text.as_ptr() as usize;
            last.suffix = &text[from..piece_at + piece.len()];
            continue;
        };
        let len = key_len(&piece[at + 1..]);
        if len == 0 {
            return None;
        }
        let before = piece[..at].trim();
        let (prefix, suppress_author) = match before.strip_suffix('-') {
            Some(rest) => (rest.trim_end(), true),
            None => (before, false),
        };
        let after = &piece[at + 1 + len..];
        let suffix_from = piece_at + at + 1 + len + lead_len(after);
        items.push(Item {
            key: &piece[at + 1..at + 1 + len],
            at: offset + piece_at + at + 1,
            prefix,
            suffix: &text[suffix_from..piece_at + piece.len()],
            suppress_author,
        });
    }
    for item in &mut items {
        item.suffix = item.suffix.trim();
    }
    (!items.is_empty()).then_some(Cluster {
        start: offset,
        end: offset + close + 1,
        items,
        narrative: false,
    })
}

/// Whether a tag (lowercase, from its "<") formats part of a line rather
/// than starting another: what stands before it is still before.
fn inline_tag(tag: &str) -> bool {
    let name = tag.trim_start_matches('<').trim_start_matches('/');
    let name = name.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
    matches!(
        name,
        "a" | "b" | "i" | "u" | "s" | "em" | "strong" | "span" | "sub" | "sup" | "mark" | "small" | "font" | "del" | "ins" | "strike"
    )
}

/// Whether "@" after `prev` may start a citation in running text. Not in
/// the middle of an e-mail address, a handle or a web address
/// ("https://example.social/@name").
fn may_cite_after(prev: Option<char>) -> bool {
    !prev.is_some_and(|p| p.is_alphanumeric() || matches!(p, '@' | '/' | '.' | ':' | '-' | '_' | '=' | '?' | '#' | '%' | '+' | '~'))
}

/// The citations in the text of (sanitized) HTML, in order. `known` tells
/// which keys exist: `@key` in running text is a citation only for those.
fn clusters<'a>(html: &'a str, known: &dyn Fn(&str) -> bool) -> Vec<Cluster<'a>> {
    let mut out = Vec::new();
    if !html.contains('@') {
        return out;
    }
    let mut code_depth = 0usize;
    let mut pos = 0;
    // The character before the one being read, across the tags that format
    // a word ("<b>joe</b>@example" is one word).
    let mut prev: Option<char> = None;
    while pos < html.len() {
        let rest = &html[pos..];
        if rest.starts_with('<') {
            let end = rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
            let lower = rest[..end].to_ascii_lowercase();
            if lower.starts_with("<code") || lower.starts_with("<pre") {
                code_depth += 1;
            } else if (lower.starts_with("</code") || lower.starts_with("</pre")) && code_depth > 0 {
                code_depth -= 1;
            }
            if !inline_tag(&lower) {
                prev = None;
            }
            pos += end;
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..end];
        if code_depth > 0 || !text.contains('@') {
            prev = text.chars().next_back().or(prev);
        } else {
            let mut i = 0;
            while i < text.len() {
                let c = text[i..].chars().next().expect("non-empty");
                // "$x_{[@a]}$" is math, whatever it looks like.
                if matches!(c, '$' | '\\')
                    && let Some(len) = crate::mathtext::skip_len(&text[i..])
                {
                    i += len;
                    prev = Some('$');
                    continue;
                }
                if c == '['
                    && let Some(cluster) = bracketed(&text[i..], pos + i)
                {
                    i = cluster.end - pos;
                    prev = Some(']');
                    out.push(cluster);
                    continue;
                }
                if c == '@' && may_cite_after(prev) {
                    let len = key_len(&text[i + 1..]);
                    let key = &text[i + 1..i + 1 + len];
                    if len > 0 && known(key) {
                        out.push(Cluster {
                            start: pos + i,
                            end: pos + i + 1 + len,
                            items: vec![Item {
                                key,
                                at: pos + i + 1,
                                prefix: "",
                                suffix: "",
                                suppress_author: false,
                            }],
                            narrative: true,
                        });
                        i += 1 + len;
                        prev = key.chars().next_back();
                        continue;
                    }
                }
                prev = Some(c);
                i += c.len_utf8();
            }
        }
        pos += end;
    }
    out
}

/// Every rich text of an element that can cite: its text, or its cells. A
/// reference list has none of its own.
fn texts(el: &Element) -> Vec<&str> {
    match &el.content {
        Content::Text(t) if t.references.is_some() => Vec::new(),
        Content::Table(t) => t.rows.iter().flatten().map(String::as_str).collect(),
        other => other.text().map(|t| vec![t.html.as_str()]).unwrap_or_default(),
    }
}

fn texts_mut(el: &mut Element) -> Vec<&mut String> {
    match &mut el.content {
        Content::Text(t) if t.references.is_some() => Vec::new(),
        Content::Table(t) => t.rows.iter_mut().flatten().collect(),
        other => other.text_mut().map(|t| vec![&mut t.html]).unwrap_or_default(),
    }
}

/// A slide's elements as they are read: from the top, then from the left.
fn reading_order(slide: &Slide) -> Vec<&Element> {
    let mut els: Vec<&Element> = slide.elements.iter().collect();
    els.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    els
}

/// Changes a key in every citation of it, as when its reference is renamed.
pub fn rename_key(deck: &mut Deck, old: &str, new: &str) {
    if old == new {
        return;
    }
    let keys: BTreeSet<String> = deck.bibliography.entries.iter().map(|e| e.key.clone()).collect();
    let known = |k: &str| keys.contains(k);
    for slide in deck.slides.iter_mut().chain(deck.layouts.iter_mut()) {
        for el in &mut slide.elements {
            for html in texts_mut(el) {
                let mut spots: Vec<usize> = clusters(html, &known)
                    .into_iter()
                    .flat_map(|c| c.items)
                    .filter(|i| i.key == old)
                    .map(|i| i.at)
                    .collect();
                spots.reverse();
                for at in spots {
                    html.replace_range(at..at + old.len(), new);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Numbers and labels
// ---------------------------------------------------------------------------

/// What the presentation cites, worked out once for a rendering: the number
/// of each cited work and the letters that tell apart works of the same
/// authors and year.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CiteIndex {
    /// Cited keys that have a reference, in order of first citation.
    order: Vec<String>,
    number: HashMap<String, usize>,
    letter: HashMap<String, char>,
    /// How often each key is cited, including keys without a reference.
    counts: BTreeMap<String, u32>,
}

/// For the interface: what is cited, and what is cited but missing.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiteSummary {
    /// Cited keys in order of first citation; a key's number is its place.
    pub order: Vec<String>,
    pub counts: BTreeMap<String, u32>,
    /// Keys cited in the text that have no reference.
    pub missing: Vec<String>,
}

impl CiteIndex {
    pub fn build(deck: &Deck) -> Self {
        let bib = &deck.bibliography;
        let mut index = CiteIndex::default();
        if bib.entries.is_empty() {
            return index;
        }
        let keys: BTreeSet<&str> = bib.entries.iter().map(|e| e.key.as_str()).collect();
        let known = |k: &str| keys.contains(k);
        // Slides the audience sees come first, so their numbers have no gaps.
        let shown = deck.slides.iter().filter(|s| !s.hidden);
        let skipped = deck.slides.iter().filter(|s| s.hidden);
        for slide in shown.chain(skipped).chain(deck.layouts.iter()) {
            for el in reading_order(slide) {
                for html in texts(el) {
                    for item in clusters(html, &known).into_iter().flat_map(|c| c.items) {
                        *index.counts.entry(item.key.to_string()).or_default() += 1;
                        if known(item.key) && !index.number.contains_key(item.key) {
                            index.order.push(item.key.to_string());
                            index.number.insert(item.key.to_string(), index.order.len());
                        }
                    }
                }
            }
        }
        // "2017a", "2017b" for cited works that would read the same.
        let mut same: BTreeMap<(String, String), Vec<&Reference>> = BTreeMap::new();
        for key in &index.order {
            if let Some(r) = bib.find(key) {
                same.entry((author_label(r), r.year.clone())).or_default().push(r);
            }
        }
        for group in same.values_mut().filter(|g| g.len() > 1) {
            group.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.key.cmp(&b.key)));
            for (r, letter) in group.iter().zip('a'..='z') {
                index.letter.insert(r.key.clone(), letter);
            }
        }
        index
    }

    pub fn summary(&self) -> CiteSummary {
        CiteSummary {
            order: self.order.clone(),
            missing: self.counts.keys().filter(|k| !self.number.contains_key(*k)).cloned().collect(),
            counts: self.counts.clone(),
        }
    }

    fn year_label(&self, r: &Reference) -> String {
        let year = if r.year.is_empty() { "n.d." } else { r.year.as_str() };
        match self.letter.get(&r.key) {
            Some(letter) => format!("{year}{letter}"),
            None => year.to_string(),
        }
    }

    /// The text of one citation (HTML) and whether a key has no reference.
    fn cite_text(&self, bib: &Bibliography, cluster: &Cluster) -> (String, bool) {
        let missing = cluster.items.iter().any(|i| bib.find(i.key).is_none());
        let lost = |key: &str| format!("{}?", esc(key));
        let around = |item: &Item, body: String| {
            let mut s = String::new();
            if !item.prefix.is_empty() {
                s.push_str(item.prefix);
                s.push(' ');
            }
            s.push_str(&body);
            if !item.suffix.is_empty() {
                s.push_str(", ");
                s.push_str(item.suffix);
            }
            s
        };
        if bib.author_year() {
            let one = |item: &Item| match bib.find(item.key) {
                None => lost(item.key),
                Some(r) if item.suppress_author => esc(&self.year_label(r)),
                Some(r) => format!("{}, {}", esc(&author_label(r)), esc(&self.year_label(r))),
            };
            if cluster.narrative {
                let item = &cluster.items[0];
                let text = match bib.find(item.key) {
                    Some(r) => format!("{} ({})", esc(&author_label(r)), esc(&self.year_label(r))),
                    None => lost(item.key),
                };
                return (text, missing);
            }
            let parts: Vec<String> = cluster.items.iter().map(|i| around(i, one(i))).collect();
            return (format!("({})", parts.join("; ")), missing);
        }
        let number = |key: &str| self.number.get(key).map(|n| n.to_string()).unwrap_or_else(|| lost(key));
        if cluster.narrative {
            let item = &cluster.items[0];
            let text = match bib.find(item.key) {
                Some(r) => format!("{} [{}]", esc(&author_label(r)), number(item.key)),
                None => lost(item.key),
            };
            return (text, missing);
        }
        let plain = !missing && cluster.items.iter().all(|i| i.prefix.is_empty() && i.suffix.is_empty());
        let body = if plain {
            let mut numbers: Vec<usize> = cluster.items.iter().filter_map(|i| self.number.get(i.key).copied()).collect();
            numbers.sort_unstable();
            numbers.dedup();
            ranges(&numbers)
        } else {
            cluster.items.iter().map(|i| around(i, number(i.key))).collect::<Vec<_>>().join("; ")
        };
        (format!("[{body}]"), missing)
    }

    /// Replaces the citations in rich text by what the style shows for
    /// them. Text without citations is passed through.
    pub fn wrap<'a>(&self, bib: &Bibliography, html: &'a str) -> Cow<'a, str> {
        self.replace(bib, html, true)
    }

    fn replace<'a>(&self, bib: &Bibliography, html: &'a str, markup: bool) -> Cow<'a, str> {
        if bib.entries.is_empty() || !html.contains('@') {
            return Cow::Borrowed(html);
        }
        let found = clusters(html, &|k| bib.find(k).is_some());
        if found.is_empty() {
            return Cow::Borrowed(html);
        }
        let mut out = String::with_capacity(html.len() + found.len() * 64);
        let mut last = 0;
        for cluster in &found {
            out.push_str(&html[last..cluster.start]);
            let (text, missing) = self.cite_text(bib, cluster);
            if markup {
                let keys: Vec<&str> = cluster.items.iter().map(|i| i.key).collect();
                out.push_str(&format!(
                    r#"<span class="cz-cite{}" data-keys="{}">{}</span>"#,
                    if missing { " cz-cite-missing" } else { "" },
                    esc(&keys.join(" ")),
                    text
                ));
            } else {
                out.push_str(&text);
            }
            last = cluster.end;
        }
        out.push_str(&html[last..]);
        Cow::Owned(out)
    }

    /// The references a list shows, each with its label ("[3]", or none in
    /// the author–year style).
    pub fn listed<'a>(&self, bib: &'a Bibliography, list: &ReferenceList) -> Vec<(String, &'a Reference)> {
        let cited = self.order.iter().filter_map(|k| bib.find(k));
        let mut all: Vec<&Reference> = if list.scope == "all" {
            cited.chain(bib.entries.iter().filter(|e| !self.number.contains_key(&e.key))).collect()
        } else {
            cited.collect()
        };
        if bib.author_year() {
            all.sort_by_cached_key(|r| {
                (
                    sort_name(r),
                    r.year.clone(),
                    self.letter.get(&r.key).copied(),
                    r.title.to_lowercase(),
                    r.key.clone(),
                )
            });
        }
        let from = (list.first.max(1) - 1) as usize;
        let take = if list.count == 0 { usize::MAX } else { list.count as usize };
        all.into_iter()
            .enumerate()
            .skip(from)
            .take(take)
            .map(|(i, r)| (if bib.author_year() { String::new() } else { format!("[{}]", i + 1) }, r))
            .collect()
    }

    /// The reference list as HTML, to stand where a text box has its text.
    /// Empty when there is nothing to list.
    pub fn list_html(&self, bib: &Bibliography, list: &ReferenceList) -> String {
        let entries = self.listed(bib, list);
        if entries.is_empty() {
            return String::new();
        }
        let mut out = format!(
            r#"<div class="cz-refs {}">"#,
            if bib.author_year() { "cz-refs-author" } else { "cz-refs-numeric" }
        );
        for (label, r) in entries {
            out.push_str(r#"<p class="cz-ref">"#);
            if !label.is_empty() {
                out.push_str(&format!(r#"<span class="cz-ref-n">{}</span>"#, esc(&label)));
            }
            out.push_str(&self.entry_html(bib, r));
            out.push_str("</p>");
        }
        out.push_str("</div>");
        out
    }

    /// One reference, written out.
    pub fn entry_html(&self, bib: &Bibliography, r: &Reference) -> String {
        let mut out = String::new();
        let mut sentence = |part: String| {
            if part.is_empty() {
                return;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            let ended = part.trim_end_matches("</i>").ends_with(['.', '?', '!']);
            out.push_str(&part);
            if !ended {
                out.push('.');
            }
        };
        let authors = authors_text(r, bib.author_year());
        if bib.author_year() {
            let year = format!("({})", esc(&self.year_label(r)));
            sentence(if authors.is_empty() { year } else { format!("{} {year}", esc(&authors)) });
        } else {
            sentence(esc(&authors));
        }
        let standalone = r.container.is_empty();
        sentence(if standalone && !r.title.is_empty() {
            format!("<i>{}</i>", esc(&r.title))
        } else {
            esc(&r.title)
        });
        if !standalone {
            let mut c = format!("<i>{}</i>", esc(&r.container));
            match (r.volume.is_empty(), r.number.is_empty()) {
                (false, false) => c.push_str(&format!(", {}({})", esc(&r.volume), esc(&r.number))),
                (false, true) => c.push_str(&format!(", {}", esc(&r.volume))),
                (true, false) => c.push_str(&format!(", ({})", esc(&r.number))),
                (true, true) => {}
            }
            if !r.pages.is_empty() {
                c.push_str(&format!(", {}", esc(&r.pages)));
            }
            sentence(c);
        }
        let extra = |name: &str| r.extra.get(name).map(String::as_str).unwrap_or("");
        let bookish = matches!(
            r.kind.as_str(),
            "book" | "inbook" | "incollection" | "phdthesis" | "mastersthesis" | "thesis" | "techreport" | "report" | "manual" | "proceedings"
        );
        if standalone || bookish {
            let publisher = [
                r.publisher.as_str(),
                extra("school"),
                extra("institution"),
                extra("organization"),
                extra("howpublished"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
            sentence(esc(publisher));
        }
        if !bib.author_year() {
            sentence(esc(&r.year));
        }
        // One way to find the work: its DOI, its preprint number or, for
        // what is only on the web, its address.
        if !r.doi.is_empty() {
            out.push_str(&format!(" doi:{}", esc(&r.doi)));
        } else if !extra("eprint").is_empty() {
            let archive = [extra("archiveprefix"), extra("eprinttype")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("arXiv");
            out.push_str(&format!(" {}:{}", esc(archive), esc(extra("eprint"))));
        } else if standalone && !r.url.is_empty() {
            out.push_str(&format!(" {}", esc(&r.url)));
        }
        out
    }
}

/// Consecutive numbers as ranges: 1, 2, 3, 5 → "1–3, 5".
fn ranges(numbers: &[usize]) -> String {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < numbers.len() {
        let mut j = i;
        while j + 1 < numbers.len() && numbers[j + 1] == numbers[j] + 1 {
            j += 1;
        }
        match j - i {
            0 => parts.push(numbers[i].to_string()),
            1 => {
                parts.push(numbers[i].to_string());
                parts.push(numbers[j].to_string());
            }
            _ => parts.push(format!("{}–{}", numbers[i], numbers[j])),
        }
        i = j + 1;
    }
    parts.join(", ")
}

fn surname(p: &Person) -> &str {
    if p.family.is_empty() { &p.given } else { &p.family }
}

/// How a citation names a work's authors: "Vaswani", "Vaswani & Shazeer",
/// "Vaswani et al."; the start of the title for a work without authors.
pub fn author_label(r: &Reference) -> String {
    let named: Vec<&Person> = r.named().collect();
    let more = r.authors.len() > named.len();
    match named.as_slice() {
        [] => {
            let words: Vec<&str> = r.title.split_whitespace().collect();
            match words.len() {
                0 => r.key.clone(),
                1..=4 => words.join(" "),
                _ => format!("{}…", words[..4].join(" ")),
            }
        }
        [one] if !more => surname(one).to_string(),
        [a, b] if !more => format!("{} & {}", surname(a), surname(b)),
        [first, ..] => format!("{} et al.", surname(first)),
    }
}

/// "Ashish K." → "A. K.", "Jean-Pierre" → "J.-P.".
fn initials(given: &str) -> String {
    given
        .split_whitespace()
        .map(|word| {
            word.split('-')
                .filter_map(|part| part.chars().next())
                .map(|c| format!("{c}."))
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The authors of a reference list entry. Slides have little room: after
/// three names comes "et al.".
fn authors_text(r: &Reference, family_first: bool) -> String {
    let named: Vec<&Person> = r.named().collect();
    let shown = named.len().min(3);
    let mut names: Vec<String> = named[..shown]
        .iter()
        .map(|p| {
            let i = initials(&p.given);
            match (p.family.is_empty(), i.is_empty()) {
                (true, _) => p.given.clone(),
                (false, true) => p.family.clone(),
                (false, false) if family_first => format!("{}, {i}", p.family),
                (false, false) => format!("{i} {}", p.family),
            }
        })
        .collect();
    if named.len() > shown || r.authors.len() > named.len() {
        match names.last_mut() {
            Some(last) => last.push_str(" et al."),
            None => names.push("et al.".into()),
        }
    }
    names.join(", ")
}

fn sort_name(r: &Reference) -> String {
    match r.named().next() {
        Some(p) => format!("{} {}", surname(p), p.given).to_lowercase(),
        None => r.title.to_lowercase(),
    }
}

/// The deck with every citation written out as text and every reference
/// list as paragraphs, for formats that take text as it is (PowerPoint).
pub fn resolve(deck: &Deck) -> Deck {
    let mut out = deck.clone();
    if deck.bibliography.entries.is_empty() {
        return out;
    }
    let index = CiteIndex::build(deck);
    let bib = &deck.bibliography;
    for slide in out.slides.iter_mut().chain(out.layouts.iter_mut()) {
        for el in &mut slide.elements {
            if let Content::Text(t) = &mut el.content
                && let Some(list) = t.references.take()
            {
                t.text.html = index
                    .listed(bib, &list)
                    .into_iter()
                    .map(|(label, r)| format!("<p>{}{}{}</p>", esc(&label), if label.is_empty() { "" } else { " " }, index.entry_html(bib, r)))
                    .collect();
                continue;
            }
            for html in texts_mut(el) {
                if let Cow::Owned(text) = index.replace(bib, html, false) {
                    *html = text;
                }
            }
        }
    }
    out.bibliography = Bibliography::default();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn person(family: &str, given: &str) -> Person {
        Person {
            family: family.into(),
            given: given.into(),
        }
    }

    fn work(key: &str, authors: &[(&str, &str)], year: &str, title: &str) -> Reference {
        Reference {
            key: key.into(),
            kind: "article".into(),
            authors: authors.iter().map(|(f, g)| person(f, g)).collect(),
            title: title.into(),
            year: year.into(),
            container: "Journal".into(),
            ..Default::default()
        }
    }

    fn bib(style: &str) -> Bibliography {
        Bibliography {
            style: style.into(),
            entries: vec![
                work(
                    "vaswani2017",
                    &[("Vaswani", "Ashish"), ("Shazeer", "Noam"), ("Parmar", "Niki"), ("Uszkoreit", "Jakob")],
                    "2017",
                    "Attention is all you need",
                ),
                work("devlin2019", &[("Devlin", "Jacob"), ("Chang", "Ming-Wei")], "2019", "BERT"),
                work("lecun1998", &[("LeCun", "Yann")], "1998", "Gradient-based learning"),
                work("lecun1998b", &[("LeCun", "Yann")], "1998", "Another paper"),
            ],
        }
    }

    fn text_el(html: &str, y: f64) -> Element {
        let mut el = Element { y, ..Default::default() };
        el.content.text_mut().unwrap().html = html.into();
        el
    }

    fn deck(style: &str, slides: &[&[&str]]) -> Deck {
        let mut deck = Deck {
            bibliography: bib(style),
            ..Default::default()
        };
        for texts in slides {
            let mut slide = Slide::default();
            for (i, html) in texts.iter().enumerate() {
                slide.elements.push(text_el(html, i as f64 * 100.0));
            }
            deck.slides.push(slide);
        }
        deck
    }

    fn shown(deck: &Deck, html: &str) -> String {
        let out = CiteIndex::build(deck).replace(&deck.bibliography, html, false);
        out.into_owned()
    }

    #[test]
    fn reads_bracketed_and_narrative_citations() {
        let known = |k: &str| k == "a1";
        let found = clusters("<p>See [@a1; see @b:2, p. 5; -@c_3] and @a1. Mail x@a1 or @zz.</p>", &known);
        assert_eq!(found.len(), 2);
        let keys: Vec<_> = found[0].items.iter().map(|i| (i.key, i.prefix, i.suffix, i.suppress_author)).collect();
        assert_eq!(keys, [("a1", "", "", false), ("b:2", "see", "p. 5", false), ("c_3", "", "", true)]);
        assert!(!found[0].narrative && found[1].narrative);
        assert_eq!(found[1].items[0].key, "a1");
        // Every key is where it says it is.
        let html = "<p>See [@a1; see @b:2, p. 5; -@c_3] and @a1. Mail x@a1 or @zz.</p>";
        for item in found.iter().flat_map(|c| &c.items) {
            assert_eq!(&html[item.at..item.at + item.key.len()], item.key);
        }
    }

    #[test]
    fn text_that_only_looks_like_a_citation_is_left_alone() {
        let known = |_: &str| true;
        for html in [
            "<p>[mail me: joe@site.com]</p>",
            "<p>[@]</p>",
            "<p>[1] and [see below]</p>",
            "<p><code>[@key]</code> and <pre>@key</pre></p>",
            r#"<p><a href="mailto:a@b.c">write</a></p>"#,
            "<p>[@key unclosed</p><p>]</p>",
            "<p>[[@key]</p>",
            "<p>$x_{[@key]}$ and \\([@key]\\)</p>",
        ] {
            let found = clusters(html, &|_| false);
            assert!(found.iter().all(|c| !c.narrative), "{html}");
            if !html.contains("[[") {
                assert!(found.is_empty(), "{html}: {found:?}");
            }
        }
        // An e-mail address is no narrative citation, even for a known key.
        assert!(clusters("<p>joe@site and @@key</p>", &known).is_empty());
        // Entities inside a citation's own text do not split it.
        let found = clusters("<p>[@a, pp. 3 &amp; 4; @b]</p>", &known);
        assert_eq!(
            found[0].items.iter().map(|i| (i.key, i.suffix)).collect::<Vec<_>>(),
            [("a", "pp. 3 &amp; 4"), ("b", "")]
        );
        // Nor do those before a key, and a non-breaking space is a space.
        let found = clusters("<p>[@a; see &amp; @b] [@a,&nbsp;p. 3]</p>", &known);
        assert_eq!(
            found.iter().flat_map(|c| &c.items).map(|i| (i.key, i.prefix, i.suffix)).collect::<Vec<_>>(),
            [("a", "", ""), ("b", "see &amp;", ""), ("a", "", "p. 3")]
        );
    }

    #[test]
    fn addresses_and_handles_are_no_citations() {
        let known = |k: &str| k == "smith2020";
        for html in [
            "<p>https://mastodon.social/@smith2020</p>",
            "<p><b>joe</b>@smith2020</p>",
            "<p>joe<i></i>@smith2020 and joe.@smith2020 or a-@smith2020</p>",
            "<p>user_@smith2020 ?q=@smith2020 #@smith2020</p>",
        ] {
            assert!(clusters(html, &known).is_empty(), "{html}");
        }
        // After a space, an opening bracket or a new paragraph it is one.
        for html in [
            "<p>As @smith2020 shows</p>",
            "<p>(@smith2020)</p>",
            "<p>End.</p><p>@smith2020 begins</p>",
            "<p>End.<br>@smith2020 begins</p>",
            "<ul><li>one</li><li>@smith2020</li></ul>",
            "<p><b>As</b> @smith2020</p>",
            "<p><b>@smith2020</b></p>",
        ] {
            let found = clusters(html, &known);
            assert_eq!(found.len(), 1, "{html}");
            assert!(found[0].narrative);
        }
        // Renaming a key leaves an address with the same name alone.
        let mut d = deck("numeric", &[&["<p>https://example.social/@vaswani2017 and @vaswani2017</p>"]]);
        rename_key(&mut d, "vaswani2017", "attention");
        assert_eq!(texts(&d.slides[0].elements[0]), ["<p>https://example.social/@vaswani2017 and @attention</p>"]);
    }

    #[test]
    fn a_text_of_brackets_is_read_in_linear_time() {
        // Every "[" looked for its "]" to the end of the text.
        let html = format!("<p>{} @a</p>", "[".repeat(100_000));
        let started = std::time::Instant::now();
        let found = clusters(&html, &|k| k == "a");
        assert_eq!(found.len(), 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
        // The longest citation that is read, and one too long.
        let long = format!("[@a, {}]", "x".repeat(MAX_CITATION - 5));
        assert_eq!(clusters(&long, &|_| false).len(), 1);
        assert!(clusters(&format!("[@a, {}]", "x".repeat(MAX_CITATION)), &|_| false).is_empty());
    }

    #[test]
    fn numbers_follow_first_citation_in_reading_order() {
        let mut d = deck(
            "numeric",
            &[
                &["<p>Second on the slide [@devlin2019]</p>", "<p>Below [@vaswani2017; @devlin2019]</p>"],
                &["<p>[@lecun1998]</p>"],
            ],
        );
        // The element drawn first sits lower on the slide: it is read last.
        d.slides[0].elements[0].y = 500.0;
        let index = CiteIndex::build(&d);
        assert_eq!(index.order, ["vaswani2017", "devlin2019", "lecun1998"]);
        assert_eq!(
            shown(&d, "<p>[@devlin2019; @vaswani2017; @lecun1998] and [@lecun1998; @vaswani2017]</p>"),
            "<p>[1–3] and [1, 3]</p>"
        );
        assert_eq!(
            shown(&d, "<p>As @vaswani2017 show [see @devlin2019, p. 4; @lecun1998]</p>"),
            "<p>As Vaswani et al. [1] show [see 2, p. 4; 3]</p>"
        );
        // A skipped slide's citations are numbered after the others.
        d.slides[0].hidden = true;
        assert_eq!(CiteIndex::build(&d).order, ["lecun1998", "vaswani2017", "devlin2019"]);
    }

    #[test]
    fn author_year_citations_and_same_year_letters() {
        let d = deck("author-year", &[&["<p>[@lecun1998; @lecun1998b; @vaswani2017]</p>"]]);
        assert_eq!(
            shown(&d, "<p>[@vaswani2017; @devlin2019, p. 3] @lecun1998 and [-@lecun1998b]</p>"),
            "<p>(Vaswani et al., 2017; Devlin &amp; Chang, 2019, p. 3) LeCun (1998b) and (1998a)</p>"
        );
        // Letters go to cited works only: an uncited twin changes nothing.
        let alone = deck("author-year", &[&["<p>[@lecun1998]</p>"]]);
        assert_eq!(shown(&alone, "<p>[@lecun1998]</p>"), "<p>(LeCun, 1998)</p>");
    }

    #[test]
    fn missing_keys_show_and_are_reported() {
        let d = deck("numeric", &[&["<p>[@vaswani2017; @nope] [@nope]</p>"]]);
        let index = CiteIndex::build(&d);
        let html = index.wrap(&d.bibliography, "<p>[@vaswani2017; @nope]</p>");
        assert_eq!(
            html,
            r#"<p><span class="cz-cite cz-cite-missing" data-keys="vaswani2017 nope">[1; nope?]</span></p>"#
        );
        let summary = index.summary();
        assert_eq!(summary.missing, ["nope"]);
        assert_eq!((summary.counts["nope"], summary.counts["vaswani2017"]), (2, 1));
    }

    #[test]
    fn without_references_citations_are_plain_text() {
        let mut d = deck("numeric", &[&["<p>Pandoc writes [@key] and @handle</p>"]]);
        d.bibliography.entries.clear();
        let index = CiteIndex::build(&d);
        assert!(matches!(index.wrap(&d.bibliography, "<p>Pandoc writes [@key]</p>"), Cow::Borrowed(_)));
        assert!(index.summary().missing.is_empty());
        // And text without "@" is never copied.
        let d = deck("numeric", &[&[]]);
        assert!(matches!(CiteIndex::build(&d).wrap(&d.bibliography, "<p>Plain</p>"), Cow::Borrowed(_)));
    }

    #[test]
    fn reference_lists_number_or_sort_their_entries() {
        let d = deck("numeric", &[&["<p>[@lecun1998; @vaswani2017]</p>"]]);
        let index = CiteIndex::build(&d);
        let cited = index.listed(&d.bibliography, &ReferenceList::default());
        assert_eq!(
            cited.iter().map(|(l, r)| (l.as_str(), r.key.as_str())).collect::<Vec<_>>(),
            [("[1]", "lecun1998"), ("[2]", "vaswani2017")]
        );
        let all = ReferenceList {
            scope: "all".into(),
            ..Default::default()
        };
        assert_eq!(index.listed(&d.bibliography, &all).len(), 4);
        // A list that goes on in a second box keeps its numbers.
        let rest = ReferenceList {
            scope: "all".into(),
            first: 3,
            count: 1,
        };
        assert_eq!(
            index.listed(&d.bibliography, &rest).iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(),
            ["[3]"]
        );
        let html = index.list_html(&d.bibliography, &ReferenceList::default());
        assert!(html.starts_with(r#"<div class="cz-refs cz-refs-numeric"><p class="cz-ref"><span class="cz-ref-n">[1]</span>Y. LeCun. Gradient-based learning. <i>Journal</i>. 1998.</p>"#), "{html}");
        assert!(html.contains("A. Vaswani, N. Shazeer, N. Parmar et al. Attention is all you need."), "{html}");

        let mut by_name = d.clone();
        by_name.bibliography.style = "author-year".into();
        let index = CiteIndex::build(&by_name);
        let html = index.list_html(&by_name.bibliography, &all);
        let order: Vec<usize> = ["Devlin, J., Chang, M.-W. (2019)", "LeCun, Y. (1998)", "Vaswani, A.,"]
            .iter()
            .map(|s| html.find(s).unwrap_or_else(|| panic!("{s} in {html}")))
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]));
        assert!(
            index
                .list_html(
                    &by_name.bibliography,
                    &ReferenceList {
                        first: 9,
                        ..Default::default()
                    }
                )
                .is_empty()
        );
    }

    #[test]
    fn entries_name_what_identifies_the_work() {
        let d = Deck {
            bibliography: Bibliography::default(),
            ..Default::default()
        };
        let index = CiteIndex::build(&d);
        let mut book = work("b", &[("Knuth", "Donald E.")], "1984", "The TeXbook");
        book.kind = "book".into();
        book.container.clear();
        book.publisher = "Addison-Wesley".into();
        assert_eq!(
            index.entry_html(&d.bibliography, &book),
            "D. E. Knuth. <i>The TeXbook</i>. Addison-Wesley. 1984."
        );
        let mut article = work("a", &[("Who", "")], "2020", "Is it <b>safe</b>?");
        article.authors.push(person("others", ""));
        article.volume = "12".into();
        article.number = "3".into();
        article.pages = "1–9".into();
        article.doi = "10.1/x".into();
        article.publisher = "Not shown for articles".into();
        assert_eq!(
            index.entry_html(&d.bibliography, &article),
            "Who et al. Is it &lt;b&gt;safe&lt;/b&gt;? <i>Journal</i>, 12(3), 1–9. 2020. doi:10.1/x"
        );
        let mut preprint = work("p", &[], "", "A preprint");
        preprint.container.clear();
        preprint.extra.insert("eprint".into(), "2301.00001".into());
        let mut by_year = d.bibliography.clone();
        by_year.style = "author-year".into();
        assert_eq!(index.entry_html(&by_year, &preprint), "(n.d.). <i>A preprint</i>. arXiv:2301.00001");
        assert_eq!(author_label(&preprint), "A preprint");
    }

    #[test]
    fn normalizing_gives_every_entry_a_key_of_its_own() {
        let mut b = Bibliography {
            style: "apa".into(),
            entries: vec![
                work("  Smith 2020!  ", &[("Smith", "A")], "2020", "One"),
                work("smith2020", &[("Smith", "A")], "2020", "Two"),
                work("", &[("Ångström", "Anders")], "1868", "Recherches"),
                work("", &[], "", ""),
                Reference {
                    kind: "Weird Type".into(),
                    doi: "https://doi.org/10.5/abc".into(),
                    title: "  spaced   out  ".into(),
                    ..Default::default()
                },
            ],
        };
        b.normalize();
        assert_eq!(b.style, "numeric");
        assert_eq!(
            b.entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            ["Smith2020", "smith2020", "ångström1868", "ref", "spaced"]
        );
        assert_eq!(
            (b.entries[4].kind.as_str(), b.entries[4].doi.as_str(), b.entries[4].title.as_str()),
            ("misc", "10.5/abc", "spaced out")
        );
        let again = b.clone();
        b.normalize();
        assert_eq!(b, again, "normalizing twice changes nothing");
        assert_eq!(b.free_key("smith2020"), "smith2020a");
    }

    #[test]
    fn renaming_a_key_rewrites_its_citations_only() {
        let mut d = deck("numeric", &[&["<p>[@lecun1998; @lecun1998b] and @lecun1998, not lecun1998 or x@lecun1998</p>"]]);
        d.slides[0].elements.push(Element {
            content: Content::Table(TableContent {
                rows: vec![vec!["[-@lecun1998, p. 2]".into()]],
                ..Default::default()
            }),
            ..Default::default()
        });
        rename_key(&mut d, "lecun1998", "lecun-98");
        assert_eq!(
            d.slides[0].elements[0].content.text().unwrap().html,
            "<p>[@lecun-98; @lecun1998b] and @lecun-98, not lecun1998 or x@lecun1998</p>"
        );
        let Content::Table(t) = &d.slides[0].elements[1].content else { panic!() };
        assert_eq!(t.rows[0][0], "[-@lecun-98, p. 2]");
    }

    #[test]
    fn resolving_writes_citations_and_lists_as_text() {
        let mut d = deck("numeric", &[&["<p>[@devlin2019]</p>"]]);
        let mut list = text_el("", 400.0);
        if let Content::Text(t) = &mut list.content {
            t.references = Some(ReferenceList::default());
        }
        d.slides[0].elements.push(list);
        let plain = resolve(&d);
        assert_eq!(plain.slides[0].elements[0].content.text().unwrap().html, "<p>[1]</p>");
        let Content::Text(t) = &plain.slides[0].elements[1].content else { panic!() };
        assert!(t.references.is_none());
        assert_eq!(t.text.html, "<p>[1] J. Devlin, M.-W. Chang. BERT. <i>Journal</i>. 2019.</p>");
        assert!(plain.bibliography.is_default());
    }
}
