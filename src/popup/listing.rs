// SPDX-License-Identifier: MIT
//! The rows of a tab: row state, the chip and topic filters, and drawing the rows.

use super::{Look, Sizes};
use crate::bands::{self, Chip};
use crate::kinds::{Grouping, Naming, TabKind};
use crate::library::{Section, SetKind};
use crate::usage::CHARS_PER_K;
use crate::util;
use eframe::egui::{self, Color32, RichText};
use jiff::ZonedDateTime;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
pub(super) struct Row {
    pub(super) doc: String,
    pub(super) label: Option<String>,
    pub(super) default: Option<String>,
    pub(super) note: String,
    pub(super) folder: String,
    pub(super) when: Option<i64>,
    pub(super) on: bool,
    /// Ticked at some point in this window: it stays in view whatever the time chip, so what
    /// will be loaded can always be seen and unticked (and a misclick undone).
    pub(super) kept: bool,
    pub(super) readable: bool,
    pub(super) new: bool,
    /// Set apart by the user (chats): found under the Marked chip.
    pub(super) marked: bool,
    pub(super) mark_note: String,
}

impl Row {
    /// What the filter box searches, in lower case: the name shown, the saved name and the
    /// automatic one (a chat's first prompt, also once it was renamed), its folder and its id.
    pub(super) fn filter_text(&self, renames: &BTreeMap<String, String>) -> String {
        let mut t = self.shown(renames, Naming::Full);
        for extra in
            [self.label.as_deref(), self.default.as_deref(), Some(self.folder.as_str()), Some(self.doc.as_str())]
                .into_iter()
                .flatten()
        {
            t.push(' ');
            t.push_str(extra);
        }
        t.to_lowercase()
    }

    /// The name shown: a rename made in this window, else the saved label, else from the id
    /// (`Naming::Short`: only its last part, when it sits under its folder heading).
    pub(super) fn shown(&self, renames: &BTreeMap<String, String>, naming: Naming) -> String {
        let from_id = || {
            if naming == Naming::Short { self.doc.rsplit('/').next().unwrap_or(&self.doc) } else { &self.doc }
                .to_string()
        };
        match renames.get(&self.doc).map(String::as_str) {
            Some("") => self.default.clone().unwrap_or_else(from_id),
            Some(n) => n.to_string(),
            None => self.label.clone().unwrap_or_else(from_id),
        }
    }
}

pub(super) struct SectionState {
    pub(super) name: String,
    /// Display name (research sets); empty = the name.
    pub(super) title: String,
    /// The preset name to save under (chats).
    pub(super) save_as: String,
    pub(super) sub: String,
    pub(super) main: Vec<Row>,
    pub(super) other: Vec<Row>,
    pub(super) other_label: String,
    pub(super) other_open: bool,
    pub(super) saved: BTreeSet<String>,
    pub(super) first: bool,
    pub(super) remember: bool,
}

impl SectionState {
    pub(super) fn rows(&self) -> impl Iterator<Item = &Row> {
        self.main.iter().chain(&self.other)
    }

    pub(super) fn rows_mut(&mut self) -> impl Iterator<Item = &mut Row> {
        self.main.iter_mut().chain(self.other.iter_mut())
    }
}

pub(super) fn subtitle(sec: &Section, kind: TabKind) -> String {
    if kind.is_chats() {
        let kept = sec.ticked.len();
        return if sec.first {
            "new preset: nothing saved yet. Tick the chats this one needs; tick Remember to keep them as its preset."
                .into()
        } else if sec.new.is_empty() {
            format!("saved preset: {kept} chats")
        } else {
            format!("saved preset: {kept} chats, {} newer chats since (marked NEW)", sec.new.len())
        };
    }
    if sec.first {
        if sec.kind == SetKind::Custom {
            "new set: nothing saved yet. Tick the research this one needs; it is saved as its preset.".into()
        } else {
            format!("{} documents (no preset saved yet, all ticked)", sec.docs.len())
        }
    } else {
        let kept = sec.ticked.difference(&sec.new).count();
        let mut s = format!("saved preset: {kept} documents");
        if !sec.new.is_empty() {
            let _ = write!(s, ", {} new in the library", sec.new.len());
        }
        s
    }
}

pub(super) fn folder(d: &str) -> &str {
    d.rsplit_once('/').map_or("", |(f, _)| f)
}

