// SPDX-License-Identifier: MIT
//! The local, anonymous usage log: one line per load in `<data dir>/researcher/usage.jsonl`.
//!
//! Counts and character sums only: never a title, path, set name or library location.
//! `--usage` prints totals and `--usage-export` writes a file to look at. Records are only sent
//! when the user said yes (`[usage] share = true`, set with `--usage-share on`): `--usage-send`
//! sends the ones not sent yet, and after a load that happens in the background: at most once a
//! day by default, after every load with `[usage] every = "change"`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::text::Texts;
use crate::util;

/// The file `--usage-export` writes is request schema 1; each record inside has its own version.
pub(crate) const EXPORT_SCHEMA: i64 = 1;
/// Record versions: 1 had counts per format (pdf, html, md, txt); 2 adds chats loaded as context
/// to `fmt` and `fmt_chars`, the loaded characters per format; 3 adds `vs_chars`, the same
/// characters per format the user would otherwise have read (see `before`). All are read and sent.
const RECORD_VERSION: i64 = 3;
fn known_version(r: &Value) -> bool {
    r.is_object() && matches!(r.get("v").and_then(Value::as_i64), Some(1..=RECORD_VERSION))
}
/// Reading the converted text instead of the original costs fewer tokens: measured with
/// `count_tokens` on 85 reports (README, "What it saves"), raw HTML = 1.73x its text and a PDF
/// read as a document = 2.2x. So per converted character HTML saves 0.73 and PDF 1.2 (markdown,
/// text and chats are read as they are). Keep these equal to `SAVED_PER_CHAR` in worker/src/index.js.
const SAVED_PER_CHAR: [(&str, f64); 2] = [("html", 0.73), ("pdf", 1.2)];
/// The request shape `--usage-send` posts: the records plus `seq`, their line number in the log.
pub(crate) const SEND_SCHEMA: i64 = 2;
/// The project's receiver (worker/ in the repo); `[usage] url` points elsewhere.
const DEFAULT_URL: &str = "https://the-researcher-usage.ludalunizz.workers.dev/v1/usage";
/// Records per request (the receiver takes up to 200).
const SEND_BATCH: usize = 200;
const SEND_TIMEOUT: Duration = Duration::from_secs(15);
const USAGE_KINDS: [&str; 4] = ["pdf", "html", "md", "txt"];
/// What a record counts per format: the four file formats and chats loaded as context.
const FORMS: [&str; 5] = ["pdf", "html", "md", "txt", "chat"];
/// ~2.4 characters per token, measured with `count_tokens` (see README). Sent as `tk`: keep equal
/// to `TK` in worker/src/validate.js, which refuses any other value (and the refused records are
/// dropped).
pub(crate) const CHARS_PER_K: usize = 2400;

