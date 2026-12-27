// SPDX-License-Identifier: MIT
//! `--retitle`: give documents a house-style file name.
//!
//! Off unless the config has a `[retitle]` section; it is the one command that changes the
//! library. Two jobs, in this order:
//!
//! 1. **Inbox**: files that match a `[[retitle.inbox]]` glob outside the library (another tool's
//!    output folder) are copied into the library under a new name. HTML gets the new title in
//!    `<title>` and the first `<h1>`, and a `render` command can make the PDF. The source (or the
//!    folder that holds it) can then be moved to an `archive` folder.
//! 2. **Library**: a document in one of the `folders` whose name does not match `keep` is
//!    renamed; every file of that document (`x.html` and `x.pdf`) moves together.
//!
//! A new title is the found title (HTML `<title>`/`<h1>`, Markdown `# `, the first line of a PDF
//! or text file, else the file name), cleaned by `strip`, dates and "round N" taken out, then
//! shortened: by an OpenAI-compatible endpoint when `[retitle.llm]` is set, else by rules. The
//! pattern (`{title} {year}`) makes the name. Document ids in config.toml sets, choices.json,
//! names.json and profiles.json follow a rename. Everything done is written to `retitle.jsonl`
//! in the data folder, and `retitle.json` remembers inbox files already brought in.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use regex::Regex;
use serde_json::{Value, json};

use crate::library::{self, Config, Glob};
use crate::state::{CHOICES_FILE, NAMES_FILE, PROFILES_FILE};
use crate::{config_edit, text, usage, util};

/// The pattern when the config gives none.
const DEFAULT_PATTERN: &str = "{title} {year}";
/// Names that already fit when the config gives no `keep`: a space, then a year, no underscore.
const DEFAULT_KEEP: &str = r"^[^_]* (19|20)\d\d\b";
/// Added for "round N" in the found title, after the pattern.
const DEFAULT_ROUND: &str = " - Round {n}";
/// The longest file name made (characters, without the extension).
const LONGEST: usize = 120;
/// ... and in bytes: ext4 and APFS take 255 bytes a name, and " (NNN)" + ".html" must still fit.
const LONGEST_BYTES: usize = 200;
/// Characters of opening text sent with the title to the endpoint, by default.
const DEFAULT_SEND_TEXT: usize = 600;
/// The ledger's `to` for an inbox file that had nothing to name it by.
const UNCLEAR_MARK: &str = "?unclear";
/// A lock older than this is from a run that died.
const STALE_LOCK: Duration = Duration::from_secs(3600);
/// A render command gets this long per file (well inside `STALE_LOCK`).
const RENDER_TIMEOUT: Duration = Duration::from_secs(600);

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Words dropped from the end of a title cut short by the rules.
const TAIL_WORDS: [&str; 23] = [
    "what", "how", "why", "when", "where", "which", "who", "a", "an", "and", "as", "at", "by", "for", "from", "in",
    "of", "on", "or", "the", "to", "with", "vs",
];
/// Words that stay lower case inside a title made by the rules.
const SMALL_WORDS: [&str; 14] = ["a", "an", "and", "as", "at", "by", "for", "in", "of", "on", "or", "the", "to", "vs"];
/// Question openings dropped by the rules ("What are the ...", "How do I ...").
static QUESTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    util::regex(
        r"(?i)^(what|which|how|why|when|where|who|is|are|was|were|will|would|can|could|should|do|does|did)\b(\s+(is|are|was|were|do|does|did|i|we|you|the|a|an|to|it|they|can|should|would|will|have|has))*\s+",
    )
});
static DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
    util::regex(
        r"(?:^|[\s_-])((?:19|20)\d\d)(?:[-_. ](?:0[1-9]|1[0-2]))?(?:[-_. ](?:0[1-9]|[12]\d|3[01]))?(?:[-_ ]\d{4,6})?(?:$|[\s_,-])",
    )
});
static ROUND_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"(?i)[\s,(_-]*\bround[\s_-]*(\d{1,2})\b\)?"));
static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"(?is)<title[^>]*>(.*?)</title\s*>"));
static H1_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"(?is)(<h1\b[^>]*>)(.*?)(</h1\s*>)"));
static YMD: LazyLock<Regex> = LazyLock::new(|| util::regex(r"((?:19|20)\d\d)[-_.](\d\d)"));
static LEAD_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"^(?:\s*(?:\([^)]*\)|\[[^\]]*\]|[?:;!]))+\s*"));
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"<[^>]*>"));
static SPACES_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"\s+"));
static BAD_CHARS_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r#"[/\\:*?"<>|\x00-\x1f]"#));

// ---------------------------------------------------------------- settings

/// One `[[retitle.inbox]]` entry.
#[derive(Debug, Clone)]
struct Inbox {
    /// Glob of files outside the library (`*` stays inside one folder name).
    files: String,
    /// Library folder the new copy goes to ("" = the library itself).
    to: String,
    /// Where the source goes after it was brought in; None = it stays (and is remembered).
    archive: Option<PathBuf>,
    /// Move the folder that holds the source instead of the file alone.
    archive_folder: bool,
    /// Copy into the library (false = only move it to `archive`, for duplicates of another inbox).
    import: bool,
    /// Command run after an HTML copy is made; `{html}` and `{pdf}` are replaced (quoted).
    render: Option<String>,
}

/// The endpoint that shortens titles.
#[derive(Debug, Clone)]
struct Llm {
    url: String,
    model: String,
    key: Option<String>,
    timeout: Duration,
    send_text: usize,
}

/// The `[retitle]` section, checked.
#[derive(Debug)]
struct Settings {
    pattern: String,
    round: String,
    keep: Regex,
    folders: Vec<String>,
    strip: Vec<Regex>,
    max_words: usize,
    min_age: Duration,
    inbox: Vec<Inbox>,
    llm: Option<Llm>,
    after: Option<String>,
}

fn err(msg: impl Into<String>) -> library::ConfigError {
    library::ConfigError(msg.into())
}

fn get_str(t: &toml::Table, key: &str) -> Result<Option<String>, library::ConfigError> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(err(format!("[retitle] `{key}` must be a string"))),
    }
}

fn get_int(t: &toml::Table, key: &str, default: u64) -> Result<u64, library::ConfigError> {
    match t.get(key) {
        None => Ok(default),
        Some(toml::Value::Integer(n)) if *n >= 0 => Ok(n.cast_unsigned()),
        Some(_) => Err(err(format!("[retitle] `{key}` must be a whole number, 0 or more"))),
    }
}

fn get_bool(t: &toml::Table, key: &str, default: bool) -> Result<bool, library::ConfigError> {
    match t.get(key) {
        None => Ok(default),
        Some(toml::Value::Boolean(b)) => Ok(*b),
        Some(_) => Err(err(format!("[retitle] `{key}` must be true or false"))),
    }
}

fn regex_of(pat: &str, key: &str) -> Result<Regex, library::ConfigError> {
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    Regex::new(pat).map_err(|e| err(format!("[retitle] `{key}`: {e}")))
}

/// Read `[retitle]`. Ok(None) = no section: the command is off.
fn settings(cfg: &Config) -> Result<Option<Settings>, library::ConfigError> {
    let t = match cfg.get("retitle") {
        None => return Ok(None),
        Some(toml::Value::Table(t)) => t,
        Some(_) => return Err(err("[retitle] must be a table")),
    };
    let pattern = get_str(t, "pattern")?.unwrap_or_else(|| DEFAULT_PATTERN.into());
    if !pattern.contains("{title}") {
        return Err(err("[retitle] `pattern` must hold {title}"));
    }
    let keep = regex_of(&get_str(t, "keep")?.unwrap_or_else(|| DEFAULT_KEEP.into()), "keep")?;
    let folders = library::str_list(t.get("folders"), "[retitle] folders")?
        .into_iter()
        .map(|f| inside_library(&f, "[retitle] folders"))
        .collect::<Result<Vec<_>, _>>()?;
    let strip = library::str_list(t.get("strip"), "[retitle] strip")?
        .iter()
        .map(|p| regex_of(p, "strip"))
        .collect::<Result<Vec<_>, _>>()?;
    let inbox = match t.get("inbox") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a.iter().map(inbox_of).collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(err("[retitle] `inbox` must be a list of tables ([[retitle.inbox]])")),
    };
    let llm = match t.get("llm") {
        None => None,
        Some(toml::Value::Table(l)) => Some(llm_of(l)?),
        Some(_) => return Err(err("[retitle.llm] must be a table")),
    };
    Ok(Some(Settings {
        pattern,
        round: get_str(t, "round")?.unwrap_or_else(|| DEFAULT_ROUND.into()),
        keep,
        folders,
        strip,
        max_words: usize::try_from(get_int(t, "max_words", 8)?.clamp(1, 30)).unwrap_or(8),
        min_age: Duration::from_secs(get_int(t, "min_age", 120)?),
        inbox,
        llm,
        after: get_str(t, "after")?,
    }))
}

/// A library folder from the config, as a clean relative path with `/`. A `..` part or a drive
/// or root start would reach outside the library: a config error.
fn inside_library(dir: &str, what: &str) -> Result<String, library::ConfigError> {
    let parts: Vec<&str> = dir.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    let drive = parts.first().is_some_and(|p| p.contains(':'));
    if parts.contains(&"..") || drive {
        return Err(err(format!("{what} must stay inside the library (no `..`, no drive)")));
    }
    Ok(parts.join("/"))
}

