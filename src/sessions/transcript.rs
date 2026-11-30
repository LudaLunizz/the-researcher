// SPDX-License-Identifier: MIT
//! Reading a chat transcript: names, prompts, session info and the text of a chat.

use std::path::Path;

use super::{NAME_MAX, SESSION_LOAD_MAX, local_time, rec_name};
use crate::util::{self, chars, py_strip};
use regex::Regex;
use serde_json::{Map, Value};
use std::fs;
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

/// Entries of a session .jsonl; unreadable or broken lines are skipped.
pub(super) fn read_transcript(path: &Path) -> Vec<Map<String, Value>> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|l| match serde_json::from_str::<Value>(l) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        })
        .collect()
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

pub(super) fn session_text(sid: &str, rec: &Value, entries: &[Map<String, Value>]) -> String {
    let get = |k: &str| rec.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let folder = Some(get("cwd")).filter(|c| !c.is_empty()).unwrap_or_else(|| get("project"));
    let mut parts = vec![
        format!("SESSION: {}", rec_name(rec)),
        format!("SESSION ID: {sid}"),
        format!("PROJECT FOLDER: {folder}"),
        format!("LAST ACTIVE: {}", local_time(&get("last"))),
        String::new(),
    ];
    for e in entries {
        let (who, text) = match s(e, "type") {
            Some("user" | "attachment") => ("USER", real_prompt(e)),
            Some("assistant") => ("ASSISTANT", py_strip(&message_text(e)).to_string()),
            _ => continue,
        };
        if !text.is_empty() {
            parts.push(format!("{who}: {text}\n"));
        }
    }
    let body = parts.join("\n");
    let n = chars(&body);
    if n <= SESSION_LOAD_MAX {
        return body;
    }
    let keep = SESSION_LOAD_MAX / 5;
    format!(
        "{}\n\n[... {} characters left out of the middle ...]\n\n{}",
        util::take_chars(&body, keep),
        n - SESSION_LOAD_MAX,
        util::last_chars(&body, SESSION_LOAD_MAX - keep)
    )
}
