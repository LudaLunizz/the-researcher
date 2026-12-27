// SPDX-License-Identifier: MIT
//! The chat registry (`sessions.json`): load, save, register, scan and look up chats.

use super::{
    SESSION_ID_RE, Settings, clean_name, last_of, read_transcript, s, scan_opencode, session_chars, session_info,
};
use crate::kinds::Role;
use crate::library::{self, ConfigError};
use crate::util::{self, chars, py_strip};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// When this run first read the registry: a chat named on disk after this was named by another
/// run while this one worked.
static LOADED_AT: std::sync::LazyLock<f64> = std::sync::LazyLock::new(now_secs);

pub(super) fn load_registry(path: &Path) -> Map<String, Value> {
    std::sync::LazyLock::force(&LOADED_AT);
    let reg = library::load_choices(path);
    if reg.get("sessions").is_some_and(Value::is_object) {
        return reg;
    }
    if !reg.is_empty() {
        util::set_aside(path);
    }
    let mut fresh = Map::new();
    fresh.insert("version".into(), json!(1));
    fresh.insert("sessions".into(), json!({}));
    fresh
}

/// Save the refreshed chat list before a command that only reads it. A failed write does not
/// stop the command (the list is rebuilt from the transcripts next time) but is not silent.
pub(super) fn save_registry_noted(path: &Path, reg: &Map<String, Value>) {
    if let Err(e) = save_registry(path, reg) {
        eprintln!("NOTE: could not save the chat list {}: {e}", path.display());
    }
}

pub(super) fn save_registry(path: &Path, reg: &Map<String, Value>) -> std::io::Result<()> {
    util::make_parent(path)?;
    let mut reg = reg.clone();
    // the lock keeps another run from writing between this re-read and the write
    util::locked(path, || {
        keep_newer_names(&mut reg, &library::load_choices(path));
        util::write_atomic(path, util::json_indent1(&Value::Object(reg)).as_bytes())
    })
}

/// A name given in another run while this one scanned (a scan of many chats takes minutes) is
/// newer than the copy this run loaded: it is kept instead of written over. A chat that other
/// run registered and named, which this run never saw, is kept too (a chat this run dropped
/// on purpose was named before it started, so it stays dropped).
fn keep_newer_names(reg: &mut Map<String, Value>, disk: &Map<String, Value>) {
    keep_newer_names_since(reg, disk, *LOADED_AT);
}

fn keep_newer_names_since(reg: &mut Map<String, Value>, disk: &Map<String, Value>, loaded_at: f64) {
    let Some(theirs) = disk.get("sessions").and_then(Value::as_object) else { return };
    let at = |r: &Value| r.get("named_at").and_then(Value::as_f64).unwrap_or(0.0);
    let mine = sessions_mut(reg);
    for (sid, t) in theirs {
        if !mine.contains_key(sid) && at(t) > loaded_at {
            mine.insert(sid.clone(), t.clone());
        }
    }
    for (sid, rec) in sessions_mut(reg).iter_mut() {
        let (Some(t), Some(mine)) = (theirs.get(sid), rec.as_object_mut()) else { continue };
        if at(t) > mine.get("named_at").and_then(Value::as_f64).unwrap_or(0.0) {
            for k in ["name", "name_source", "named_at"] {
                match t.get(k) {
                    Some(v) => mine.insert(k.into(), v.clone()),
                    None => mine.remove(k),
                };
            }
        }
    }
}

/// Seconds since the epoch, for `named_at`.
pub(super) fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn stamp_name(reg: &mut Map<String, Value>, sid: &str) {
    if let Some(rec) = sessions_mut(reg).get_mut(sid).and_then(Value::as_object_mut) {
        rec.insert("named_at".into(), json!(now_secs()));
    }
}