pub(super) fn rows(docs: &[String], sec: &Section, sizes: &Sizes, look: &Look) -> Vec<Row> {
    docs.iter()
        .map(|d| {
            let readable = sizes.contains_key(d);
            Row {
                doc: d.clone(),
                label: look.labels.get(d).cloned(),
                default: look.defaults.get(d).cloned(),
                note: look.notes.get(d).cloned().unwrap_or_default(),
                folder: look.groups.get(d).cloned().unwrap_or_else(|| {
                    let f = folder(d);
                    if f.is_empty() { "(top level)".to_string() } else { format!("{f}/") }
                }),
                when: look.times.get(d).copied(),
                on: readable && !look.start_empty && sec.ticked.contains(d),
                kept: readable && !look.start_empty && sec.ticked.contains(d),
                readable,
                new: sec.new.contains(d),
                marked: look.marks.contains_key(d),
                mark_note: look.marks.get(d).cloned().unwrap_or_default(),
            }
        })
        .collect()
}

/// A rename in progress: the tab, the section, the row id ("" = the section's own name).
pub(super) struct Edit {
    pub(super) tab: usize,
    pub(super) sec: usize,
    pub(super) doc: String,
    pub(super) buf: String,
    pub(super) focus: bool,
}

/// What a frame's drawing of the rows asks for.
#[derive(Default)]
pub(super) struct Asked {
    pub(super) start: Option<(String, String)>,
    pub(super) commit: Option<(String, String)>,
    /// A row's mark was clicked: its id and whether it is now marked.
    pub(super) mark: Option<(String, bool)>,
}

/// Everything a list of rows is drawn with.
pub(super) struct View<'a> {
    pub(super) filter: &'a str,
    pub(super) chip: Chip,
    pub(super) topic: Option<&'a BTreeSet<String>>,
    pub(super) group: Grouping,
    pub(super) kind: TabKind,
    pub(super) now: &'a ZonedDateTime,
    pub(super) renames: &'a BTreeMap<String, String>,
    pub(super) sizes: &'a Sizes,
    pub(super) editing: Option<&'a mut Edit>,
}

/// Every word of the filter appears in `text`, in any order ("redirects login" finds "login
/// page flash before it redirects"); `text` and `filter` are lower case already.
pub(super) fn words_match(text: &str, filter: &str) -> bool {
    filter.split_whitespace().all(|w| text.contains(w))
}

impl View<'_> {
    pub(super) fn visible(&self, r: &Row) -> bool {
        if !chip_shows(self.chip, self.now, r) || !topic_shows(self.topic, r) {
            return false;
        }
        if self.filter.is_empty() {
            return true;
        }
        words_match(&r.filter_text(self.renames), self.filter)
    }
}

/// A row shows under the time chip when its time falls in it, or when it is kept (ticked in
/// this window): a ticked row the chip hid would still load, with no way to untick it.
pub(super) fn chip_shows(chip: Chip, now: &ZonedDateTime, r: &Row) -> bool {
    chip == Chip::All
        || r.kept
        || (chip == Chip::Marked && r.marked)
        || r.when.is_some_and(|w| chip.holds(now, &bands::local(w)))
}

/// A row shows under a topic chip when it belongs to the topic, or when it is kept (ticked).
pub(super) fn topic_shows(topic: Option<&BTreeSet<String>>, r: &Row) -> bool {
    topic.is_none_or(|t| r.kept || t.contains(&r.doc))
}

