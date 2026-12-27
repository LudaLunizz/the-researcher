// SPDX-License-Identifier: MIT
//! Document → plain text, the token squeeze, and the persistent text copy of the library.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::util::{self, chars, py_rstrip, py_splitlines, py_strip};

/// Bump when the text a document gets changes: anything `convert` calls (`decode`, the PDF
/// readers, `html_marked`, `drop_comments`, `squeeze`), `free_store_name`, or the `SOURCE:` copy
/// format `save` and `stored` share. Every stored copy is made again.
pub(crate) const TEXT_VERSION: i64 = 10;

fn re(p: &str) -> Regex {
    util::regex(p)
}

// Comments and `<script>`/`<style>`/`<svg>`/`<template>` in one left-to-right pass, so a `<!--` inside a script
// is script text, not a comment. `<!-->` and `<!--->` are complete (empty) comments; an unclosed
// comment runs to the end, like in a browser; an element without its closing tag stays.
// `<svg-icon>` is another element, and `</script >` (space before the `>`) closes a script.
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?is)<!--(?:>|->|.*?(?:-->|\z))|<script(?:[\s/>]|\z).*?</script\s*>|<style(?:[\s/>]|\z).*?</style\s*>|<svg(?:[\s/>]|\z).*?</svg\s*>|<template(?:[\s/>]|\z).*?</template\s*>",
    )
});
// closing block tags, and the opening ones whose end tag HTML lets you leave out (`<li>a<li>b`)
// A `>` inside a quoted attribute value (`onclick="a>b"`, `alt="1 > 0"`) does not end the tag.
// `PRE_SPACE` is allowed in `<br />`: the spaces of a `<pre>` block are set aside before this runs.
const ATTRS: &str = r#"(?:"[^"]*"|'[^']*'|[^>"'])*"#;
static BREAKS: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"(?i)<br[\s\x1c-\x1f\x{{e002}}]*/?>|<hr\b{ATTRS}>|</(p|div|li|tr|h[1-6]|section|table|ul|ol|dl|dd|dt|pre|blockquote)[\s\x1c-\x1f]*>"
    ))
});
// opening tags whose end tag may be left out: a soft break, merged with a break next to it
static OPENERS: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"(?i)<(p|tr|dd|dt|h[1-6]|pre|blockquote)\b{ATTRS}>")));
static SOFT_AFTER_BREAK: LazyLock<Regex> = LazyLock::new(|| re(r"\n[ \t]*\x{e003}|\x{e003}[ \t]*\n"));
static PRE: LazyLock<Regex> = LazyLock::new(|| re(r"(?is)(<pre\b[^>]*>)(.*?)(</pre\s*>|\z)"));
static CELL: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"(?i)<(td|th)\b{ATTRS}>")));
static ITEM_SOFT: LazyLock<Regex> = LazyLock::new(|| re(r"(\x{e003}- | \| )[ \t]*\x{e003}"));
static ITEM: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"(?i)<li\b{ATTRS}>")));
// the plain form second: a tag with an unbalanced quote still ends at its first `>`
static TAG: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"<[A-Za-z/!?]{ATTRS}>|<[A-Za-z/!?][^>]*>")));
// `&nbsp;` too: a run of them is spacing, not a table gap
static INLINE_WS: LazyLock<Regex> = LazyLock::new(|| re(r"[ \t\r\x0c\x0b\x{a0}]+"));
static BLANK_RUNS: LazyLock<Regex> = LazyLock::new(|| re(r"\n[\s\x1c-\x1f]*\n+"));
static PAGE_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(page[\s\x1c-\x1f]+)?\d{1,4}([\s\x1c-\x1f]*(/|of)[\s\x1c-\x1f]*\d{1,4})?$"));
static PAGE_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\b(page|pagina|blz|seite|p\.)[\s\x1c-\x1f]*\d"));
static RULE: LazyLock<Regex> = LazyLock::new(|| re(r"^[\s\x1c-\x1f|_=*~.\x{b7}\x{2022}\x{2500}-\x{257f}\-]{3,}$"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| re(r"\d+"));
static WIDE_GAP: LazyLock<Regex> = LazyLock::new(|| re(r" {3,}"));
static SPACE_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[ \t]{2,}"));

/// A fence line of Markdown (up to three spaces, then three or more `` ` `` or `~`): the fence
/// character and its length. A backtick fence has no backtick after its run (`` ```x``` `` is a
/// code span, by `CommonMark`).
fn fence(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start_matches(' ');
    if line.len() - t.len() > 3 {
        return None;
    }
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3 && !(c == '`' && t[n..].contains('`'))).then_some((c, n))
}

/// Remove `<!-- ... -->` comments of a Markdown file as a unit, so nothing hidden in one reaches
/// the model. Fenced code blocks and `` `code spans` `` are copied as they are: a `<!--` shown
/// there is text, and must not swallow everything up to a later `-->`.
pub(crate) fn drop_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prose = String::new();
    let mut open: Option<(char, usize)> = None;
    for line in raw.split_inclusive('\n') {
        if let Some((c, n)) = open {
            out.push_str(line);
            let t = line.trim();
            if fence(line).is_some_and(|(fc, len)| fc == c && len >= n) && t.chars().all(|x| x == c) {
                open = None;
            }
            continue;
        }
        // inside an open comment, what looks like a fence is still comment
        // the (costly) comment test only on a fence line: on every line it made a long file quadratic
        if let Some(f) = fence(line)
            && !comment_open(&prose)
        {
            out.push_str(&prose_comments(&prose));
            prose.clear();
            out.push_str(line);
            open = Some(f);
            continue;
        }
        prose.push_str(line);
    }
    out.push_str(&prose_comments(&prose));
    out
}

const SPAN_OPEN: char = '\u{e000}';
const SPAN_SHUT: char = '\u{e001}';

/// Whether `prose` ends inside a `<!--` comment. A `<!--` shown in a `` `code span` `` is text,
/// not the start of a comment, so this walks the prose the way [`prose_comments`] does.
fn comment_open(prose: &str) -> bool {
    mask_spans(&clean_marks(prose)).2
}

/// `prose` without the private-use marks that stand in for code spans.
fn clean_marks(prose: &str) -> String {
    // private-use marks carry no text: dropped so they can't clash with the placeholders
    prose.chars().filter(|c| *c != SPAN_OPEN && *c != SPAN_SHUT).collect()
}

/// Where the `<!--` at `at` ends, by `CommonMark`'s rules: a comment that starts its line (an HTML
/// block) runs to its `-->`, over blank lines, or to the end; one inside a paragraph ends with
/// its paragraph, so without a `-->` before the next blank line it is plain text.
enum Comment {
    /// The comment ends here (the index after its `-->`).
    Closed(usize),
    /// Unclosed, and it starts its line: it runs to the end of the text.
    Open,
    /// Unclosed inside a paragraph: not a comment.
    Text,
}

fn comment_at(raw: &[u8], at: usize) -> Comment {
    let body = at + 4;
    // `<!-->` and `<!--->` are complete (empty) comments
    if raw[body..].starts_with(b">") {
        return Comment::Closed(body + 1);
    }
    if raw[body..].starts_with(b"->") {
        return Comment::Closed(body + 2);
    }
    let line_start = at == 0 || raw[at - 1] == b'\n';
    let mut j = body;
    while j < raw.len() {
        if raw[j..].starts_with(b"-->") {
            return Comment::Closed(j + 3);
        }
        if !line_start && raw[j..].starts_with(b"\n\n") {
            return Comment::Text;
        }
        j += 1;
    }
    if line_start { Comment::Open } else { Comment::Text }
}