#[expect(clippy::expect_used, reason = "load_registry always leaves `sessions` as an object")]
pub(super) fn sessions_mut(reg: &mut Map<String, Value>) -> &mut Map<String, Value> {
    reg.get_mut("sessions").and_then(Value::as_object_mut).expect("checked by load_registry")
}

#[expect(clippy::expect_used, reason = "load_registry always leaves `sessions` as an object")]
pub(super) fn sessions(reg: &Map<String, Value>) -> &Map<String, Value> {
    reg.get("sessions").and_then(Value::as_object).expect("checked by load_registry")
}

pub(super) fn opt(v: Option<&str>) -> Value {
    v.map_or(Value::Null, |s| Value::String(s.to_string()))
}

/// Add or refresh the registry record of one session from its transcript. Returns 1 when the
/// session is new, 0 when it was known or nothing was ever asked.
pub(super) fn register(
    reg: &mut Map<String, Value>,
    sid: &str,
    path: &Path,
    mtime: f64,
    proj: &str,
    source: Option<&str>,
    entries: &[Map<String, Value>],
) -> usize {
    let mut info = session_info(entries);
    let Some(base) = info.title.clone().or_else(|| info.first.clone()) else {
        // nothing was ever asked: remembered, so this version of the file is not read again
        if let Value::Object(m) = reg.entry(EMPTY).or_insert_with(|| json!({})) {
            m.insert(sid.into(), json!({"file": path.to_string_lossy(), "mtime": mtime}));
        }
        return 0;
    };
    if let Some(Value::Object(m)) = reg.get_mut(EMPTY) {
        m.remove(sid);
    }
    // a chat started from a command or skill opens with its whole expanded text: opencode's own
    // title is the better label
    if source == Some("opencode") && info.title.is_some() {
        info.first.clone_from(&info.title);
    }
    let auto = clean_name(&base);
    let map = sessions_mut(reg);
    let existing = map.get(sid).and_then(Value::as_object).cloned();
    let added = usize::from(existing.is_none());
    let mut rec = existing.unwrap_or_else(|| {
        let registered = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M").to_string();
        let mut fresh = Map::new();
        fresh.insert("name".into(), Value::Null); // keeps `name` first; set just below
        fresh.insert("name_source".into(), Value::String("auto".into()));
        fresh.insert("registered".into(), Value::String(registered));
        fresh
    });
    if s(&rec, "name_source") != Some("manual") {
        rec.insert("name".into(), Value::String(auto));
        // a title set with Claude Code's /rename is the user's own name for the chat: the picker
        // shows it instead of the first prompt (an opencode or AI title is not)
        let how = if info.custom && source != Some("opencode") { "custom" } else { "auto" };
        rec.insert("name_source".into(), Value::String(how.into()));
    }
    rec.insert("file".into(), Value::String(path.to_string_lossy().into_owned()));
    rec.insert("mtime".into(), json!(mtime));
    rec.insert("project".into(), Value::String(proj.to_string()));
    rec.insert("cwd".into(), opt(info.cwd.as_deref()));
    rec.insert("started".into(), opt(info.started.as_deref()));
    rec.insert("last".into(), opt(info.last.as_deref()));
    rec.insert("first".into(), opt(info.first.as_deref().map(clean_name).as_deref()));
    if let Some(src) = source {
        rec.insert("source".into(), Value::String(src.to_string()));
    }
    let n = session_chars(sid, &Value::Object(rec.clone()), entries);
    rec.insert("chars".into(), json!(n));
    map.insert(sid.to_string(), Value::Object(rec));
    added
}

