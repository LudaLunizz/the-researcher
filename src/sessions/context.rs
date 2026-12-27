// SPDX-License-Identifier: MIT
//! `--context`: the chats tab, its presets, loading the picked chats and the usage note.

use super::{
    find_session, is_opencode, load_registry, read_transcript, rec_name, save_registry, scan_sessions, session_text,
    sessions, set_name, settings, write_outputs,
};
use crate::kinds::{Mode, Role, TabKind};
use crate::library::{self, Choices, Config, ConfigError, Section, SetKind};
use crate::marks;
use crate::popup;
use crate::usage::CHARS_PER_K;
use crate::util::{self, chars, py_strip};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The preset used when none is named.
pub(crate) const DEFAULT_PRESET: &str = "default";

/// What a chat is called in the picker: a name the user gave it (here, or with Claude Code's
/// `/rename`), otherwise its first prompt.
pub(super) fn shown_name(rec: &Value) -> String {
    let first = rec.get("first").and_then(Value::as_str).filter(|f| !f.is_empty());
    let given = matches!(rec.get("name_source").and_then(Value::as_str), Some("manual" | "custom"));
    match first {
        Some(f) if !given => f.to_string(),
        _ => rec_name(rec).to_string(),
    }
}

/// The chat a mark goes on: the one named (a full id or a prefix), else the chat that runs this
/// (Claude Code tells its id; inside opencode it must be named). The bool: it is the running chat.
pub(super) fn chat_to_mark(
    reg: &Map<String, Value>,
    ident: Option<&str>,
    opencode: bool,
) -> Result<(String, bool), ConfigError> {
    if let Some(i) = ident.filter(|i| !py_strip(i).is_empty()) {
        return find_session(reg, i, opencode).map(|s| (s, false));
    }
    let me = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default().to_lowercase();
    if me.is_empty() {
        return Err(ConfigError(
            "this chat's id is not known here (only Claude Code tells it); name the chat with --chat ID \
             (`researcher --sessions` lists the ids)"
                .into(),
        ));
    }
    Ok((me, true))
}

/// A chat's name for the list of marks (what the picker shows).
pub(super) fn chat_label_short(rec: &Value) -> String {
    format!("\"{}\"", shown_name(rec))
}

pub(super) fn chat_label(sid: &str, rec: &Value) -> String {
    format!("\"{}\" ({sid})", shown_name(rec))
}

