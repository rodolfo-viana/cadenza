//! A small BibTeX reader and writer for the presentation's references.
//!
//! The reader accepts what reference managers export: `@type{key, field =
//! {value}, …}` entries with braced or quoted values, numbers, `@string`
//! macros joined with `#`, and `@comment`/`@preamble` blocks, which it skips.
//! Common LaTeX accents and commands become plain Unicode text. An entry it
//! cannot read is left out; the others still come in.

use std::collections::{BTreeMap, HashMap};

use crate::citations::{Person, Reference};
use crate::ops::n_;

/// The largest `.bib` text that is read.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most entries one import brings in.
pub const MAX_ENTRIES: usize = 5000;

/// Fields with a place of their own in [`Reference`].
const MAPPED: &[&str] = &[
    "author",
    "title",
    "year",
    "date",
    "journal",
    "journaltitle",
    "booktitle",
    "volume",
    "number",
    "issue",
    "pages",
    "publisher",
    "doi",
    "url",
];

/// Other fields worth keeping: they identify the work or are shown in the
/// reference list. The rest (abstracts, file paths, keywords) is left out.
const KEPT: &[&str] = &[
    "editor",
    "eprint",
    "archiveprefix",
    "eprinttype",
    "primaryclass",
    "school",
    "institution",
    "organization",
    "howpublished",
    "series",
    "edition",
    "address",
    "location",
    "month",
    "note",
    "chapter",
    "type",
    "isbn",
    "issn",
    "urldate",
];

struct Reader<'a> {
    text: &'a str,
    pos: usize,
    /// Bytes that `@string` macros may still expand to. A macro made of
    /// macros doubles with every line: without a limit, a few hundred bytes
    /// of text ask for gigabytes.
    budget: usize,
    /// The macros asked for more than the budget.
    spent: bool,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// Reads while `keep` holds.
    fn take(&mut self, keep: impl Fn(char) -> bool) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(&keep) {
            self.bump();
        }
        &self.text[start..self.pos]
    }

    /// The text up to the delimiter closing a block opened by `open`, with
    /// nested braces balanced. The reader ends after the delimiter.
    fn balanced(&mut self, open: char) -> Option<&'a str> {
        let close = if open == '(' { ')' } else { '}' };
        let start = self.pos;
        let mut depth = 0usize;
        while let Some(c) = self.bump() {
            match c {
                '\\' => {
                    self.bump();
                }
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                c if c == close && depth == 0 => return Some(&self.text[start..self.pos - 1]),
                _ => {}
            }
        }
        None
    }

    /// A quoted value: ends at the next `"` outside braces.
    fn quoted(&mut self) -> Option<&'a str> {
        let start = self.pos;
        let mut depth = 0usize;
        while let Some(c) = self.bump() {
            match c {
                '\\' => {
                    self.bump();
                }
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '"' if depth == 0 => return Some(&self.text[start..self.pos - 1]),
                _ => {}
            }
        }
        None
    }

    /// A field value: pieces joined with `#`.
    fn value(&mut self, macros: &HashMap<String, String>) -> Option<String> {
        let mut out = String::new();
        loop {
            self.skip_space();
            match self.peek()? {
                '{' => {
                    self.bump();
                    out.push_str(self.balanced('{')?);
                }
                '"' => {
                    self.bump();
                    out.push_str(self.quoted()?);
                }
                _ => {
                    let word = self.take(|c| !c.is_whitespace() && !matches!(c, ',' | '}' | ')' | '#' | '=' | '{' | '"'));
                    if word.is_empty() {
                        return None;
                    }
                    match macros.get(&word.to_ascii_lowercase()) {
                        Some(expansion) if expansion.len() > self.budget => {
                            self.spent = true;
                            return None;
                        }
                        Some(expansion) => {
                            self.budget -= expansion.len();
                            out.push_str(expansion);
                        }
                        None => out.push_str(word),
                    }
                }
            }
            self.skip_space();
            if self.peek() == Some('#') {
                self.bump();
            } else {
                return Some(out);
            }
        }
    }
}