/// The folders that hold project folders: `projects_dir`, then each of `extra_dirs` itself and
/// every `<extra>/<name>/projects` in it (the layout of chats moved away on /clear).
pub(super) fn project_bases(st: &Settings) -> Vec<PathBuf> {
    let mut out = vec![st.projects_dir.clone()];
    for x in &st.extra_dirs {
        out.push(x.clone());
        // lint-allow(swallowed-error): a folder that cannot be listed is skipped, the others are still scanned
        let Ok(rd) = fs::read_dir(x) else { continue };
        let mut subs: Vec<std::ffi::OsString> = rd.flatten().map(|e| e.file_name()).collect();
        subs.sort();
        subs.reverse(); // newest dated folder first, so its copy of a chat wins
        for d in subs {
            let p = x.join(&d).join("projects");
            if fs::metadata(&p).is_ok_and(|m| m.is_dir()) {
                out.push(p);
            }
        }
    }
    out
}

/// Chats whose transcript held no prompt when it was read: `{id: {"file", "mtime"}}`.
const EMPTY: &str = "empty";

/// True when the registry already holds this version of the session's transcript (or knows it
/// holds no prompt).
pub(super) fn up_to_date(reg: &Map<String, Value>, sid: &str, path: &Path, mtime: f64) -> bool {
    let same = |r: &Map<String, Value>| {
        r.get("mtime").and_then(Value::as_f64) == Some(mtime) && s(r, "file") == Some(&*path.to_string_lossy())
    };
    let empty = reg.get(EMPTY).and_then(|m| m.get(sid)).and_then(Value::as_object).is_some_and(same);
    empty
        || sessions(reg)
            .get(sid)
            .and_then(Value::as_object)
            .is_some_and(|r| same(r) && r.contains_key("first") && r.contains_key("chars"))
}

/// Add sessions untouched for `idle_secs` to the registry and refresh the changed ones (never
/// `skip`, the session that runs this). Returns the number added. opencode chats are added too
/// when `[sessions] opencode` is on. The quiet second tab of a window prints no notes.
pub(super) fn scan_sessions(
    reg: &mut Map<String, Value>,
    st: &Settings,
    idle_secs: f64,
    skip: &str,
    reg_path: &Path,
    role: Role,
    live_out: &mut Option<String>,
) -> usize {
    let now = now_secs();
    let quiet = role.is_secondary();
    let mut added = 0;
    let mut seen = std::collections::HashSet::new();
    for base in project_bases(st) {
        // lint-allow(swallowed-error): a folder that cannot be listed is skipped, the others are still scanned
        let Ok(rd) = fs::read_dir(&base) else { continue };
        let mut projects: Vec<std::ffi::OsString> = rd.flatten().map(|e| e.file_name()).collect();
        projects.sort();
        for proj in projects {
            let pdir = base.join(&proj);
            // the registry stores paths as text: a path that is not UTF-8 could not be found again
            let Some(proj) = pdir.to_str().and(proj.to_str()) else {
                if !quiet {
                    eprintln!("NOTE: chats in {} left out: the folder name is not UTF-8", pdir.display());
                }
                continue;
            };
            // lint-allow(swallowed-error): a folder that cannot be listed is skipped, the others are still scanned
            let Ok(rd) = fs::read_dir(&pdir) else { continue };
            let mut files: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
            files.sort();
            for f in files {
                let Some(sid) = f.strip_suffix(".jsonl") else { continue };
                if !SESSION_ID_RE.is_match(sid) || sid == skip || !seen.insert(sid.to_string()) {
                    continue; // the first copy wins: projects_dir before extra_dirs
                }
                let path = pdir.join(&f);
                // lint-allow(swallowed-error): a transcript that cannot be stat'ed is skipped, the others are still listed
                let Ok(meta) = fs::metadata(&path) else { continue };
                let mtime = util::mtime_secs(&meta);
                if now - mtime < idle_secs {
                    continue; // probably still open
                }
                if up_to_date(reg, sid, &path, mtime) {
                    continue;
                }
                match read_transcript(&path) {
                    Ok(entries) => added += register(reg, sid, &path, mtime, proj, None, &entries),
                    Err(e) => {
                        if !quiet {
                            eprintln!("NOTE: could not read the chat {}: {e}", path.display());
                        }
                    }
                }
            }
        }
    }
    if st.opencode {
        added += scan_opencode(reg, st, idle_secs, reg_path, role, live_out);
    }
    added
}