pub(crate) fn data_home() -> PathBuf {
    let base = util::xdg_override("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| util::expanduser("~/.local/share"));
    util::join(&base, crate::APP)
}

pub(crate) fn usage_file() -> PathBuf {
    util::join(&data_home(), "usage.jsonl")
}

pub(crate) fn sent_file() -> PathBuf {
    util::join(&data_home(), "usage-sent")
}

/// When the last send went through (unix seconds): the once-a-day clock.
fn last_send_file() -> PathBuf {
    util::join(&data_home(), "usage-last-send")
}

/// How often a load sends in the background (`--usage-send` always sends at once).
const SEND_EVERY_SECS: u64 = 24 * 3600;

/// The log is rotated once it is bigger than this (about 4,000 loads): the file becomes
/// `usage.jsonl.1`, the one generation before it is dropped.
const LOG_MAX_BYTES: u64 = 2_000_000;

fn old_log_file() -> PathBuf {
    util::with_suffix(&usage_file(), ".1")
}

/// How many lines were rotated away so far. A record's `seq` is this plus its line number in the
/// log, so it stays the same when the file is rotated (and a record sent twice is stored once).
fn base_file() -> PathBuf {
    util::join(&data_home(), "usage-base")
}

fn base() -> usize {
    read_count(&base_file())
}

/// The `seq` of the last record sent (0 = none yet).
fn sent_mark() -> usize {
    read_count(&sent_file())
}

/// The number in a one-number state file; 0 when there is none.
fn read_count(path: &Path) -> usize {
    // lint-allow(result-to-default): a count file that is missing or not a number counts as zero
    fs::read_to_string(path).ok().and_then(|s| util::py_strip(&s).parse::<usize>().ok()).unwrap_or(0)
}

/// Start a new log when this one is big. With sharing on, only when every record in it was sent
/// (the sender then starts from the next one); otherwise nothing leaves the log unsent.
fn rotate_if_big(sharing_on: bool) {
    // best effort: a log that can't be rotated now is tried again on the next load
    let _ = (|| -> std::io::Result<()> {
        if fs::metadata(usage_file())?.len() <= LOG_MAX_BYTES {
            return Ok(());
        }
        if sharing_on {
            // the last record that can be sent: a cut-off or unknown last line is never sent, so
            // it must not keep the log from rotating
            let text = fs::read_to_string(usage_file())?;
            let last = text
                .lines()
                .enumerate()
                .filter(|(_, l)| serde_json::from_str::<Value>(l).is_ok_and(|r| known_version(&r)))
                .last()
                .map_or(0, |(i, _)| i + 1);
            if sent_mark() < base() + last {
                return Ok(());
            }
        }
        let base_now = base();
        fs::rename(usage_file(), old_log_file())?;
        // counted after the move: a load that wrote a line meanwhile is in the moved file too
        let lines = fs::read_to_string(old_log_file())?.lines().count();
        util::write_atomic(&base_file(), format!("{}\n", base_now + lines).as_bytes())
    })();
}

fn usage_table(cfg: &toml::Table) -> Option<&toml::Table> {
    cfg.get("usage").and_then(toml::Value::as_table)
}

/// False only with `[usage] log = false` in the config.
pub(crate) fn enabled(cfg: &toml::Table) -> bool {
    usage_table(cfg).and_then(|t| t.get("log")) != Some(&toml::Value::Boolean(false))
}

/// The user's answer to "share the anonymous usage counts?": `[usage] share = true/false`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Share {
    On,
    Off,
    Undecided,
}

impl Share {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Share::On => "on",
            Share::Off => "off",
            Share::Undecided => "not decided",
        }
    }
}

pub(crate) fn share(cfg: &toml::Table) -> Share {
    match usage_table(cfg).and_then(|t| t.get("share")) {
        Some(toml::Value::Boolean(true)) => Share::On,
        Some(toml::Value::Boolean(false)) => Share::Off,
        _ => Share::Undecided,
    }
}

/// How often the background send runs: `[usage] every = "day"` (the default, at most once in
/// 24 hours; the records wait in the log until then) or `"change"` (after every load).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Every {
    Day,
    Change,
}

