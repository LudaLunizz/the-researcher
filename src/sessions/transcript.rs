// SPDX-License-Identifier: MIT
//! Reading a chat transcript: names, prompts, session info and the text of a chat.

use std::path::Path;

use super::{NAME_MAX, SESSION_LOAD_MAX, local_time, rec_name};
use crate::util::{self, chars, py_strip};
use regex::Regex;
use serde_json::{Map, Value};
use std::fs;
use std::io::BufRead;
use std::sync::LazyLock;

pub(super) static WS_RUN: LazyLock<Regex> = LazyLock::new(|| util::regex(r"[\s\x1c-\x1f]+"));

pub(super) fn clean_name(text: &str) -> String {
    let t = WS_RUN.replace_all(text, " ");
    let t = py_strip(&t);
    if chars(t) <= NAME_MAX {
        t.to_string()
    } else {
        format!("{}…", util::py_rstrip(util::take_chars(t, NAME_MAX - 1)))
    }
}

/// The plain text of a message: a string, or the text blocks of a list (tools skipped).
pub(super) fn block_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .map(|b| b.get("text").and_then(Value::as_str).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The top-level keys the chat code reads; the rest of an entry (tool output, usage, metadata)
/// is dropped as the line is read, so a big transcript never sits in memory whole.
const KEEP: [&str; 11] = [
    "type",
    "customTitle",
    "aiTitle",
    "isMeta",
    "isCompactSummary",
    "isVisibleInTranscriptOnly",
    "isSidechain",
    "attachment",
    "message",
    "cwd",
    "timestamp",
];

/// Entries of a session .jsonl, read line by line; broken lines are skipped. Err: the file could
/// not be read (not the same as a chat with nothing in it).
pub(super) fn read_transcript(path: &Path) -> std::io::Result<Vec<Map<String, Value>>> {
    let mut r = std::io::BufReader::new(fs::File::open(path)?);
    let (mut out, mut line) = (Vec::new(), Vec::new());
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line)? == 0 {
            return Ok(out);
        }
        // lint-allow(swallowed-error): a broken line (a crash mid-write) is skipped, the rest is read
        let Ok(Value::Object(mut m)) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&line)) else { continue };
        m.retain(|k, _| KEEP.contains(&k.as_str()));
        if let Some(Value::Array(blocks)) = m.get_mut("message").and_then(|v| v.get_mut("content")) {
            blocks.retain(|b| b.get("type").and_then(Value::as_str) == Some("text")); // images, tool results
        }
        if m.get("attachment").and_then(|a| a.get("type")).and_then(Value::as_str) != Some("queued_command") {
            m.remove("attachment"); // attached files: only a queued prompt is read
        }
        out.push(m);
    }
}

pub(super) fn s<'a>(e: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    e.get(k).and_then(Value::as_str)
}

pub(super) fn message_text(e: &Map<String, Value>) -> String {
    block_text(e.get("message").and_then(Value::as_object).and_then(|m| m.get("content")))
}

pub(super) static PASTE_TAG: LazyLock<Regex> = LazyLock::new(|| util::regex(r"</?pasted_content[^>]*>"));

/// The tags Claude Code wraps its own text in when it stores it as a user turn (slash commands,
/// `!` shell lines and their output, background-task notices). A prompt that only starts with
/// `<` (pasted HTML or XML, a log line) is the user's own and stays.
pub(super) static TOOL_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    util::regex(
        r"^<(command-|local-command-|bash-|task-notification|system-reminder|user-memory-input|user-prompt-submit-hook)",
    )
});

static COMMAND_NAME: LazyLock<Regex> = LazyLock::new(|| util::regex(r"(?s)<command-name>(.*?)</command-name>"));
static COMMAND_ARGS: LazyLock<Regex> = LazyLock::new(|| util::regex(r"(?s)<command-args>(.*?)</command-args>"));

/// Claude Code's own line when the user pressed Esc: not a prompt.
static INTERRUPTED: LazyLock<Regex> = LazyLock::new(|| util::regex(r"^\[Request interrupted by user"));