/// A registry id from a full id or a unique prefix (4+ characters).
/// `opencode` = opencode's chats count (`[sessions] opencode`): with it off, the ones registered
/// before stay in the registry (switching back on brings them back) but are not found.
pub(super) fn find_session(reg: &Map<String, Value>, ident: &str, opencode: bool) -> Result<String, ConfigError> {
    let ident = py_strip(ident).to_lowercase();
    let keys: Vec<&String> =
        sessions(reg).iter().filter(|(_, r)| opencode || !is_opencode(r)).map(|(k, _)| k).collect();
    // opencode ids mix upper and lower case: match without case, answer with the real id
    if let Some(k) = keys.iter().find(|k| k.to_lowercase() == ident) {
        return Ok((*k).clone());
    }
    let hits: Vec<&String> =
        keys.into_iter().filter(|i| chars(&ident) >= 4 && i.to_lowercase().starts_with(&ident)).collect();
    match hits.len() {
        1 => Ok(hits[0].clone()),
        0 => Err(ConfigError(format!("no session matches '{ident}'"))),
        n => Err(ConfigError(format!("'{ident}' matches {n} sessions; give more of the id"))),
    }
}

/// A chat from opencode (not Claude Code).
pub(super) fn is_opencode(rec: &Value) -> bool {
    rec.get("source").and_then(Value::as_str) == Some("opencode")
}

pub(super) fn rec_name(rec: &Value) -> &str {
    rec.get("name").and_then(Value::as_str).unwrap_or("")
}

/// Name and full id, always together. The stored name, as `--sessions` lists it; the picker and
/// the marks show `context::shown_name` instead (the first prompt unless the user named the chat).
pub(super) fn label(sid: &str, rec: &Value) -> String {
    format!("\"{}\" ({sid})", rec_name(rec))
}

pub(super) fn when(rec: &Value) -> String {
    local_time(&last_of(rec))
}

/// A stored UTC time as local `YYYY-MM-DD HH:MM` (as the marks and the window show it); a time
/// that does not parse is shown as it is.
pub(super) fn local_time(t: &str) -> String {
    match crate::bands::parse_iso(t) {
        Some(secs) => crate::bands::local(secs).strftime("%Y-%m-%d %H:%M").to_string(),
        None => util::take_chars(t, 16).replace('T', " "),
    }
}

/// Give a chat its automatic name back (its title or first prompt, as a rescan would). False
/// when there is none (no title or prompt in the transcript, none remembered): nothing changed.
pub(super) fn reset_name(reg: &mut Map<String, Value>, sid: &str) -> bool {
    let Some(rec) = sessions_mut(reg).get_mut(sid).and_then(Value::as_object_mut) else { return false };
    let get = |k: &str| rec.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (file, proj, source) = (PathBuf::from(get("file")), get("project"), get("source"));
    let mtime = rec.get("mtime").and_then(Value::as_f64).unwrap_or(0.0);
    // lint-allow(result-to-default): a transcript that is gone or unreadable falls back to the first prompt it had
    let entries = read_transcript(&file).unwrap_or_default();
    let info = session_info(&entries);
    if info.title.is_some() || info.first.is_some() {
        rec.insert("name_source".into(), "auto".into());
        register(reg, sid, &file, mtime, &proj, Some(source.as_str()).filter(|s| !s.is_empty()), &entries);
    } else {
        let first = clean_name(&get("first"));
        if first.is_empty() {
            return false;
        }
        rec.insert("name".into(), Value::String(first));
        rec.insert("name_source".into(), "auto".into());
    }
    stamp_name(reg, sid);
    true
}