fn inbox_of(v: &toml::Value) -> Result<Inbox, library::ConfigError> {
    let toml::Value::Table(t) = v else { return Err(err("[[retitle.inbox]] must be a table")) };
    let files = get_str(t, "files")?.ok_or_else(|| err("[[retitle.inbox]] needs `files`"))?;
    let import = get_bool(t, "import", /* default = */ true)?;
    let archive = get_str(t, "archive")?.map(|a| util::user_path(&a));
    if !import && archive.is_none() {
        return Err(err(format!("[[retitle.inbox]] {files}: `import = false` needs an `archive` folder")));
    }
    let to = inside_library(&get_str(t, "to")?.unwrap_or_default(), &format!("[[retitle.inbox]] {files}: `to`"))?;
    Ok(Inbox {
        files,
        to,
        archive,
        archive_folder: get_bool(t, "archive_folder", /* default = */ false)?,
        import,
        render: get_str(t, "render")?,
    })
}

fn llm_of(t: &toml::Table) -> Result<Llm, library::ConfigError> {
    let url = get_str(t, "url")?.ok_or_else(|| err("[retitle.llm] needs `url`"))?;
    let key = match (get_str(t, "key_file")?, std::env::var("RESEARCHER_LLM_KEY").ok()) {
        (_, Some(k)) if !k.trim().is_empty() => Some(k.trim().to_string()),
        (Some(f), _) => {
            let p = util::user_path(&f);
            // lint-allow(flattened-error): the error type is a message shown to the user as one line
            let k = fs::read_to_string(&p).map_err(|e| err(format!("[retitle.llm] key_file {}: {e}", p.display())))?;
            Some(k.trim().to_string())
        }
        _ => None,
    };
    Ok(Llm {
        url,
        model: get_str(t, "model")?.unwrap_or_else(|| "auto".into()),
        key,
        timeout: Duration::from_secs(get_int(t, "timeout", 60)?.max(1)),
        send_text: usize::try_from(get_int(t, "send_text", DEFAULT_SEND_TEXT as u64)?).unwrap_or(DEFAULT_SEND_TEXT),
    })
}

// ---------------------------------------------------------------- titles

/// What a document says it is called, and its opening text (for the endpoint).
struct Found {
    title: String,
    opening: String,
    /// Nothing to go on: no heading, no text, a one-word file name ("supp2"). Left alone.
    unclear: bool,
}

fn clean_space(s: &str) -> String {
    SPACES_RE.replace_all(s, " ").trim().to_string()
}

fn html_inner(s: &str) -> String {
    clean_space(&htmlize::unescape(TAG_RE.replace_all(s, " ").as_ref()))
}

/// The file name as words: `GNOME-Stability_Research` → `GNOME Stability Research`.
fn stem_words(stem: &str) -> String {
    clean_space(&stem.replace(['_', '-', '.'], " "))
}

fn find_title(path: &Path) -> Found {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = util::ext_lower(path);
    let mut title = String::new();
    if ext == ".html" || ext == ".htm" {
        // read as the text copies are (BOM, <meta charset>, windows-1252), not UTF-8 only
        if let Ok(raw) = fs::read(path).map(|b| text::decode(&b, /* html = */ true)) {
            let t = TITLE_RE.captures(&raw).map(|c| html_inner(&c[1])).unwrap_or_default();
            let h = H1_RE.captures(&raw).map(|c| html_inner(&c[2])).unwrap_or_default();
            // the longer of the two: a <title> is sometimes cut short, an <h1> sometimes a logo
            title = if h.chars().count() > t.chars().count() { h } else { t };
        }
    } else if ext == ".md"
        && let Ok(raw) = fs::read(path).map(|b| text::decode(&b, /* html = */ false))
    {
        let lines: Vec<&str> = raw.lines().collect();
        title = md_h1(lines.iter().copied())
            .and_then(|i| lines[i].trim_start_matches('\u{FEFF}').strip_prefix("# "))
            .map(clean_space)
            .unwrap_or_default();
    }
    // lint-allow(result-to-default): a file that cannot be converted has no opening text to match against
    let opening = text::convert(path).map(|(_, t)| t).unwrap_or_default();
    if title.is_empty() && (ext == ".txt" || ext == ".pdf") {
        title = opening.lines().map(clean_space).find(|l| l.chars().count() >= 3).unwrap_or_default();
        if title.chars().count() > 160 {
            title.clear(); // a paragraph, not a heading
        }
    }
    // a file name that says more than a generic heading ("Report") wins
    let words = stem_words(&stem);
    if title.is_empty() || (title.split_whitespace().count() < 2 && words.split_whitespace().count() >= 2) {
        title = words;
    }
    let unclear = opening.trim().is_empty() && title.split_whitespace().count() < 2;
    Found { title, opening, unclear }
}

/// The year and month a document is from: a date in its file name, else in the folder it sits
/// in (`2026-11-18-topic/report.html`), else in its title, else its file time.
fn when(path: &Path, title: &str, meta_time: Option<SystemTime>) -> (i16, i8) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = path.parent().and_then(Path::file_name).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    for text in [stem.as_str(), folder.as_str(), title] {
        // every match, not the first only: in `covid_2020-2021_review_2026-03` `2020-20` is no date
        for c in YMD.captures_iter(text) {
            if let (Ok(y), Ok(m)) = (c[1].parse::<i16>(), c[2].parse::<i8>())
                && (1..=12).contains(&m)
            {
                return (y, m);
            }
        }
    }
    let secs = meta_time
        .unwrap_or_else(SystemTime::now)
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let z = crate::bands::local(secs);
    // a bare year (`Research-2024`, which `clean_title` takes out of the title) still dates it
    let year = [stem.as_str(), folder.as_str(), title]
        .iter()
        .find_map(|t| DATE_RE.captures(t).and_then(|c| c[1].parse::<i16>().ok()));
    (year.unwrap_or(z.year()), z.month())
}

/// A found title without the parts the name gets anyway: `strip` matches, dates, "round N".
/// Returns (clean title, round number).
fn clean_title(s: &Settings, found: &str) -> (String, Option<u32>) {
    let mut t = found.to_string();
    for re in &s.strip {
        t = re.replace_all(&t, "").into_owned();
    }
    let round = ROUND_RE.captures(&t).and_then(|c| c[1].parse::<u32>().ok());
    t = ROUND_RE.replace_all(&t, " ").into_owned();
    t = DATE_RE.replace_all(&t, " ").into_owned();
    let t = clean_space(t.trim_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c)));
    (t, round)
}

fn title_case(word: &str, first: bool) -> String {
    let lower = word.to_lowercase();
    if !first && SMALL_WORDS.contains(&lower.as_str()) {
        return lower;
    }
    if word.chars().any(char::is_uppercase) {
        return word.to_string(); // keeps "GNOME", "iroh", "macOS" as written
    }
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The rules: drop a question opening, cut at the first clause, keep `max` words, title case.
fn shorten_by_rules(title: &str, max: usize) -> String {
    let t = QUESTION_RE.replace(title, "");
    // "[Draft] ...", "(2025) ...", "? ...": a cut at the very start would leave nothing
    let t = LEAD_RE.replace(&t, "");
    let cut = t.find(['?', ':', ';', '(', '[', '!']).map_or(&*t, |i| &t[..i]);
    let cut = match cut.find(", ") {
        Some(i) if cut[..i].split_whitespace().count() >= 3 => &cut[..i],
        _ => cut,
    };
    let mut words: Vec<&str> = cut.split_whitespace().take(max).collect();
    while words.len() > 1 && words.last().is_some_and(|w| TAIL_WORDS.contains(&w.to_lowercase().as_str())) {
        words.pop();
    }
    let out: Vec<String> = words.iter().enumerate().map(|(i, w)| title_case(w, i == 0)).collect();
    let out = out.join(" ");
    if out.is_empty() {
        let words: Vec<String> =
            title.split_whitespace().take(max).enumerate().map(|(i, w)| title_case(w, i == 0)).collect();
        words.join(" ")
    } else {
        out
    }
}

/// Ask the endpoint for a short title. Err = no usable answer (the rules take over).
fn shorten_by_llm(llm: &Llm, title: &str, opening: &str, max: usize) -> Result<String, String> {
    let opening = util::take_chars(opening, llm.send_text);
    let user = if opening.is_empty() {
        format!("Current title: {title}")
    } else {
        format!("Current title: {title}\n\nOpening text:\n{opening}")
    };
    let body = json!({
        "model": llm.model,
        "temperature": 0.2,
        "max_tokens": 40,
        "messages": [
            {"role": "system", "content": format!(
                "You name research papers. Reply with one short title of at most {max} words in Title \
                 Case that says what the paper is about, like \"Android Phone Security\" or \"Games User \
                 Research for Indie Devs\". No year, no date, no quotes, no full stop, no other text.")},
            {"role": "user", "content": user},
        ],
    });
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(llm.timeout))
        .http_status_as_error(false)
        .user_agent(format!("the-researcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut req = agent.post(&llm.url).header("content-type", "application/json");
    if let Some(k) = &llm.key {
        req = req.header("authorization", &format!("Bearer {k}"));
    }
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let mut resp = req.send(body.to_string()).map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let text = resp.body_mut().read_to_string().map_err(|e| format!("answer could not be read: {e}"))?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("answer is not JSON: {e}"))?;
    title_of_answer(&v, max)
}

/// The title in an endpoint's answer, or why there is none.
fn title_of_answer(v: &Value, max: usize) -> Result<String, String> {
    // a cut-off answer is half a thought, not a title, and would be remembered for good
    if v.pointer("/choices/0/finish_reason").and_then(Value::as_str) == Some("length") {
        return Err("answer was cut off (finish_reason length)".into());
    }
    let said = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| "answer has no choices[0].message.content".to_string())?;
    // thinking models may wrap their answer: the title comes after the last `</think>`
    let said = match said.rfind("</think>") {
        Some(i) => &said[i + "</think>".len()..],
        None if said.contains("<think>") => return Err("answer is all thinking, no title".into()),
        None => said,
    };
    let line = said
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default()
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '*' || c == '.' || c == '`' || c.is_whitespace())
        .to_string();
    let line = line.strip_prefix("Title:").map_or(line.as_str(), str::trim).to_string();
    let line = clean_space(&DATE_RE.replace_all(&line, " "));
    let n = line.split_whitespace().count();
    // `???` passes the word count but leaves no file name
    if n == 0 || n > max + 2 || line.chars().count() > LONGEST || safe_name(&line).is_empty() {
        return Err(format!("answer does not look like a title: {:?}", util::take_chars(&line, 80)));
    }
    Ok(line)
}

