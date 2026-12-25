// SPDX-License-Identifier: MIT
//! opencode chats: running opencode, reading its exports and registering them.

use super::{Settings, is_opencode, now_secs, read_transcript, register, up_to_date};
use crate::kinds::Role;
use crate::util::{self, py_strip};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// opencode session ids: `ses_` and letters/digits (case matters).
pub(super) static OC_ID_RE: LazyLock<Regex> = LazyLock::new(|| util::regex(r"^ses_[A-Za-z0-9]+$"));

/// Why the opencode program gave no output.
#[derive(Debug, thiserror::Error)]
pub(super) enum OpencodeError {
    #[error("{cmd}: {source}")]
    Start { cmd: String, source: std::io::Error },
    #[error("{cmd} {args} failed")]
    Failed { cmd: String, args: String },
    #[error("{cmd} {args} gave no answer in {secs} s")]
    Timeout { cmd: String, args: String, secs: u64 },
}

/// How long one opencode call may take: a hung opencode (database locked by a running opencode,
/// a migration, a prompt) must not hold the load until the skill's own limit kills it.
/// `RESEARCHER_OPENCODE_TIMEOUT` (seconds) overrides it, for tests.
fn oc_timeout() -> Duration {
    std::env::var("RESEARCHER_OPENCODE_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        // lint-allow(result-to-default): a timeout that is not a number keeps the default of 60 seconds
        .map_or(Duration::from_secs(60), Duration::from_secs)
}
/// `opencode session list` gives only the 100 newest chats unless told otherwise.
const OC_LIST_MAX: usize = 1_000_000;

/// Run the opencode program and return its standard output.
pub(super) fn oc_run(cmd: &str, args: &[&str]) -> Result<Vec<u8>, OpencodeError> {
    let mut c = Command::new(util::program(cmd));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW); // the popup may run without a console
    }
    // its own process group, so a hung opencode is stopped with the helpers it started
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| OpencodeError::Start { cmd: cmd.to_string(), source })?;
    // read the output on its own thread, so a full pipe never blocks the wait below. It fills a
    // shared buffer and says when the pipe is at its end: a helper opencode left running keeps
    // the pipe open after opencode itself is gone, and waiting for that end would wait for it
    let mut stdout = child.stdout.take();
    let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    let shared = std::sync::Arc::clone(&buf);
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        if let Some(o) = stdout.as_mut() {
            while let Ok(n) = std::io::Read::read(o, &mut chunk) {
                if n == 0 {
                    break;
                }
                if let Ok(mut b) = shared.lock() {
                    b.extend_from_slice(&chunk[..n]);
                }
            }
        }
        let _ = tx.send(());
    });
    let (start, limit) = (Instant::now(), oc_timeout());
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                kill_group(&mut child);
                // the reader thread ends with the pipe (a grandchild holding it open is let go)
                return Err(OpencodeError::Timeout {
                    cmd: cmd.to_string(),
                    args: args.join(" "),
                    secs: limit.as_secs(),
                });
            }
            Err(_) => {
                kill_group(&mut child);
                break None;
            }
        }
    };
    if !status.is_some_and(|s| s.success()) {
        return Err(OpencodeError::Failed { cmd: cmd.to_string(), args: args.join(" ") });
    }
    // opencode is gone, so all it wrote is in the pipe: a moment for the reader to catch up. A
    // helper still holding the pipe is stopped, and what was read is the answer, not a timeout.
    if rx.recv_timeout(OUTPUT_GRACE).is_err() {
        kill_group(&mut child);
    }
    let out = buf.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default();
    Ok(out)
}

