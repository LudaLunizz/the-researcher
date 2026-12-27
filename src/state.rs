// SPDX-License-Identifier: MIT
//! Small state files next to the config: `names.json` (display names of documents and research
//! sets; the library is never touched) and `ui.json` (the last time chip and grouping per tab).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::bands::Chip;
use crate::kinds::{Grouping, TabKind};
use crate::library::{self, Choices};

/// The state files that hold document ids. `retitle::rename_in_state` must list every one of them,
/// or a rename leaves stale ids behind.
pub(crate) const CHOICES_FILE: &str = "choices.json";
/// Display names: `{"docs": {id: name}, "sets": {set: name}}`.
pub(crate) const NAMES_FILE: &str = "names.json";
/// Profiles with their presets of document ids.
pub(crate) const PROFILES_FILE: &str = "profiles.json";

/// {id: name} under `key` ("docs" or "sets") of names.json.
pub(crate) fn names(path: &Path, key: &str) -> BTreeMap<String, String> {
    library::load_choices(path)
        .get(key)
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
        .unwrap_or_default()
}

/// Apply renames under `key` ("" removes the name) and save.
///
/// # Errors
/// The I/O error when the names file can not be written.
#[expect(clippy::expect_used, reason = "the entry was just made an object")]
pub(crate) fn rename(path: &Path, key: &str, changes: &BTreeMap<String, String>) -> std::io::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    library::update_choices(path, |all| {
        let entry = all.entry(key.to_string()).or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        let m = entry.as_object_mut().expect("just made an object");
        for (id, name) in changes {
            if name.is_empty() {
                m.remove(id);
            } else {
                m.insert(id.clone(), Value::String(name.clone()));
            }
        }
    })
}

/// The record of a tab's window look: each tab has its own (the code tab once read research's).
fn ui_key(kind: TabKind) -> &'static str {
    if kind.is_chats() {
        "chats"
    } else if kind.is_code() {
        "code"
    } else {
        "research"
    }
}

/// (chip, group by time) last used in a tab; first run: chats on Week by time, research and code
/// on All by folder.
pub(crate) fn ui(path: &Path, kind: TabKind) -> (Chip, Grouping) {
    let chats = kind.is_chats();
    let all: Choices = library::load_choices(path);
    let rec = all.get(ui_key(kind));
    let chip = rec.and_then(|r| r.get("chip")).and_then(Value::as_str).and_then(Chip::from_key);
    let group = rec
        .and_then(|r| r.get("group"))
        .and_then(Value::as_str)
        .map(|g| if g == "time" { Grouping::Time } else { Grouping::Folder });
    let by_default = if chats { Grouping::Time } else { Grouping::Folder };
    (chip.unwrap_or(if chats { Chip::Week } else { Chip::All }), group.unwrap_or(by_default))
}

/// Save the window look (chip, grouping) for the chats, research or code tab.
///
/// # Errors
/// The I/O error when the file can not be written.
pub(crate) fn save_ui(path: &Path, kind: TabKind, chip: Chip, group: Grouping) -> std::io::Result<()> {
    library::update_choices(path, |all| {
        all.insert(
            ui_key(kind).to_string(),
            json!({"chip": chip.key(), "group": if group.is_time() { "time" } else { "folder" }}),
        );
    })
}

/// The presets of a project profile in profiles.json, in saved order: name → {"code" |
/// "chats" | "research" → row ids}.
pub(crate) fn profile_presets(path: &Path, profile: &str) -> Vec<(String, BTreeMap<String, Vec<String>>)> {
    let all = library::load_choices(path);
    let Some(presets) = all.get(profile).and_then(|p| p.get("presets")).and_then(Value::as_object) else {
        return Vec::new();
    };
    presets
        .iter()
        .map(|(name, kinds)| {
            let lists = ["code", "chats", "research"]
                .iter()
                .map(|k| {
                    let ids = kinds
                        .get(*k)
                        .and_then(Value::as_array)
                        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).map(str::to_string).collect());
                    (k.to_string(), ids)
                })
                .collect();
            (name.clone(), lists)
        })
        .collect()
}

/// Save (or replace) one preset of a profile.
///
/// # Errors
/// The I/O error when the presets file can not be written.
pub(crate) fn save_profile_preset(
    path: &Path,
    profile: &str,
    preset: &str,
    lists: &BTreeMap<String, Vec<String>>,
) -> std::io::Result<()> {
    library::update_choices(path, |all| {
        let entry = all.entry(profile.to_string()).or_insert_with(|| json!({"presets": {}}));
        if !entry.get("presets").is_some_and(Value::is_object) {
            *entry = json!({"presets": {}});
        }
        entry["presets"][preset] = json!(lists);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_from_many_threads_all_land() {
        let dir = tempfile::tempdir().unwrap();
        let n = dir.path().join("names.json");
        let hs: Vec<_> = (0..16)
            .map(|i| {
                let n = n.clone();
                std::thread::spawn(move || {
                    rename(&n, "docs", &BTreeMap::from([(format!("doc-{i}"), "x".to_string())])).unwrap();
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(names(&n, "docs").len(), 16);
    }

    #[test]
    fn names_and_ui_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (n, u) = (d.join("names.json"), d.join("ui.json"));
        let (n, u) = (n.as_path(), u.as_path());
        assert_eq!(ui(u, TabKind::Chats), (Chip::Week, Grouping::Time));
        assert_eq!(ui(u, TabKind::Research), (Chip::All, Grouping::Folder));
        save_ui(u, TabKind::Chats, Chip::Month, Grouping::Folder).unwrap();
        assert_eq!(ui(u, TabKind::Chats), (Chip::Month, Grouping::Folder));
        assert_eq!(ui(u, TabKind::Research), (Chip::All, Grouping::Folder));
        // the code tab has its own look: research on Week does not hide older source files
        save_ui(u, TabKind::Research, Chip::Week, Grouping::Time).unwrap();
        assert_eq!(ui(u, TabKind::Code), (Chip::All, Grouping::Folder));
        save_ui(u, TabKind::Code, Chip::Day, Grouping::Time).unwrap();
        assert_eq!(ui(u, TabKind::Code), (Chip::Day, Grouping::Time));
        assert_eq!(ui(u, TabKind::Research), (Chip::Week, Grouping::Time));
        let ch = |k: &str, v: &str| BTreeMap::from([(k.to_string(), v.to_string())]);
        rename(n, "docs", &ch("rust/linux", "Linux notes")).unwrap();
        rename(n, "sets", &ch("rust", "Rust")).unwrap();
        assert_eq!(names(n, "docs"), ch("rust/linux", "Linux notes"));
        rename(n, "docs", &ch("rust/linux", "")).unwrap();
        assert!(names(n, "docs").is_empty());
        assert_eq!(names(n, "sets"), ch("rust", "Rust"));
        let p = d.join("profiles.json");
        let p = p.as_path();
        assert_eq!(
            profile_presets(p, "app"),
            [] as [(
                std::string::String,
                std::collections::BTreeMap<std::string::String, std::vec::Vec<std::string::String>>
            ); 0]
        );
        let lists = BTreeMap::from([("code".to_string(), vec!["src/gui.rs".to_string()])]);
        save_profile_preset(p, "app", "gui", &lists).unwrap();
        save_profile_preset(p, "app", "full", &BTreeMap::new()).unwrap();
        let got = profile_presets(p, "app");
        assert_eq!(got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["gui", "full"]);
        assert_eq!(got[0].1["code"], ["src/gui.rs"]);
        assert_eq!(got[0].1["chats"], [] as [std::string::String; 0]);
    }
}