/// A title as a file name: no path or reserved characters, not too long, no dots at the ends.
fn safe_name(s: &str) -> String {
    let s = BAD_CHARS_RE.replace_all(s, " ");
    // cmd.exe expands %VAR% (and !VAR!) even inside the quotes round a render path
    let s = clean_space(&if cfg!(windows) { s.replace(['%', '!'], " ") } else { s.into_owned() });
    let s = cap(&s, LONGEST, LONGEST_BYTES);
    s.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string()
}

/// At most `chars` characters and `bytes` bytes, cut on a character.
fn cap(s: &str, chars: usize, bytes: usize) -> &str {
    let s = util::take_chars(s, chars);
    let mut end = s.len().min(bytes);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim()
}

/// The name from the pattern: `{title}`, `{year}`, `{month}`; then " - Round N" when found.
fn render_name(s: &Settings, title: &str, year: i16, month: i8, round: Option<u32>) -> String {
    let month_name = MONTHS.get(usize::try_from(month - 1).unwrap_or(0)).copied().unwrap_or("");
    // the title is cut to fit before it goes in, so `{year}` and the round are never cut off
    let rest = s.pattern.replace("{title}", "").replace("{year}", "0000").replace("{month}", month_name);
    let room = LONGEST.saturating_sub(rest.chars().count() + 12);
    let title = cap(title, room.max(10), LONGEST_BYTES.saturating_sub(rest.len() + 12).max(30));
    let mut name =
        s.pattern.replace("{title}", title).replace("{year}", &year.to_string()).replace("{month}", month_name);
    if let Some(n) = round.filter(|n| *n > 1) {
        name.push_str(&s.round.replace("{n}", &n.to_string()));
    }
    safe_name(&name)
}

// ---------------------------------------------------------------- the ledger

/// `retitle.json` in the data folder: inbox sources done, and titles found before (so the same
/// source title always gets the same name, which also finds a duplicate in a second inbox).
struct Ledger {
    path: PathBuf,
    data: serde_json::Map<String, Value>,
}

/// The ledger's key of a file: its path. A name that is not UTF-8 is kept exactly (a NUL in front,
/// bad bytes as `%XX`, `%` as `%25`), so two names that differ only there stay two files; a
/// lossy key made both the same and the second was never brought in.
fn ledger_key(p: &Path) -> String {
    if let Some(s) = p.to_str() {
        return s.to_string();
    }
    #[cfg(unix)]
    {
        use std::fmt::Write;
        use std::os::unix::ffi::OsStrExt;
        let mut out = String::from("\0");
        for chunk in p.as_os_str().as_bytes().utf8_chunks() {
            for c in chunk.valid().chars() {
                if c == '%' {
                    out.push_str("%25");
                } else {
                    out.push(c);
                }
            }
            for b in chunk.invalid() {
                let _ = write!(out, "%{b:02X}");
            }
        }
        out
    }
    #[cfg(not(unix))]
    {
        p.to_string_lossy().into_owned()
    }
}

impl Ledger {
    fn open() -> Result<Ledger, String> {
        Ledger::open_at(util::join(&usage::data_home(), "retitle.json"))
    }

    fn open_at(path: PathBuf) -> Result<Ledger, String> {
        // unreadable or not a JSON object (permissions, a folder, a cut-off write): going on with
        // an empty ledger would forget every inbox file done, and bring them all in again
        let data = match fs::read(&path) {
            Ok(b) => match serde_json::from_slice::<Value>(&b) {
                Ok(Value::Object(m)) => m,
                Ok(_) => return Err(format!("{}: not a JSON object; fix or remove it", path.display())),
                Err(e) => return Err(format!("{}: {e}; fix or remove it", path.display())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Ok(Ledger { path, data })
    }

    fn section(&mut self, key: &str) -> &mut serde_json::Map<String, Value> {
        let e = self.data.entry(key.to_string()).or_insert_with(|| json!({}));
        if !e.is_object() {
            *e = json!({});
        }
        e.as_object_mut().unwrap_or_else(|| unreachable!("just made an object"))
    }

    fn done(&self, src: &Path) -> bool {
        self.data.get("done").and_then(|d| d.get(ledger_key(src).as_str())).is_some()
    }

    fn unclear(&self, src: &Path) -> bool {
        self.data
            .get("done")
            .and_then(|d| d.get(ledger_key(src).as_str()))
            .and_then(|r| r.get("to"))
            .and_then(Value::as_str)
            == Some(UNCLEAR_MARK)
    }

    fn mark_done(&mut self, src: &Path, to: &str) {
        let rec = json!({"to": to, "when": jiff::Timestamp::now().to_string()});
        self.section("done").insert(ledger_key(src), rec);
    }

    /// An inbox file moved to the archive is gone from its path: a new file there later is new.
    fn forget_under(&mut self, unit: &Path) {
        let key = ledger_key(unit);
        let key = key.strip_prefix('\0').unwrap_or(&key).to_string();
        let sep = std::path::MAIN_SEPARATOR;
        self.section("done").retain(|k, _| {
            // a non-UTF-8 key carries a NUL in front: the path part compares like any other
            let k = k.strip_prefix('\0').unwrap_or(k);
            k != key && !k.strip_prefix(&key).is_some_and(|r| r.starts_with(sep) || r.starts_with('/'))
        });
    }

    fn title_for(&self, clean: &str) -> Option<String> {
        self.data.get("titles").and_then(|t| t.get(clean.to_lowercase())).and_then(Value::as_str).map(str::to_string)
    }

    fn remember_title(&mut self, clean: &str, short: &str) {
        self.section("titles").insert(clean.to_lowercase(), Value::String(short.to_string()));
    }

    fn save(&self) -> std::io::Result<()> {
        util::make_parent(&self.path)?;
        util::write_atomic(&self.path, util::json_indent1(&Value::Object(self.data.clone())).as_bytes())
    }
}

/// One line of `retitle.jsonl` (what was done, to undo by hand).
fn log_line(rec: &Value) -> std::io::Result<()> {
    let path = util::join(&usage::data_home(), "retitle.jsonl");
    let mut line = rec.to_string();
    line.push('\n');
    util::make_parent(&path).and_then(|()| {
        use std::io::Write;
        fs::OpenOptions::new().create(true).append(true).open(&path)?.write_all(line.as_bytes())
    })
}

/// Only one `--retitle` at a time (a timer and a hand run): a lock file in the data folder.
struct Lock(PathBuf);

impl Lock {
    /// `Ok(None)` = another run holds it; `Err` = the lock file could not be made at all.
    fn take() -> std::io::Result<Option<Lock>> {
        let path = util::join(&usage::data_home(), "retitle.lock");
        util::make_parent(&path)?;
        let stale = |p: &Path| {
            fs::metadata(p)
                // lint-allow(swallowed-error): a lock file that cannot be examined counts as not stale, so it is kept
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > STALE_LOCK)
        };
        if stale(&path) {
            // moved aside under a name of our own rather than removed: if another run took the
            // stale lock over between our look and now, we moved its fresh lock, see that and
            // put it back (a plain remove would have deleted it, and both runs would go on)
            let aside = util::with_suffix(&path, &format!(".stale-{}", std::process::id()));
            if fs::rename(&path, &aside).is_ok() {
                if stale(&aside) {
                    util::remove_noted(&aside);
                } else {
                    // lint-allow(drop-call-result): putting the lock back is best effort; the next run finds it missing and makes a new one
                    let _ = fs::rename(&aside, &path);
                    return Ok(None);
                }
            }
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => Ok(Some(Lock(path))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
            Err(e) => Err(std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
        }
    }

    /// A run still busy says so, so a long run is not taken for a dead one after an hour.
    fn touch(&self) {
        if let Ok(f) = fs::OpenOptions::new().write(true).open(&self.0) {
            let _ = f.set_modified(SystemTime::now());
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        util::remove_noted(&self.0);
    }
}

// ---------------------------------------------------------------- finding files

/// The fixed folder a glob starts from (its path parts before the first one with a wildcard),
/// and the parts after it. A path with no wildcard starts from its folder, not from the file.
fn glob_split(pattern: &str) -> (PathBuf, Vec<String>) {
    let mut base = PathBuf::new();
    let mut rest: Vec<String> = Vec::new();
    for comp in util::user_path(pattern).components() {
        let part = comp.as_os_str().to_string_lossy().into_owned();
        if rest.is_empty() && !library::is_glob(&part) {
            base.push(comp.as_os_str());
        } else {
            rest.push(part);
        }
    }
    if rest.is_empty()
        && let Some(name) = base.file_name()
    {
        rest.push(name.to_string_lossy().into_owned());
        base.pop();
    }
    (base, rest)
}

/// Files matching a glob whose `*`, `?` and `[...]` stay inside one path part. Linked folders
/// below the fixed one are not followed (as the library scan does not); a linked file is kept,
/// to be reported.
fn fs_glob(pattern: &str) -> Vec<PathBuf> {
    let (base, rest) = glob_split(pattern);
    let mut hits = vec![base];
    for (i, part) in rest.iter().enumerate() {
        let last = i + 1 == rest.len();
        let g = Glob::new(part);
        let mut next = Vec::new();
        for dir in &hits {
            if !library::is_glob(part) {
                let p = dir.join(part);
                if fs::symlink_metadata(&p).is_ok_and(|m| last || m.is_dir()) {
                    next.push(p);
                }
                continue;
            }
            // lint-allow(swallowed-error): a folder that cannot be listed is skipped, the others are still scanned
            let Ok(rd) = fs::read_dir(dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || !g.matches(&name) {
                    continue;
                }
                // the entry itself, not where a link points
                let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                if last != is_dir {
                    next.push(e.path());
                }
            }
        }
        hits = next;
    }
    // a named pipe called report.html would hang the read
    hits.retain(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file() || m.is_symlink()));
    hits.sort();
    hits
}

/// The newest change time of `path`, and of the files right inside it when it is a folder.
fn newest_change(path: &Path) -> Option<SystemTime> {
    // lint-allow(swallowed-error): a path without a modified time has no date of its own
    let own = fs::metadata(path).and_then(|m| m.modified()).ok();
    if !path.is_dir() {
        return own;
    }
    let inner = fs::read_dir(path)
        // lint-allow(swallowed-error): a folder that cannot be listed adds no dates, its own date stays
        .ok()
        .into_iter()
        .flat_map(std::iter::Iterator::flatten)
        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok())
        .max();
    own.max(inner)
}

fn settled(path: &Path, min_age: Duration) -> bool {
    newest_change(path).and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= min_age)
}

/// A free file name: `stem` + `ext` in `dir`, or `stem (2)` + `ext`, ... (checked for every
/// extension in `exts`, so an HTML and its PDF keep the same stem, and for every document
/// extension on disk: the library knows a document by its stem, so a new `X.html` beside an
/// old `X.txt` would hide the `.txt`).
fn free_stem(dir: &Path, stem: &str, exts: &[String], reserved: &[PathBuf]) -> String {
    for n in 1..1000 {
        let cand = if n == 1 { stem.to_string() } else { format!("{stem} ({n})") };
        let taken = exts.iter().any(|e| {
            let p = dir.join(format!("{cand}{e}"));
            p.exists() || reserved.contains(&p)
        }) || library::DOC_EXTS.iter().any(|e| dir.join(format!("{cand}{e}")).exists());
        if !taken {
            return cand;
        }
    }
    // unchecked, but every writer refuses a name that is taken (create_new, rename_new, move_path)
    format!("{stem} ({})", std::process::id())
}

// ---------------------------------------------------------------- doing it

/// What one run did, for the output and the `after` command.
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    changes: Vec<Value>,
    failed: usize,
    /// {old doc id: new doc id} for the state files.
    renamed_ids: BTreeMap<String, String>,
    /// Ids renamed in the config's sets.
    config_renamed: usize,
}

#[expect(clippy::struct_excessive_bools, reason = "independent once-per-run flags, not one state")]
struct Run<'a> {
    s: &'a Settings,
    lib: PathBuf,
    dry: bool,
    ledger: Ledger,
    rep: Report,
    /// The endpoint failed once this run: the rules do the rest (no 60 s wait per file).
    llm_down: bool,
    /// Names given out this run (a dry run makes no files, so it must not give one out twice).
    reserved: Vec<PathBuf>,
    cfg_path: &'a Path,
    /// The run's lock (None in a dry run), kept fresh while the run works.
    lock: Option<&'a Lock>,
    /// The ledger could not be saved once this run: said once, and no more inbox files come in.
    ledger_failed: bool,
    /// `retitle.jsonl` could not be written once this run: said once.
    log_failed: bool,
}

