// SPDX-License-Identifier: MIT
//! Marked chats: `marks.json` next to the config holds the chats the user set apart ("I will come
//! back to this one") with an optional note and the time they were marked. The chat transcripts
//! are never touched; a mark is only a line in this file, so it works for Claude Code and opencode
//! chats alike and survives a chat being moved or renamed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde_json::{Value, json};

use crate::library::{self, Choices};
use crate::util;

/// One mark: when it was placed and the note that went with it (may be empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub at: String,
    pub note: String,
}

/// The marks file that sits in the same folder as `any_config_file` (config.toml, sessions.json).
pub(crate) fn path_near(any_config_file: &Path) -> PathBuf {
    util::join(&util::dirname(any_config_file), "marks.json")
}

/// {chat id: mark}. A missing or unreadable file is an empty list (an unreadable one is set
/// aside, like the other state files).
pub(crate) fn load(path: &Path) -> BTreeMap<String, Mark> {
    library::load_choices(path)
        .into_iter()
        .map(|(id, v)| {
            let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            (id, Mark { at: text("at"), note: text("note") })
        })
        .collect()
}

fn save(path: &Path, marks: &BTreeMap<String, Mark>) -> std::io::Result<()> {
    let all: Choices = marks.iter().map(|(id, m)| (id.clone(), json!({"at": m.at, "note": m.note}))).collect();
    library::save_choices(path, &all)
}

/// Run `f` (read, change, write the marks) while holding `marks.json.lock`, so a `/mark` in one
/// chat and the window's Load in another can not both read the old list and the last write win.
/// When the lock file can not be made, `f` runs anyway (as before: one write still lands whole).
pub(crate) fn locked<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let lock_path = util::with_suffix(path, ".lock");
    // lint-allow(drop-call-result): the lock is best effort; without the folder the open below fails and the mark goes unlocked
    let _ = util::make_parent(&lock_path);
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path);
    let held = file.as_ref().is_ok_and(|f| f.lock().is_ok());
    let out = f();
    if held && let Ok(f) = &file {
        let _ = f.unlock();
    }
    out
}

/// A note kept to one short line.
pub(crate) fn clean_note(note: &str) -> String {
    let one: String = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 120 { format!("{}…", one.chars().take(119).collect::<String>()) } else { one }
}

/// Place (or update) the mark of `id`. Returns true when the chat was already marked.
///
/// # Errors
/// The I/O error when the marks file can not be written.
pub(crate) fn mark(path: &Path, id: &str, note: &str) -> std::io::Result<bool> {
    locked(path, || mark_now(path, id, note))
}

fn mark_now(path: &Path, id: &str, note: &str) -> std::io::Result<bool> {
    let mut all = load(path);
    let note = clean_note(note);
    let at = ZonedDateTime::now().strftime("%Y-%m-%d %H:%M").to_string();
    let again = match all.get(id) {
        // marking again without a note keeps the old note and the original day
        Some(_) if note.is_empty() => return Ok(true),
        Some(_) => true,
        None => false,
    };
    all.insert(id.to_string(), Mark { at, note });
    save(path, &all)?;
    Ok(again)
}

/// Take the mark of `id` away. Returns true when there was one.
///
/// # Errors
/// The I/O error when the marks file can not be written.
pub(crate) fn unmark(path: &Path, id: &str) -> std::io::Result<bool> {
    locked(path, || unmark_now(path, id))
}

fn unmark_now(path: &Path, id: &str) -> std::io::Result<bool> {
    let mut all = load(path);
    if all.remove(id).is_none() {
        return Ok(false);
    }
    save(path, &all)?;
    Ok(true)
}

/// Apply the changes made in the window (id → marked or not) in one write. A chat that is
/// already marked keeps its note and day.
///
/// # Errors
/// The I/O error when the marks file can not be written.
pub(crate) fn apply(path: &Path, changes: &BTreeMap<String, bool>) -> std::io::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    locked(path, || apply_now(path, changes))
}

fn apply_now(path: &Path, changes: &BTreeMap<String, bool>) -> std::io::Result<()> {
    let mut all = load(path);
    let at = ZonedDateTime::now().strftime("%Y-%m-%d %H:%M").to_string();
    for (id, on) in changes {
        if *on {
            all.entry(id.clone()).or_insert_with(|| Mark { at: at.clone(), note: String::new() });
        } else {
            all.remove(id);
        }
    }
    save(path, &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_from_many_threads_all_land() {
        let (_d, p) = tmp();
        let hs: Vec<_> = (0..16)
            .map(|i| {
                let p = p.clone();
                std::thread::spawn(move || mark(&p, &format!("chat-{i}"), "n").unwrap())
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(load(&p).len(), 16);
    }

    fn tmp() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("marks.json");
        (d, p)
    }

    #[test]
    fn mark_note_unmark() {
        let (_dir, p) = tmp();
        assert!(load(&p).is_empty());
        assert!(!mark(&p, "abc", "  the   long\nrefactor ").unwrap());
        assert_eq!(load(&p)["abc"].note, "the long refactor");
        assert!(mark(&p, "abc", "new note").unwrap()); // already marked: the note is replaced
        assert_eq!(load(&p)["abc"].note, "new note");
        assert!(mark(&p, "abc", "").unwrap()); // no note given: nothing is lost
        assert_eq!(load(&p)["abc"].note, "new note");
        assert!(unmark(&p, "abc").unwrap());
        assert!(!unmark(&p, "abc").unwrap());
        assert!(load(&p).is_empty());
    }

    #[test]
    fn window_changes_keep_notes() {
        let (_dir, p) = tmp();
        mark(&p, "keep", "important").unwrap();
        let changes =
            BTreeMap::from([("keep".to_string(), true), ("new".to_string(), true), ("gone".to_string(), false)]);
        mark(&p, "gone", "x").unwrap();
        apply(&p, &changes).unwrap();
        let m = load(&p);
        assert_eq!(m["keep"].note, "important");
        assert_eq!(m["new"].note, "");
        assert!(!m.contains_key("gone"));
    }

    #[test]
    fn long_notes_are_cut() {
        let c = clean_note(&"x".repeat(300));
        assert_eq!(c.chars().count(), 120);
        assert!(c.ends_with('…'));
    }
}