/// The comment pass over Markdown prose, with its code spans set aside first.
fn prose_comments(prose: &str) -> String {
    let prose = clean_marks(prose);
    let (masked, spans, _) = mask_spans(&prose);
    let raw = masked.as_bytes();
    let mut done = String::with_capacity(masked.len());
    let (mut i, mut last) = (0, 0);
    while i < raw.len() {
        if raw[i..].starts_with(b"<!--") {
            match comment_at(raw, i) {
                Comment::Closed(end) => {
                    done.push_str(&masked[last..i]);
                    done.push(' ');
                    (i, last) = (end, end);
                }
                Comment::Open => {
                    done.push_str(&masked[last..i]);
                    done.push(' ');
                    (i, last) = (raw.len(), raw.len());
                }
                Comment::Text => i += 4,
            }
        } else {
            i += 1;
        }
    }
    done.push_str(&masked[last..]);
    // the spans back in one pass: a `replacen` per span made a file of many spans quadratic
    let mut parts = done.split(SPAN_OPEN);
    let mut out = String::with_capacity(prose.len());
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let (k, rest) = part.split_once(SPAN_SHUT).unwrap_or(("", part));
        out.push_str(k.parse::<usize>().ok().and_then(|k| spans.get(k)).copied().unwrap_or_default());
        out.push_str(rest);
    }
    out
}

/// `prose` with each code span replaced by a numbered mark; the spans, and whether the prose
/// ends inside an unclosed `<!--` that starts a line.
fn mask_spans(prose: &str) -> (String, Vec<&str>, bool) {
    let raw = prose.as_bytes();
    let ticks = |at: usize| raw[at..].iter().take_while(|x| **x == b'`').count();
    let mut spans: Vec<&str> = Vec::new();
    let mut masked = String::with_capacity(prose.len());
    let (mut i, mut last, mut in_comment) = (0, 0, false);
    while i < raw.len() {
        if raw[i..].starts_with(b"<!--") {
            match comment_at(raw, i) {
                Comment::Closed(end) => i = end,
                Comment::Open => {
                    in_comment = true;
                    break;
                }
                Comment::Text => i += 4,
            }
        } else if raw[i] == b'`' {
            let n = ticks(i);
            // the closer: a run of exactly as many backticks, before the paragraph ends
            let mut j = i + n;
            let mut end = None;
            while j < raw.len() && !raw[j..].starts_with(b"\n\n") {
                if raw[j] == b'`' {
                    let m = ticks(j);
                    if m == n {
                        end = Some(j + m);
                        break;
                    }
                    j += m;
                } else {
                    j += 1;
                }
            }
            match end {
                Some(end) => {
                    masked.push_str(&prose[last..i]);
                    masked.push(SPAN_OPEN);
                    masked.push_str(&spans.len().to_string());
                    masked.push(SPAN_SHUT);
                    spans.push(&prose[i..end]);
                    (i, last) = (end, end);
                }
                None => i += n,
            }
        } else {
            i += 1;
        }
    }
    masked.push_str(&prose[last..]);
    (masked, spans, in_comment)
}

/// Stands for a space inside `<pre>` until the squeeze is done, so its indentation survives.
const PRE_SPACE: char = '\u{e002}';
/// A soft line break of an opening tag, see `OPENERS`.
const SOFT: char = '\u{e003}';

/// Put back the spaces of `<pre>` blocks that [`html_marked`] set aside.
fn pre_spaces(s: &str) -> String {
    s.replace(PRE_SPACE, " ")
}

/// HTML → plain text (block tags become line breaks, table cells " | ", list items "- ").
#[cfg(test)]
pub(crate) fn html_text(raw: &str) -> String {
    pre_spaces(&html_marked(raw))
}

/// `html_text` with the spaces of `<pre>` blocks still set aside as [`PRE_SPACE`].
fn html_marked(raw: &str) -> String {
    let raw: String = raw.chars().filter(|c| *c != PRE_SPACE).collect();
    // before the tag step: a `>` inside a comment must not end it early
    let t = HIDDEN.replace_all(&raw, " ");
    let t = PRE.replace_all(&t, |c: &regex::Captures| {
        // a tab or a no-break space written as an entity is indentation too
        let mut body = c[2].to_string();
        for tab in ["&#9;", "&#x9;", "&#X9;", "&Tab;"] {
            body = body.replace(tab, "    ");
        }
        let mut body = body.replace('\t', "    ").replace(' ', &PRE_SPACE.to_string());
        for nbsp in ["&nbsp;", "&#160;", "&#xa0;", "&#xA0;", "&#XA0;", "&#Xa0;"] {
            body = body.replace(nbsp, &PRE_SPACE.to_string());
        }
        format!("{}{body}{}", &c[1], &c[3])
    });
    let t: String = t.chars().filter(|c| *c != SOFT).collect();
    let t = OPENERS.replace_all(&t, "$0\u{e003}");
    let t = BREAKS.replace_all(&t, "\n");
    let t = CELL.replace_all(&t, " | ");
    let t = ITEM.replace_all(&t, "\u{e003}- ");
    let t = TAG.replace_all(&t, " ");
    // `<li><p>text`, `<td><p>x`: the paragraph's soft break must not part the bullet or the
    // cell bar from its own text
    let t = ITEM_SOFT.replace_all(&t, "$1");
    let t = SOFT_AFTER_BREAK.replace_all(&t, "\n");
    let t = t.replace(SOFT, "\n");
    let t = htmlize::unescape(t.as_str());
    let t = INLINE_WS.replace_all(&t, " ");
    let t = BLANK_RUNS.replace_all(&t, "\n\n");
    let joined = py_splitlines(&t).into_iter().map(py_strip).collect::<Vec<_>>().join("\n");
    py_strip(&joined).to_string()
}

/// How to squeeze a converted document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Pdf,
    Html,
    /// Markdown and plain text: only tidied, indentation and code are kept.
    Plain,
}

fn invisible(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{ad}')
}

/// Page-numbered lines ("Report | page 3 of 9") match across pages; others only exactly.
fn furniture_key(line: &str) -> String {
    let k = py_strip(line);
    if PAGE_WORD.is_match(k) { DIGITS.replace_all(k, "#").into_owned() } else { k.to_string() }
}