impl Run<'_> {
    /// Saved after every change, so a run killed halfway does not bring the same files in again.
    fn save_ledger(&mut self) {
        if let Err(e) = self.ledger.save()
            && !self.ledger_failed
        {
            self.ledger_failed = true;
            self.rep.failed += 1;
            self.rep
                .lines
                .push(format!("FAILED: {}: {e}; no more inbox files brought in this run", self.ledger.path.display()));
        }
    }

    /// A change done: into `retitle.jsonl` (the undo log) and the report.
    fn record(&mut self, rec: Value) {
        if let Err(e) = log_line(&rec)
            && !self.log_failed
        {
            self.log_failed = true;
            self.rep.failed += 1;
            self.rep.lines.push(format!("FAILED: retitle.jsonl not written, changes not logged for undo: {e}"));
        }
        self.rep.changes.push(rec);
    }

    /// Put renamed ids in the sets and state files straight away, so a run killed halfway leaves
    /// nothing pointing at a name that is gone.
    fn flush_ids(&mut self) {
        if self.rep.renamed_ids.is_empty() {
            return;
        }
        let ids = std::mem::take(&mut self.rep.renamed_ids);
        match config_edit::rename_doc_ids(self.cfg_path, &ids) {
            Ok(n) => self.rep.config_renamed += n,
            Err(e) => {
                self.rep.failed += 1;
                self.rep.lines.push(format!("FAILED: sets in {} still name the old ids: {e}", self.cfg_path.display()));
            }
        }
        let fails = rename_in_state(&util::dirname(self.cfg_path), &ids);
        self.rep.failed += fails.len();
        self.rep.lines.extend(fails);
    }

    /// The new title of a document (cached per clean source title).
    /// (new title, round, how it was made: `endpoint|rules|memory, from "<clean title>"`).
    fn new_title(&mut self, found: &Found) -> (String, Option<u32>, String) {
        let (title, round, how, clean) = self.make_title(found);
        (title, round, format!("{how}, from {:?}", util::take_chars(&clean, 100)))
    }

    fn make_title(&mut self, found: &Found) -> (String, Option<u32>, &'static str, String) {
        let (clean, round) = clean_title(self.s, &found.title);
        if !clean.chars().any(char::is_alphanumeric) {
            // only a date, "round N" or punctuation was left: no name to give (the caller leaves
            // the file as it is, rather than naming it by its date alone)
            return (String::new(), round, "nothing left", clean);
        }
        if let Some(t) = self.ledger.title_for(&clean) {
            return (t, round, "memory", clean);
        }
        // a name of up to three words with capitals ("Julius Caesar") is not sent to the endpoint
        let short_enough = clean.split_whitespace().count() <= 3 && clean.chars().any(char::is_uppercase);
        let (title, how) = match &self.s.llm {
            Some(llm) if !self.llm_down && !short_enough => {
                match shorten_by_llm(llm, &clean, &found.opening, self.s.max_words) {
                    Ok(t) => (t, "endpoint"),
                    Err(e) => {
                        self.rep.lines.push(format!("NOTE: title endpoint failed ({e}); rules used from here on"));
                        self.llm_down = true;
                        (shorten_by_rules(&clean, self.s.max_words), "rules")
                    }
                }
            }
            _ => (shorten_by_rules(&clean, self.s.max_words), "rules"),
        };
        let title = safe_name(&title);
        if !self.dry && !title.is_empty() {
            self.ledger.remember_title(&clean, &title);
        }
        (title, round, how, clean)
    }

    fn inbox(&mut self, ib: &Inbox) {
        // archive_folder: the folders to move once every matching file in them is dealt with
        // (folder → (all files done, id of the last copy)); a folder with a file still waiting,
        // failed or unclear stays where it is
        let mut units: BTreeMap<PathBuf, (bool, String)> = BTreeMap::new();
        let (base, _) = glob_split(&ib.files);
        for src in fs_glob(&ib.files) {
            if self.ledger_failed {
                break; // what comes in now would come in again next run
            }
            if let Some(l) = self.lock {
                l.touch();
            }
            // a file straight in the glob's fixed folder (`~/out/*.html`) is archived alone: its
            // folder is the inbox itself, with other files in it, not one run's folder
            let unit = if ib.archive_folder && src.parent() != Some(base.as_path()) {
                src.parent().map_or_else(|| src.clone(), Path::to_path_buf)
            } else {
                src.clone()
            };
            let mut hold = |ok: bool, id: Option<&str>| {
                if ib.archive_folder {
                    let e = units.entry(unit.clone()).or_insert((true, String::new()));
                    e.0 &= ok;
                    if let Some(id) = id {
                        e.1 = id.to_string();
                    }
                }
            };
            // nor what was archived already, when the glob also reaches the archive: it would
            // come in again on every run
            if util::inside(&src, &self.lib) || ib.archive.as_deref().is_some_and(|a| util::inside(&src, a)) {
                continue;
            }
            if self.ledger.done(&src) && (ib.archive.is_none() || self.ledger.unclear(&src)) {
                hold(!self.ledger.unclear(&src), None);
                continue;
            }
            // a link could pull in a file from anywhere (a key, a password list): not followed
            if fs::symlink_metadata(&src).is_ok_and(|m| m.file_type().is_symlink()) {
                self.rep.lines.push(format!("SKIPPED: {} is a link, not brought in", util::tilde(&src)));
                if !self.dry {
                    self.ledger.mark_done(&src, UNCLEAR_MARK);
                    self.save_ledger();
                }
                hold(false, None);
                continue;
            }
            if !settled(&unit, self.s.min_age) {
                self.rep.lines.push(format!(
                    "WAITING: {} (changed less than {} s ago)",
                    util::tilde(&src),
                    self.s.min_age.as_secs()
                ));
                hold(false, None);
                continue;
            }
            let mut to_id = String::new();
            if ib.import && !self.ledger.done(&src) && !library::DOC_EXTS.contains(&util::ext_lower(&src).as_str()) {
                // said once, then left where it is (like a file with nothing to name it by)
                self.rep.lines.push(format!("SKIPPED: {} is not a document type the library reads", util::tilde(&src)));
                if !self.dry {
                    self.ledger.mark_done(&src, UNCLEAR_MARK);
                    self.save_ledger();
                }
                hold(false, None);
                continue;
            }
            if ib.import && !self.ledger.done(&src) {
                match self.import(ib, &src) {
                    Ok(Some(id)) => to_id = id,
                    Ok(None) => {
                        // nothing to name it by: said once, then left where it is
                        self.rep.lines.push(format!(
                            "UNCLEAR: {} (no heading or text to name it by; not brought in)",
                            util::tilde(&src)
                        ));
                        if !self.dry {
                            self.ledger.mark_done(&src, UNCLEAR_MARK);
                            self.save_ledger();
                        }
                        hold(false, None);
                        continue;
                    }
                    Err(e) => {
                        self.rep.failed += 1;
                        self.rep.lines.push(format!("FAILED: {}: {e}", util::tilde(&src)));
                        hold(false, None);
                        continue;
                    }
                }
            }
            // a retry (an archive that failed before) keeps the id the import gave
            if !self.dry && !self.ledger.done(&src) {
                self.ledger.mark_done(&src, &to_id);
                self.save_ledger();
            }
            hold(true, Some(&to_id));
            if let (Some(arch), false) = (&ib.archive, ib.archive_folder) {
                self.archive(&unit, arch, &to_id);
            }
        }
        if let Some(arch) = &ib.archive {
            for (unit, (all_done, id)) in units {
                if all_done {
                    self.archive(&unit, arch, &id);
                }
            }
        }
    }

    /// Copy one inbox file into the library under its new name; returns the new doc id, or
    /// None when the file has nothing to name it by.
    fn import(&mut self, ib: &Inbox, src: &Path) -> Result<Option<String>, String> {
        let ext = util::ext_lower(src);
        let found = find_title(src);
        if found.unclear {
            return Ok(None);
        }
        let (title, round, how) = self.new_title(&found);
        if title.is_empty() {
            return Ok(None);
        }
        // lint-allow(swallowed-error): a file without a modified time is dated by its name or title, else today
        let (year, month) = when(src, &found.title, fs::metadata(src).and_then(|m| m.modified()).ok());
        let stem = render_name(self.s, &title, year, month, round);
        let dest_dir = if ib.to.is_empty() { self.lib.clone() } else { util::join(&self.lib, &ib.to) };
        let is_html = ext == ".html" || ext == ".htm";
        let mut exts = vec![ext.clone()];
        if is_html && ib.render.is_some() {
            exts.push(".pdf".into());
        }
        let stem = free_stem(&dest_dir, &stem, &exts, &self.reserved);
        for e in &exts {
            self.reserved.push(dest_dir.join(format!("{stem}{e}")));
        }
        let dest = dest_dir.join(format!("{stem}{ext}"));
        let id = id_of(&ib.to, &stem);
        let line = format!("IMPORTED: {} -> {id}{ext} (title by {how})", util::tilde(src));
        if self.dry {
            self.rep.lines.push(line);
            return Ok(Some(id));
        }
        if linked(&self.lib, &ib.to) {
            return Err(format!("{} is a link; nothing is written through it", util::tilde(&dest_dir)));
        }
        // lint-allow(flattened-error): the error type is a message shown to the user as one line
        fs::create_dir_all(&dest_dir).map_err(|e| format!("{}: {e}", dest_dir.display()))?;
        let data = if is_html {
            // a file that is not UTF-8 is copied as it is: rewriting its title would mangle its
            // other letters (the new name is in the file name all the same)
            // lint-allow(flattened-error): the error type is a message shown to the user as one line
            let raw = fs::read(src).map_err(|e| e.to_string())?;
            match String::from_utf8(raw) {
                Ok(t) => set_html_title(&t, &stem).into_bytes(),
                Err(e) => e.into_bytes(),
            }
        } else if ext == ".md" {
            // lint-allow(flattened-error): the error type is a message shown to the user as one line
            let raw = fs::read(src).map_err(|e| e.to_string())?;
            match String::from_utf8(raw) {
                Ok(t) => set_md_title(&t, &stem).into_bytes(),
                Err(e) => e.into_bytes(),
            }
        } else {
            // lint-allow(flattened-error): the error type is a message shown to the user as one line
            fs::read(src).map_err(|e| e.to_string())?
        };
        // made under a hidden name (the library skips dot files) and put in place only when whole:
        // a failed write or a run stopped during the render leaves no half copy under the new
        // name, so the next run brings the file in under that name, not as ` (2)`
        let part = dest_dir.join(format!(".{stem}.{}.part", std::process::id()));
        let mut out = vec![(util::with_suffix(&part, &ext), dest.clone())];
        if is_html && ib.render.is_some() {
            out.push((util::with_suffix(&part, ".pdf"), dest_dir.join(format!("{stem}.pdf"))));
        }
        let res = put_in_place(&data, ib.render.as_deref().filter(|_| is_html), &out);
        for (t, _) in &out {
            util::remove_noted(t);
        }
        if let Err(e) = res {
            return Err(format!("{e} (not brought in; tried again next run)"));
        }
        self.rep.lines.push(line);
        let files: Vec<String> = out.iter().map(|(_, d)| util::tilde(d)).collect();
        self.record(json!({"when": jiff::Timestamp::now().to_string(), "kind": "import", "from": src.to_string_lossy(), "to": files, "id": id}));
        Ok(Some(id))
    }

    fn archive(&mut self, unit: &Path, arch: &Path, id: &str) {
        let Some(name) = unit.file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
        let (stem, ext) = if unit.is_dir() { (name.as_str(), "") } else { util::split_ext(&name) };
        let stem = free_stem(arch, stem, &[ext.to_string()], &[]);
        let dest = arch.join(format!("{stem}{ext}"));
        // a folder that holds the library or the archive is never moved (a glob reaching too high)
        if util::inside(&self.lib, unit) || util::inside(arch, unit) {
            self.rep.failed += 1;
            self.rep.lines.push(format!("FAILED: {} holds the library or the archive; not moved", util::tilde(unit)));
            return;
        }
        self.rep.lines.push(format!("ARCHIVED: {} -> {}", util::tilde(unit), util::tilde(&dest)));
        if self.dry {
            return;
        }
        let res = fs::create_dir_all(arch).and_then(|()| move_path(unit, &dest));
        match res {
            Ok(()) => {
                self.ledger.forget_under(unit);
                self.save_ledger();
                self.record(json!({"when": jiff::Timestamp::now().to_string(), "kind": "archive", "from": unit.to_string_lossy(), "to": dest.to_string_lossy(), "id": id}));
            }
            Err(e) => {
                self.rep.failed += 1;
                self.rep.lines.push(format!(
                    "FAILED: could not move {} ({e}); it stays and is not brought in again",
                    util::tilde(unit)
                ));
            }
        }
    }

    /// Rename the documents in `folder` whose names do not fit.
    fn folder(&mut self, folder: &str, exclude: &[Glob]) {
        let dir = if folder.is_empty() { self.lib.clone() } else { util::join(&self.lib, folder) };
        if linked(&self.lib, folder) {
            self.rep
                .lines
                .push(format!("SKIPPED: folder {} is a link, which the library does not follow", util::tilde(&dir)));
            return;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            self.rep.lines.push(format!("NOTE: folder {} not found", util::tilde(&dir)));
            return;
        };
        // stem → its document files (x.html, x.pdf)
        let mut docs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in rd.flatten() {
            let Some(name) = e.file_name().to_str().map(str::to_string) else {
                // a lossy name is no path: it would wait for ever as a file that is not there
                self.rep
                    .lines
                    .push(format!("SKIPPED: {} (name is not UTF-8; rename it by hand)", util::tilde(&e.path())));
                continue;
            };
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            let (stem, ext) = util::split_ext(&name);
            if !is_file || name.starts_with('.') || !library::DOC_EXTS.contains(&ext.to_lowercase().as_str()) {
                continue;
            }
            docs.entry(stem.to_string()).or_default().push(ext.to_string());
        }
        // a folder with an index file is one document (as the library reads it): its other
        // files are parts the index links to, and renaming them would break the links
        if !folder.is_empty() && docs.keys().any(|stem| stem.eq_ignore_ascii_case("index")) {
            return;
        }
        for (stem, mut exts) in docs {
            if let Some(l) = self.lock {
                l.touch();
            }
            let id = id_of(folder, &stem);
            // `index.*` stands for the folder it sits in: renaming it would change that document
            if stem.eq_ignore_ascii_case("index")
                || self.s.keep.is_match(&stem)
                || exclude.iter().any(|g| g.matches(&id))
            {
                continue;
            }
            exts.sort_by_key(|e| library::DOC_EXTS.iter().position(|d| *d == e.to_lowercase()).unwrap_or(9));
            let main = dir.join(format!("{stem}{}", exts[0]));
            if !settled(&main, self.s.min_age) {
                self.rep.lines.push(format!("WAITING: {id} (changed less than {} s ago)", self.s.min_age.as_secs()));
                continue;
            }
            let found = find_title(&main);
            if found.unclear {
                self.rep.lines.push(format!("UNCLEAR: {id} (no heading or text to name it by; left as it is)"));
                continue;
            }
            let (title, round, how) = self.new_title(&found);
            if title.is_empty() {
                self.rep
                    .lines
                    .push(format!("UNCLEAR: {id} (nothing is left of its title to name it by; left as it is)"));
                continue;
            }
            // lint-allow(swallowed-error): a file without a modified time is dated by its name or title, else today
            let (year, month) = when(&main, &found.title, fs::metadata(&main).and_then(|m| m.modified()).ok());
            let new_stem = render_name(self.s, &title, year, month, round);
            // `T 2026 (2)` already is `T 2026` made free: renaming it again would only swap it
            // with another free number on every run
            if new_stem == stem
                || new_stem.is_empty()
                || stem
                    .strip_prefix(new_stem.as_str())
                    .and_then(|r| r.strip_prefix(" ("))
                    .and_then(|r| r.strip_suffix(')'))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            {
                continue;
            }
            let new_stem = free_stem(&dir, &new_stem, &exts, &self.reserved);
            let new_id = id_of(folder, &new_stem);
            let line = format!("RENAMED: {id} -> {new_id} ({}; title by {how})", exts.join(" "));
            if self.dry {
                self.rep.lines.push(line);
                for e in &exts {
                    self.reserved.push(dir.join(format!("{new_stem}{e}")));
                }
                continue;
            }
            let pairs: Vec<(PathBuf, PathBuf)> =
                exts.iter().map(|e| (dir.join(format!("{stem}{e}")), dir.join(format!("{new_stem}{e}")))).collect();
            if let Err((from, err)) = rename_all(&pairs) {
                self.rep.failed += 1;
                self.rep.lines.push(format!("FAILED: {} ({err}); {id} left as it was", util::tilde(&from)));
                continue;
            }
            self.rep.lines.push(line);
            self.rep.renamed_ids.insert(id.clone(), new_id.clone());
            let files: Vec<Value> = pairs.iter().map(|(f, t)| json!([f, t])).collect();
            self.record(json!({"when": jiff::Timestamp::now().to_string(), "kind": "rename", "from": id, "to": new_id, "files": files}));
            self.flush_ids();
        }
    }
}