/// The user's own prompt of an entry, or "" (tool results, meta and system text, commands
/// without arguments).
pub(super) fn real_prompt(e: &Map<String, Value>) -> String {
    if util::truthy_json(e.get("isSidechain")) {
        return String::new(); // an old transcript's sub-agent turn: Claude's prompt for it
    }
    let raw = match s(e, "type") {
        Some("user") => {
            if ["isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"].iter().any(|k| util::truthy_json(e.get(*k)))
            {
                return String::new(); // a compaction summary is Claude Code's text, not the user's
            }
            message_text(e)
        }
        // a prompt typed while Claude was busy is stored only as a queued command
        Some("attachment") => {
            let Some(a) = e.get("attachment").and_then(Value::as_object) else { return String::new() };
            if s(a, "type") != Some("queued_command") || s(a, "commandMode").is_some_and(|m| m != "prompt") {
                return String::new();
            }
            block_text(a.get("prompt"))
        }
        _ => return String::new(),
    };
    // a large paste is the user's own prompt, wrapped in <pasted_content id="..."> tags
    let text = PASTE_TAG.replace_all(&raw, "").into_owned();
    let text = py_strip(&text);
    if text.starts_with("<command-") {
        return slash_command(text);
    }
    if text.is_empty() || TOOL_TEXT.is_match(text) || text.starts_with("<agent-message") || INTERRUPTED.is_match(text) {
        String::new()
    } else {
        text.to_string()
    }
}

/// A slash command the user typed, as `/name args`; "" for one without arguments (`/clear`,
/// `/model`): those say nothing about what the chat is for.
fn slash_command(text: &str) -> String {
    let name = COMMAND_NAME.captures(text).map(|c| py_strip(&c[1]).to_string()).unwrap_or_default();
    let args = COMMAND_ARGS.captures(text).map(|c| py_strip(&c[1]).to_string()).unwrap_or_default();
    if name.is_empty() || args.is_empty() {
        return String::new();
    }
    let slash = if name.starts_with('/') { "" } else { "/" };
    format!("{slash}{name} {args}")
}

#[derive(Default)]
pub(super) struct Info {
    pub(super) title: Option<String>,
    /// The title is one the user set in Claude Code (`/rename`), not one made up for the chat.
    pub(super) custom: bool,
    pub(super) first: Option<String>,
    pub(super) cwd: Option<String>,
    pub(super) started: Option<String>,
    pub(super) last: Option<String>,
}

pub(super) fn session_info(entries: &[Map<String, Value>]) -> Info {
    let mut i = Info::default();
    for e in entries {
        match s(e, "type") {
            Some("custom-title") if s(e, "customTitle").is_some_and(|t| !t.is_empty()) => {
                i.title = s(e, "customTitle").map(str::to_string);
                i.custom = true;
            }
            Some("ai-title") if s(e, "aiTitle").is_some_and(|t| !t.is_empty()) && i.title.is_none() => {
                i.title = s(e, "aiTitle").map(str::to_string);
            }
            _ => {}
        }
        if i.first.is_none() {
            i.first = Some(real_prompt(e)).filter(|p| !p.is_empty());
        }
        if i.cwd.as_deref().is_none_or(str::is_empty) {
            i.cwd = s(e, "cwd").map(str::to_string);
        }
        if let Some(ts) = s(e, "timestamp") {
            if i.started.is_none() {
                i.started = Some(ts.to_string());
            }
            i.last = Some(ts.to_string());
        }
    }
    i
}

/// The parts of a chat's text before they are joined with newlines: the header, then one per
/// prompt or answer.
fn session_parts(sid: &str, rec: &Value, entries: &[Map<String, Value>]) -> impl Iterator<Item = String> {
    let get = |k: &str| rec.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let folder = Some(get("cwd")).filter(|c| !c.is_empty()).unwrap_or_else(|| get("project"));
    let head = [
        format!("SESSION: {}", rec_name(rec)),
        format!("SESSION ID: {sid}"),
        format!("PROJECT FOLDER: {folder}"),
        format!("LAST ACTIVE: {}", local_time(&get("last"))),
        String::new(),
    ];
    head.into_iter().chain(entries.iter().filter_map(|e| {
        let (who, text) = match s(e, "type") {
            Some("user" | "attachment") => ("USER", real_prompt(e)),
            Some("assistant") if !util::truthy_json(e.get("isSidechain")) => {
                ("ASSISTANT", py_strip(&message_text(e)).to_string())
            }
            _ => return None,
        };
        (!text.is_empty()).then(|| format!("{who}: {text}\n"))
    }))
}

/// The line that stands for the middle of a chat of `n` characters left out.
fn cut_note(n: usize) -> String {
    format!("\n\n[... {} characters left out of the middle ...]\n\n", n - SESSION_LOAD_MAX)
}