pub(crate) fn every(cfg: &toml::Table) -> Every {
    match usage_table(cfg).and_then(|t| t.get("every")).and_then(toml::Value::as_str) {
        Some("change") => Every::Change,
        _ => Every::Day,
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Is a background send due? Always with `every = "change"`; once a day otherwise (a missing or
/// unreadable clock, or one in the future, counts as due).
fn send_due(cfg: &toml::Table) -> bool {
    if every(cfg) == Every::Change {
        return true;
    }
    // lint-allow(swallowed-error): a missing or broken send time means a send is due
    let last = fs::read_to_string(last_send_file()).ok().and_then(|s| util::py_strip(&s).parse::<u64>().ok());
    match last {
        Some(t) => {
            let now = now_secs();
            t > now || now - t >= SEND_EVERY_SECS
        }
        None => true,
    }
}

/// Start the once-a-day clock again: called after a send that went through.
pub(crate) fn mark_sent_now() {
    // best effort: if the clock can't be written, the next load just sends once more
    let _ = util::private_dir(&data_home())
        .and_then(|()| util::write_atomic(&last_send_file(), format!("{}\n", now_secs()).as_bytes()));
}

/// How the user read research before the researcher: `[usage] before = "pdf"` or `"html"`.
/// A document that exists in that format is counted against it; any other document (and every
/// document when `before` is not set) against the format of the file loaded, the one copy kept.
pub(crate) fn before(cfg: &toml::Table) -> Option<&'static str> {
    match usage_table(cfg).and_then(|t| t.get("before")).and_then(toml::Value::as_str) {
        Some("pdf") => Some("pdf"),
        Some("html") => Some("html"),
        _ => None,
    }
}

/// The same document in another format: `path` with its extension swapped (`x.html` -> `x.pdf`).
fn has_twin(path: &Path, form: &str) -> bool {
    let exts: &[&str] = match form {
        "pdf" => &[".pdf", ".PDF"],
        "html" => &[".html", ".htm", ".HTML", ".HTM"],
        _ => return false,
    };
    exts.iter().any(|e| fs::metadata(path.with_extension(e.trim_start_matches('.'))).is_ok_and(|m| m.is_file()))
}

/// What a document loaded from `path` is counted against: see `before`.
fn counted_as(path: &Path, before: Option<&'static str>) -> &'static str {
    let loaded = format_of(path);
    match before {
        Some(b) if b != loaded && has_twin(path, b) => b,
        _ => loaded,
    }
}

/// Where records are sent: `[usage] url`, or the project's receiver.
pub(crate) fn url(cfg: &toml::Table) -> String {
    usage_table(cfg)
        .and_then(|t| t.get("url"))
        .and_then(toml::Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_URL)
        .to_string()
}

/// 16 lower-case hex characters: the only id the receiver takes.
fn valid_id(v: &str) -> bool {
    v.len() == 16 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A random id for this install, made on first use; delete the file to start a new one.
fn install_id() -> std::io::Result<String> {
    let path = util::join(&data_home(), "usage-id");
    if let Ok(s) = fs::read_to_string(&path) {
        let v = util::py_strip(&s);
        if valid_id(v) {
            return Ok(v.to_string());
        }
    }
    let mut bytes = [0u8; 8];
    // lint-allow(flattened-error): the error type is a message shown to the user as one line
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    let val = bytes.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    util::private_dir(&data_home())?;
    // made only if no other load made it first (two loads at once on first use): then use theirs
    let tmp = util::with_suffix(&path, &format!(".{}.tmp", std::process::id()));
    fs::write(&tmp, format!("{val}\n"))?;
    let made = fs::hard_link(&tmp, &path);
    util::remove_noted(&tmp);
    match made {
        Ok(()) => Ok(val),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match fs::read_to_string(&path) {
            // made by another load just now: use theirs
            Ok(s) if valid_id(util::py_strip(&s)) => Ok(util::py_strip(&s).to_string()),
            // a broken id file (the receiver would refuse every record of it): replace it
            _ => util::write_atomic(&path, format!("{val}\n").as_bytes()).map(|()| val),
        },
        // no hard links here (some network or FAT drives): write it as before
        Err(_) => util::write_atomic(&path, format!("{val}\n").as_bytes()).map(|()| val),
    }
}

fn format_of(path: &Path) -> &'static str {
    let ext = util::ext_lower(path);
    let ext = ext.trim_start_matches('.');
    if ext == "htm" {
        return "html";
    }
    USAGE_KINDS.iter().find(|k| **k == ext).copied().unwrap_or("txt")
}

/// One load as numbers. Characters, not tokens: the reader applies its own ratio.
/// `vs`: characters per format counted against (None = the same as loaded).
fn build(
    counts: &BTreeMap<&str, (usize, usize)>,
    vs: Option<&BTreeMap<&str, usize>>,
    src_bytes: u64,
    raw: usize,
    lib: (usize, usize),
) -> std::io::Result<Value> {
    let get = |k: &str| counts.get(k).copied().unwrap_or((0, 0));
    let fmt: BTreeMap<&str, usize> = FORMS.iter().map(|k| (*k, get(k).0)).collect();
    let fmt_chars: BTreeMap<&str, usize> = FORMS.iter().map(|k| (*k, get(k).1)).collect();
    let vs_chars: BTreeMap<&str, usize> = match vs {
        Some(v) => FORMS.iter().map(|k| (*k, v.get(k).copied().unwrap_or(0))).collect(),
        None => fmt_chars.clone(),
    };
    Ok(json!({
        "v": RECORD_VERSION,
        "day": jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string(),
        "id": install_id()?,
        "docs": fmt.values().sum::<usize>(),
        "fmt": fmt,
        "fmt_chars": fmt_chars,
        "vs_chars": vs_chars,
        "src_bytes": src_bytes,
        "raw": raw,
        "chars": fmt_chars.values().sum::<usize>(),
        "lib_docs": lib.0,
        "lib_chars": lib.1,
        "tk": CHARS_PER_K,
    }))
}

/// The record of one library load; `before` = `[usage] before` (see `before`).
///
/// # Errors
/// The I/O error when the record can not be serialised for the log.
pub(crate) fn record(
    docs: &[String],
    texts: &mut Texts,
    paths: &BTreeMap<String, PathBuf>,
    before: Option<&'static str>,
) -> std::io::Result<Value> {
    let (counts, vs, src_bytes) = tally(docs, texts, paths, before);
    build(&counts, Some(&vs), src_bytes, docs.iter().map(|d| texts.raw_chars(d)).sum(), lib_size(texts, paths))
}

/// (documents, characters) of the library, counting only documents whose text is at hand: a load
/// without the window must not wait while every other document is converted just for this number.
/// The loaded documents are always among them.
fn lib_size(texts: &Texts, paths: &BTreeMap<String, PathBuf>) -> (usize, usize) {
    let lens: Vec<usize> = paths.keys().filter_map(|d| texts.len_if_stored(d)).collect();
    (lens.len(), lens.iter().sum())
}

/// (documents, characters) per format.
type PerFormat = BTreeMap<&'static str, (usize, usize)>;

/// The numbers of a library load: (documents, characters) per format, the characters per format
/// counted against (see `counted_as`) and the bytes of the sources. A source that is gone by now
/// (renamed or deleted while the load ran, by `--retitle` on a timer say) adds 0 bytes: its text
/// was loaded, so the load is still logged and counted.
fn tally(
    docs: &[String],
    texts: &mut Texts,
    paths: &BTreeMap<String, PathBuf>,
    before: Option<&'static str>,
) -> (PerFormat, BTreeMap<&'static str, usize>, u64) {
    let mut counts = PerFormat::new();
    let mut vs: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut src_bytes = 0u64;
    for d in docs {
        let n = texts.len(d);
        let c = counts.entry(format_of(&paths[d])).or_default();
        c.0 += 1;
        c.1 += n;
        *vs.entry(counted_as(&paths[d], before)).or_default() += n;
        // lint-allow(result-to-default): a source that cannot be stat'ed counts zero bytes in the usage record
        src_bytes += fs::metadata(&paths[d]).map_or(0, |m| m.len());
    }
    (counts, vs, src_bytes)
}

/// The record of earlier Claude Code chats loaded as context: `chats` = (characters, transcript
/// bytes) of each chat loaded; `lib` = (chats, characters) of every chat up to the newest one picked.
/// A chat is read as it is written, so nothing is squeezed (raw = chars).
///
/// # Errors
/// The I/O error when the record can not be serialised for the log.
pub(crate) fn chat_record(chats: &[(usize, u64)], lib: (usize, usize)) -> std::io::Result<Value> {
    let total: usize = chats.iter().map(|c| c.0).sum();
    let counts = BTreeMap::from([("chat", (chats.len(), total))]);
    build(&counts, None, chats.iter().map(|c| c.1).sum(), total, lib)
}

/// Log the record of a finished load and, when the user said yes, send it in the background.
/// Returns the one line to print when sharing is not decided yet. Never breaks a load.
pub(crate) fn finish(cfg: &toml::Table, cfg_path: &Path, rec: &Value) -> Option<&'static str> {
    rotate_if_big(matches!(share(cfg), Share::On));
    log(rec);
    match share(cfg) {
        Share::On => {
            if send_due(cfg) {
                send_in_background(cfg_path);
            }
            None
        }
        Share::Off => None,
        Share::Undecided => Some("USAGE SHARING: not decided (researcher --usage-share on|off)"),
    }
}

/// A new log after the old one was deleted (a rotated log moves `base` along itself) starts at
/// line 1 again. Its records must not get the `seq` numbers of records already sent: the sender
/// would take them for sent and skip them once the new log is as long as the old mark. So the
/// new log goes on after the last record sent.
fn continue_after_sent() {
    let sent = sent_mark();
    if sent > base() {
        // lint-allow(drop-call-result): the number is best effort: without it new records are still logged, only numbered from 1
        let _ = util::write_atomic(&base_file(), format!("{sent}\n").as_bytes());
    }
}

/// Append one record. A failure here must never break a load.
fn log(rec: &Value) {
    let _ = (|| -> std::io::Result<()> {
        util::private_dir(&data_home())?;
        if fs::symlink_metadata(usage_file()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            continue_after_sent();
        }
        let mut f = fs::OpenOptions::new().create(true).append(true).open(usage_file())?;
        // one write call, so two loads finishing together never split a line
        f.write_all(format!("{}\n", util::sorted(rec)).as_bytes())
    })();
}

/// Records from the log (and the one rotated log before it); lines that are not this schema are
/// skipped.
pub(crate) fn read() -> Vec<Value> {
    // lint-allow(result-to-default): a missing old log means there are no older records
    let mut text = fs::read_to_string(old_log_file()).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    // the log may be gone while the rotated one is there: that one still counts
    // lint-allow(result-to-default): a missing log means there are no records yet
    text.push_str(&fs::read_to_string(usage_file()).unwrap_or_default());
    text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(known_version).collect()
}

fn num(r: &Value, k: &str) -> f64 {
    r.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

#[derive(Debug, Default)]
pub(crate) struct Summary {
    pub loads: usize,
    pub docs: f64,
    pub raw: f64,
    pub chars: f64,
    pub squeezed: f64,
    pub unticked: f64,
    pub tokens: f64,
    pub tokens_squeezed: f64,
    /// reading text instead of the HTML/PDF originals (records that say their formats only)
    pub tokens_converted: f64,
    /// how many records say their formats (version 2 or later)
    pub loads_with_formats: usize,
    pub tokens_unticked: f64,
}

/// Totals over records. Characters are summed; tokens use each record's own ratio.
pub(crate) fn summary(recs: &[Value]) -> Summary {
    let tok = |chars: f64, r: &Value| {
        let tk = num(r, "tk");
        chars / if tk == 0.0 { CHARS_PER_K as f64 } else { tk } * 1000.0
    };
    let mut t = Summary { loads: recs.len(), ..Summary::default() };
    for r in recs {
        let (raw, chars, lib) = (num(r, "raw"), num(r, "chars"), num(r, "lib_chars"));
        t.docs += num(r, "docs");
        t.raw += raw;
        t.chars += chars;
        t.unticked += (lib - chars).max(0.0);
        t.tokens += tok(chars, r);
        t.tokens_squeezed += tok(raw - chars, r);
        t.tokens_unticked += tok((lib - chars).max(0.0), r);
        // counted against what the user read before (version 3), else the loaded format
        let fc = r.get("vs_chars").or_else(|| r.get("fmt_chars")).and_then(Value::as_object);
        if let Some(fc) = fc {
            t.loads_with_formats += 1;
            let saved: f64 =
                SAVED_PER_CHAR.iter().map(|(k, per)| per * fc.get(*k).and_then(Value::as_f64).unwrap_or(0.0)).sum();
            t.tokens_converted += tok(saved, r);
        }
    }
    t.squeezed = t.raw - t.chars;
    t
}

pub(crate) fn report(recs: &[Value]) -> String {
    if recs.is_empty() {
        return "no usage recorded yet (a log line is written after every load)".into();
    }
    let t = summary(recs);
    let n = t.loads as f64;
    let mut days: Vec<&str> = recs.iter().map(|r| r.get("day").and_then(Value::as_str).unwrap_or("")).collect();
    days.sort_unstable();
    days.dedup();
    let pct = if t.raw == 0.0 { 0.0 } else { (100.0 * t.squeezed / t.raw).floor() };
    [
        format!("usage log: {}", usage_file().display()),
        format!(
            "{} loads on {} days ({} to {}), {} documents loaded",
            t.loads,
            days.len(),
            days[0],
            days[days.len() - 1],
            t.docs as i64
        ),
        format!(
            "loaded:        {:>10} chars  (~{:.0}k tokens, {:.1}k per load)",
            t.chars as i64,
            t.tokens / 1000.0,
            t.tokens / n / 1000.0
        ),
        format!(
            "squeezed away: {:>10} chars  (~{:.0}k tokens, {}% of the converted text)",
            t.squeezed as i64,
            t.tokens_squeezed / 1000.0,
            pct as i64
        ),
        format!(
            "converted:     ~{:.0}k tokens saved by reading text instead of the HTML/PDF originals (counted against [usage] before where set; from measured ratios, {} of {} loads say their formats)",
            t.tokens_converted / 1000.0,
            t.loads_with_formats,
            t.loads
        ),
        format!(
            "left unticked: {:>10} chars  (~{:.0}k tokens, against loading the whole library every time: a ceiling, not a measurement)",
            t.unticked as i64,
            t.tokens_unticked / 1000.0
        ),
        "tokens are estimates from characters, not counted by a tokenizer".into(),
    ]
    .join("\n")
}

/// The records not sent yet, oldest first, each with `seq` = its line number in the log. The
/// line number is what tells two identical loads on one day apart, and it stays the same when a
/// record is sent again, so a resend is stored once.
pub(crate) fn pending() -> Vec<Value> {
    let Ok(text) = fs::read_to_string(usage_file()) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    let base = base();
    let mut done = sent_mark().saturating_sub(base);
    if done > lines.len() {
        done = 0; // the log was cut: start again
    }
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(done) {
        // lint-allow(swallowed-error): a line that is not a record is skipped, as the doc comment says
        let Ok(mut rec) = serde_json::from_str::<Value>(line) else { continue };
        if known_version(&rec) {
            rec["seq"] = json!(base + i + 1);
            out.push(util::sorted(&rec));
        }
    }
    out
}

/// The body `--usage-send` posts for these records.
pub(crate) fn payload(recs: &[Value]) -> Value {
    util::sorted(&json!({"schema": SEND_SCHEMA, "loads": recs}))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sent {
    /// records the receiver took (new or already there)
    pub taken: usize,
    /// of those, rows it did not have yet
    pub new: u64,
    /// records it refused (they are skipped, so one bad line can never block the rest)
    pub refused: usize,
}

/// Why a send stopped.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SendFailure {
    /// No answer from the receiver (network, TLS, timeout).
    #[error("{0}")]
    Network(#[from] ureq::Error),
    /// The receiver answered with something other than "taken".
    #[error("HTTP {status}: {why}")]
    Refused { status: u16, why: String },
}

/// A failed send: what went through before it stopped, and why it stopped.
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub(crate) struct SendError {
    pub done: Sent,
    #[source]
    pub cause: SendFailure,
}

/// One POST: (HTTP status, body), or an error when there was no answer.
fn post(url: &str, body: &str) -> Result<(u16, String), ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(SEND_TIMEOUT))
        .http_status_as_error(false)
        .user_agent(format!("the-researcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut resp = agent.post(url).header("content-type", "application/json").send(body)?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string()?;
    Ok((status, text))
}

/// Send the records in batches. After each batch the sent marker moves on, so a failure later
/// on never sends the earlier batches twice (and if it did, the receiver stores them once).
///
/// # Errors
/// [`SendError`] carries the part that went through before the receiver or the network failed.
pub(crate) fn send(url: &str, recs: &[Value]) -> Result<Sent, SendError> {
    let mut done = Sent::default();
    for batch in recs.chunks(SEND_BATCH) {
        let mut left: Vec<&Value> = batch.iter().collect();
        // counted only once the batch went through: a batch that fails is sent whole next time
        // (its marker did not move), refused records included, so they still wait in the queue
        let mut refused = 0;
        while !left.is_empty() {
            let body = payload(&left.iter().map(|v| (*v).clone()).collect::<Vec<_>>()).to_string();
            let (status, text) = post(url, &body)
                .map_err(|e| SendError { done: std::mem::take(&mut done), cause: SendFailure::Network(e) })?;
            // lint-allow(result-to-default): a reply that is not JSON counts as refused, handled by the status check below
            let reply: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if status == 200 && reply.get("ok") == Some(&Value::Bool(true)) {
                done.taken += left.len();
                done.new += reply.get("new").and_then(Value::as_u64).unwrap_or(0);
                break;
            }
            let err = reply.get("error").and_then(Value::as_str).unwrap_or("").to_string();
            // `bad` lists every record the receiver refused (an older receiver only names the
            // first, "record N: ..."): skip those, send the rest
            let mut bad: Vec<usize> = reply
                .get("bad")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_u64).filter_map(|n| usize::try_from(n).ok()).collect())
                .unwrap_or_default();
            if bad.is_empty()
                && let Some(n) =
                    err.strip_prefix("record ").and_then(|r| r.split(':').next()).and_then(|n| n.parse::<usize>().ok())
            {
                bad.push(n);
            }
            bad.sort_unstable();
            bad.dedup();
            bad.retain(|n| *n < left.len());
            match status {
                400 if !bad.is_empty() => {
                    for n in bad.iter().rev() {
                        left.remove(*n);
                    }
                    refused += bad.len();
                }
                _ => {
                    let why = if err.is_empty() { util::py_strip(&text).chars().take(200).collect() } else { err };
                    return Err(SendError { done, cause: SendFailure::Refused { status, why } });
                }
            }
        }
        done.refused += refused;
        if let Some(last) = batch.last().and_then(|r| r.get("seq")).and_then(Value::as_u64) {
            // best effort by design: if the marker can't be written the batch is sent again next
            // time, and the receiver stores a record once
            let _ = util::private_dir(&data_home())
                .and_then(|()| util::write_atomic(&sent_file(), format!("{last}\n").as_bytes()));
        }
    }
    Ok(done)
}

/// Start `researcher --usage-send` on its own and return at once: a load never waits on the
/// network, and the sender outlives the load (its own process group on Unix).
fn send_in_background(cfg_path: &Path) {
    // lint-allow(swallowed-error): without its own path the sender cannot start; the next load tries again
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--usage-send", "--config"])
        .arg(cfg_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        // DETACHED_PROCESS alone: no console is made, and CREATE_NO_WINDOW is ignored beside it
        cmd.creation_flags(DETACHED_PROCESS);
    }
    let _ = cmd.spawn(); // a sender that can't start leaves the records queued for the next load
}

/// The last line of `--usage`: is anything sent, and how much is waiting.
pub(crate) fn share_line(share: Share, every: Every, waiting: usize) -> String {
    match share {
        Share::On => {
            let when = match every {
                Every::Day => "once a day",
                Every::Change => "after every load",
            };
            format!(
                "sharing: on ({when}), {waiting} records waiting to be sent (researcher --usage-send sends them now)"
            )
        }
        Share::Off => "sharing: off, nothing is sent (researcher --usage-share on|off)".into(),
        Share::Undecided => "sharing: not decided, nothing is sent (researcher --usage-share on|off)".into(),
    }
}

/// Write the records as one JSON file to look at. Returns how many.
///
/// # Errors
/// The I/O error when the file can not be read or written.
pub(crate) fn export(path: &Path) -> std::io::Result<usize> {
    let recs = read();
    let body = util::json_indent1(&util::sorted(&json!({"schema": EXPORT_SCHEMA, "loads": recs})));
    fs::write(path, format!("{body}\n"))?;
    Ok(recs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_math() {
        let recs = vec![
            json!({"v": 1, "docs": 2, "raw": 4600, "chars": 2300, "lib_chars": 23000, "tk": 2300}),
            json!({"v": 1, "docs": 1, "raw": 1000, "chars": 1000, "lib_chars": 1000, "tk": 2300}),
        ];
        let t = summary(&recs);
        assert_eq!(t.squeezed, 2300.0);
        assert_eq!(t.unticked, 20700.0);
        assert!((t.tokens_squeezed - 1000.0).abs() < 1e-9);
        assert!((t.tokens_unticked - 9000.0).abs() < 1e-9);
    }

    #[test]
    fn summary_counts_against_before() {
        // 1000 chars loaded from HTML; version 3 says they count against PDF
        let rec = |v: i64| {
            json!({"v": v, "docs": 1, "raw": 1000, "chars": 1000, "lib_chars": 1000, "tk": 1000,
                   "fmt_chars": {"chat": 0, "html": 1000, "md": 0, "pdf": 0, "txt": 0},
                   "vs_chars": {"chat": 0, "html": 0, "md": 0, "pdf": 1000, "txt": 0}})
        };
        assert!((summary(&[rec(3)]).tokens_converted - 1200.0).abs() < 1e-9);
        let mut v2 = rec(2);
        v2.as_object_mut().unwrap().remove("vs_chars");
        assert!((summary(&[v2]).tokens_converted - 730.0).abs() < 1e-9);
    }

    #[test]
    fn counted_against_before() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let p = |n: &str| dir.join(n);
        for n in ["both.html", "both.pdf", "only.html", "notes.md", "notes.PDF", "paper.pdf"] {
            fs::write(p(n), "x").unwrap();
        }
        assert_eq!(counted_as(&p("both.html"), Some("pdf")), "pdf");
        assert_eq!(counted_as(&p("both.html"), None), "html"); // nothing set: the loaded format
        assert_eq!(counted_as(&p("only.html"), Some("pdf")), "html"); // one copy: that one
        assert_eq!(counted_as(&p("notes.md"), Some("pdf")), "pdf");
        assert_eq!(counted_as(&p("notes.md"), Some("html")), "md");
        assert_eq!(counted_as(&p("paper.pdf"), Some("html")), "pdf");
    }

    #[test]
    fn a_source_gone_during_the_load_is_still_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let (lib, store) = (tmp.path().join("lib"), tmp.path().join("store"));
        fs::create_dir_all(&lib).unwrap();
        fs::create_dir_all(&store).unwrap();
        fs::write(lib.join("a.md"), "alpha text").unwrap();
        fs::write(lib.join("b.md"), "beta").unwrap();
        let paths: BTreeMap<String, PathBuf> =
            [("a".to_string(), lib.join("a.md")), ("b".to_string(), lib.join("b.md"))].into();
        let docs = vec!["a".to_string(), "b".to_string()];
        let mut texts = Texts::new(&paths, &store);
        let chars: usize = docs.iter().map(|d| texts.len(d)).sum(); // read while loading
        assert!(chars > 0);
        fs::remove_file(lib.join("a.md")).unwrap(); // renamed away before the record is made
        let (counts, vs, bytes) = tally(&docs, &mut texts, &paths, None);
        assert_eq!(counts["md"], (2, chars));
        assert_eq!(vs["md"], chars);
        assert_eq!(bytes, 4); // b.md only
    }

    #[test]
    fn saved_per_char_matches_the_worker() {
        let js = include_str!("../worker/src/index.js");
        let line = js.lines().find(|l| l.contains("const SAVED_PER_CHAR =")).unwrap();
        let body = line.split_once('{').unwrap().1.split_once('}').unwrap().0;
        let worker: Vec<(&str, f64)> = body
            .split(',')
            .map(|kv| {
                let (k, v) = kv.split_once(':').unwrap();
                (k.trim(), v.trim().parse().unwrap())
            })
            .collect();
        assert_eq!(worker, SAVED_PER_CHAR);
    }

    #[test]
    fn the_library_size_converts_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let (lib, store) = (tmp.path().join("lib"), tmp.path().join("store"));
        fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("a.md"), "alpha").unwrap();
        fs::write(lib.join("b.md"), "beta").unwrap();
        let paths: BTreeMap<String, PathBuf> =
            [("a".to_string(), lib.join("a.md")), ("b".to_string(), lib.join("b.md"))].into();
        let mut texts = Texts::new(&paths, &store);
        assert!(texts.has("a")); // the one document loaded
        assert_eq!(lib_size(&texts, &paths), (1, 5));
        texts.flush();
        assert_eq!(fs::read_dir(&store).unwrap().count(), 2); // a's copy and the index, no copy of b
    }

    #[test]
    fn chars_per_k_matches_the_worker() {
        let js = include_str!("../worker/src/validate.js");
        assert!(js.contains(&format!("export const TK = {CHARS_PER_K};")));
    }

    #[test]
    fn the_current_record_version_is_read() {
        assert!(known_version(&json!({ "v": RECORD_VERSION })));
        assert!(!known_version(&json!({ "v": RECORD_VERSION + 1 })));
    }

    #[test]
    fn formats() {
        assert_eq!(format_of(Path::new("/a/x.HTM")), "html");
        assert_eq!(format_of(Path::new("/a/x.pdf")), "pdf");
        assert_eq!(format_of(Path::new("/a/x.weird")), "txt");
    }
}