fn id_of(folder: &str, stem: &str) -> String {
    if folder.is_empty() { stem.to_string() } else { format!("{folder}/{stem}") }
}

/// A library folder (relative, `/`) reached through a link: the library scan does not follow
/// it, so a file renamed or written there is outside the library.
fn linked(lib: &Path, rel: &str) -> bool {
    let mut p = lib.to_path_buf();
    rel.split('/').filter(|s| !s.is_empty()).any(|part| {
        p.push(part);
        fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink())
    })
}

/// Write `data` to the first temp file of `out` (pairs of temp file, final name), run `render`
/// on it (making the second temp file, the PDF), then give every temp file its final name. The
/// caller removes the temp files; a final name already given is taken back on a failure.
fn put_in_place(data: &[u8], render: Option<&str>, out: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let (tmp, dest) = &out[0];
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    fs::write(tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    if let (Some(cmd), Some((pdf, pdf_dest))) = (render, out.get(1)) {
        // lint-allow(flattened-error): the error type is a message shown to the user as one line
        run_render(cmd, tmp, pdf).map_err(|e| format!("render of {}: {e}", util::tilde(dest)))?;
        if !pdf.is_file() {
            return Err(format!("render made no {}", util::tilde(pdf_dest)));
        }
    }
    rename_all(out).map_err(|(from, e)| format!("{}: {e}", util::tilde(&from)))
}

/// Rename every pair, never over a file that is there; on a failure the ones done are put back,
/// so a document is never left half renamed. Err = (the file that failed, why).
fn rename_all(pairs: &[(PathBuf, PathBuf)]) -> Result<(), (PathBuf, std::io::Error)> {
    for (i, (from, to)) in pairs.iter().enumerate() {
        if let Err(e) = rename_new(from, to) {
            for (f, t) in &pairs[..i] {
                if let Err(back) = rename_new(t, f) {
                    eprintln!("NOTE: {} could not be named back to {}: {back}", t.display(), f.display());
                }
            }
            return Err((from.clone(), e));
        }
    }
    Ok(())
}

/// Rename a file, never over one that is there (`fs::rename` replaces it): a hard link fails on
/// an existing name. Where no link can be made (FAT, another drive) a checked rename.
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from).inspect_err(|_| util::remove_noted(to)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        // shortcut: a file made at `to` between this look and the rename is replaced; renameat2(RENAME_NOREPLACE) would close that, at the cost of libc code per OS
        Err(_) if fs::symlink_metadata(to).is_ok() => Err(std::io::ErrorKind::AlreadyExists.into()),
        Err(_) => fs::rename(from, to),
    }
}