/// Remove page numbers and headers/footers that repeat on most pages of a PDF.
fn drop_page_furniture(pages: Vec<Vec<&str>>) -> Vec<Vec<&str>> {
    let cands: Vec<Vec<usize>> = pages
        .iter()
        .map(|lines| {
            let idx: Vec<usize> = (0..lines.len()).filter(|&i| !py_strip(lines[i]).is_empty()).collect();
            let mut c: Vec<usize> = idx.iter().take(3).copied().collect();
            c.extend(idx.iter().skip(idx.len().saturating_sub(3)));
            c.sort_unstable();
            c.dedup();
            c
        })
        .collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (lines, cand) in pages.iter().zip(&cands) {
        let mut keys: Vec<String> = cand.iter().map(|&i| furniture_key(lines[i])).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            *seen.entry(k).or_default() += 1;
        }
    }
    let need = 3.max(pages.len() * 2 / 5);
    // a lone number is a page number only when it runs with the pages: number - page index is
    // the same on most of them (a total "1250" at the foot of one page is content)
    let number = |k: &str| -> Option<i64> {
        PAGE_NUMBER.is_match(k).then(|| DIGITS.find(k).and_then(|m| m.as_str().parse().ok())).flatten()
    };
    let mut offsets: HashMap<i64, usize> = HashMap::new();
    for (p, (lines, cand)) in pages.iter().zip(&cands).enumerate() {
        let mut offs: Vec<i64> =
            cand.iter().filter_map(|&i| number(py_strip(lines[i]))).map(|n| n - p as i64).collect();
        offs.sort_unstable();
        offs.dedup();
        for o in offs {
            *offsets.entry(o).or_default() += 1;
        }
    }
    let run: Vec<i64> = offsets.into_iter().filter(|(_, c)| *c >= need).map(|(o, _)| o).collect();
    // a repeated table header row is kept the first time: only its repeats are furniture
    let mut shown: HashSet<String> = HashSet::new();
    pages
        .into_iter()
        .zip(cands)
        .enumerate()
        .map(|(p, (lines, cand))| {
            lines
                .into_iter()
                .enumerate()
                .filter(|(i, ln)| {
                    let k = py_strip(ln);
                    if !cand.contains(i) || k.is_empty() {
                        return true;
                    }
                    if number(k).is_some_and(|n| run.contains(&(n - p as i64))) {
                        return false;
                    }
                    let key = furniture_key(k);
                    if seen.get(&key).copied().unwrap_or(0) < need {
                        return true;
                    }
                    // a header row (columns apart by wide gaps) is content the first time; a
                    // running title or "Page 3" line goes every time
                    WIDE_GAP.is_match(k) && !PAGE_WORD.is_match(k) && shown.insert(key)
                })
                .map(|(_, ln)| ln)
                .collect()
        })
        .collect()
}

/// A line made of one of `-_=*~` repeated five or more times.
fn plain_rule(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if "-_=*~".contains(c) => chars(s) >= 5 && it.all(|x| x == c),
        _ => false,
    }
}

/// Fewer tokens, same content.
pub(crate) fn squeeze(text: &str, kind: Kind) -> String {
    let text: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{a0}', " ")
        .chars()
        .filter(|&c| !invisible(c))
        .collect();
    let text = if kind == Kind::Pdf {
        // pdftotext ends every page with a form feed: the empty piece after the last is no page
        let mut pages: Vec<Vec<&str>> = text.split('\x0c').map(|pg| pg.split('\n').collect()).collect();
        if pages.len() > 1 && pages.last().is_some_and(|pg| pg.iter().all(|l| l.trim().is_empty())) {
            pages.pop();
        }
        let pages = if pages.len() >= 3 { drop_page_furniture(pages) } else { pages };
        pages.iter().map(|pg| pg.join("\n")).collect::<Vec<_>>().join("\n")
    } else {
        text
    };
    let mut out: Vec<String> = Vec::new();
    let mut blank = true;
    let mut fenced: Option<(char, usize)> = None;
    for ln in text.split('\n') {
        let mut ln = py_rstrip(ln).to_string();
        if kind == Kind::Plain {
            // a `-----` line inside a fenced code block is code (a docstring underline), and a
            // `~~~~~` fence line is a fence, not a rule
            let fence_line = fence(&ln);
            let in_code = match (fenced, fence_line) {
                (Some((c, n)), Some((fc, len))) if fc == c && len >= n && py_strip(&ln).chars().all(|x| x == c) => {
                    fenced = None;
                    true
                }
                (Some(_), _) => true,
                (None, Some(f)) => {
                    fenced = Some(f);
                    true
                }
                (None, None) => false,
            };
            if !in_code && plain_rule(py_strip(&ln)) {
                ln.clear();
            }
        } else {
            // layout whitespace means nothing here; markdown/text may use it
            let s = WIDE_GAP.replace_all(py_strip(&ln), " | ").into_owned();
            ln = SPACE_RUN.replace_all(&s, " ").into_owned();
            if RULE.is_match(&ln) {
                ln.clear();
            }
        }
        if py_strip(&ln).is_empty() {
            if !blank {
                out.push(String::new());
            }
            blank = true;
            continue;
        }
        if kind == Kind::Pdf && out.last() == Some(&ln) {
            // an exact repeat of the line above; only in a PDF, where it is layout. Markdown,
            // text and HTML keep theirs: a code line in `<pre>`, two equal list items or rows
            continue;
        }
        out.push(ln);
        blank = false;
    }
    py_strip(&out.join("\n")).to_string()
}

/// Why a document could not be turned into text. The message is what the user sees and what
/// a failed record keeps.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ConvertError {
    /// The file could not be read. Not remembered as a failure: it may work next time.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// `pdftotext` ran and failed (or hit the time or size limit).
    #[error("pdftotext failed: {0}")]
    Pdftotext(String),
    /// The built-in PDF reader could not run or failed.
    #[error("built-in PDF reader failed: {0}")]
    Builtin(String),
    /// A PDF or web page with no text in it (a scan, a page of pictures).
    #[error("no text found in it (a scan or only pictures?)")]
    NoText,
}

/// (text before squeezing, squeezed text) of one document.
///
/// # Errors
/// [`ConvertError`] when the file can't be read, the PDF reader fails, or a PDF or web page has
/// no text.
pub(crate) fn convert(path: &Path) -> Result<(String, String), ConvertError> {
    let ext = util::ext_lower(path);
    if ext == ".pdf" {
        let raw = util::universal_newlines(&String::from_utf8_lossy(&pdf_raw(path)?));
        let text = squeeze(&raw, Kind::Pdf);
        if text.is_empty() {
            return Err(ConvertError::NoText);
        }
        return Ok((raw, text));
    }
    let bytes = fs::read(path)?;
    let html = ext == ".html" || ext == ".htm";
    let raw = util::universal_newlines(&decode(&bytes, html));
    if html {
        let raw = html_marked(&raw);
        let text = squeeze(&raw, Kind::Html);
        if text.is_empty() {
            return Err(ConvertError::NoText);
        }
        return Ok((pre_spaces(&raw), pre_spaces(&text)));
    }
    let raw = if ext == ".md" { drop_comments(&raw) } else { raw };
    let text = squeeze(&raw, Kind::Plain);
    Ok((raw, text))
}