fn month_macros() -> HashMap<String, String> {
    [
        ("jan", "January"),
        ("feb", "February"),
        ("mar", "March"),
        ("apr", "April"),
        ("may", "May"),
        ("jun", "June"),
        ("jul", "July"),
        ("aug", "August"),
        ("sep", "September"),
        ("oct", "October"),
        ("nov", "November"),
        ("dec", "December"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Reads the entries of a `.bib` text. Entries without a usable key, and
/// repeated keys after their first, are left out.
pub fn parse(text: &str) -> anyhow::Result<Vec<Reference>> {
    anyhow::ensure!(text.len() <= MAX_BYTES, n_("The BibTeX text is too large (maximum 8 MB)"));
    let mut macros = month_macros();
    let mut out: Vec<Reference> = Vec::new();
    let mut r = Reader {
        text,
        pos: 0,
        budget: MAX_BYTES,
        spent: false,
    };
    // An entry that cannot be read is read again from after its "@", for the
    // entries it may hold. One with an unclosed brace is read to the end of
    // the text, so thousands of them would take hours: the text is given up
    // once what was read for nothing is several times its length.
    let allowance = text.len().saturating_mul(8).max(1024 * 1024);
    let mut wasted = 0usize;
    while let Some(at) = r.rest().find('@') {
        r.pos += at + 1;
        let resume = r.pos;
        let kind = r.take(|c| c.is_ascii_alphabetic()).to_ascii_lowercase();
        r.skip_space();
        let open = match r.peek() {
            Some(c @ ('{' | '(')) if !kind.is_empty() => c,
            // An e-mail address or stray "@" in a comment: not an entry.
            _ => {
                r.pos = resume;
                continue;
            }
        };
        r.bump();
        match kind.as_str() {
            "comment" | "preamble" => {
                if r.balanced(open).is_none() {
                    break;
                }
            }
            "string" => {
                r.skip_space();
                let name = r.take(field_char).to_ascii_lowercase();
                r.skip_space();
                if r.peek() == Some('=') {
                    r.bump();
                    if let Some(value) = r.value(&macros) {
                        macros.insert(name, value);
                    }
                }
                anyhow::ensure!(!r.spent, n_("The BibTeX text is too large (maximum 8 MB)"));
                // Whatever is left of the block.
                let _ = r.balanced(open);
            }
            _ => match entry(&mut r, open, &kind, &macros) {
                Some(reference) => {
                    if !reference.key.is_empty() && !out.iter().any(|e| e.key == reference.key) {
                        out.push(reference);
                        anyhow::ensure!(out.len() <= MAX_ENTRIES, n_("The BibTeX text has too many entries (maximum 5000)"));
                    }
                }
                // Malformed: look for the next entry after this "@".
                None => {
                    anyhow::ensure!(!r.spent, n_("The BibTeX text is too large (maximum 8 MB)"));
                    wasted += r.pos - resume;
                    anyhow::ensure!(wasted <= allowance, n_("The BibTeX text is damaged: too many of its entries cannot be read"));
                    r.pos = resume;
                }
            },
        }
    }
    Ok(out)
}

fn field_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.' | '+')
}

/// One entry, read from after its opening delimiter.
fn entry(r: &mut Reader, open: char, kind: &str, macros: &HashMap<String, String>) -> Option<Reference> {
    let close = if open == '(' { ')' } else { '}' };
    r.skip_space();
    let key = r.take(|c| !c.is_whitespace() && !matches!(c, ',' | '}' | ')' | '{' | '"' | '=')).to_string();
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    loop {
        r.skip_space();
        match r.peek()? {
            ',' => {
                r.bump();
            }
            c if c == close => {
                r.bump();
                break;
            }
            _ => {
                let name = r.take(field_char).to_ascii_lowercase();
                r.skip_space();
                if name.is_empty() || r.peek() != Some('=') {
                    return None;
                }
                r.bump();
                let value = r.value(macros)?;
                // The first of a repeated field counts, as in BibTeX.
                fields.entry(name).or_insert(value);
            }
        }
    }
    Some(reference(crate::citations::clean_key(&key), kind, fields))
}

fn reference(key: String, kind: &str, mut fields: BTreeMap<String, String>) -> Reference {
    let authors_raw = fields.get("author").or_else(|| fields.get("editor")).cloned().unwrap_or_default();
    let by_editors = !fields.contains_key("author") && fields.contains_key("editor");
    let mut take = |names: &[&str]| -> String { names.iter().find_map(|n| fields.remove(*n)).map(|v| plain(&v)).unwrap_or_default() };
    let year = {
        let y = take(&["year"]);
        // biblatex's `date = {2017-06-12}`.
        let date = take(&["date"]);
        if y.is_empty() {
            date.chars().take_while(char::is_ascii_digit).collect()
        } else {
            y
        }
    };
    let mut out = Reference {
        key,
        kind: kind.to_string(),
        authors: people(&authors_raw),
        title: take(&["title"]),
        year,
        container: take(&["journal", "journaltitle", "booktitle"]),
        volume: take(&["volume"]),
        number: take(&["number", "issue"]),
        pages: take(&["pages"]).replace(" – ", "–"),
        publisher: take(&["publisher"]),
        doi: bare_doi(&take(&["doi"])),
        url: fields.remove("url").map(|u| verbatim(&u)).unwrap_or_default(),
        extra: BTreeMap::new(),
    };
    if by_editors {
        fields.remove("editor");
        out.extra.insert("editors".into(), "yes".into());
    }
    fields.remove("author");
    for (name, value) in fields {
        if KEPT.contains(&name.as_str()) && !MAPPED.contains(&name.as_str()) {
            let value = if name == "editor" { people_text(&people(&value)) } else { plain(&value) };
            if !value.is_empty() {
                out.extra.insert(name, value);
            }
        }
    }
    out
}

/// A DOI without the resolver's address in front.
pub fn bare_doi(doi: &str) -> String {
    let d = doi.trim();
    let lower = d.to_ascii_lowercase();
    for prefix in ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "doi:"] {
        if lower.starts_with(prefix) {
            return d[prefix.len()..].trim().to_string();
        }
    }
    d.to_string()
}

/// Addresses are kept as written, minus LaTeX's escapes and wrappers.
fn verbatim(value: &str) -> String {
    let v = value.trim();
    let v = v.strip_prefix("\\url{").and_then(|s| s.strip_suffix('}')).unwrap_or(v);
    v.replace("\\_", "_")
        .replace("\\%", "%")
        .replace("\\&", "&")
        .replace("\\#", "#")
        .replace("\\~", "~")
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// Splits at separators that stand outside braces.
fn split_top(s: &str, is_sep: impl Fn(&str) -> Option<usize>) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().expect("non-empty");
        match c {
            '\\' => {
                i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0
            && let Some(len) = is_sep(rest)
        {
            out.push(&s[start..i]);
            i += len;
            start = i;
            continue;
        }
        i += c.len_utf8();
    }
    out.push(&s[start..]);
    out
}

/// The people of an `author` or `editor` field ("A and B and others").
pub fn people(field: &str) -> Vec<Person> {
    let names = split_top(field, |rest| {
        let mut chars = rest.chars();
        let first = chars.next()?;
        if !first.is_whitespace() {
            return None;
        }
        let after = rest.trim_start();
        let lead = rest.len() - after.len();
        let word = after.get(..3)?;
        let end = after[3..].chars().next()?;
        (word.eq_ignore_ascii_case("and") && end.is_whitespace()).then(|| lead + 3 + end.len_utf8())
    });
    names.into_iter().filter_map(person).collect()
}

fn person(raw: &str) -> Option<Person> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.eq_ignore_ascii_case("others") {
        return Some(Person {
            family: "others".into(),
            given: String::new(),
        });
    }
    let parts = split_top(raw, |rest| rest.starts_with(',').then_some(1));
    let (family, given) = if parts.len() > 2 {
        // "von Last, Jr, First": the suffix stays with the family name, as
        // it is said ("King Jr.").
        (format!("{} {}", parts[0].trim(), parts[1].trim()), parts[parts.len() - 1].to_string())
    } else if parts.len() == 2 {
        // "von Last, First".
        (parts[0].to_string(), parts[1].to_string())
    } else {
        // "First von Last": the family name is the last word, with the
        // lowercase particles in front of it. A braced name is one word.
        let words: Vec<&str> = split_top(raw, |rest| rest.chars().next().filter(|c| c.is_whitespace()).map(char::len_utf8))
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect();
        let mut first_family = words.len().saturating_sub(1);
        while first_family > 0 && words[first_family - 1].chars().next().is_some_and(char::is_lowercase) {
            first_family -= 1;
        }
        (words[first_family..].join(" "), words[..first_family].join(" "))
    };
    let person = Person {
        family: plain(&family),
        given: plain(&given),
    };
    (!person.family.is_empty() || !person.given.is_empty()).then_some(person)
}

fn people_text(people: &[Person]) -> String {
    people
        .iter()
        .map(|p| match (p.given.is_empty(), p.family.contains(char::is_whitespace)) {
            // An organization's name stays whole when read back.
            (true, true) => format!("{{{}}}", p.family),
            (true, false) => p.family.clone(),
            _ => format!("{}, {}", p.family, p.given),
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

// ---------------------------------------------------------------------------
// LaTeX to text
// ---------------------------------------------------------------------------

/// A letter with an accent, as one character where Unicode has it and with
/// a combining mark otherwise.
fn accented(accent: char, base: char) -> String {
    const TABLE: &[(char, &str, &str)] = &[
        ('\'', "aeiouyncszrlgAEIOUYNCSZRLG", "áéíóúýńćśźŕĺǵÁÉÍÓÚÝŃĆŚŹŔĹǴ"),
        ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('^', "aeioucghjswyAEIOUCGHJSWY", "âêîôûĉĝĥĵŝŵŷÂÊÎÔÛĈĜĤĴŜŴŶ"),
        ('"', "aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
        ('~', "anoiuANOIU", "ãñõĩũÃÑÕĨŨ"),
        ('c', "cgklnrstCGKLNRST", "çģķļņŗşţÇĢĶĻŅŖŞŢ"),
        ('v', "cdenrstzCDENRSTZ", "čďěňřšťžČĎĚŇŘŠŤŽ"),
        ('u', "agAG", "ăğĂĞ"),
        ('H', "ouOU", "őűŐŰ"),
        ('k', "aeiouAEIOU", "ąęįǫųĄĘĮǪŲ"),
        ('r', "auAU", "åůÅŮ"),
        ('.', "cegzCEGZI", "ċėġżĊĖĠŻİ"),
        ('=', "aeiouAEIOU", "āēīōūĀĒĪŌŪ"),
    ];
    for (a, bases, composed) in TABLE {
        if *a == accent
            && let Some(i) = bases.chars().position(|b| b == base)
        {
            return composed.chars().nth(i).expect("tables match").to_string();
        }
    }
    let mark = match accent {
        '\'' => '\u{301}',
        '`' => '\u{300}',
        '^' => '\u{302}',
        '"' => '\u{308}',
        '~' => '\u{303}',
        'c' => '\u{327}',
        'v' => '\u{30c}',
        'u' => '\u{306}',
        'H' => '\u{30b}',
        'k' => '\u{328}',
        'r' => '\u{30a}',
        '.' => '\u{307}',
        '=' => '\u{304}',
        _ => return base.to_string(),
    };
    format!("{base}{mark}")
}

/// Letters LaTeX writes as commands.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "ss" => "ß",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "o" => "ø",
        "O" => "Ø",
        "aa" => "å",
        "AA" => "Å",
        "l" => "ł",
        "L" => "Ł",
        "i" => "ı",
        "j" => "ȷ",
        "dh" => "ð",
        "DH" => "Ð",
        "th" => "þ",
        "TH" => "Þ",
        "textendash" => "–",
        "textemdash" => "—",
        "ldots" | "dots" | "textellipsis" => "…",
        "textbackslash" => "\\",
        "textasciitilde" => "~",
        "textasciicircum" => "^",
        "copyright" => "©",
        "textregistered" => "®",
        "texttrademark" => "™",
        "pounds" | "textsterling" => "£",
        "texteuro" | "euro" => "€",
        "S" => "§",
        "P" => "¶",
        // Names that are commands in LaTeX and plain words on a slide.
        "TeX" => "TeX",
        "LaTeX" => "LaTeX",
        "BibTeX" => "BibTeX",
        _ => return None,
    })
}

/// LaTeX source as plain text: accents and symbols as Unicode, formatting
/// commands and protective braces dropped, spaces collapsed. Math (`$…$`)
/// stays as written, to be typeset where it is shown.
pub fn plain(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut math = false;
    // The base letter of an accent: `\'e`, `\'{e}` or `\c{c}`, also `\'\i`.
    let base_at = |mut j: usize| -> Option<(char, usize)> {
        while chars.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        let braced = chars.get(j) == Some(&'{');
        if braced {
            j += 1;
        }
        let mut base = *chars.get(j)?;
        j += 1;
        if base == '\\' {
            // Dotless i and j take the accent like the plain letters.
            base = *chars.get(j)?;
            j += 1;
        }
        if !base.is_alphabetic() {
            return None;
        }
        if braced {
            if chars.get(j) != Some(&'}') {
                return None;
            }
            j += 1;
        }
        Some((base, j))
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '$' {
            math = !math;
            out.push(c);
            i += 1;
            continue;
        }
        if math {
            out.push(c);
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                let Some(&next) = chars.get(i + 1) else {
                    i += 1;
                    continue;
                };
                if matches!(next, '\'' | '`' | '^' | '"' | '~' | '.' | '=') {
                    match base_at(i + 2) {
                        Some((base, end)) => {
                            out.push_str(&accented(next, base));
                            i = end;
                        }
                        None => i += 2,
                    }
                } else if matches!(next, '&' | '%' | '$' | '#' | '_' | '{' | '}') {
                    out.push(next);
                    i += 2;
                } else if matches!(next, ' ' | ',' | ';' | '/' | '!' | '-' | '@') {
                    // Spacing commands and discretionary hyphens.
                    if matches!(next, ' ' | ',' | ';') {
                        out.push(' ');
                    }
                    i += 2;
                } else if next.is_alphabetic() {
                    let mut j = i + 1;
                    while chars.get(j).is_some_and(|c| c.is_ascii_alphabetic()) {
                        j += 1;
                    }
                    let name: String = chars[i + 1..j].iter().collect();
                    if name.len() == 1
                        && matches!(next, 'c' | 'v' | 'u' | 'H' | 'k' | 'r')
                        && chars.get(j).is_some_and(|c| *c == '{' || c.is_whitespace())
                        && let Some((base, end)) = base_at(j)
                    {
                        out.push_str(&accented(next, base));
                        i = end;
                        continue;
                    }
                    if let Some(s) = symbol(&name) {
                        out.push_str(s);
                        // The space that ends a command name is not text.
                        if chars.get(j) == Some(&' ') {
                            j += 1;
                        }
                    }
                    // Any other command (\emph, \textit, \url…) goes; its
                    // argument, if any, stays as text.
                    i = j;
                } else {
                    i += 2;
                }
            }
            '{' | '}' => i += 1,
            '~' => {
                out.push(' ');
                i += 1;
            }
            '-' => {
                let run = chars[i..].iter().take_while(|c| **c == '-').count();
                out.push_str(match run {
                    1 => "-",
                    2 => "–",
                    _ => "—",
                });
                i += run;
            }
            '`' | '\'' if chars.get(i + 1) == Some(&c) => {
                out.push('"');
                i += 2;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Text as a braced BibTeX value: LaTeX's special characters are escaped
/// and braces balanced. Math (`$…$`, as the slides typeset it) is written
/// as it is; a dollar sign that opens none is escaped, or a reader would
/// take the rest of the value for math.
fn braced(text: &str, verbatim: bool) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    let mut depth = 0usize;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().expect("non-empty");
        if !verbatim && (c == '$' || rest.starts_with("\\$")) {
            match crate::mathtext::skip_len(rest) {
                // "\$" is a dollar sign here as in LaTeX.
                Some(len) => {
                    out.push_str(&rest[..len]);
                    i += len;
                }
                None => {
                    out.push_str("\\$");
                    i += 1;
                }
            }
            continue;
        }
        i += c.len_utf8();
        match c {
            '{' => {
                depth += 1;
                out.push(c);
            }
            '}' if depth > 0 => {
                depth -= 1;
                out.push(c);
            }
            '}' => {}
            '&' | '%' | '#' | '_' if !verbatim => {
                out.push('\\');
                out.push(c);
            }
            '\\' if !verbatim => out.push_str("\\textbackslash{}"),
            '~' if !verbatim => out.push_str("\\textasciitilde{}"),
            '^' if !verbatim => out.push_str("\\textasciicircum{}"),
            // "--" is a dash in LaTeX: dashes are written that way, and two
            // hyphens are kept apart.
            '–' if !verbatim => out.push_str("--"),
            '—' if !verbatim => out.push_str("---"),
            '-' if !verbatim && out.ends_with('-') => out.push_str("{}-"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push_str(&"}".repeat(depth));
    format!("{{{out}}}")
}

/// The references as a `.bib` file (UTF-8).
pub fn write(entries: &[Reference]) -> String {
    let mut out = String::new();
    for e in entries {
        let kind = if e.kind.chars().all(|c| c.is_ascii_alphabetic()) && !e.kind.is_empty() {
            e.kind.as_str()
        } else {
            "misc"
        };
        out.push_str(&format!("@{kind}{{{},\n", e.key));
        let mut field = |name: &str, value: &str, verbatim: bool| {
            if !value.trim().is_empty() {
                out.push_str(&format!("  {name} = {},\n", braced(value.trim(), verbatim)));
            }
        };
        let by_editors = e.extra.contains_key("editors");
        field(if by_editors { "editor" } else { "author" }, &people_text(&e.authors), false);
        field("title", &e.title, false);
        let container = match kind {
            "article" => "journal",
            _ => "booktitle",
        };
        field(container, &e.container, false);
        field("year", &e.year, false);
        field("volume", &e.volume, false);
        field("number", &e.number, false);
        field("pages", &e.pages, false);
        field("publisher", &e.publisher, false);
        field("doi", &e.doi, true);
        field("url", &e.url, true);
        for (name, value) in &e.extra {
            if name != "editors" {
                field(name, value, matches!(name.as_str(), "eprint" | "isbn" | "issn"));
            }
        }
        out.push_str("}\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
% A comment line with an e-mail: someone@example.org
@string{nips = "Advances in Neural Information Processing Systems"}
@comment{ @article{ignored, title = {No} } }
@preamble{ "\newcommand{\noop}[1]{}" }

@inproceedings{vaswani2017attention,
  title     = {Attention is All you Need},
  author    = {Vaswani, Ashish and Shazeer, Noam and Parmar, Niki and Uszkoreit, Jakob and others},
  booktitle = nips,
  volume    = 30,
  year      = {2017},
  pages     = {5998--6008},
  abstract  = {Dropped.},
}

@article{mueller2020,
  author = "J{\"u}rgen M{\"u}ller and Fran\c{c}ois de la Fontaine and {World Health Organization}",
  title = "The {GPU} era: \emph{fast} \& cheap",
  journal = "Journal of " # "Examples",
  year = 2020, number = {4},
  doi = {https://doi.org/10.1000/xyz_123},
  url = {https://example.org/a\_b?x=1\&y=2},
}

@misc(arxiv1, title = {A Preprint}, author = {Ana Souza}, eprint = {2301.00001}, archivePrefix = {arXiv}, date = {2023-01-05})
"#;

    #[test]
    fn reads_entries_macros_and_both_delimiters() {
        let refs = parse(SAMPLE).unwrap();
        assert_eq!(
            refs.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            ["vaswani2017attention", "mueller2020", "arxiv1"]
        );
        let v = &refs[0];
        assert_eq!(
            (v.kind.as_str(), v.title.as_str(), v.year.as_str()),
            ("inproceedings", "Attention is All you Need", "2017")
        );
        assert_eq!(v.container, "Advances in Neural Information Processing Systems");
        assert_eq!((v.volume.as_str(), v.pages.as_str()), ("30", "5998–6008"));
        assert_eq!(v.authors.len(), 5);
        assert_eq!((v.authors[0].family.as_str(), v.authors[0].given.as_str()), ("Vaswani", "Ashish"));
        assert_eq!(v.authors[4].family, "others");
        assert!(!v.extra.contains_key("abstract"));
    }

    #[test]
    fn decodes_latex_and_parses_names() {
        let refs = parse(SAMPLE).unwrap();
        let m = &refs[1];
        assert_eq!(m.title, "The GPU era: fast & cheap");
        assert_eq!(m.container, "Journal of Examples");
        assert_eq!((m.year.as_str(), m.number.as_str()), ("2020", "4"));
        assert_eq!(m.doi, "10.1000/xyz_123");
        assert_eq!(m.url, "https://example.org/a_b?x=1&y=2");
        let names: Vec<_> = m.authors.iter().map(|p| (p.family.as_str(), p.given.as_str())).collect();
        assert_eq!(names, [("Müller", "Jürgen"), ("de la Fontaine", "François"), ("World Health Organization", "")]);
        let a = &refs[2];
        assert_eq!(
            (a.year.as_str(), a.extra["eprint"].as_str(), a.extra["archiveprefix"].as_str()),
            ("2023", "2301.00001", "arXiv")
        );
        assert_eq!((a.authors[0].family.as_str(), a.authors[0].given.as_str()), ("Souza", "Ana"));
    }

    #[test]
    fn latex_text_becomes_unicode() {
        assert_eq!(plain(r#"Erd{\H{o}}s and Sch\"onhage --- pp. 1--2"#), "Erdős and Schönhage — pp. 1–2");
        assert_eq!(
            plain(r#"{\'E}cole, na{\"\i}ve, \v{S}koda, \aa ngstr\"om, Stra\ss e"#),
            "École, naïve, Škoda, ångström, Straße"
        );
        assert_eq!(
            plain(r"``Quoted'' $O(n^{2})$ and 50\% of \textbf{bold}~text"),
            "\"Quoted\" $O(n^{2})$ and 50% of bold text"
        );
        // An accent without a table entry keeps its letter, with a combining mark.
        assert_eq!(plain(r"\'{x}"), "x\u{301}");
        assert_eq!(plain("trailing \\"), "trailing");
        // Names that LaTeX draws as logos are words here.
        assert_eq!(plain(r"The {\TeX}book and \LaTeX\ in \BibTeX"), "The TeXbook and LaTeX in BibTeX");
    }

    #[test]
    fn damaged_input_never_panics_and_keeps_good_entries() {
        let text = "@article{ok1, title = {Fine}}\n@article{broken, title = {Never closed\n@book{ok2, title = \"Also fine\"}\n@article{";
        let refs = parse(text).unwrap();
        // The unclosed entry is left out; reading goes on with the next "@".
        assert_eq!(refs.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["ok1", "ok2"]);
        for junk in [
            "",
            "@",
            "@{",
            "@article",
            "@article{",
            "@article{k,",
            "@article{k, a =",
            "@article{k, a = {",
            "@string{x",
            "@a{k, =}",
            "@@@{{{",
            "@article{k, t = \"unclosed}",
        ] {
            let _ = parse(junk).unwrap();
        }
        assert!(parse(&"x".repeat(MAX_BYTES + 1)).is_err());
    }

    #[test]
    fn repeated_keys_keep_the_first_and_editors_stand_in_for_authors() {
        let refs = parse("@book{a, title={One}, editor={Lee, Ann}}\n@book{a, title={Two}}").unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].title, "One");
        assert_eq!(refs[0].authors[0].family, "Lee");
        assert!(refs[0].extra.contains_key("editors"));
    }

    #[test]
    fn written_files_read_back_the_same() {
        let refs = parse(SAMPLE).unwrap();
        let text = write(&refs);
        assert!(text.contains("@inproceedings{vaswani2017attention,"));
        assert!(text.contains("pages = {5998--6008}"));
        assert!(text.contains(r"title = {The GPU era: fast \& cheap}"));
        assert!(text.contains("doi = {10.1000/xyz_123}"), "{text}");
        assert_eq!(parse(&text).unwrap(), refs);
    }

    #[test]
    fn characters_latex_reads_as_commands_are_written_escaped() {
        let title = r"Costs $5 & 10% off ~now, C:\temp, x--y, 2^n, a_b — and $x^2_i$ – \$7";
        let mut entry = parse("@misc{k, title={T}, author={King, Jr., Martin Luther and {Free Software Foundation}}}")
            .unwrap()
            .remove(0);
        // The suffix is not lost, and an organization is one name.
        assert_eq!(
            (entry.authors[0].family.as_str(), entry.authors[0].given.as_str()),
            ("King Jr.", "Martin Luther")
        );
        assert_eq!(entry.authors[1].family, "Free Software Foundation");
        entry.title = title.into();
        entry.pages = "10–12".into();
        let text = write(&[entry.clone()]);
        // The lone dollar sign is escaped; the equation is not.
        assert!(
            text.contains(r"Costs \$5 \& 10\% off \textasciitilde{}now, C:\textbackslash{}temp, x-{}-y, 2\textasciicircum{}n, a\_b --- and $x^2_i$ -- \$7"),
            "{text}"
        );
        assert!(text.contains("pages = {10--12}"));
        let back = parse(&text).unwrap().remove(0);
        // An escaped dollar sign is a dollar sign once read.
        assert_eq!(back.title, title.replace(r"\$7", "$7"));
        assert_eq!(
            Reference {
                title: entry.title.clone(),
                ..back
            },
            entry
        );
    }

    #[test]
    fn macros_that_double_are_refused_before_they_fill_the_memory() {
        // 600 bytes that would expand to 128 MiB, then to gigabytes.
        let mut text = String::from("@string{m0 = \"xxxxxxxx\"}\n");
        for n in 1..=40 {
            text.push_str(&format!("@string{{m{n} = m{} # m{}}}\n", n - 1, n - 1));
        }
        text.push_str("@misc{k, title = m40}\n");
        let error = parse(&text).unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");
        // Macros of an ordinary file are far from the limit.
        let fine = "@string{a = \"Journal of \"}\n@string{b = a # \"Things\"}\n@article{k, title={T}, journal = b # \" and \" # b}";
        assert_eq!(parse(fine).unwrap()[0].container, "Journal of Things and Journal of Things");
    }

    #[test]
    fn a_text_of_unclosed_entries_is_given_up_in_linear_time() {
        // Each entry has a brace that never closes: reading each to the end
        // of the text would take minutes for 1 MB.
        let text = "@a{k,t={".repeat(150_000);
        let started = std::time::Instant::now();
        let error = parse(&text).unwrap_err().to_string();
        assert!(error.contains("damaged"), "{error}");
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
        // A few broken entries do not stop the others from coming in.
        let mixed = format!("@article{{broken, title={{Never closed}}\n{}", "@misc{ok, title={Fine}}\n".repeat(3));
        assert_eq!(parse(&mixed).unwrap().iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["ok"]);
    }
}
