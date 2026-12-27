// SPDX-License-Identifier: MIT
//! The chat commands of the command line: list, rename, resume, load, mark, unmark, marked.

use super::{
    chat_catalog, chat_label, chat_label_short, chat_to_mark, chats_up_to, find_session, is_opencode, label, last_of,
    load_registry, now_secs, read_transcript, rec_name, save_registry, save_registry_noted, scan_sessions,
    session_text, sessions, set_name, settings, usage_of_chats, when,
};
use crate::kinds::Role;
use crate::library::{Config, ConfigError};
use crate::marks;
use crate::usage::CHARS_PER_K;
use crate::util::{self, chars};
use serde_json::Value;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// How long a chat file of an earlier load is left for a session that may still be reading it.
const KEEP_FRESH: std::time::Duration = std::time::Duration::from_secs(3600);

/// Write one .txt per (name, text); only files this tool wrote earlier are removed first.
pub(super) fn write_outputs(out_dir: &Path, docs: &[(String, String, String)]) -> std::io::Result<Vec<PathBuf>> {
    util::private_dir(out_dir)?;
    let manifest = out_dir.join(".manifest.json");
    let old: Vec<String> = fs::read_to_string(&manifest)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        // lint-allow(result-to-default): a missing or broken manifest means no earlier files to clean up
        .unwrap_or_default();
    // chat ids pass SESSION_ID_RE or OC_ID_RE (no `/`, no " - "), so these names never collide
    let written: Vec<String> = docs.iter().map(|(d, _, _)| crate::text::store_name(d)).collect();
    // A file of an earlier load that is still fresh may be read right now by another session
    // (a big chat is read in parts over minutes): it stays, and the next load looks again.
    let mut listed = written.clone();
    for f in old {
        let mut parts = Path::new(&f).components();
        // never follow a path out of the folder (`..`, `a/b`, and on Windows `C:x` or `\\x`)
        if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) || written.contains(&f) {
            continue;
        }
        let path = out_dir.join(&f);
        let fresh = fs::metadata(&path)
            .and_then(|m| m.modified())
            // lint-allow(swallowed-error): a file without an age counts as not fresh
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < KEEP_FRESH);
        if fresh {
            listed.push(f);
        } else {
            util::remove_noted(path);
        }
    }
    // The manifest comes first: it lists the files about to be written, so a crash half way
    // leaves names that the next load removes, never files nobody knows about.
    util::write_atomic(&manifest, Value::from(listed).to_string().as_bytes())?;
    for ((_, src, text), f) in docs.iter().zip(&written) {
        util::write_atomic(&out_dir.join(f), format!("SOURCE: {src}\n\n{text}\n").as_bytes())?;
    }
    Ok(written.iter().map(|f| out_dir.join(f)).collect())
}

pub(crate) enum Action {
    List {
        limit: usize,
    },
    Rename {
        id: String,
        name: String,
    },
    Resume {
        id: String,
    },
    Load {
        id: String,
    },
    /// Set a chat apart: `id` None = the chat that runs this.
    Mark {
        id: Option<String>,
        note: String,
    },
    Unmark {
        id: Option<String>,
    },
    Marked,
}