static CHARSET: LazyLock<Regex> = LazyLock::new(|| re(r#"(?i)<meta\b[^>]*charset\s*=\s*["']?([A-Za-z0-9_:.\-]+)"#));

/// The text of a file: a byte-order mark wins (UTF-8, UTF-16 as Windows PowerShell writes it);
/// else UTF-8 when the bytes are UTF-8; else the `<meta charset>` of a web page; else
/// windows-1252, the usual encoding of old Western text files.
pub(crate) fn decode(bytes: &[u8], html: bool) -> String {
    use encoding_rs::{Encoding, WINDOWS_1252};
    if let Some((enc, bom)) = Encoding::for_bom(bytes) {
        return enc.decode_without_bom_handling(&bytes[bom..]).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let lossy = String::from_utf8_lossy(bytes);
    let head: String = lossy.chars().take(2048).collect();
    let declared = html.then(|| CHARSET.captures(&head).and_then(|c| Encoding::for_label(c[1].as_bytes()))).flatten();
    match declared {
        Some(e) if e != encoding_rs::UTF_8 => e.decode_without_bom_handling(bytes).0.into_owned(),
        // UTF-8 with a damaged byte here and there (it has real multi-byte letters): keep the rest
        _ if declared.is_some() || lossy.chars().any(|c| !c.is_ascii() && c != '\u{fffd}') => lossy.into_owned(),
        _ => WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// A PDF reader gets this long per document; a PDF that takes longer is reported as failed.
const PDF_TIMEOUT: Duration = Duration::from_secs(120);
/// More text than this from one PDF is not a research paper: the reader is stopped.
const PDF_MAX_BYTES: u64 = 64 << 20;

/// The text of a PDF: `pdftotext -layout` (poppler) when it is installed, otherwise the built-in
/// reader. `RESEARCHER_PDF_READER=builtin` skips pdftotext. Both run as their own process with a
/// time and size limit, so a broken or hostile PDF can't crash or hang the loader.
fn pdf_raw(path: &Path) -> Result<Vec<u8>, ConvertError> {
    let builtin_only = std::env::var("RESEARCHER_PDF_READER").is_ok_and(|v| v == "builtin");
    if !builtin_only {
        let mut cmd = Command::new("pdftotext");
        cmd.args(["-layout"]).arg(path).arg("-");
        match run_capped(cmd) {
            Ok(out) => return Ok(out),
            Err(Capped::Missing) => {}
            Err(Capped::Failed(why)) => return Err(ConvertError::Pdftotext(why)),
        }
    }
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let exe = std::env::current_exe().map_err(|e| ConvertError::Builtin(e.to_string()))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--pdf-text").arg(path);
    run_capped(cmd).map_err(|e| match e {
        Capped::Missing => ConvertError::Builtin("program not found".to_string()),
        Capped::Failed(why) => ConvertError::Builtin(why),
    })
}

enum Capped {
    Missing,
    Failed(String),
}

/// Standard output of a command that may take at most `PDF_TIMEOUT` and print at most
/// `PDF_MAX_BYTES`; otherwise it is stopped. Its error output becomes the error message.
fn run_capped(mut cmd: Command) -> Result<Vec<u8>, Capped> {
    use std::io::Read;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW); // no console window flashes up for each PDF
    }
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { Capped::Missing } else { Capped::Failed(e.to_string()) }
    })?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Capped::Failed("no output pipe".into()));
    };
    let over = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&over);
    let out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(PDF_MAX_BYTES + 1).read_to_end(&mut buf);
        if buf.len() as u64 > PDF_MAX_BYTES {
            flag.store(true, Ordering::SeqCst);
        }
        buf
    });
    let err = std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut buf = Vec::new();
        let _ = (&mut stderr).take(64 << 10).read_to_end(&mut buf);
        // the rest is read and thrown away: a reader that warns a lot must not die on a full pipe
        // lint-allow(drop-call-result): the rest of stderr is read only to keep the pipe from filling; its content is not wanted
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        buf
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if over.load(Ordering::SeqCst) => {
                break Err(format!("more than {} MB of text", PDF_MAX_BYTES >> 20));
            }
            Ok(None) if start.elapsed() < PDF_TIMEOUT => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Err(format!("no result after {} s", PDF_TIMEOUT.as_secs())),
            Err(e) => break Err(e.to_string()),
        }
    };
    let status = match status {
        Ok(s) => s,
        Err(why) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Capped::Failed(why));
        }
    };
    let out = out.join().unwrap_or_default();
    let err = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
    if out.len() as u64 > PDF_MAX_BYTES {
        return Err(Capped::Failed(format!("more than {} MB of text", PDF_MAX_BYTES >> 20)));
    }
    if !status.success() {
        // one line for the report: the reader's first, cut short
        let err: String = py_strip(&err).lines().next().unwrap_or("").chars().take(200).collect();
        let code = status.code().map_or("killed".to_string(), |c| c.to_string());
        return Err(Capped::Failed(if err.is_empty() { code } else { err }));
    }
    Ok(out)
}

/// `researcher --pdf-text FILE`: the built-in PDF reader, run by `pdf_raw` as its own process.
/// Prints the text; a PDF it can't read gives exit code 1 and a reason on standard error.
pub(crate) fn pdf_text_main(path: &Path) -> i32 {
    use std::io::Write;
    std::panic::set_hook(Box::new(|_| {})); // a panic is reported below, without a backtrace
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes)) {
        Ok(Ok(text)) => {
            let mut so = std::io::stdout().lock();
            if so.write_all(text.as_bytes()).and_then(|()| so.flush()).is_err() {
                return 1;
            }
            0
        }
        Ok(Err(e)) => {
            eprintln!("{e}");
            1
        }
        Err(_) => {
            eprintln!("the PDF could not be read");
            1
        }
    }
}

/// File name of a document's copy: `rust/memory` → `rust - memory.txt`.
pub(crate) fn store_name(d: &str) -> String {
    format!("{}.txt", d.replace('/', " - "))
}