pub(super) fn draw_rows(ui: &mut egui::Ui, rows: &mut [Row], v: &mut View, indent: f32) -> Asked {
    let mut asked = Asked::default();
    let folders: HashSet<&str> = rows.iter().map(|r| r.folder.as_str()).collect();
    let folder_heads = !v.group.is_time() && (v.kind.is_chats() || folders.len() > 1);
    let naming = if folder_heads && !v.kind.is_chats() { Naming::Short } else { Naming::Full };
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if v.group.is_time() {
        order.sort_by_key(|&i| std::cmp::Reverse(rows[i].when.unwrap_or(i64::MIN))); // stable
    }
    let mut last: Option<String> = None;
    let pad = if folder_heads || v.group.is_time() { indent + 12.0 } else { indent };
    for i in order {
        let r = &mut rows[i];
        if !v.visible(r) {
            continue;
        }
        let head = if v.group.is_time() {
            Some(r.when.map_or("Unknown time", |w| bands::band(v.now, &bands::local(w)).label()).to_string())
        } else if folder_heads {
            Some(r.folder.clone())
        } else {
            None
        };
        if head.is_some() && head != last {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.label(RichText::new(head.as_deref().unwrap_or("")).small().strong());
            });
            last = head;
        }
        let shown = r.shown(v.renames, naming);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            if let Some(e) = v.editing.as_deref_mut().filter(|e| e.doc == r.doc) {
                let hint =
                    if v.kind.is_chats() { "empty = the first prompt again" } else { "empty = the file name again" };
                let resp = ui.add(egui::TextEdit::singleline(&mut e.buf).hint_text(hint).desired_width(360.0));
                if e.focus {
                    resp.request_focus();
                    e.focus = false;
                }
                if resp.lost_focus() {
                    let name = util::py_strip(&e.buf).to_string();
                    // left as it was: only end the edit (an empty id commits nothing)
                    let doc = if name == shown { String::new() } else { r.doc.clone() };
                    asked.commit = Some((doc, name));
                }
                ui.label(RichText::new("Enter keeps it, Esc undoes").small().weak());
            } else if r.readable {
                let cb = ui.checkbox(&mut r.on, &shown);
                if !v.kind.is_code() {
                    let pen = ui.small_button("rename").on_hover_text("Rename (or double-click the name)");
                    if cb.double_clicked() || pen.clicked() {
                        asked.start = Some((r.doc.clone(), shown.clone()));
                    }
                }
                if v.kind.is_chats() {
                    let star = if r.marked { "marked" } else { "mark" };
                    let tip = if r.marked {
                        "Take the mark off: this chat goes back among the others"
                    } else {
                        "Set this chat apart: it is found again under the Marked chip"
                    };
                    if ui.small_button(star).on_hover_text(tip).clicked() {
                        asked.mark = Some((r.doc.clone(), !r.marked));
                    }
                }
                let k = v.sizes.get(&r.doc).copied().unwrap_or(0) as f64 / CHARS_PER_K as f64;
                ui.label(RichText::new(format!("~{k:.0}k")).small());
                if r.marked && !r.mark_note.is_empty() {
                    ui.label(
                        RichText::new(format!("\"{}\"", r.mark_note))
                            .small()
                            .color(Color32::from_rgb(0xff, 0xcc, 0x33)),
                    );
                }
                if !r.note.is_empty() {
                    ui.label(RichText::new(&r.note).small().weak());
                }
                if v.group.is_time() && v.kind.is_chats() {
                    ui.label(RichText::new(&r.folder).small().weak()); // the folder heading moves onto the row
                }
                if !v.kind.is_chats()
                    && shown != r.doc
                    && !shown.is_empty()
                    && r.doc.rsplit('/').next() != Some(shown.as_str())
                {
                    ui.label(RichText::new(&r.doc).small().weak().monospace()); // the real id under a display name
                }
                if r.new {
                    ui.label(RichText::new("NEW").strong().color(Color32::from_rgb(0xff, 0xcc, 0x33)));
                }
            } else {
                ui.add_enabled(false, egui::Checkbox::new(&mut r.on, RichText::new(&shown).strikethrough()));
                ui.label(RichText::new("MISSING or unreadable").color(Color32::from_rgb(0xff, 0x66, 0x66)));
            }
        });
    }
    asked
}

#[cfg(test)]
mod tests {
    #[test]
    fn filter_words_match_in_any_order() {
        let t = "why does the login page flash before it redirects?";
        assert!(super::words_match(t, "redirects login"));
        assert!(super::words_match(t, "login page"));
        assert!(super::words_match(t, "  "));
        assert!(!super::words_match(t, "login logout"));
    }

    use super::*;

    #[test]
    fn the_filter_finds_a_renamed_chat_by_its_first_prompt() {
        let r = Row {
            doc: "abc".into(),
            label: Some("Release blocker".into()),
            default: Some("Fix the popup crash on start-up".into()),
            note: String::new(),
            folder: "/work/app".into(),
            when: None,
            on: false,
            kept: false,
            readable: true,
            new: false,
            marked: false,
            mark_note: String::new(),
        };
        let mut renames = BTreeMap::new();
        assert!(r.filter_text(&renames).contains("popup crash"));
        assert!(r.filter_text(&renames).contains("release blocker"));
        renames.insert("abc".to_string(), "Window work".to_string());
        let t = r.filter_text(&renames);
        assert!(t.contains("window work") && t.contains("popup crash") && t.contains("/work/app"), "{t}");
    }
}