fn set_html_title(raw: &str, title: &str) -> String {
    let esc = htmlize::escape_text(title);
    let mut out = if TITLE_RE.is_match(raw) {
        TITLE_RE.replace(raw, |_: &regex::Captures<'_>| format!("<title>{esc}</title>")).into_owned()
    } else {
        raw.to_string()
    };
    if H1_RE.is_match(&out) {
        out = H1_RE.replace(&out, |c: &regex::Captures<'_>| format!("{}{esc}{}", &c[1], &c[3])).into_owned();
    }
    out
}

fn set_md_title(raw: &str, title: &str) -> String {
    let mut lines: Vec<String> = raw.split('\n').map(str::to_string).collect();
    if let Some(i) = md_h1(lines.iter().map(String::as_str)) {
        // a byte order mark in front of the heading stays where it was
        let bom = if lines[i].starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
        let cr = if lines[i].ends_with('\r') { "\r" } else { "" };
        lines[i] = format!("{bom}# {title}{cr}");
    }
    lines.join("\n")
}

/// The first `# ` heading line of Markdown text: not a `# comment` inside a code fence, and
/// found behind a byte order mark too.
fn md_h1<'a>(lines: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut fence: Option<(char, usize)> = None;
    for (i, l) in lines.enumerate() {
        let l = l.trim_start_matches('\u{FEFF}');
        let t = l.trim_start();
        let lead = t.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(c) = lead {
            let n = t.chars().take_while(|x| *x == c).count();
            if n >= 3 {
                match fence {
                    None => fence = Some((c, n)),
                    Some((fc, fnn)) if fc == c && n >= fnn && t.trim_end().chars().all(|x| x == c) => fence = None,
                    Some(_) => {}
                }
                continue;
            }
        }
        if fence.is_none() && l.starts_with("# ") {
            return Some(i);
        }
    }
    None
}

/// Move a file or folder; across drives (where a rename can not) copy it, then remove the
/// source once the whole copy is there.
fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    // never over or into what is there: a rename replaces a file or an empty folder, and the
    // cleanup of a failed copy below would remove it
    if fs::symlink_metadata(to).is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} is there already", to.display()),
        ));
    }
    let moved = if is_real_dir(from) { fs::rename(from, to) } else { rename_new(from, to) };
    match moved {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices || e.raw_os_error() == Some(18) => {
            if let Err(e) = copy_all(from, to) {
                let _ = if is_real_dir(to) { fs::remove_dir_all(to) } else { fs::remove_file(to) };
                return Err(e);
            }
            if is_real_dir(from) { fs::remove_dir_all(from) } else { fs::remove_file(from) }
        }
        r => r,
    }
}

/// A folder that is not a link to one (`remove_dir_all` on a link would fail, `remove_file` is right).
fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else if meta.file_type().is_symlink() {
        // a link is made again as a link (never followed out of an inbox); the source is removed
        // after the copy, so skipping it here would lose it from both places
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(fs::read_link(from)?, to)
        }
        #[cfg(not(unix))]
        {
            Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "a link can not be moved across drives here"))
        }
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

/// Run the render command: `{html}` and `{pdf}` become the quoted paths.
fn run_render(cmd: &str, html: &Path, pdf: &Path) -> Result<(), String> {
    let line = cmd.replace("{html}", &quote_path(html)).replace("{pdf}", &quote_path(pdf));
    let mut cmd = shell(&line);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    // its own process group, so a render that hangs is stopped with everything it started
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.take(64 << 10).read_to_end(&mut buf);
            // lint-allow(drop-call-result): the rest of stderr is read only to keep the pipe from filling; its content is not wanted
            let _ = std::io::copy(e, &mut std::io::sink());
        }
        let _ = tx.send(buf); // a receiver that stopped waiting no longer wants it
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() < RENDER_TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                #[cfg(unix)]
                let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).status();
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("no result after {} s, stopped", RENDER_TIMEOUT.as_secs()));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    // a helper the render left running (`tool &`, a browser zygote) can keep stderr open after
    // the render is done: its message is waited for a moment, not until that helper ends
    // lint-allow(result-to-default): a message still held by a lingering helper is left out, the exit code still counts
    let msg = String::from_utf8_lossy(&rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default()).into_owned();
    if status.success() {
        Ok(())
    } else {
        Err(format!("exit {}: {}", status.code().unwrap_or(-1), util::take_chars(msg.trim(), 300)))
    }
}