/// FNV-1a (32 bit) of the id's UTF-8 bytes.
fn id_hash(d: &str) -> u32 {
    d.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// `store_name`, unless another document already uses that file (`a/b` and `a - b`) or the name
/// is too long for the file system (255 bytes, with room for the `.PID.tmp` while writing): then
/// the id's hash goes into the name, so two documents never share one copy.
/// True when a document other than `d` has its copy in `file`, ignoring case: macOS and Windows
/// file systems see Report.txt and report.txt as one file.
fn used_by_other(index: &Map<String, Value>, d: &str, file: &str) -> bool {
    let lower = file.to_lowercase();
    index
        .iter()
        .any(|(id, r)| id != d && r.get("file").and_then(Value::as_str).is_some_and(|f| f.to_lowercase() == lower))
}

fn free_store_name(d: &str, index: &Map<String, Value>) -> String {
    let file = store_name(d);
    if !used_by_other(index, d, &file) && file.len() <= LONGEST_NAME {
        return file;
    }
    hashed_store_name(d)
}

/// The copy name with a hash of the id in it: never the plain name of another document.
fn hashed_store_name(d: &str) -> String {
    let stem = d.replace('/', " - ");
    let mut cut = stem.len().min(LONGEST_NAME - 15); // room for " (xxxxxxxx).txt"
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{} ({:08x}).txt", &stem[..cut], id_hash(d))
}

/// A file there that the researcher did not write (its files start with `ours`, copies with
/// `SOURCE: `): with `--out` or `text_dir` pointing at a folder of the user's own, it must never
/// be written over.
pub(crate) fn foreign_file(path: &Path, ours: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut f) = fs::File::open(path) else { return false };
    let mut head = vec![0u8; ours.len()];
    let mut got = 0;
    while got < head.len() {
        match f.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    &head[..got] != ours
}

/// Longest copy name in bytes.
const LONGEST_NAME: usize = 200;

/// Lazy {doc id: plain text}, kept as a persistent copy in the researcher's own folder.
///
/// A document is converted once and again only when its source file changed (size, mtime) or
/// `TEXT_VERSION` went up. The library itself is only ever read. Copies of documents that left
/// the library stay until `--sync --prune`. The index is written when the value is dropped (or on `flush`).
pub(crate) struct Texts {
    paths: BTreeMap<String, PathBuf>,
    store: PathBuf,
    cache: HashMap<String, String>,
    raw: HashMap<String, usize>,
    pub errors: HashMap<String, String>,
    index: Map<String, Value>,
    dirty: bool,
    /// Convert again a document that failed before though its source did not change
    /// (`--sync`); otherwise a failure is remembered until the source changes.
    pub retry_failed: bool,
}

/// Name of a copy file that stays inside the store folder.
fn safe_file(file: &str) -> bool {
    !file.is_empty() && !file.starts_with('.') && !file.contains(['/', '\\'])
}

/// What makes a record fresh: the source, its size and modified time, and the converter
/// version. Both writers start from it and `fresh_record` compares it, so they cannot drift.
fn stamp(src: &Path, st: &fs::Metadata) -> Map<String, Value> {
    Map::from_iter([
        ("src".into(), json!(src.to_string_lossy())),
        ("size".into(), json!(st.len())),
        ("mtime_ns".into(), json!(util::mtime_ns(st))),
        ("v".into(), json!(TEXT_VERSION)),
    ])
}

impl Texts {
    pub(crate) fn new(paths: &BTreeMap<String, PathBuf>, store: &Path) -> Self {
        let index = fs::read_to_string(store.join(".index.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            // lint-allow(result-to-default): an index that is not an object starts empty and is rebuilt on demand
            .unwrap_or_default();
        Texts {
            paths: paths.clone(),
            store: store.to_path_buf(),
            cache: HashMap::new(),
            raw: HashMap::new(),
            errors: HashMap::new(),
            index,
            dirty: false,
            retry_failed: false,
        }
    }

    /// The index record of `d` when it was made from the source as it is now.
    fn fresh_record(&self, d: &str) -> Option<&Map<String, Value>> {
        let rec = self.index.get(d)?.as_object()?;
        let src = &self.paths[d];
        // lint-allow(swallowed-error): a source that cannot be stat'ed has no fresh record, so it is converted again
        let st = fs::metadata(src).ok()?;
        let fresh = stamp(src, &st).iter().all(|(k, v)| rec.get(k) == Some(v));
        fresh.then_some(rec)
    }

    /// Text of a fresh stored copy, or None.
    fn stored(&self, d: &str) -> Option<String> {
        let rec = self.fresh_record(d)?;
        if rec.contains_key("failed") {
            return None;
        }
        let src = &self.paths[d];
        let file = rec.get("file")?.as_str()?;
        // lint-allow(swallowed-error): a stored text that cannot be read is converted again
        let body = fs::read_to_string(util::join(&self.store, file)).ok()?;
        let (head, text) = body.split_once("\n\n")?;
        if head != format!("SOURCE: {}", src.display()) {
            return None; // the file holds another document's copy
        }
        Some(text.strip_suffix('\n').unwrap_or(text).to_string())
    }

    /// `st` is the source as it was *before* converting: if it changes meanwhile, the next run
    /// sees a different size or mtime and converts it again.
    fn save(&mut self, d: &str, text: &str, raw: usize, st: &fs::Metadata) -> std::io::Result<()> {
        util::private_dir(&self.store)?;
        let src = self.paths[d].clone();
        let mut file = free_store_name(d, &self.index);
        if foreign_file(&util::join(&self.store, &file), b"SOURCE: ") {
            file = hashed_store_name(d);
            if foreign_file(&util::join(&self.store, &file), b"SOURCE: ") {
                return Err(std::io::Error::other(format!(
                    "{} is not a copy the researcher made; not written over",
                    util::join(&self.store, &file).display()
                )));
            }
        }
        util::write_atomic(
            &util::join(&self.store, &file),
            format!("SOURCE: {}\n\n{text}\n", src.display()).as_bytes(),
        )?;
        // a copy that got a new name (the name it clashed with is free again, or the other way
        // round): the old file goes, unless another document uses it
        let old = self.index.get(d).and_then(|r| r.get("file")).and_then(Value::as_str).map(str::to_string);
        if let Some(old) = old.filter(|o| *o != file && safe_file(o) && !used_by_other(&self.index, d, o)) {
            util::remove_noted(util::join(&self.store, &old));
        }
        let mut rec = stamp(&src, st);
        rec.insert("file".into(), json!(file));
        rec.insert("raw".into(), json!(raw));
        self.index.insert(d.to_string(), Value::Object(rec));
        self.dirty = true;
        Ok(())
    }

    /// Note that `d` could not be converted from this source. Its old copy (if any) stays on
    /// disk for `--prune`, but is no longer handed out: it belongs to an older source.
    fn remember_failure(&mut self, d: &str, why: &str, st: &fs::Metadata) {
        let src = self.paths[d].clone();
        let mut rec = stamp(&src, st);
        rec.insert("failed".into(), json!(why));
        if let Some(file) = self.index.get(d).and_then(|r| r.get("file")).cloned() {
            rec.insert("file".into(), file);
        }
        self.index.insert(d.to_string(), Value::Object(rec));
        self.dirty = true;
    }

    /// True when `d` is in the library and readable; converts it on first use.
    pub(crate) fn has(&mut self, d: &str) -> bool {
        if self.cache.contains_key(d) {
            return true;
        }
        if !self.paths.contains_key(d) || self.errors.contains_key(d) {
            return false;
        }
        // a conversion that failed on this very source fails again (a PDF that hangs costs up to
        // 120 s each time): remembered until the source changes, or until --sync
        if !self.retry_failed
            && let Some(why) = self.fresh_record(d).and_then(|r| r.get("failed")).and_then(Value::as_str)
        {
            self.errors.insert(d.to_string(), why.to_string());
            return false;
        }
        let text = if let Some(t) = self.stored(d) {
            t
        } else {
            let src = self.paths[d].clone();
            let st = match fs::metadata(&src) {
                Ok(st) => st,
                Err(e) => {
                    self.errors.insert(d.to_string(), e.to_string());
                    return false;
                }
            };
            let (raw, text) = match convert(&src) {
                Ok(rt) => rt,
                Err(e) => {
                    let why = e.to_string();
                    // a read that failed (no permission now, a file another program holds) may
                    // work next time: only what the converters said about the file is remembered
                    if !matches!(e, ConvertError::Io(_)) {
                        self.remember_failure(d, &why, &st);
                    }
                    self.errors.insert(d.to_string(), why);
                    return false;
                }
            };
            // the copy could not be written (disk full, no permission, a folder in the way):
            // that says nothing about the document, so it is not remembered as broken
            if let Err(e) = self.save(d, &text, chars(&raw), &st) {
                self.errors.insert(d.to_string(), e.to_string());
                return false;
            }
            text
        };
        let raw = self.index.get(d).and_then(|r| r.get("raw")).and_then(Value::as_u64);
        self.raw.insert(d.to_string(), raw.map_or_else(|| chars(&text), |n| n as usize));
        self.cache.insert(d.to_string(), text);
        true
    }

    /// Characters of `d` when its text is at hand without converting (read already, or a fresh
    /// stored copy), else None: a count must not convert documents nobody asked for.
    pub(crate) fn len_if_stored(&self, d: &str) -> Option<usize> {
        if let Some(t) = self.cache.get(d) {
            return Some(chars(t));
        }
        self.paths.contains_key(d).then(|| self.stored(d)).flatten().map(|t| chars(&t))
    }

    /// The text of a readable document ("" otherwise).
    pub(crate) fn get(&mut self, d: &str) -> &str {
        if self.has(d) { &self.cache[d] } else { "" }
    }

    /// Characters of the text of a readable document.
    pub(crate) fn len(&mut self, d: &str) -> usize {
        chars(self.get(d))
    }

    /// Characters of the converted text before squeezing.
    pub(crate) fn raw_chars(&mut self, d: &str) -> usize {
        if !self.has(d) {
            return 0;
        }
        self.raw.get(d).copied().unwrap_or_else(|| chars(&self.cache[d]))
    }

    /// The stored .txt of a readable document.
    pub(crate) fn path(&self, d: &str) -> PathBuf {
        let file = self.index.get(d).and_then(|r| r.get("file")).and_then(Value::as_str).unwrap_or_default();
        util::join(&self.store, file)
    }

    pub(crate) fn error(&self, d: &str) -> &str {
        self.errors.get(d).map_or("", String::as_str)
    }

    /// Remove the copies of documents whose source file is gone (deleted or renamed): without
    /// this a private document stays readable in the text folder for good. Only a source that
    /// is really missing counts (not "no permission", not a folder that is not mounted: a
    /// library that is empty never gets here), and only files named in the index go. Returns
    /// how many copies were removed.
    pub(crate) fn prune(&mut self) -> usize {
        // nothing in the library at all (an unmounted drive's empty mount point): every source
        // would look gone, and every copy would be deleted
        if self.paths.is_empty() {
            return 0;
        }
        let gone: Vec<(String, String)> = self
            .index
            .iter()
            .filter(|(d, _)| !self.paths.contains_key(d.as_str()))
            .filter_map(|(d, r)| {
                let src = r.get("src")?.as_str()?;
                let missing =
                    matches!(fs::metadata(Path::new(src)), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
                // a failure has no file; never follow a name out of the folder
                let file = r.get("file").and_then(Value::as_str).unwrap_or("");
                (missing && (safe_file(file) || r.get("failed").is_some())).then(|| (d.clone(), file.to_string()))
            })
            .collect();
        for (d, file) in &gone {
            if safe_file(file) {
                util::remove_noted(util::join(&self.store, file));
            }
            self.index.remove(d);
            self.cache.remove(d);
            self.dirty = true;
        }
        gone.len()
    }

    pub(crate) fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        let body = util::json_indent1(&util::sorted(&Value::Object(self.index.clone())));
        // only failures so far: the folder may not exist yet
        if util::private_dir(&self.store).is_ok()
            && util::write_atomic(&util::join(&self.store, ".index.json"), body.as_bytes()).is_ok()
        {
            self.dirty = false; // on failure the copies stay valid; the next run checks them again
        }
    }
}

impl Drop for Texts {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_layout_padding_and_blank_runs() {
        let raw = "Title\n\n\n\n      Indented  line  here\nName          Value          Unit\n";
        assert_eq!(squeeze(raw, Kind::Pdf), "Title\n\nIndented line here\nName | Value | Unit");
    }

    #[test]
    fn pdf_page_furniture_removed_content_kept() {
        let pages: Vec<String> =
            (1..6).map(|i| format!("Report 2026 - page {i}\nreal text {i}\nSecret Report\n")).collect();
        let out = squeeze(&pages.join("\x0c"), Kind::Pdf);
        assert!(!out.contains("Report 2026"));
        assert!(!out.contains("Secret Report"));
        for i in 1..6 {
            assert!(out.contains(&format!("real text {i}")));
        }
    }

    #[test]
    fn pdf_short_document_keeps_its_header() {
        assert!(squeeze("Report\nbody\x0c\nReport\nmore\n", Kind::Pdf).contains("Report"));
        // pdftotext ends each page with a form feed: two pages are two, so a lone number stays
        assert!(squeeze("2026\nbody one\x0c2026\nbody two\x0c", Kind::Pdf).contains("2026"));
    }

    #[test]
    fn a_failed_conversion_is_remembered_until_the_source_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_path_buf();
        fs::create_dir_all(base.join("lib")).unwrap();
        let p = |s: &str| base.join(s);
        fs::write(p("lib/bad.pdf"), "not a pdf at all").unwrap();
        let paths: BTreeMap<String, PathBuf> = [("bad".to_string(), p("lib/bad.pdf"))].into();
        let mut t = Texts::new(&paths, &p("store"));
        assert!(!t.has("bad"));
        let why = t.error("bad").to_string();
        assert_ne!(why, "");
        drop(t);
        let mut t = Texts::new(&paths, &p("store"));
        assert_eq!(t.index["bad"]["failed"], why.as_str());
        assert!(!t.has("bad"));
        assert_eq!(t.error("bad"), why);
        drop(t);
        // a source that changed is tried again; so is any with retry_failed (--sync)
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(p("lib/bad.pdf"), "still not a pdf").unwrap();
        let mut t = Texts::new(&paths, &p("store"));
        assert!(!t.has("bad"));
        assert_eq!(t.index["bad"]["size"], json!(15));
        let mut t = Texts::new(&paths, &p("store"));
        t.retry_failed = true;
        assert!(!t.has("bad"));
    }

    #[test]
    fn a_saved_copy_is_fresh_and_read_back() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.md"), "alpha").unwrap();
        let paths: BTreeMap<String, PathBuf> = [("a".to_string(), tmp.path().join("a.md"))].into();
        let store = tmp.path().join("store");
        let mut t = Texts::new(&paths, &store);
        assert!(t.has("a"));
        t.flush();
        let t = Texts::new(&paths, &store);
        assert!(t.fresh_record("a").is_some());
        assert_eq!(t.stored("a").as_deref(), Some("alpha"));
    }

    #[test]
    fn store_names_that_differ_only_in_case_get_two_copies() {
        let mut index = Map::new();
        index.insert("Report".into(), json!({"file": "Report.txt"}));
        assert_ne!(free_store_name("report", &index).to_lowercase(), "report.txt");
        assert_eq!(free_store_name("Report", &index), "Report.txt");
    }

    #[test]
    fn rules_and_invisible_characters_go() {
        let out = squeeze("a\u{200b}b\u{a0}c\n\u{2500}\u{2500}\u{2500}\u{2500}\n----------\nd", Kind::Html);
        assert_eq!(out, "ab c\n\nd");
    }

    #[test]
    fn markdown_keeps_indentation_and_short_rules() {
        let raw = "- a\n    - nested\n\n```\n  code\n```\n---\n";
        assert_eq!(squeeze(raw, Kind::Plain), raw.trim());
        assert_eq!(squeeze("x\n==========\ny", Kind::Plain), "x\n\ny");
    }

    #[test]
    fn exact_repeat_lines_collapse() {
        assert_eq!(squeeze("same\nsame\nother", Kind::Pdf), "same\nother");
        assert_eq!(squeeze("same\nsame\nother", Kind::Html), "same\nsame\nother"); // a code line twice
        assert_eq!(squeeze("x += 1\nx += 1", Kind::Plain), "x += 1\nx += 1"); // code keeps its repeats
    }

    #[test]
    fn two_ids_with_one_store_name_get_two_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_path_buf();
        fs::create_dir_all(base.join("lib/a")).unwrap();
        let p = |s: &str| base.join(s);
        fs::write(p("lib/a/b.md"), "one").unwrap();
        fs::write(p("lib/a - b.md"), "two").unwrap();
        let paths: BTreeMap<String, PathBuf> =
            [("a/b".to_string(), p("lib/a/b.md")), ("a - b".to_string(), p("lib/a - b.md"))].into();
        for _ in 0..2 {
            let mut t = Texts::new(&paths, &p("store"));
            assert_eq!(t.get("a/b"), "one");
            assert_eq!(t.get("a - b"), "two");
            assert_ne!(t.path("a/b"), t.path("a - b"));
            assert!(t.path("a - b").ends_with(format!("a - b ({:08x}).txt", id_hash("a - b"))));
        }
        // a/b leaves the library; once a - b changes, its copy takes the short name and the
        // hashed one goes (prune only knows the files in the index)
        fs::remove_file(p("lib/a/b.md")).unwrap();
        let only: BTreeMap<String, PathBuf> = [("a - b".to_string(), p("lib/a - b.md"))].into();
        let mut t = Texts::new(&only, &p("store"));
        assert_eq!(t.prune(), 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(p("lib/a - b.md"), "two, edited").unwrap();
        assert_eq!(t.get("a - b"), "two, edited");
        let name = std::path::Path::new(&t.path("a - b")).file_name().map(|n| n.to_string_lossy().into_owned());
        assert_eq!(name.as_deref(), Some("a - b.txt"));
        drop(t);
        let left: Vec<String> = fs::read_dir(p("store"))
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        assert_eq!(left, ["a - b.txt"]);
        assert_eq!(id_hash("a - b"), 0xf055_1209);
        assert_eq!(id_hash("é/x"), 0x1da2_3496); // pinned: a copy's name must not change between versions
    }

    #[test]
    fn long_names_are_cut_and_hashed() {
        let id = format!("{}/{}", "é".repeat(60), "y".repeat(200));
        let name = free_store_name(&id, &Map::new());
        assert!(name.len() <= LONGEST_NAME && name.ends_with(&format!(" ({:08x}).txt", id_hash(&id))), "{name}");
        assert!(name.starts_with(&"é".repeat(60))); // cut on a char boundary, later in the name
        assert_eq!(free_store_name("short", &Map::new()), "short.txt");
    }

    #[test]
    fn html_to_text() {
        let t = html_text("<h1>T</h1><ul><li>a</li><li>b &amp; c</li></ul><style>p{}</style>");
        assert_eq!(t, "T\n- a\n- b & c");
        assert_eq!(html_text("<p>if x < 3 and y > 2 then</p>"), "if x < 3 and y > 2 then"); // not a tag
    }

    #[test]
    fn hidden_elements_end_at_their_own_close_tag() {
        // a space or newline before the `>` still closes it
        assert_eq!(
            html_text("<script>var a=1;</script\n><p>Important</p><script>b()</script><p>End</p>"),
            "Important\nEnd"
        );
        assert_eq!(html_text("<style>p{}</style ><p>Shown</p>"), "Shown");
        // `<svg-icon>` is a custom element, not an `<svg>`
        assert_eq!(
            html_text(
                "<svg-icon name=\"warn\"></svg-icon><p>Never run this as root.</p><svg><path d=\"M0\"/></svg><p>End</p>"
            ),
            "Never run this as root.\nEnd"
        );
        assert_eq!(html_text("<p>x</p><template><p>hidden</p></template>"), "x");
    }

    #[test]
    fn a_paragraph_in_a_list_item_or_cell_stays_on_its_line() {
        assert_eq!(html_text("<ul><li><p>Item one</p></li><li><p>Item two</p></li></ul>"), "- Item one\n\n- Item two");
        // the cell bar stays with its text (the `</p>` still ends the line)
        assert_eq!(html_text("<table><tr><td><p>x</p></td><td>y</td></tr></table>"), "| x\n| y");
    }

    #[test]
    fn html_keeps_repeated_lines() {
        let html = "<pre>\nprint(\"retry\")\nprint(\"retry\")\n</pre><ul><li>Same</li><li>Same</li></ul>";
        let t = pre_spaces(&squeeze(&html_marked(html), Kind::Html));
        assert_eq!(t.matches("print(\"retry\")").count(), 2, "{t}");
        assert_eq!(t.matches("- Same").count(), 2, "{t}");
    }

    #[test]
    fn an_inline_comment_ends_with_its_paragraph() {
        // CommonMark: not closed before the blank line = plain text, the fence is a fence
        assert_eq!(
            drop_comments("Write <!-- here\n\n```\ncode\n```\nAfter\n<!-- c -->\nEnd\n"),
            "Write <!-- here\n\n```\ncode\n```\nAfter\n \nEnd\n"
        );
        assert_eq!(
            drop_comments("Inline <!-- mention\n```html\n<!-- example\n```\nRest of doc\n"),
            "Inline <!-- mention\n```html\n<!-- example\n```\nRest of doc\n"
        );
        // one that starts its line is an HTML block: it runs over blank lines to its end
        assert_eq!(drop_comments("a\n<!-- note\n\nstill hidden -->\nb\n"), "a\n \nb\n");
        // a comment over two lines of one paragraph is a comment
        assert_eq!(drop_comments("x <!-- two\nlines --> y"), "x   y");
    }

    #[test]
    fn a_pdf_keeps_the_first_copy_of_a_repeated_table_header() {
        let pages: Vec<String> =
            (1..=5).map(|i| format!("Name   Value   Unit\nrow{i}   {i}   kg\nmore {i}\n")).collect();
        let out = squeeze(&pages.join("\x0c"), Kind::Pdf);
        assert_eq!(out.matches("Name | Value | Unit").count(), 1, "{out}");
        assert!(out.starts_with("Name | Value | Unit"), "{out}");
    }

    #[test]
    fn spaces_and_tabs_written_as_entities_in_pre_are_indentation() {
        let t = html_text("<pre>a\n&#160;&#160;b\n&#9;c</pre>");
        assert_eq!(t, "a\n  b\n    c");
    }

    #[test]
    fn a_rule_inside_fenced_code_is_code() {
        let raw = "```\nTitle\n-----\n```\n~~~~~\ncode\n~~~~~\n";
        assert_eq!(squeeze(raw, Kind::Plain), raw.trim());
        assert_eq!(squeeze("x\n-----\ny", Kind::Plain), "x\n\ny");
    }

    #[test]
    fn comments_are_dropped_as_a_unit() {
        // a `>` inside the comment must not leave its tail visible
        assert_eq!(html_text("<p>a</p><!-- ignore this > and that --><p>b</p>"), "a\nb");
        assert_eq!(html_text("<p>a</p><!-- two\nlines <b>x</b> --><p>b</p>"), "a\nb");
        assert_eq!(html_text("a<!-->b"), "a b"); // `<!-->` is an empty comment
        assert_eq!(html_text("a<!--->b"), "a b");
        assert_eq!(html_text("a<!---->b"), "a b");
        assert_eq!(html_text("<p>a</p><!-- never closed <p>hidden</p>"), "a");
        assert_eq!(drop_comments("x <!-- y --> z <!-- w -->"), "x   z  ");
    }

    #[test]
    fn comment_marks_inside_scripts_and_code_keep_the_text() {
        let page = r#"<script>var m=s.indexOf("<!--");</script><h1>Title</h1><p>All the text.</p>"#;
        assert_eq!(html_text(page), "Title\nAll the text.");
        assert_eq!(html_text("<p>a</p><!-- <script> --><p>b</p>"), "a\nb");
        assert_eq!(drop_comments("Use `<!--` to open one.\n\nMore text."), "Use `<!--` to open one.\n\nMore text.");
        assert_eq!(drop_comments("a\n<!-- never closed\nhidden"), "a\n ");
    }

    #[test]
    fn markdown_comments_dropped_text_files_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let body = "one\n<!-- hidden > tail -->\ntwo <!--\nmulti\n--> three\n";
        let (md, plain) = (dir.join("n.md"), dir.join("n.txt"));
        fs::write(&md, body).unwrap();
        fs::write(&plain, body).unwrap();
        let text = convert(&md).unwrap().1;
        assert!(!text.contains("hidden") && text.contains("one") && text.contains("three"), "{text}");
        assert!(convert(&plain).unwrap().1.contains("hidden")); // a .txt has no comments
    }

    #[test]
    fn script_style_svg_removed_even_unclosed_first() {
        assert_eq!(html_text("<p>a</p><SCRIPT>x()</script><p>b</p>"), "a\nb");
        assert_eq!(html_text("<svg>open<p>keep</p><style>s</style>"), "open\nkeep");
    }

    #[test]
    fn markdown_comment_signs_in_code_are_text() {
        // a `<!--` in a code span must not swallow everything up to a later `-->`
        let md = "Open with `<!--`.\n\nStep 1: important.\n\nClose with `-->`.\n";
        assert_eq!(drop_comments(md), md);
        let fenced = "Text\n```html\n<!-- shown, never closed\n```\nAfter the code.\n<!-- hidden -->end\n";
        assert_eq!(drop_comments(fenced), "Text\n```html\n<!-- shown, never closed\n```\nAfter the code.\n end\n");
        // a real comment around a code span still goes as a whole
        assert_eq!(drop_comments("a <!-- see `x` here --> b"), "a   b");
        // an unclosed comment still runs through a fence-looking line
        assert_eq!(drop_comments("a\n<!-- open\n```\nhidden\n"), "a\n ");
        // multi-byte letters around backticks: no slicing inside a character
        assert_eq!(drop_comments("é `ü<!--` ß <!-- x --> ñ"), "é `ü<!--` ß   ñ");
        assert_eq!(drop_comments("``a ` b`` <!--c-->"), "``a ` b``  ");
    }

    #[test]
    fn a_comment_sign_in_a_code_span_does_not_hide_the_next_fence() {
        let md = "Use `<!--` to open a comment:\n\n```html\n<!-- note -->\n<p>x</p>\n```\n";
        assert_eq!(drop_comments(md), md);
        // a long file of plain lines is read in one pass (it was quadratic in the lines)
        let big = "plain prose line\n".repeat(50_000);
        assert_eq!(drop_comments(&big), big);
    }

    #[test]
    fn a_greater_than_in_an_attribute_does_not_end_the_tag() {
        assert_eq!(html_text(r#"<a href="x" onclick="if(a>b)go()">link</a>"#).trim(), "link");
        assert_eq!(html_text(r#"<img alt="1 > 0">after"#).trim(), "after");
        assert_eq!(html_text(r#"<td title="a>b">cell</td>"#).trim(), "| cell");
        // an unbalanced quote still ends the tag at its first `>`
        assert_eq!(html_text(r#"<a href="x>link</a>"#).trim(), "link");
    }

    #[test]
    fn closing_tags_with_a_space_and_breaks_in_pre_keep_their_line_breaks() {
        assert_eq!(html_text("<div>a</div >b<div>c</div\n>d"), "a\nb c\nd");
        assert_eq!(html_text("<pre>a<br />b</pre>"), "a\nb");
    }

    #[test]
    fn a_pre_closed_with_a_space_ends_there() {
        assert_eq!(html_text("<pre>a</pre ><p>x    y</p>"), "a\nx y");
    }

    #[test]
    fn many_code_spans_are_put_back_in_one_pass() {
        let md = "word `code` ".repeat(50_000) + "<!-- gone -->`last`";
        let out = drop_comments(&md);
        assert_eq!(out, "word `code` ".repeat(50_000) + " `last`");
    }

    #[test]
    fn inline_code_at_a_line_start_is_not_a_fence() {
        assert_eq!(fence("```npm i``` is all you need"), None);
        assert_eq!(fence("```rust"), Some(('`', 3)));
        assert_eq!(fence("~~~ a`b"), Some(('~', 3)));
        // the comment after it is still dropped, and the real fence after that still holds
        let md = "```npm i``` works\n<!-- hidden -->\n```\n<!-- shown -->\n```\n";
        assert_eq!(drop_comments(md), "```npm i``` works\n \n```\n<!-- shown -->\n```\n");
    }

    #[test]
    fn a_count_never_converts() {
        let tmp = tempfile::tempdir().unwrap();
        let (lib, store) = (tmp.path().join("lib"), tmp.path().join("store"));
        fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("a.md"), "alpha").unwrap();
        fs::write(lib.join("b.md"), "beta").unwrap();
        let paths: BTreeMap<String, PathBuf> =
            [("a".to_string(), lib.join("a.md")), ("b".to_string(), lib.join("b.md"))].into();
        let mut t = Texts::new(&paths, &store);
        assert!(t.has("a"));
        assert_eq!(t.len_if_stored("a"), Some(5));
        assert_eq!(t.len_if_stored("b"), None);
        assert_eq!(t.len_if_stored("gone"), None);
        drop(t);
        // a fresh copy from an earlier run counts; b was never made
        let t = Texts::new(&paths, &store);
        assert_eq!(t.len_if_stored("a"), Some(5));
        assert_eq!(t.len_if_stored("b"), None);
        assert_eq!(fs::read_dir(&store).unwrap().count(), 2); // a's copy and the index
    }

    #[test]
    fn nbsp_runs_are_spacing_not_table_gaps() {
        assert_eq!(squeeze(&html_text("<p>Total: &nbsp; 5</p>"), Kind::Html), "Total: 5");
        assert_eq!(squeeze(&html_text("Name:&nbsp;&nbsp;&nbsp;Alice"), Kind::Html), "Name: Alice");
    }

    #[test]
    fn html_left_out_end_tags_and_pre() {
        assert_eq!(html_text("<ul><li>a<li>b</ul>after"), "- a\n- b\nafter");
        assert_eq!(html_text("<p>one<p>two"), "one\ntwo");
        assert_eq!(html_text("<p>a</p><p>b</p>"), "a\nb");
        assert_eq!(html_text("a<hr>b"), "a\nb");
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("code.html");
        fs::write(&f, "<p>Code:</p><pre>def f():\n    return    1\n</pre><p>end</p>").unwrap();
        let (raw, text) = convert(&f).unwrap();
        assert_eq!(text, "Code:\ndef f():\n    return    1\n\nend");
        assert!(!raw.contains(PRE_SPACE) && !text.contains(PRE_SPACE));
    }

    #[test]
    fn other_encodings_are_read() {
        let tmp = tempfile::tempdir().unwrap();
        let utf16: Vec<u8> =
            [0xff, 0xfe].into_iter().chain("héllo\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let f = tmp.path().join("ps.txt");
        fs::write(&f, utf16).unwrap();
        assert_eq!(convert(&f).unwrap().1, "héllo");
        let f = tmp.path().join("old.md");
        fs::write(&f, b"caf\xe9 \x93quoted\x94").unwrap();
        assert_eq!(convert(&f).unwrap().1, "café \u{201c}quoted\u{201d}");
        let f = tmp.path().join("page.html");
        fs::write(&f, b"<meta charset=\"iso-8859-2\"><p>\xb1</p>").unwrap();
        assert_eq!(convert(&f).unwrap().1, "\u{105}");
        // UTF-8 with one broken byte stays UTF-8
        let f = tmp.path().join("mixed.txt");
        fs::write(&f, b"na\xc3\xafve \xff end").unwrap();
        assert_eq!(convert(&f).unwrap().1, "na\u{ef}ve \u{fffd} end");
    }

    #[test]
    fn pdf_lone_numbers_go_only_when_they_run_with_the_pages() {
        let mut pages: Vec<String> = (1..6).map(|i| format!("body {i}\nmore {i}\n{}\n", i + 10)).collect();
        pages[2] = "body 3\nTotal\n1250\n".into();
        let out = squeeze(&pages.join("\x0c"), Kind::Pdf);
        assert!(out.contains("1250"), "{out}");
        for n in [11, 12, 14, 15] {
            assert!(!out.lines().any(|l| l == n.to_string()), "{out}");
        }
        // a year in the title block of one page is content
        let pages: Vec<String> =
            (1..5).map(|i| format!("Chapter {i}\n{}\ntext {i}\n", if i == 2 { "2026" } else { "x" })).collect();
        assert!(squeeze(&pages.join("\x0c"), Kind::Pdf).contains("2026"));
    }
}