/// How long the output of an opencode that has exited is waited for.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// Stop a child and, on Unix, everything in its process group (it was started as the leader).
fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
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
/// The quiet second tab of a window says nothing about chats left out.
pub(super) fn scan_opencode(
    reg: &mut Map<String, Value>,
    st: &Settings,
    idle_secs: f64,
    reg_path: &Path,
    role: Role,
    live_out: &mut Option<String>,
) -> usize {
    let say = |m: String| {
        if !role.is_secondary() {
            println!("{m}");
        }
    };
    // every chat, not only the 100 newest; an opencode without --max-count gets the old call,
    // and then the list may be cut short (`complete` false: nothing is pruned)
    let max = OC_LIST_MAX.to_string();
    let mut complete = true;
    let listed = match oc_run(&st.opencode_cmd, &["session", "list", "--max-count", &max, "--format", "json"]) {
        Err(OpencodeError::Failed { .. }) => {
            complete = false;
            oc_run(&st.opencode_cmd, &["session", "list", "--format", "json"])
        }
        other => other,
    };
    let list = match listed {
        Ok(b) => serde_json::from_slice::<Value>(&b).ok().and_then(|v| v.as_array().cloned()),
        Err(e) => {
            say(format!("OPENCODE SKIPPED ({e}): opencode chats left out"));
            return 0;
        }
    };
    let Some(list) = list else {
        say("OPENCODE SKIPPED (unreadable session list): opencode chats left out".into());
        return 0;
    };
    let now = now_secs();
    let upd = |v: &Value| v.get("updated").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    // inside opencode, the chat that runs this is the newest one, still being written
    let live = if std::env::var_os("OPENCODE").is_some() {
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
    if complete && list.len() < OC_LIST_MAX {
        prune_deleted(reg, &list, &cache);
    }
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
            match read_transcript(&path) {
                Ok(entries) => added += register(reg, sid, &path, mtime, "opencode", Some("opencode"), &entries),
                Err(e) => say(format!("NOTE: could not read the copy of opencode chat {sid}: {e}")),
            }
            continue;
        }
        let dir = v.get("directory").and_then(Value::as_str).unwrap_or("").to_string();
        todo.push((sid.to_string(), mtime, dir, path));
    }
    // opencode takes about two seconds per export: four at a time
    // the first export that hangs stops the rest: each would wait its full limit, and forty of
    // them would outlast the skill's own limit on the whole load
    let next = AtomicUsize::new(0);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let done: Mutex<Vec<Option<Value>>> = Mutex::new(vec![None; todo.len()]);
    std::thread::scope(|sc| {
        for _ in 0..4.min(todo.len()) {
            sc.spawn(|| {
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((sid, ..)) = todo.get(i) else { break };
                    let ex = match oc_run(&st.opencode_cmd, &["export", sid]) {
                        Ok(b) => serde_json::from_slice::<Value>(&b).ok(),
                        Err(e) => {
                            if matches!(e, OpencodeError::Timeout { .. }) {
                                stop.store(true, Ordering::Relaxed);
                            }
                            None
                        }
                    };
                    if let Ok(mut d) = done.lock() {
                        d[i] = ex;
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_default();
    let mut left_out = 0;
    for ((sid, mtime, dir, path), ex) in todo.iter().zip(done) {
        let Some(ex) = ex else {
            left_out += 1;
            continue;
        };
        let entries = oc_entries(&ex, dir);
        let body: Vec<String> = entries.iter().map(Value::to_string).collect();
        if util::private_dir(&util::dirname(path)).is_err()
            || util::write_atomic(path, (body.join("\n") + "\n").as_bytes()).is_err()
        {
            left_out += 1;
            continue;
        }
        let maps: Vec<Map<String, Value>> =
            entries.into_iter().filter_map(|e| if let Value::Object(m) = e { Some(m) } else { None }).collect();
        added += register(reg, sid, path, *mtime, "opencode", Some("opencode"), &maps);
    }
    if left_out > 0 {
        let why = if stop.load(Ordering::Relaxed) {
            format!("opencode export gave no answer in {} s", oc_timeout().as_secs())
        } else {
            "opencode export failed or gave no readable chat".to_string()
        };
        say(format!(
            "OPENCODE PARTIAL ({why}): {left_out} of {} changed opencode chats left out, tried again next time",
            todo.len()
        ));
    }
    added
}

/// A chat deleted in opencode leaves its record and exported copy behind: drop both, so the
/// chat is no longer listed or loaded (opencode never gives an id out twice). Only copies in our
/// own cache folder are removed.
fn prune_deleted(reg: &mut Map<String, Value>, list: &[Value], cache: &Path) {
    let live: std::collections::HashSet<&str> =
        list.iter().filter_map(|v| v.get("id").and_then(Value::as_str)).collect();
    let gone: Vec<String> = super::sessions(reg)
        .iter()
        .filter(|(sid, rec)| is_opencode(rec) && OC_ID_RE.is_match(sid) && !live.contains(sid.as_str()))
        .map(|(sid, _)| sid.clone())
        .collect();
    let map = super::sessions_mut(reg);
    for sid in gone {
        let copy = cache.join(format!("{sid}.jsonl"));
        if map.get(&sid).and_then(|r| r.get("file")).and_then(Value::as_str).map(Path::new) == Some(copy.as_path()) {
            util::remove_noted(&copy);
        }
        map.remove(&sid);
    }
}