/// A path quoted for the shell `shell` starts: POSIX single quotes, or double quotes for
/// cmd.exe (a Windows path cannot hold a `"`, and cmd does not read single quotes).
fn quote_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) { format!("\"{s}\"") } else { util::shell_quote(&s) }
}

fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        // cmd.exe does not read the C-runtime quoting Rust puts around an argument, so the
        // line goes in raw; `/S /C "..."` takes exactly the outer quotes off and keeps the rest
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.arg("/S").arg("/C").raw_arg(format!("\"{line}\""));
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.args(["-c", line]);
        c
    }
}

/// Put the renames into the state files next to the config (choices, names, profiles). Every
/// state file holding document ids must be listed here. Returns a FAILED line for each file that
/// still names the old ids.
fn rename_in_state(cfg_dir: &Path, ids: &BTreeMap<String, String>) -> Vec<String> {
    let mut fails = Vec::new();
    for file in [CHOICES_FILE, NAMES_FILE, PROFILES_FILE] {
        let path = util::join(cfg_dir, file);
        // under the file's lock: the window saving a rename or preset meanwhile keeps its change
        if let Some(fail) = util::locked(&path, || rename_in_file(file, &path, ids)) {
            fails.push(fail);
        }
    }
    fails
}

/// Rename the ids in one state file; Some(why) when it could not be read or written.
fn rename_in_file(file: &str, path: &Path, ids: &BTreeMap<String, String>) -> Option<String> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None, // no ids to rename
        Err(e) => return Some(format!("FAILED: {} not read, renames not put in it: {e}", path.display())),
    };
    let Ok(mut v) = serde_json::from_slice::<Value>(&bytes) else {
        return Some(format!("FAILED: {} not read, renames not put in it", path.display()));
    };
    if replace_ids(file, &mut v, ids) > 0
        && let Err(e) = util::write_atomic(path, util::json_indent1(&v).as_bytes())
    {
        return Some(format!("FAILED: {}: {e}", path.display()));
    }
    None
}

/// Rename document ids where `file` keeps them, and nowhere else: a set called like an old id,
/// a chat id or a display name stays as it is. Returns how many ids changed.
fn replace_ids(file: &str, v: &mut Value, ids: &BTreeMap<String, String>) -> usize {
    #[expect(clippy::needless_pass_by_value, reason = "the callers hand over `get_mut(..)` as it comes")]
    fn list(v: Option<&mut Value>, ids: &BTreeMap<String, String>) -> usize {
        let Some(Value::Array(a)) = v else { return 0 };
        let mut n = 0;
        for x in a {
            if let Value::String(s) = x
                && let Some(new) = ids.get(s.as_str())
            {
                *s = new.clone();
                n += 1;
            }
        }
        n
    }
    let mut n = 0;
    match file {
        // {SET: {"selected": [ids], "known": [ids]}}
        CHOICES_FILE => {
            for rec in v.as_object_mut().into_iter().flat_map(|m| m.values_mut()) {
                n += list(rec.get_mut("selected"), ids) + list(rec.get_mut("known"), ids);
            }
        }
        // {"docs": {id: name}, "sets": {set: name}}
        NAMES_FILE => {
            if let Some(Value::Object(docs)) = v.get_mut("docs") {
                let keys: Vec<String> = docs.keys().filter(|k| ids.contains_key(k.as_str())).cloned().collect();
                for k in keys {
                    if let Some(name) = docs.remove(&k) {
                        docs.insert(ids[&k].clone(), name);
                        n += 1;
                    }
                }
            }
        }
        // {PROFILE: {"presets": {PRESET: {"research": [ids], ...}}}}
        PROFILES_FILE => {
            for profile in v.as_object_mut().into_iter().flat_map(|m| m.values_mut()) {
                if let Some(Value::Object(presets)) = profile.get_mut("presets") {
                    for preset in presets.values_mut() {
                        n += list(preset.get_mut("research"), ids);
                    }
                }
            }
        }
        _ => {}
    }
    n
}