/// The heading a chat sits under: its project folder (~ for the home folder).
pub(super) fn chat_folder(rec: &Value) -> String {
    match rec.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()) {
        Some(c) => util::tilde(Path::new(c)),
        None => rec.get("project").and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

pub(super) fn last_of(rec: &Value) -> String {
    ["last", "started"]
        .iter()
        .filter_map(|k| rec.get(*k).and_then(Value::as_str))
        .find(|t| !t.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Every chat that can be loaded, by folder (the folder used most recently first), newest first
/// inside a folder.
/// `opencode` = opencode's chats count (`[sessions] opencode`).
pub(super) fn chat_catalog(reg: &Map<String, Value>, skip: &[&str], opencode: bool) -> Vec<String> {
    /// (folder, its newest last-active time, [(last-active, session id)])
    type Folder = (String, String, Vec<(String, String)>);
    let mut by_folder: Vec<Folder> = Vec::new();
    for (sid, rec) in sessions(reg) {
        let file = rec.get("file").and_then(Value::as_str).unwrap_or("");
        if skip.contains(&sid.as_str())
            || (!opencode && is_opencode(rec))
            || !fs::metadata(file).is_ok_and(|m| m.is_file())
        {
            continue;
        }
        let (folder, last) = (chat_folder(rec), last_of(rec));
        match by_folder.iter_mut().find(|(f, _, _)| *f == folder) {
            Some((_, newest, v)) => {
                if last > *newest {
                    newest.clone_from(&last);
                }
                v.push((last, sid.clone()));
            }
            None => by_folder.push((folder, last.clone(), vec![(last, sid.clone())])),
        }
    }
    by_folder.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    by_folder
        .into_iter()
        .flat_map(|(_, _, mut v)| {
            v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            v.into_iter().map(|(_, sid)| sid)
        })
        .collect()
}

/// (chats, characters) of the chats last active at or before `cutoff` (all of them when the
/// cutoff is unknown): what loading everything up to that chat would have cost.
pub(super) fn chats_up_to<'a>(recs: impl Iterator<Item = &'a Value>, cutoff: &str) -> (usize, usize) {
    recs.filter(|r| cutoff.is_empty() || last_of(r).as_str() <= cutoff)
        .fold((0, 0), |(n, c), r| (n + 1, c + chat_chars(r) as usize))
}

pub(super) fn str_set(rec: Option<&Value>, key: &str) -> BTreeSet<String> {
    rec.and_then(|r| r.get(key))
        .and_then(Value::as_array)
        .map_or_else(BTreeSet::new, |a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
}

/// One popup section per preset. Like a custom set: nothing ticked on first use, chats added
/// since the preset was saved show NEW but are never ticked on their own, and Remember is only
/// pre-ticked on first use (new chats come all the time; a one-off load must not replace the
/// preset).
pub(super) fn chat_sections(names: &[String], catalog: &[String], presets: &Choices, mode: Mode) -> Vec<Section> {
    let setup = mode.is_setup();
    names
        .iter()
        .map(|n| {
            let rec = presets.get(n);
            let selected = str_set(rec, "selected");
            let known = str_set(rec, "known");
            let new: BTreeSet<String> = match rec {
                Some(_) => catalog.iter().filter(|d| !known.contains(*d)).cloned().collect(),
                None => BTreeSet::new(),
            };
            let main: Vec<String> = catalog.iter().filter(|d| selected.contains(*d)).cloned().collect();
            let other: Vec<String> = catalog.iter().filter(|d| !selected.contains(*d)).cloned().collect();
            Section {
                name: n.clone(),
                kind: SetKind::Custom,
                docs: catalog.to_vec(),
                ticked: main.iter().cloned().collect(),
                asked: !main.is_empty(),
                main,
                other,
                new,
                remember: rec.is_none() || setup,
                first: rec.is_none(),
            }
        })
        .collect()
}

pub(crate) struct ContextArgs<'a> {
    pub names: &'a [String],
    pub mode: Mode,
    pub list: bool,
    pub reg_path: &'a Path,
    pub presets_path: &'a Path,
    pub out_dir: &'a Path,
    pub cfg_path: &'a Path,
    pub ui_path: &'a Path,
}

pub(super) fn chat_chars(rec: &Value) -> u64 {
    rec.get("chars").and_then(Value::as_u64).unwrap_or(0)
}

/// Log a chat load (and send it when sharing is on). Returns the sharing note, if any.
pub(super) fn usage_of_chats(
    cfg: &Config,
    cfg_path: &Path,
    loaded: &[(usize, u64)],
    lib: (usize, usize),
) -> Option<&'static str> {
    if loaded.is_empty() || !crate::usage::enabled(cfg) {
        return None;
    }
    // lint-allow(swallowed-error): a usage record that cannot be made means no note, a load never fails for it
    let rec = crate::usage::chat_record(loaded, lib).ok()?;
    crate::usage::finish(cfg, cfg_path, &rec)
}

/// The chats side of a load, ready for the popup.
pub(crate) struct Chats {
    pub(super) presets: Choices,
    pub(super) names: Vec<String>,
    pub(super) reg: Map<String, Value>,
    pub(super) catalog: Vec<String>,
    pub secs: Vec<Section>,
    /// The other tab of a load that started on research: quiet, and only loaded when ticked.
    pub(super) role: Role,
}

/// Find the chats for `--context [PRESET ...]` (or, as the second tab, the preset `default`).
/// Err(code) = stop with that exit code (the message is printed, unless secondary).
///
/// # Errors
/// [`util::Exit`] with the exit code when the load ends before the window, after saying why (including a clean `0` when nothing is left to load).
pub(crate) fn prep(cfg: &Config, a: &ContextArgs, role: Role) -> Result<Chats, util::Exit> {
    let secondary = role.is_secondary();
    let say = |m: String| {
        if !secondary {
            println!("{m}");
        }
    };
    let Some(st) = settings(cfg) else {
        say("SESSIONS OFF: add `[sessions]` with `enabled = true` to the config to load earlier chats; nothing done"
            .into());
        return Err(util::Exit(7));
    };
    let presets = library::load_choices(a.presets_path);
    if a.list {
        if presets.is_empty() {
            println!("no context presets saved yet");
        }
        for (n, rec) in &presets {
            let k = str_set(Some(rec), "selected").len();
            println!("{n:20} {k:>4} chats");
        }
        return Err(util::Exit(0));
    }
    if st.load_only {
        say("LOAD ONLY: reply in one line whether it loaded; no summary, no question".into());
    }
    let names: Vec<String> = if a.names.is_empty() {
        vec![DEFAULT_PRESET.to_string()]
    } else {
        library::dedupe(a.names.iter().map(|n| n.trim().to_lowercase()))
    };
    let bad: Vec<&str> = names.iter().filter(|n| !popup::valid_preset(n)).map(String::as_str).collect();
    if !bad.is_empty() {
        say(format!("bad preset name(s): {} (use {})", bad.join(", "), crate::popup::PRESET_RULE));
        return Err(util::Exit(crate::EXIT_NAME));
    }

    // the chat that runs this is never offered; chats closed a moment ago are
    let me = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default().to_lowercase();
    let mut reg = load_registry(a.reg_path);
    let mut live = None; // inside opencode: the opencode chat that runs this
    scan_sessions(&mut reg, &st, 0.0, &me, a.reg_path, role, &mut live);
    if let Err(e) = save_registry(a.reg_path, &reg) {
        say(format!("could not save the session registry to {}: {e}", a.reg_path.display()));
    }
    let catalog = chat_catalog(&reg, &[&me, live.as_deref().unwrap_or("")], st.opencode);
    if catalog.is_empty() {
        if st.opencode {
            say(format!(
                "NO CHATS: no earlier Claude Code ({}) or opencode chats; nothing loaded",
                st.projects_dir.display()
            ));
        } else {
            say(format!("NO CHATS: no earlier Claude Code chats in {}; nothing loaded", st.projects_dir.display()));
        }
        return Err(util::Exit(0));
    }
    let mut secs = chat_sections(&names, &catalog, &presets, a.mode);
    if secondary {
        for s in &mut secs {
            s.remember = false; // a second tab never saves a preset unless the user asks
        }
    }
    Ok(Chats { presets, names, reg, catalog, secs, role })
}

/// The popup tab of the chats.
/// `setup`: the preset window, which shows the saved ticks; a load window always opens on All
/// with nothing ticked and every chat in view (the grouping is remembered).
pub(crate) fn tab(c: &Chats, ui_path: &Path, mode: Mode) -> popup::Tab {
    let setup = mode.is_setup();
    let (chip, group) = crate::state::ui(ui_path, TabKind::Chats);
    let chip = if setup { chip } else { crate::bands::Chip::All };
    let mut look = popup::Look { kind: TabKind::Chats, chip, group, start_empty: !setup, ..popup::Look::default() };
    look.taken = c.presets.keys().cloned().collect();
    let map = sessions(&c.reg);
    let mut sizes = popup::Sizes::new();
    let all_marks = marks::load(&marks::path_near(ui_path));
    for sid in &c.catalog {
        let rec = &map[sid];
        look.labels.insert(sid.clone(), shown_name(rec));
        if let Some(first) = rec.get("first").and_then(Value::as_str).filter(|f| !f.is_empty()) {
            look.defaults.insert(sid.clone(), first.to_string());
        }
        look.groups.insert(sid.clone(), chat_folder(rec));
        if let Some(m) = all_marks.get(sid) {
            look.marks.insert(sid.clone(), m.note.clone());
        }
        let when = crate::bands::parse_iso(&last_of(rec))
            .or_else(|| rec.get("mtime").and_then(Value::as_f64).map(|m| m as i64));
        if let Some(w) = when {
            look.times.insert(sid.clone(), w);
            // the local day, like the Today / Yesterday headings (the record holds UTC)
            look.notes.insert(sid.clone(), crate::bands::local(w).strftime("%Y-%m-%d").to_string());
        }
        sizes.insert(sid.clone(), chat_chars(rec) as usize);
    }
    popup::Tab { sections: c.secs.clone(), sizes, look }
}

/// Put the remembered picks into the presets (a new name moves the ticks: the old name goes).
/// `away`: a saved chat the window could not show (its drive is not mounted, or it is the running
/// chat); it keeps its tick, as the user could not untick it. Returns true when something changed.
pub(super) fn save_presets(
    presets: &mut Choices,
    picks: &[popup::Pick],
    catalog: &[String],
    setup: bool,
    away: &dyn Fn(&String) -> bool,
) -> bool {
    let mut saved_any = false;
    let in_view: BTreeSet<&String> = catalog.iter().collect();
    for p in picks.iter().filter(|p| p.remember || setup) {
        let old = presets.get(&p.name);
        let kept = |key: &str| -> Vec<String> {
            str_set(old, key).into_iter().filter(|d| !in_view.contains(d) && away(d)).collect()
        };
        let mut selected: Vec<String> = catalog.iter().filter(|d| p.ticked.contains(*d)).cloned().collect();
        selected.extend(kept("selected"));
        let mut known: Vec<String> = catalog.to_vec();
        known.extend(kept("known"));
        let to = if p.save_as.is_empty() { p.name.clone() } else { p.save_as.clone() };
        if to != p.name && presets.remove(&p.name).is_some() {
            println!("RENAMED context preset {} to {to}", p.name);
        }
        presets.insert(to.clone(), json!({"selected": selected, "known": known}));
        println!("SAVED context preset {to}: {} of {} chats", p.ticked.len(), catalog.len());
        saved_any = true;
    }
    saved_any
}

/// Save and load what was picked (`picks` None: no popup, the saved presets). Returns the exit
/// code.
pub(crate) fn finish(c: Chats, cfg: &Config, a: &ContextArgs, picks: Option<popup::TabPick>) -> i32 {
    let Chats { mut presets, names, mut reg, catalog, secs, role } = c;
    let secondary = role.is_secondary();
    let unsaved: Vec<&str> = names.iter().filter(|n| !presets.contains_key(*n)).map(String::as_str).collect();
    if picks.is_none() && !unsaved.is_empty() {
        if !secondary {
            println!("NO POPUP: context preset {} has no saved choice yet; nothing loaded", unsaved.join(", "));
            return 5;
        }
        return 0;
    }
    // a saved preset can name a chat whose transcript was deleted since (the popup just drops it;
    // a profile preset passes it on)
    let all: BTreeSet<&String> = catalog.iter().collect();
    let saved: Vec<String> = match &picks {
        None => names.iter().flat_map(|n| str_set(presets.get(n), "selected")).collect(),
        Some(t) => t.picks.iter().flat_map(|p| p.ticked.iter().cloned()).collect(),
    };
    // the running chat (and the live opencode one) is left out of the catalog, but not gone
    let on_disk = |d: &String| {
        sessions(&reg)
            .get(d)
            .and_then(|r| r.get("file"))
            .and_then(Value::as_str)
            .is_some_and(|f| std::path::Path::new(f).is_file())
    };
    let gone = library::dedupe(saved.into_iter().filter(|d| !all.contains(d) && !on_disk(d)));
    let picks = match picks {
        Some(t) => {
            // a load window always opens on All: only the setup window changes the saved chip
            let chip = if a.mode.is_setup() { t.chip } else { crate::state::ui(a.ui_path, TabKind::Chats).0 };
            if let Err(e) = crate::state::save_ui(a.ui_path, TabKind::Chats, chip, t.group) {
                println!("could not save the window settings to {}: {e}", a.ui_path.display());
            }
            if !t.marks.is_empty() {
                match marks::apply(&marks::path_near(a.reg_path), &t.marks) {
                    Ok(()) => {
                        for (sid, on) in &t.marks {
                            let what =
                                sessions(&reg).get(sid).map_or_else(|| format!("({sid})"), |r| chat_label(sid, r));
                            println!("{} {what}", if *on { "MARKED" } else { "UNMARKED" });
                        }
                    }
                    Err(e) => println!("could not save the marks to {}: {e}", marks::path_near(a.reg_path).display()),
                }
            }
            if !t.renames.is_empty() {
                // renamed in the file as it is now: a rename another run saved meanwhile stays
                let mut fresh = load_registry(a.reg_path);
                for (sid, name) in &t.renames {
                    let done = set_name(&mut reg, sid, name);
                    set_name(&mut fresh, sid, name);
                    let what = chat_label(sid, &sessions(&reg)[sid]);
                    if done {
                        println!("RENAMED {what}");
                    } else {
                        println!("NOT RENAMED {what}: no automatic name (no title or prompt found)");
                    }
                }
                if let Err(e) = save_registry(a.reg_path, &fresh) {
                    println!("could not save the session registry to {}: {e}", a.reg_path.display());
                }
            }
            t.picks
        }
        None => secs
            .iter()
            .map(|s| popup::Pick {
                name: s.name.clone(),
                ticked: s.ticked.clone(),
                remember: false,
                save_as: s.name.clone(),
                title: None,
            })
            .collect(),
    };
    // nothing ticked (the other tab left alone, only marks or names changed, or a first-use
    // Remember that was ticked for the user): no preset saved, nothing loaded. Not in `--setup`:
    // there an empty tick list is the preset to save.
    if !a.mode.is_setup() && picks.iter().all(|p| p.ticked.is_empty()) {
        return 0;
    }

    // a chat whose folder is not there (an unmounted drive) or whose file still is (the running
    // chat) is away, not deleted
    let away = |d: &String| {
        sessions(&reg).get(d).and_then(|r| r.get("file")).and_then(Value::as_str).is_some_and(|f| {
            let f = std::path::Path::new(f);
            f.is_file() || f.parent().is_some_and(|dir| !dir.is_dir())
        })
    };
    if picks.iter().any(|p| p.remember || a.mode.is_setup()) {
        // re-read under the lock: a preset another run saved meanwhile stays
        util::locked(a.presets_path, || {
            presets = library::load_choices(a.presets_path);
            if save_presets(&mut presets, &picks, &catalog, a.mode.is_setup(), &away)
                && let Err(e) = library::save_choices(a.presets_path, &presets)
            {
                println!("could not save the presets to {}: {e}", a.presets_path.display());
            }
        });
    }
    if a.mode.is_setup() {
        println!("setup only: nothing loaded");
        return 0;
    }

    let map = sessions(&reg);
    let chosen: BTreeSet<&String> = picks.iter().flat_map(|p| p.ticked.iter()).collect();
    let mut docs = Vec::new();
    let mut labels = Vec::new();
    for sid in catalog.iter().filter(|d| chosen.contains(d)) {
        let rec = &map[sid];
        let file = rec.get("file").and_then(Value::as_str).unwrap_or("").to_string();
        let entries = match read_transcript(Path::new(&file)) {
            Ok(e) => e,
            Err(e) => {
                println!("UNREADABLE  chat {} ({e})", chat_label(sid, rec));
                continue;
            }
        };
        let text = session_text(sid, rec, &entries);
        labels.push(chat_label(sid, rec));
        docs.push((format!("sessions/{sid}"), file, text));
    }
    let written = match write_outputs(a.out_dir, &docs) {
        Ok(w) => w,
        Err(e) => {
            println!("SESSION ERROR: could not write to {}: {e}", a.out_dir.display());
            return 8;
        }
    };
    let mut total = 0;
    let mut loaded = Vec::new();
    for ((label, (_, file, text)), path) in labels.iter().zip(&docs).zip(&written) {
        let n = chars(text);
        total += n;
        // lint-allow(result-to-default): a chat file that cannot be stat'ed counts zero bytes in the usage record
        loaded.push((n, fs::metadata(file).map_or(0, |m| m.len())));
        println!("CHAT {label}");
        println!("{n:>7} chars  {}", path.display());
    }
    for sid in gone {
        println!("MISSING  chat {sid} (its transcript is gone)");
    }
    println!("total: {} chats, {total} chars (~{}k tokens)", docs.len(), total / CHARS_PER_K);
    // the "whole library" of this load: every chat up to the newest one picked
    let newest = chosen.iter().filter_map(|sid| map.get(*sid)).map(last_of).max().unwrap_or_default();
    let lib = chats_up_to(catalog.iter().map(|sid| &map[sid]), &newest);
    if let Some(note) = usage_of_chats(cfg, a.cfg_path, &loaded, lib) {
        println!("{note}");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Nothing ticked in a load (only a mark placed, Remember pre-ticked on first use): no empty
    /// preset is saved. In `--setup` the empty preset is saved.
    #[test]
    fn nothing_ticked_saves_no_preset_unless_setup() {
        let tmp = tempfile::tempdir().unwrap();
        let p = |n: &str| tmp.path().join(n);
        let (reg, presets, out, cfg_path, ui) =
            (p("sessions.json"), p("contexts.json"), p("out"), p("config.toml"), p("ui.json"));
        let run = |mode: Mode| {
            let chats = Chats {
                presets: Choices::new(),
                names: vec![DEFAULT_PRESET.into()],
                reg: load_registry(&reg),
                catalog: vec!["aaaa".into()],
                secs: Vec::new(),
                role: Role::Primary,
            };
            let pick = popup::Pick {
                name: DEFAULT_PRESET.into(),
                ticked: BTreeSet::new(),
                remember: true,
                save_as: DEFAULT_PRESET.into(),
                title: None,
            };
            let t = popup::TabPick {
                kind: crate::kinds::TabKind::Chats,
                picks: vec![pick],
                renames: BTreeMap::new(),
                marks: [("aaaa".to_string(), true)].into(),
                chip: crate::bands::Chip::All,
                group: crate::kinds::Grouping::default(),
            };
            let a = ContextArgs {
                names: &[],
                mode,
                list: false,
                reg_path: &reg,
                presets_path: &presets,
                out_dir: &out,
                cfg_path: &cfg_path,
                ui_path: &ui,
            };
            finish(chats, &Config::new(), &a, Some(t))
        };
        assert_eq!(run(Mode::Load), 0);
        assert!(!presets.exists(), "an empty preset was saved");
        assert!(!out.exists(), "an empty load was written");
        assert_eq!(run(Mode::Setup), 0);
        assert!(library::load_choices(&presets).contains_key(DEFAULT_PRESET));
    }
}