/// Name a chat (an empty name gives it its automatic name back). False when an empty name
/// found no automatic one: the old name stays.
pub(super) fn set_name(reg: &mut Map<String, Value>, sid: &str, name: &str) -> bool {
    let name = clean_name(name);
    if name.is_empty() {
        return reset_name(reg, sid);
    }
    if let Some(rec) = sessions_mut(reg).get_mut(sid).and_then(Value::as_object_mut) {
        rec.insert("name".into(), Value::String(name));
        rec.insert("name_source".into(), "manual".into());
    }
    stamp_name(reg, sid);
    true
}

#[cfg(test)]
mod name_race_tests {
    use super::*;

    #[test]
    fn a_name_given_meanwhile_is_kept() {
        let mut mine = Map::new();
        mine.insert("sessions".into(), json!({"a": {"name": "auto a"}, "b": {"name": "mine", "named_at": 9.0}}));
        let disk = json!({"sessions": {"a": {"name": "given", "name_source": "manual", "named_at": 5.0},
                                       "b": {"name": "older", "name_source": "manual", "named_at": 2.0}}});
        keep_newer_names(&mut mine, disk.as_object().unwrap_or_else(|| unreachable!()));
        assert_eq!(sessions(&mine)["a"]["name"], "given");
        assert_eq!(sessions(&mine)["a"]["name_source"], "manual");
        assert_eq!(sessions(&mine)["b"]["name"], "mine");
    }

    fn fresh() -> Map<String, Value> {
        let mut reg = Map::new();
        reg.insert("sessions".into(), json!({}));
        reg
    }

    #[test]
    fn a_chat_without_a_prompt_is_not_read_again_until_it_changes() {
        let mut reg = fresh();
        let p = Path::new("/x/a.jsonl");
        let clear = json!({"type": "user", "message": {"content": "<command-name>/clear</command-name>"}});
        assert_eq!(register(&mut reg, "a", p, 5.0, "proj", None, &[clear.as_object().unwrap().clone()]), 0);
        assert!(sessions(&reg).is_empty());
        assert!(up_to_date(&reg, "a", p, 5.0));
        assert!(!up_to_date(&reg, "a", p, 6.0), "a changed file is read again");
        let ask = json!({"type": "user", "message": {"content": "a question"}});
        assert_eq!(register(&mut reg, "a", p, 6.0, "proj", None, &[ask.as_object().unwrap().clone()]), 1);
        assert!(!up_to_date(&reg, "a", p, 5.0), "the empty note stayed");
    }

    #[test]
    fn no_automatic_name_keeps_the_manual_one() {
        let mut reg = fresh();
        sessions_mut(&mut reg)
            .insert("a".into(), json!({"name": "mine", "name_source": "manual", "file": "/gone/a.jsonl", "first": ""}));
        assert!(!set_name(&mut reg, "a", ""));
        assert_eq!(sessions(&reg)["a"]["name"], "mine");
        assert_eq!(sessions(&reg)["a"]["name_source"], "manual");
        sessions_mut(&mut reg)["a"]["first"] = json!("the first prompt");
        assert!(set_name(&mut reg, "a", ""));
        assert_eq!(sessions(&reg)["a"]["name"], "the first prompt");
        assert_eq!(sessions(&reg)["a"]["name_source"], "auto");
    }

    #[test]
    fn a_chat_named_by_another_run_is_not_dropped() {
        let mut mine = Map::new();
        mine.insert("sessions".into(), json!({"a": {"name": "auto a"}}));
        let disk = json!({"sessions": {"new": {"name": "given", "name_source": "manual", "named_at": 20.0},
                                       "gone": {"name": "old", "name_source": "manual", "named_at": 5.0}}});
        keep_newer_names_since(&mut mine, disk.as_object().unwrap_or_else(|| unreachable!()), 10.0);
        assert_eq!(sessions(&mine)["new"]["name"], "given");
        assert!(!sessions(&mine).contains_key("gone")); // dropped by this run on purpose
    }
}