/// One report line to stdout. A closed pipe (`| head`, `>&-`) must not abort the run here: the
/// renames are done by now, and a panic would skip the `after` command and leave the lock behind.
fn say(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// `researcher --retitle [--dry-run]`. Exit 0 = done (or nothing to do), 1 = something failed,
/// 6 = config error or no `[retitle]` section, 11 = another run holds the lock.
pub(crate) fn main(cfg: &Config, cfg_path: &Path, library: &Path, dry: bool) -> i32 {
    let s = match settings(cfg) {
        Ok(Some(s)) => s,
        Ok(None) => {
            println!(
                "RETITLE OFF: no [retitle] section in {}; nothing renamed (see the manual, \"Renaming \
                 documents\")",
                cfg_path.display()
            );
            return 6;
        }
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    // a bad `exclude` must stop the run: read as "nothing excluded" it would rename the very
    // documents the user keeps out of the library
    let exclude: Vec<Glob> = match library::str_list(cfg.get("exclude"), "exclude") {
        Ok(v) => v.iter().map(|p| Glob::new(p)).collect(),
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    let lock = if dry {
        None
    } else {
        match Lock::take() {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                println!("BUSY: another --retitle is running; nothing done");
                return 11;
            }
            // not BUSY: a timer would retry for ever and the real cause would stay hidden
            Err(e) => {
                println!("FAILED: the retitle lock could not be made ({e}); nothing done");
                return 1;
            }
        }
    };
    let ledger = match Ledger::open() {
        Ok(l) => l,
        Err(e) => {
            println!(
                "FAILED: the retitle ledger could not be read ({e}); nothing done, so no file is brought in twice"
            );
            return 1;
        }
    };
    let mut run = Run {
        s: &s,
        lib: library.to_path_buf(),
        dry,
        ledger,
        rep: Report::default(),
        llm_down: false,
        reserved: Vec::new(),
        cfg_path,
        lock: lock.as_ref(),
        ledger_failed: false,
        log_failed: false,
    };
    for ib in &s.inbox {
        run.inbox(ib);
    }
    for f in &s.folders {
        run.folder(f, &exclude);
    }
    if !dry {
        run.save_ledger();
        run.flush_ids();
    }
    let Run { mut rep, .. } = run;
    if rep.config_renamed > 0 {
        rep.lines.push(format!(
            "CONFIG: {} document id(s) renamed in the sets of {}",
            rep.config_renamed,
            cfg_path.display()
        ));
    }
    for l in &rep.lines {
        say(l);
    }
    let changed = rep.changes.len();
    if !dry
        && changed > 0
        && let Some(cmd) = &s.after
    {
        let list = util::join(&usage::data_home(), "retitle-last.json");
        // no list, no `after`: it would read the list of an earlier run
        if let Err(e) = util::write_atomic(&list, util::json_indent1(&Value::Array(rep.changes.clone())).as_bytes()) {
            rep.failed += 1;
            say(&format!("FAILED: after command not run, the list of changes could not be written: {e}"));
        } else {
            match shell(cmd).env("RESEARCHER_RETITLED", &list).status() {
                Ok(st) if st.success() => {}
                Ok(st) => {
                    rep.failed += 1;
                    say(&format!("FAILED: after command exit {}", st.code().unwrap_or(-1)));
                }
                Err(e) => {
                    rep.failed += 1;
                    say(&format!("FAILED: after command: {e}"));
                }
            }
        }
    }
    let verb = if dry { "DRY RUN" } else { "RETITLE DONE" };
    // a dry run counts what it would do; a real run only what got done (a failed move is no change)
    let planned = if dry {
        rep.lines
            .iter()
            .filter(|l| l.starts_with("RENAMED") || l.starts_with("IMPORTED") || l.starts_with("ARCHIVED"))
            .count()
    } else {
        changed
    };
    let failed = if rep.failed > 0 { format!(", {} failed", rep.failed) } else { String::new() };
    if planned == 0 {
        say(&format!("{verb}: nothing to rename{failed}"));
    } else {
        say(&format!("{verb}: {planned} change(s){failed}"));
    }
    i32::from(rep.failed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Settings {
        let cfg: Config = "[retitle]\nstrip = [\"^Deep research:\\\\s*\"]\n".parse().unwrap();
        settings(&cfg).ok().flatten().unwrap_or_else(|| unreachable!())
    }

    #[test]
    fn a_date_is_found_behind_a_year_range() {
        assert_eq!(when(Path::new("/x/covid_2020-2021_review_2026-03-14.md"), "", None), (2026, 3));
    }

    #[test]
    fn rules_make_short_titles() {
        let st = s();
        let (c, r) =
            clean_title(&st, "Deep research: What are the industry-standard game research methodologies, frameworks");
        assert_eq!(r, None);
        assert_eq!(shorten_by_rules(&c, 8), "Industry-standard Game Research Methodologies");
        let (c, _) = clean_title(&st, "Deep research: wireguard");
        assert_eq!(shorten_by_rules(&c, 8), "Wireguard");
        let (c, r) = clean_title(&st, "RTM Audio teardown round 2");
        assert_eq!((shorten_by_rules(&c, 8).as_str(), r), ("RTM Audio Teardown", Some(2)));
        let (c, _) = clean_title(&st, "CPP Windows Audio Drivers Research 2026 10 28");
        assert_eq!(c, "CPP Windows Audio Drivers Research");
        let (c, _) = clean_title(&st, "2026-11-17_deep-research_Topology-optimization-for-structural");
        assert!(!c.contains("2026"), "{c}");
    }

    #[test]
    fn names_follow_the_pattern() {
        let st = s();
        assert_eq!(render_name(&st, "Albert Einstein", 2026, 11, None), "Albert Einstein 2026");
        assert_eq!(render_name(&st, "RTM Audio Teardown", 2026, 11, Some(2)), "RTM Audio Teardown 2026 - Round 2");
        assert_eq!(render_name(&st, "a/b: c?", 2026, 11, None), "a b c 2026");
        assert!(st.keep.is_match("Android Phone Security, November 2026 - Round 2"));
        assert!(st.keep.is_match("3D Voxel Grid Budget for Generative Design in SolidCraft, November 2026"));
        assert!(!st.keep.is_match("2026-11-17_deep-research_Second-round"));
        assert!(!st.keep.is_match("GNOME-Stability-Research"));
        assert!(!st.keep.is_match("CPP-Windows-Audio-Drivers-Research-2026-10-28"));
    }

    #[test]
    fn leading_brackets_do_not_empty_the_cut() {
        let t = shorten_by_rules("[Draft] Kubernetes networking: a deep dive into CNI plugins", 8);
        assert_eq!(t, "Kubernetes Networking");
        assert_eq!(shorten_by_rules("(x) ? one two three four five six seven eight nine ten", 4), "One Two Three Four");
    }

    #[test]
    fn long_names_fit_in_bytes_and_keep_the_year() {
        let st = s();
        let cjk = "研究".repeat(45);
        let name = render_name(&st, &cjk, 2026, 11, Some(3));
        assert!(name.len() <= LONGEST_BYTES, "{} bytes", name.len());
        assert!(name.ends_with(" 2026 - Round 3"), "{name}");
        let long = "word ".repeat(60);
        assert!(render_name(&st, &long, 2026, 11, None).ends_with(" 2026"));
    }

    #[test]
    fn a_folder_moves_whole_by_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::create_dir_all(d.join("a/sub")).unwrap();
        fs::write(d.join("a/sub/f.txt"), "x").unwrap();
        copy_all(&d.join("a"), &d.join("b")).unwrap();
        assert_eq!(fs::read_to_string(d.join("b/sub/f.txt")).unwrap(), "x");
    }

    #[test]
    fn html_title_and_h1_are_set() {
        let out = set_html_title(
            "<title>Deep research: x</title><h1 class=a>Deep research: x</h1><h1>keep</h1>",
            "A & B 2026",
        );
        assert_eq!(out, "<title>A &amp; B 2026</title><h1 class=a>A &amp; B 2026</h1><h1>keep</h1>");
        assert_eq!(set_md_title("intro\n# Old\n# Two", "New"), "intro\n# New\n# Two");
        // behind a byte order mark: that heading, not the next one
        assert_eq!(set_md_title("\u{FEFF}# Old\nx\n# Results", "New"), "\u{FEFF}# New\nx\n# Results");
        // a `# comment` in a code fence is not the heading
        assert_eq!(
            set_md_title("intro\n```bash\n# install deps\n```\n# Old", "New"),
            "intro\n```bash\n# install deps\n```\n# New"
        );
        assert_eq!(set_md_title("```\n# only code\n```", "New"), "```\n# only code\n```");
        assert_eq!(set_md_title("# Old\r\nx\r\n", "New"), "# New\r\nx\r\n");
    }

    #[test]
    fn ids_are_replaced_only_where_ids_live() {
        let ids: BTreeMap<String, String> = [("wireguard".to_string(), "WireGuard 2026".to_string())].into();
        // a set that is called like the old id keeps its name; its lists follow
        let mut c = json!({"wireguard": {"selected": ["wireguard", "x"], "known": ["wireguard"]}});
        assert_eq!(replace_ids("choices.json", &mut c, &ids), 2);
        assert_eq!(c, json!({"wireguard": {"selected": ["WireGuard 2026", "x"], "known": ["WireGuard 2026"]}}));
        // display names: the key under "docs" follows, a set name and a name text do not
        let mut n = json!({"docs": {"wireguard": "wireguard"}, "sets": {"wireguard": "wireguard"}});
        assert_eq!(replace_ids("names.json", &mut n, &ids), 1);
        assert_eq!(n, json!({"docs": {"WireGuard 2026": "wireguard"}, "sets": {"wireguard": "wireguard"}}));
        let mut p = json!({"wireguard": {"presets": {"a": {"research": ["wireguard"], "chats": ["wireguard"]}}}});
        assert_eq!(replace_ids("profiles.json", &mut p, &ids), 1);
        assert_eq!(p["wireguard"]["presets"]["a"], json!({"research": ["WireGuard 2026"], "chats": ["wireguard"]}));
    }

    #[test]
    fn config_folders_stay_inside_the_library() {
        assert_eq!(inside_library("/Research/", "x").unwrap(), "Research");
        assert_eq!(inside_library("a\\b/./c", "x").unwrap(), "a/b/c");
        assert_eq!(inside_library("", "x").unwrap(), "");
        assert!(inside_library("../out", "x").is_err());
        assert!(inside_library("a\\..\\..", "x").is_err());
        assert!(inside_library("C:\\data", "x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_import_is_put_in_place_only_when_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let out = vec![(d.join(".T.part.html"), d.join("T.html")), (d.join(".T.part.pdf"), d.join("T.pdf"))];
        // a render that fails leaves nothing under the new name
        assert!(put_in_place(b"<h1>x</h1>", Some("exit 3"), &out).is_err());
        assert!(!d.join("T.html").exists() && !d.join("T.pdf").exists());
        // a name taken meanwhile is not written over, and the half done rename is taken back
        fs::write(d.join("T.pdf"), "theirs").unwrap();
        assert!(put_in_place(b"<h1>x</h1>", Some("cp {html} {pdf}"), &out).is_err());
        assert!(!d.join("T.html").exists());
        assert_eq!(fs::read_to_string(d.join("T.pdf")).unwrap(), "theirs");
        fs::remove_file(d.join("T.pdf")).unwrap();
        put_in_place(b"<h1>x</h1>", Some("cp {html} {pdf}"), &out).unwrap();
        assert_eq!(fs::read_to_string(d.join("T.pdf")).unwrap(), "<h1>x</h1>");
        assert!(!d.join(".T.part.html").exists() && !d.join(".T.part.pdf").exists());
    }

    #[test]
    fn a_literal_inbox_path_starts_from_its_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("out/report.html");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "x").unwrap();
        let pat = f.to_string_lossy().into_owned();
        assert_eq!(glob_split(&pat), (tmp.path().join("out"), vec!["report.html".to_string()]));
        assert_eq!(fs_glob(&pat), vec![f]);
    }

    #[test]
    fn a_bare_year_in_the_name_dates_the_document() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000); // in 2026
        assert_eq!(when(Path::new("/x/GNOME-Stability-Research-2024.pdf"), "", Some(t)).0, 2024);
        assert_eq!(when(Path::new("/x/GNOME-Stability-Research.pdf"), "", Some(t)).0, 2026);
    }

    #[test]
    fn a_failed_rename_puts_the_document_back() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        for f in ["x.html", "x.pdf", "T.pdf"] {
            fs::write(d.join(f), f).unwrap();
        }
        let pairs = vec![(d.join("x.html"), d.join("T.html")), (d.join("x.pdf"), d.join("T.pdf"))];
        let (failed, _) = rename_all(&pairs).unwrap_err();
        assert_eq!(failed, d.join("x.pdf"));
        assert_eq!(fs::read_to_string(d.join("x.html")).unwrap(), "x.html");
        assert_eq!(fs::read_to_string(d.join("T.pdf")).unwrap(), "T.pdf", "not written over");
        assert!(!d.join("T.html").exists());
    }

    #[test]
    fn a_cut_off_or_thinking_answer_is_no_title() {
        let answer = |content: &str, finish: &str| json!({"choices": [{"message": {"content": content}, "finish_reason": finish}]});
        let cut = answer("<think>\nThe user wants a short title for this. Let me", "length");
        assert!(title_of_answer(&cut, 8).is_err());
        assert!(title_of_answer(&answer("<think>\nThe user wants a short title. Let me", "stop"), 8).is_err());
        assert!(title_of_answer(&answer("???", "stop"), 8).is_err());
        let ok = answer("<think>\nhm\n</think>\n\nWireGuard Setup Notes", "stop");
        assert_eq!(title_of_answer(&ok, 8).unwrap(), "WireGuard Setup Notes");
    }

    #[test]
    fn a_ledger_that_does_not_parse_stops_the_run() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("retitle.json");
        fs::write(&p, "{").unwrap();
        assert!(Ledger::open_at(p.clone()).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "{", "left as it is, not set aside");
        assert!(Ledger::open_at(tmp.path().join("none.json")).is_ok());
    }
}