pub(crate) fn main(action: &Action, cfg: &Config, cfg_path: &Path, reg_path: &Path, out_dir: &Path) -> i32 {
    let Some(st) = settings(cfg) else {
        println!(
            "SESSIONS OFF: add `[sessions]` with `enabled = true` to the config to track closed sessions; nothing done"
        );
        return 7;
    };
    let mut reg = load_registry(reg_path);
    let added = scan_sessions(&mut reg, &st, st.idle_minutes * 60.0, "", reg_path, Role::Primary, &mut None);
    let result = (|| -> Result<Option<i32>, ConfigError> {
        let io = |e: std::io::Error| ConfigError(e.to_string());
        match action {
            Action::Rename { id, name } => {
                let sid = find_session(&reg, id, st.opencode)?;
                // an empty name gives it its automatic name back
                if !set_name(&mut reg, &sid, name) {
                    let what = label(&sid, &sessions(&reg)[&sid]);
                    return Err(ConfigError(format!(
                        "no automatic name for {what}: no title or prompt found; name kept"
                    )));
                }
                save_registry(reg_path, &reg).map_err(io)?;
                println!("RENAMED {}", label(&sid, &sessions(&reg)[&sid]));
                return Ok(Some(0));
            }
            Action::Resume { id } => {
                save_registry_noted(reg_path, &reg);
                let sid = find_session(&reg, id, st.opencode)?;
                let rec = &sessions(&reg)[&sid];
                if transcript_gone(rec) {
                    // claude can not resume a chat whose transcript it deleted
                    return Err(ConfigError(format!("the transcript of {} is gone", label(&sid, rec))));
                }
                println!("SESSION {}", label(&sid, rec));
                let cmd =
                    if is_opencode(rec) { format!("opencode -s {sid}") } else { format!("claude --resume {sid}") };
                match rec.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()) {
                    Some(cwd) => println!("{}", util::cd_then(Path::new(cwd), &cmd)),
                    None => println!("{cmd}"),
                }
                return Ok(Some(0));
            }
            Action::Load { id } => {
                save_registry_noted(reg_path, &reg);
                let sid = find_session(&reg, id, st.opencode)?;
                let rec = sessions(&reg)[&sid].clone();
                let file = PathBuf::from(rec.get("file").and_then(Value::as_str).unwrap_or(""));
                if !fs::metadata(&file).is_ok_and(|m| m.is_file()) {
                    return Err(ConfigError(format!("the transcript of {} is gone", label(&sid, &rec))));
                }
                let entries = read_transcript(&file)
                    // lint-allow(flattened-error): printed as SESSION ERROR and the command ends; no one reads a source chain
                    .map_err(|e| ConfigError(format!("could not read the transcript of {}: {e}", label(&sid, &rec))))?;
                let text = session_text(&sid, &rec, &entries);
                let written = write_outputs(
                    out_dir,
                    &[(format!("sessions/{sid}"), file.to_string_lossy().into_owned(), text.clone())],
                )
                .map_err(io)?;
                let n = chars(&text);
                println!("SESSION {}", label(&sid, &rec));
                println!("{n:>7} chars  {}", written[0].display());
                println!("total: 1 session, {n} chars (~{}k tokens)", n / CHARS_PER_K);
                // one chat, against every chat up to it (last active at or before it)
                let lib = chats_up_to(
                    chat_catalog(&reg, &[], st.opencode).iter().map(|s| &sessions(&reg)[s]),
                    &last_of(&rec),
                );
                // lint-allow(result-to-default): a chat file that cannot be stat'ed counts zero bytes in the usage note
                let bytes = fs::metadata(&file).map_or(0, |m| m.len());
                if let Some(note) = usage_of_chats(cfg, cfg_path, &[(n, bytes)], lib) {
                    println!("{note}");
                }
                return Ok(Some(0));
            }
            Action::Mark { id, note } => {
                save_registry_noted(reg_path, &reg);
                let (sid, open) = chat_to_mark(&reg, id.as_deref(), st.opencode)?;
                let path = marks::path_near(reg_path);
                let again = marks::mark(&path, &sid, note).map_err(io)?;
                let what = match sessions(&reg).get(&sid) {
                    Some(rec) => chat_label(&sid, rec),
                    None if open => format!("this chat ({sid})"),
                    None => format!("({sid})"),
                };
                let note = marks::clean_note(note);
                println!(
                    "{} {what}{}",
                    match (again, note.is_empty()) {
                        (false, _) => "MARKED",
                        (true, false) => "MARK UPDATED",
                        (true, true) => "ALREADY MARKED",
                    },
                    if note.is_empty() { String::new() } else { format!(": {note}") }
                );
                println!("find it again: the Marked chip in /load-context, or `researcher --marked`");
                return Ok(Some(0));
            }
            Action::Unmark { id } => {
                save_registry_noted(reg_path, &reg);
                // a mark can always be taken off, also of an opencode chat while those are off
                let (sid, open) = chat_to_mark(&reg, id.as_deref(), /* opencode = */ true)?;
                let what = match sessions(&reg).get(&sid) {
                    Some(rec) => chat_label(&sid, rec),
                    None if open => format!("this chat ({sid})"),
                    None => format!("({sid})"),
                };
                if marks::unmark(&marks::path_near(reg_path), &sid).map_err(io)? {
                    println!("UNMARKED {what}");
                } else {
                    println!("NOT MARKED {what}");
                }
                return Ok(Some(0));
            }
            Action::Marked => {
                save_registry_noted(reg_path, &reg);
                let all = marks::load(&marks::path_near(reg_path));
                if all.is_empty() {
                    println!("no marked chats yet (in a chat: `researcher --mark \"note\"`)");
                    return Ok(Some(0));
                }
                let mut items: Vec<(&String, &marks::Mark)> = all.iter().collect();
                items.sort_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(b.0)));
                println!("{} marked chats; newest mark first", items.len());
                for (sid, m) in items {
                    let note = if m.note.is_empty() { String::new() } else { format!("  [{}]", m.note) };
                    match sessions(&reg).get(sid) {
                        Some(rec) => println!(
                            "{sid}  marked {:16}  active {:16}  {}{note}",
                            m.at,
                            when(rec),
                            chat_label_short(rec)
                        ),
                        None => println!(
                            "{sid}  marked {:16}  (not in the chat list: still open, or its transcript is gone){note}",
                            m.at
                        ),
                    }
                }
                return Ok(Some(0));
            }
            Action::List { .. } => {
                save_registry_noted(reg_path, &reg);
            }
        }
        Ok(None)
    })();
    match result {
        Ok(Some(code)) => return code,
        Ok(None) => {}
        Err(e) => {
            println!("SESSION ERROR: {e}");
            return 8;
        }
    }
    let Action::List { limit } = *action else { return 0 };
    // --context also registers sessions that were open a moment ago; the list shows closed ones
    let now = now_secs();
    let closed = |r: &Value| r.get("mtime").and_then(Value::as_f64).is_none_or(|m| now - m >= st.idle_minutes * 60.0);
    let mut items: Vec<(&String, &Value)> = sessions(&reg)
        .iter()
        .filter(|(_, r)| closed(r) && (st.opencode || !is_opencode(r)) && !transcript_gone(r))
        .collect();
    items.sort_by_key(|(_, r)| std::cmp::Reverse(last_of(r)));
    println!("{} closed sessions tracked ({added} new); newest first", items.len());
    for (sid, rec) in items.iter().take(limit) {
        println!("{sid}  {:16}  {}", when(rec), rec_name(rec));
    }
    if items.len() > limit {
        println!("... {} more (--limit N)", items.len() - limit);
    }
    0
}

/// A Claude Code chat whose transcript file was deleted (Claude does it after its retention
/// period): listed and resumed no more. opencode records are pruned elsewhere; a record that
/// names no file is kept.
fn transcript_gone(rec: &Value) -> bool {
    !is_opencode(rec)
        && rec.get("file").and_then(Value::as_str).is_some_and(|f| !f.is_empty() && !Path::new(f).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_file_of_another_load_stays_an_old_one_goes() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("out");
        let doc = |n: &str| (n.to_string(), "src".to_string(), "text".to_string());
        let a = write_outputs(&d, &[doc("sessions - a")]).unwrap();
        let b = write_outputs(&d, &[doc("sessions - b")]).unwrap();
        assert!(a[0].is_file() && b[0].is_file(), "a is fresh: another session may be reading it");
        let old = std::time::SystemTime::now() - KEEP_FRESH - std::time::Duration::from_secs(60);
        fs::File::options().write(true).open(&a[0]).and_then(|f| f.set_modified(old)).unwrap();
        write_outputs(&d, &[doc("sessions - c")]).unwrap();
        assert!(!a[0].exists(), "an old file of an earlier load is removed");
        assert!(b[0].is_file());
    }
}
