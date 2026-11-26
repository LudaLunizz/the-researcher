// SPDX-License-Identifier: MIT
//! opencode chats: running opencode, reading its exports and registering them.

use super::{Settings, read_transcript, register, up_to_date};
use crate::util::{self, py_strip};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// opencode session ids: `ses_` and letters/digits (case matters).
pub(super) static OC_ID_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"^ses_[A-Za-z0-9]+$"));

/// Why the opencode program gave no output.
#[derive(Debug, thiserror::Error)]
pub(super) enum OpencodeError {
    #[error("{cmd}: {source}")]
    Start { cmd: String, source: std::io::Error },
    #[error("{cmd} {args} failed")]
    Failed { cmd: String, args: String },
}

/// Run the opencode program and return its standard output.
pub(super) fn oc_run(cmd: &str, args: &[&str]) -> Result<Vec<u8>, OpencodeError> {
    let mut c = Command::new(util::program(cmd));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW); // the popup may run without a console
    }
    let out = c
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|source| OpencodeError::Start { cmd: cmd.to_string(), source })?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(OpencodeError::Failed { cmd: cmd.to_string(), args: args.join(" ") })
    }
}

pub(super) fn iso_ms(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}

/// The text parts of an opencode message (tool calls, reasoning, synthetic and ignored text left out).
pub(super) fn oc_text(parts: Option<&Value>) -> String {
    let texts: Vec<&str> = parts
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter(|p| !util::truthy_json(p.get("synthetic")) && !util::truthy_json(p.get("ignored")))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    py_strip(&texts.join("\n")).to_string()
}

/// `opencode export` as transcript entries in the shape of a Claude Code .jsonl (title, user and
/// assistant text with timestamps), so the rest of the program reads both the same way.
pub(super) fn oc_entries(export: &Value, dir: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let title = export.pointer("/info/title").and_then(Value::as_str).unwrap_or("");
    if !title.is_empty() && !title.starts_with("New session - ") && !title.starts_with('<') {
        out.push(json!({"type": "ai-title", "aiTitle": title}));
    }
    for m in export.get("messages").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
        let role = m.pointer("/info/role").and_then(Value::as_str).unwrap_or("");
        let text = oc_text(m.get("parts"));
        if text.is_empty() || !matches!(role, "user" | "assistant") {
            continue;
        }
        let ms = m.pointer("/info/time/created").and_then(Value::as_i64).unwrap_or(0);
        let content = if role == "user" { json!(text) } else { json!([{"type": "text", "text": text}]) };
        out.push(
            json!({"type": role, "timestamp": iso_ms(ms), "cwd": dir, "message": {"role": role, "content": content}}),
        );
    }
    out
}

/// Add opencode's chats (top-level ones; sub-agent sessions are not listed by opencode) to the
/// registry. Each changed chat is exported once and cached as a transcript next to the registry.
pub(super) fn scan_opencode(
    reg: &mut Map<String, Value>,
    st: &Settings,
    idle_secs: f64,
    reg_path: &Path,
    in_opencode: bool,
    live_out: &mut Option<String>,
) -> usize {
    let list = match oc_run(&st.opencode_cmd, &["session", "list", "--format", "json"]) {
        Ok(b) => serde_json::from_slice::<Value>(&b).ok().and_then(|v| v.as_array().cloned()),
        Err(e) => {
            println!("OPENCODE SKIPPED ({e}): opencode chats left out");
            return 0;
        }
    };
    let Some(list) = list else {
        println!("OPENCODE SKIPPED (unreadable session list): opencode chats left out");
        return 0;
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let upd = |v: &Value| v.get("updated").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    // inside opencode, the chat that runs this is the newest one, still being written
    let live = if in_opencode {
        list.iter()
            .filter(|v| now - upd(v) < 600.0)
            .max_by(|a, b| upd(a).total_cmp(&upd(b)))
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
    } else {
        None
    };
    *live_out = live.map(str::to_string); // an earlier scan from Claude Code may have registered it
    let cache = util::dirname(reg_path).join("sessions-opencode");
    let mut todo: Vec<(String, f64, String, PathBuf)> = Vec::new(); // id, mtime, directory, cache file
    let mut added = 0;
    for v in &list {
        let Some(sid) = v.get("id").and_then(Value::as_str).filter(|i| OC_ID_RE.is_match(i)) else { continue };
        let mtime = upd(v);
        if Some(sid) == live || now - mtime < idle_secs {
            continue;
        }
        let path = cache.join(format!("{sid}.jsonl"));
        if up_to_date(reg, sid, &path, mtime) && fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        if fs::metadata(&path).is_ok_and(|m| m.is_file() && util::mtime_secs(&m) >= mtime) {
            // exported after its last change (an empty chat never gets a record): read the copy
            added += register(reg, sid, &path, mtime, "opencode", Some("opencode"), &read_transcript(&path));
            continue;
        }
        let dir = v.get("directory").and_then(Value::as_str).unwrap_or("").to_string();
        todo.push((sid.to_string(), mtime, dir, path));
    }
    // opencode takes about two seconds per export: four at a time
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<Value>>> = Mutex::new(vec![None; todo.len()]);
    std::thread::scope(|sc| {
        for _ in 0..4.min(todo.len()) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((sid, ..)) = todo.get(i) else { break };
                    let ex = oc_run(&st.opencode_cmd, &["export", sid])
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                    if let Ok(mut d) = done.lock() {
                        d[i] = ex;
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_default();
    for ((sid, mtime, dir, path), ex) in todo.iter().zip(done) {
        let Some(ex) = ex else { continue };
        let entries = oc_entries(&ex, dir);
        let body: Vec<String> = entries.iter().map(Value::to_string).collect();
        if util::private_dir(&util::dirname(path)).is_err()
            || util::write_atomic(path, (body.join("\n") + "\n").as_bytes()).is_err()
        {
            continue;
        }
        let maps: Vec<Map<String, Value>> =
            entries.into_iter().filter_map(|e| if let Value::Object(m) = e { Some(m) } else { None }).collect();
        added += register(reg, sid, path, *mtime, "opencode", Some("opencode"), &maps);
    }
    added
}