pub(super) fn session_text(sid: &str, rec: &Value, entries: &[Map<String, Value>]) -> String {
    let body = session_parts(sid, rec, entries).collect::<Vec<_>>().join("\n");
    let n = chars(&body);
    if n <= SESSION_LOAD_MAX {
        return body;
    }
    let keep = SESSION_LOAD_MAX / 5;
    format!("{}{}{}", util::take_chars(&body, keep), cut_note(n), util::last_chars(&body, SESSION_LOAD_MAX - keep))
}

/// `chars(&session_text(..))`, counted without building the text.
pub(super) fn session_chars(sid: &str, rec: &Value, entries: &[Map<String, Value>]) -> usize {
    let (n, parts) = session_parts(sid, rec, entries).fold((0, 0), |(n, k), p| (n + chars(&p), k + 1));
    let n = n + parts - 1; // the newlines between the parts (the header alone has five)
    if n <= SESSION_LOAD_MAX { n } else { SESSION_LOAD_MAX + chars(&cut_note(n)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn transcript(text: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("t.jsonl");
        fs::write(&p, text).unwrap();
        (tmp, p)
    }

    #[test]
    fn broken_lines_are_skipped_and_a_read_error_is_no_empty_chat() {
        let mut text = br#"{"type":"user","message":{"content":"caf"#.to_vec();
        text.extend_from_slice(
            b"\xff\"}}\n{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"image\",\"source\":\"x\"},",
        );
        text.extend_from_slice(
            b"{\"type\":\"text\",\"text\":\"hi\"}]},\"toolUseResult\":\"big\"}\n{\"type\":\"assistant\"",
        );
        let (_tmp, p) = transcript(&text); // invalid UTF-8, then a whole line, then a cut last line
        let e = read_transcript(&p).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(message_text(&e[0]), "caf\u{fffd}");
        assert_eq!(e[1]["message"]["content"], json!([{"type": "text", "text": "hi"}]), "image not dropped");
        assert!(!e[1].contains_key("toolUseResult"));
        assert!(read_transcript(p.parent().unwrap()).is_err(), "a folder read as an empty chat");
        assert!(read_transcript(&p.with_extension("gone")).is_err());
        let (_t, empty) = transcript(b"");
        assert_eq!(read_transcript(&empty).unwrap().len(), 0);
    }

    #[test]
    fn the_counted_chars_match_the_text() {
        let rec = json!({"name": "n", "cwd": "/w", "last": "2026-01-01T00:00:00Z"});
        let line = |t: &str, x: &str| json!({"type": t, "message": {"content": x}}).as_object().unwrap().clone();
        let small = [line("user", "héllo"), line("assistant", "ok")];
        let big = [line("user", &"ä".repeat(SESSION_LOAD_MAX)), line("assistant", "end")];
        for e in [&small[..], &big[..], &[]] {
            assert_eq!(session_chars("id", &rec, e), chars(&session_text("id", &rec, e)));
        }
    }

    #[test]
    fn sub_agent_turns_are_left_out() {
        let e = |v: Value| v.as_object().unwrap().clone();
        let entries = vec![
            e(json!({"type": "user", "isSidechain": true, "message": {"content": "Claude's brief"}})),
            e(json!({"type": "assistant", "isSidechain": true, "message": {"content": "agent reply"}})),
            e(json!({"type": "user", "message": {"content": "my question"}})),
        ];
        assert_eq!(session_info(&entries).first.as_deref(), Some("my question"));
        let text = session_text("id", &json!({}), &entries);
        assert!(!text.contains("brief") && !text.contains("agent reply"), "{text}");
    }

    #[test]
    fn a_custom_title_wins_over_ai_titles() {
        let e = |v: Value| v.as_object().unwrap().clone();
        let ai = |t: &str| e(json!({"type": "ai-title", "aiTitle": t}));
        let custom = |t: &str| e(json!({"type": "custom-title", "customTitle": t}));
        let info = session_info(&[ai(""), ai("first ai"), ai("second ai")]);
        assert_eq!((info.title.as_deref(), info.custom), (Some("first ai"), false));
        let info = session_info(&[custom("mine"), ai("later ai"), custom("")]);
        assert_eq!((info.title.as_deref(), info.custom), (Some("mine"), true));
        let info = session_info(&[ai("ai"), custom("renamed"), custom("again")]);
        assert_eq!((info.title.as_deref(), info.custom), (Some("again"), true));
    }
}
