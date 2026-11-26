// SPDX-License-Identifier: MIT
//! The chooser window, in egui (eframe): pure Rust, the same code on Linux, Windows and macOS.
//! One window, up to two tabs (Chats | Research), each with its own ticks, filter, time chips and
//! names; one Load button loads what is ticked in both.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, RichText};
use jiff::ZonedDateTime;

use crate::bands::{self, Chip};
use crate::library::{Section, SetKind};
use crate::usage::CHARS_PER_K;
use crate::util;

/// Seconds for the whole load; the skill runs the program with a 600 s Bash timeout.
pub(crate) const POPUP_TIMEOUT: u64 = 540;

/// What the user picked in one section.
pub(crate) struct Pick {
    pub name: String,
    pub ticked: BTreeSet<String>,
    pub remember: bool,
    /// The preset name to save under (chats; differs from `name` when renamed).
    pub save_as: String,
    /// A new display name for the section (research sets); Some("") = back to its own name.
    pub title: Option<String>,
}

/// What the user did in one tab.
pub(crate) struct TabPick {
    pub picks: Vec<Pick>,
    /// Row id → new name ("" = back to the automatic name).
    pub renames: BTreeMap<String, String>,
    /// Row id → marked (true) or unmarked (false) in this window (chats).
    pub marks: BTreeMap<String, bool>,
    pub chip: Chip,
    pub by_time: bool,
}

/// What the user did: one `TabPick` per tab, in the order the tabs were given (None: a tab
/// that was never opened, so never loaded).
pub(crate) enum Outcome {
    /// The picks, and the name of the profile preset to save them as (if asked).
    Picked(Vec<Option<TabPick>>, Option<String>),
    Cancelled,
    Timeout,
}

/// Size (characters of the squeezed text) of each readable document; absent = unreadable.
pub(crate) type Sizes = BTreeMap<String, usize>;

/// How the rows of a tab read. The default shows research documents by their id; the chats tab
/// shows earlier chats by their first prompt, under their project folder.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
pub(crate) struct Look {
    /// Shown instead of the id.
    pub labels: BTreeMap<String, String>,
    /// Shown again when a row's name is cleared (default: from its id).
    pub defaults: BTreeMap<String, String>,
    /// Small text after the size (for chats: the last-active day).
    pub notes: BTreeMap<String, String>,
    /// Heading each row sits under, instead of the folder part of its id.
    pub groups: BTreeMap<String, String>,
    /// Seconds since the epoch: last active (chats) or last changed (documents).
    pub times: BTreeMap<String, i64>,
    /// Shown instead of a section's name (research sets).
    pub titles: BTreeMap<String, String>,
    /// Preset names in use (a preset cannot be renamed onto one).
    pub taken: BTreeSet<String>,
    /// Marked chats: row id → the note placed with the mark (may be empty).
    pub marks: BTreeMap<String, String>,
    /// Chats instead of research documents.
    pub chats: bool,
    /// Source files of a project profile (no renaming, no Remember).
    pub code: bool,
    /// No Remember box (a profile saves its presets itself).
    pub no_remember: bool,
    pub chip: Chip,
    pub by_time: bool,
    /// Research: topic chips (label, document ids) shown instead of the time chips; the window
    /// always opens on All.
    pub topics: Vec<(String, BTreeSet<String>)>,
    /// Research: open with nothing ticked (the saved preset stays one click away under "Back to
    /// saved preset").
    pub start_empty: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            labels: BTreeMap::new(),
            defaults: BTreeMap::new(),
            notes: BTreeMap::new(),
            groups: BTreeMap::new(),
            times: BTreeMap::new(),
            titles: BTreeMap::new(),
            taken: BTreeSet::new(),
            marks: BTreeMap::new(),
            chats: false,
            code: false,
            no_remember: false,
            chip: Chip::All,
            by_time: false,
            topics: Vec::new(),
            start_empty: false,
        }
    }
}

/// One tab of the window.
pub(crate) struct Tab {
    pub sections: Vec<Section>,
    pub sizes: Sizes,
    pub look: Look,
}

/// A project profile: named presets that tick all tabs at once. Each preset holds one set of
/// row ids per tab, in the order of the tabs.
pub(crate) struct ProfileUi {
    pub name: String,
    pub presets: Vec<(String, Vec<BTreeSet<String>>)>,
    /// The preset to apply when the window opens.
    pub selected: Option<usize>,
}

/// Makes a tab when it is first opened (it may take a while: chats are scanned then). None =
/// nothing to show.
pub(crate) type Loader = Box<dyn FnOnce() -> Option<Tab> + Send>;

/// A tab ready to show, or one that loads only when the user clicks it.
pub(crate) enum TabSlot {
    Ready(Box<Tab>),
    Later { chats: bool, code: bool, load: Loader },
}

/// One tab of the window as it runs.
struct Slot {
    chats: bool,
    code: bool,
    /// Ticks a profile preset asked for before the tab was loaded.
    want: Option<BTreeSet<String>>,
    state: Option<TabState>,
    load: Option<Loader>,
    loading: Option<std::sync::mpsc::Receiver<Option<Tab>>>,
}

impl Slot {
    fn new(t: TabSlot) -> Slot {
        match t {
            TabSlot::Ready(tab) => Slot {
                chats: tab.look.chats,
                code: tab.look.code,
                want: None,
                state: Some(tab_state(&tab)),
                load: None,
                loading: None,
            },
            TabSlot::Later { chats, code, load } => {
                Slot { chats, code, want: None, state: None, load: Some(load), loading: None }
            }
        }
    }

    /// Start loading a tab that waits for its first click (in a thread: the window keeps
    /// drawing).
    fn open(&mut self) {
        if let Some(load) = self.load.take() {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(load());
            });
            self.loading = Some(rx);
        }
    }

    /// Pick up a finished load; true when one came in.
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.loading else { return false };
        let got = match rx.try_recv() {
            Ok(t) => t,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None, // the loader panicked
        };
        self.state = got.as_ref().map(tab_state);
        self.loading = None;
        if let (Some(t), Some(want)) = (self.state.as_mut(), self.want.take()) {
            t.tick_only(&want);
        }
        true
    }

    /// Tick exactly `want` (a profile preset); a tab not loaded yet keeps it for later and loads
    /// now when the preset needs it.
    fn apply(&mut self, want: &BTreeSet<String>) {
        if let Some(t) = self.state.as_mut() {
            t.tick_only(want);
        } else {
            if !want.is_empty() {
                self.open();
            }
            self.want = Some(want.clone());
        }
    }

    fn name(&self) -> &'static str {
        if self.code {
            "Code"
        } else if self.chats {
            "Chats"
        } else {
            "Research"
        }
    }

    /// What the tab button says after the name.
    fn status(&self) -> String {
        match (&self.state, &self.load, &self.loading) {
            (Some(t), ..) => format!("{} ticked", t.chosen().len()),
            (None, Some(_), _) => "click to load".into(),
            (None, None, Some(_)) => "loading…".into(),
            _ => "nothing to show".into(),
        }
    }
}

/// A preset name: lowercase letters, digits, `.`, `_`, `-`.
pub(crate) fn valid_preset(n: &str) -> bool {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| crate::util::regex(r"^[a-z0-9][a-z0-9._-]*$"));
    RE.is_match(n)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
struct Row {
    doc: String,
    label: Option<String>,
    default: Option<String>,
    note: String,
    folder: String,
    when: Option<i64>,
    on: bool,
    /// Ticked at some point in this window: it stays in view whatever the time chip, so what
    /// will be loaded can always be seen and unticked (and a misclick undone).
    kept: bool,
    readable: bool,
    new: bool,
    /// Set apart by the user (chats): found under the Marked chip.
    marked: bool,
    mark_note: String,
}

impl Row {
    /// The name shown: a rename made in this window, else the saved label, else from the id
    /// (`short`: only its last part, when it sits under its folder heading).
    fn shown(&self, renames: &BTreeMap<String, String>, short: bool) -> String {
        let from_id = || if short { self.doc.rsplit('/').next().unwrap_or(&self.doc) } else { &self.doc }.to_string();
        match renames.get(&self.doc).map(String::as_str) {
            Some("") => self.default.clone().unwrap_or_else(from_id),
            Some(n) => n.to_string(),
            None => self.label.clone().unwrap_or_else(from_id),
        }
    }
}

struct SectionState {
    name: String,
    /// Display name (research sets); empty = the name.
    title: String,
    /// The preset name to save under (chats).
    save_as: String,
    sub: String,
    main: Vec<Row>,
    other: Vec<Row>,
    other_label: String,
    other_open: bool,
    saved: BTreeSet<String>,
    first: bool,
    remember: bool,
}

impl SectionState {
    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.main.iter().chain(&self.other)
    }

    fn rows_mut(&mut self) -> impl Iterator<Item = &mut Row> {
        self.main.iter_mut().chain(self.other.iter_mut())
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
struct TabState {
    chats: bool,
    code: bool,
    no_remember: bool,
    sections: Vec<SectionState>,
    sizes: Sizes,
    filter: String,
    chip: Chip,
    by_time: bool,
    /// Some row has a time: the chips show.
    timed: bool,
    /// Research topics (label, ids); when there are any they replace the time chips.
    topics: Vec<(String, BTreeSet<String>)>,
    /// The topic chip that is on (None = All).
    topic: Option<usize>,
    renames: BTreeMap<String, String>,
    /// Marks placed or taken off in this window (applied when it closes with Load).
    marks: BTreeMap<String, bool>,
    /// The chats that were marked when the window opened (a mark put back as it was is no change).
    marked0: BTreeSet<String>,
    titles0: BTreeMap<String, String>,
    taken: BTreeSet<String>,
}

impl TabState {
    fn tick_only(&mut self, want: &BTreeSet<String>) {
        for s in &mut self.sections {
            s.rows_mut().for_each(|r| r.on = r.readable && want.contains(&r.doc));
        }
    }

    fn chosen(&self) -> BTreeSet<String> {
        self.sections.iter().flat_map(SectionState::rows).filter(|r| r.on).map(|r| r.doc.clone()).collect()
    }

    /// Every ticked row is kept in view from now on (ticks come from clicks, the buttons, the
    /// saved preset and profile presets: marking them once a frame covers them all).
    fn keep_ticked(&mut self) {
        for s in &mut self.sections {
            s.rows_mut().filter(|r| r.on).for_each(|r| r.kept = true);
        }
    }

    /// Rows inside each chip (each id once).
    fn chip_count(&self, chip: Chip, now: &ZonedDateTime) -> usize {
        let docs: BTreeMap<&String, Option<i64>> =
            self.sections.iter().flat_map(SectionState::rows).map(|r| (&r.doc, r.when)).collect();
        docs.values().filter(|w| chip == Chip::All || w.is_some_and(|w| chip.holds(now, &bands::local(w)))).count()
    }

    /// Rows inside a topic, or in the whole tab for None (each id once).
    fn topic_count(&self, topic: Option<usize>) -> usize {
        self.sections
            .iter()
            .flat_map(SectionState::rows)
            .map(|r| &r.doc)
            .filter(|d| topic.is_none_or(|i| self.topics[i].1.contains(*d)))
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Chats with a mark (each id once).
    fn marked_count(&self) -> usize {
        self.sections
            .iter()
            .flat_map(SectionState::rows)
            .filter(|r| r.marked)
            .map(|r| &r.doc)
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Place or take off the mark of one chat in every section that lists it.
    fn set_mark(&mut self, doc: &str, on: bool) {
        for s in &mut self.sections {
            for r in s.rows_mut().filter(|r| r.doc == doc) {
                r.marked = on;
                if !on {
                    r.mark_note.clear();
                }
            }
        }
        if self.marked0.contains(doc) == on {
            self.marks.remove(doc); // back as it was when the window opened
        } else {
            self.marks.insert(doc.to_string(), on);
        }
    }

    /// A chat preset name that cannot be saved, with the reason.
    fn bad_name(&self) -> Option<String> {
        if !self.chats {
            return None;
        }
        let mut seen = HashSet::new();
        for s in self.sections.iter().filter(|s| s.remember) {
            let n = s.save_as.trim();
            if !valid_preset(n) {
                return Some(format!("\"{n}\" cannot be a preset name: use lowercase letters, digits, . _ -"));
            }
            if (n != s.name && self.taken.contains(n)) || !seen.insert(n.to_string()) {
                return Some(format!("a preset named \"{n}\" exists already: pick another name"));
            }
        }
        None
    }

    fn noun(&self) -> &'static str {
        if self.code {
            "files"
        } else if self.chats {
            "chats"
        } else {
            "documents"
        }
    }
}

fn subtitle(sec: &Section, chats: bool) -> String {
    if chats {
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

fn folder(d: &str) -> &str {
    d.rsplit_once('/').map_or("", |(f, _)| f)
}

fn rows(docs: &[String], sec: &Section, sizes: &Sizes, look: &Look) -> Vec<Row> {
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
struct Edit {
    tab: usize,
    sec: usize,
    doc: String,
    buf: String,
    focus: bool,
}

/// What a frame's drawing of the rows asks for.
#[derive(Default)]
struct Asked {
    start: Option<(String, String)>,
    commit: Option<(String, String)>,
    /// A row's mark was clicked: its id and whether it is now marked.
    mark: Option<(String, bool)>,
}

/// Everything a list of rows is drawn with.
struct View<'a> {
    filter: &'a str,
    chip: Chip,
    topic: Option<&'a BTreeSet<String>>,
    by_time: bool,
    chats: bool,
    code: bool,
    now: &'a ZonedDateTime,
    renames: &'a BTreeMap<String, String>,
    sizes: &'a Sizes,
    editing: Option<&'a mut Edit>,
}

impl View<'_> {
    fn visible(&self, r: &Row, short: bool) -> bool {
        if !chip_shows(self.chip, self.now, r) || !topic_shows(self.topic, r) {
            return false;
        }
        if self.filter.is_empty() {
            return true;
        }
        format!("{} {} {}", r.shown(self.renames, short), r.folder, r.doc).to_lowercase().contains(self.filter)
    }
}

/// A row shows under the time chip when its time falls in it, or when it is kept (ticked in
/// this window): a ticked row the chip hid would still load, with no way to untick it.
fn chip_shows(chip: Chip, now: &ZonedDateTime, r: &Row) -> bool {
    chip == Chip::All
        || r.kept
        || (chip == Chip::Marked && r.marked)
        || r.when.is_some_and(|w| chip.holds(now, &bands::local(w)))
}

/// A row shows under a topic chip when it belongs to the topic, or when it is kept (ticked).
fn topic_shows(topic: Option<&BTreeSet<String>>, r: &Row) -> bool {
    topic.is_none_or(|t| r.kept || t.contains(&r.doc))
}

fn draw_rows(ui: &mut egui::Ui, rows: &mut [Row], v: &mut View, indent: f32) -> Asked {
    let mut asked = Asked::default();
    let folders: HashSet<&str> = rows.iter().map(|r| r.folder.as_str()).collect();
    let folder_heads = !v.by_time && (v.chats || folders.len() > 1);
    let short = folder_heads && !v.chats;
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if v.by_time {
        order.sort_by_key(|&i| std::cmp::Reverse(rows[i].when.unwrap_or(i64::MIN))); // stable
    }
    let mut last: Option<String> = None;
    let pad = if folder_heads || v.by_time { indent + 12.0 } else { indent };
    for i in order {
        let r = &mut rows[i];
        if !v.visible(r, short) {
            continue;
        }
        let head = if v.by_time {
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
        let shown = r.shown(v.renames, short);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            if let Some(e) = v.editing.as_deref_mut().filter(|e| e.doc == r.doc) {
                let hint = if v.chats { "empty = the first prompt again" } else { "empty = the file name again" };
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
                if !v.code {
                    let pen = ui.small_button("rename").on_hover_text("Rename (or double-click the name)");
                    if cb.double_clicked() || pen.clicked() {
                        asked.start = Some((r.doc.clone(), shown.clone()));
                    }
                }
                if v.chats {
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
                if v.by_time && v.chats {
                    ui.label(RichText::new(&r.folder).small().weak()); // the folder heading moves onto the row
                }
                if !v.chats && shown != r.doc && !shown.is_empty() && r.doc.rsplit('/').next() != Some(shown.as_str()) {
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

struct App {
    tabs: Vec<Slot>,
    active: usize,
    profile: Option<ProfileUi>,
    /// The profile preset last clicked.
    picked: Option<usize>,
    /// Save the ticks as a profile preset, under `save_name`.
    save: bool,
    save_name: String,
    setup: bool,
    command: String,
    edit: Option<Edit>,
    until: Instant,
    shot: Option<Shot>,
    result: Arc<Mutex<Option<Outcome>>>,
    closing: bool,
}

impl App {
    fn finish(&mut self, ctx: &egui::Context, value: Outcome) {
        let mut slot = self.result.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(value);
        }
        drop(slot);
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn done(&mut self, ctx: &egui::Context) {
        let tabs = self
            .tabs
            .iter()
            .map(|slot| slot.state.as_ref())
            .map(|t| {
                t.map(|t| TabPick {
                    picks: t
                        .sections
                        .iter()
                        .map(|s| {
                            let title0 = t.titles0.get(&s.name).cloned().unwrap_or_default();
                            Pick {
                                name: s.name.clone(),
                                ticked: s.rows().filter(|r| r.on).map(|r| r.doc.clone()).collect(),
                                remember: s.remember,
                                save_as: s.save_as.trim().to_string(),
                                title: (s.title.trim() != title0).then(|| s.title.trim().to_string()),
                            }
                        })
                        .collect(),
                    renames: t.renames.clone(),
                    marks: t.marks.clone(),
                    chip: t.chip,
                    by_time: t.by_time,
                })
            })
            .collect();
        let save = (self.profile.is_some() && self.save).then(|| self.save_name.trim().to_string());
        self.finish(ctx, Outcome::Picked(tabs, save));
    }

    /// Tick what profile preset `i` holds, in every tab (loading the tabs it needs).
    fn apply_preset(&mut self, i: usize) {
        let Some((name, sets)) = self.profile.as_ref().and_then(|p| p.presets.get(i)).cloned() else { return };
        for (slot, want) in self.tabs.iter_mut().zip(&sets) {
            slot.apply(want);
        }
        self.picked = Some(i);
        self.save_name = name;
    }

    /// Why the profile preset cannot be saved, or None.
    fn bad_save(&self) -> Option<String> {
        let n = self.save_name.trim();
        (self.profile.is_some() && self.save && !valid_preset(n))
            .then(|| format!("\"{n}\" cannot be a preset name: use lowercase letters, digits, . _ -"))
    }

    /// The Load button's text and the summary line.
    fn totals(&self) -> (String, String, usize) {
        let mut parts = Vec::new();
        let mut short = Vec::new();
        let (mut k, mut n) = (0.0, 0);
        for t in self.tabs.iter().filter_map(|s| s.state.as_ref()) {
            let c = t.chosen();
            k += c.iter().map(|d| t.sizes.get(d).copied().unwrap_or(0) as f64 / CHARS_PER_K as f64).sum::<f64>();
            n += c.len();
            if !c.is_empty() || self.tabs.len() == 1 {
                parts.push(format!("{} {}", c.len(), t.noun()));
                short.push(format!(
                    "{} {}",
                    c.len(),
                    if t.code {
                        "files"
                    } else if t.chats {
                        "chats"
                    } else {
                        "docs"
                    }
                ));
            }
        }
        let k = k + 0.0; // an empty f64 sum is -0.0
        let what = if parts.is_empty() { "nothing ticked".to_string() } else { parts.join(" + ") };
        let tail = if self.setup { "" } else { " will be loaded" };
        let line = format!("{what}, ~{k:.0}k tokens{tail}");
        let button = if self.setup {
            "Save presets".to_string()
        } else if self.tabs.len() == 1 {
            format!("Load {}", parts.join(""))
        } else if short.is_empty() {
            "Load".to_string()
        } else {
            format!("Load {}", short.join(" + "))
        };
        (button, line, n)
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // runs even while the window is hidden, so the timeout always fires
        if !self.closing && Instant::now() >= self.until {
            self.finish(ctx, Outcome::Timeout);
        }
        if !self.closing && (ctx.input(|i| i.viewport().close_requested()) || shot_taken(&mut self.shot, ctx)) {
            self.finish(ctx, Outcome::Cancelled);
        }
        if self.tabs.iter_mut().map(Slot::poll).filter(|got| *got).count() > 0 {
            ctx.request_repaint();
        }
        let busy = self.tabs.iter().any(|s| s.loading.is_some());
        ctx.request_repaint_after(Duration::from_millis(if self.shot.is_some() || busy { 50 } else { 1000 }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.closing {
            return;
        }
        // Esc undoes a rename in progress; otherwise it is Cancel
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.edit.take().is_none() {
            self.finish(&ctx, Outcome::Cancelled);
            return;
        }
        let now = ZonedDateTime::now();
        self.tabs.iter_mut().filter_map(|s| s.state.as_mut()).for_each(TabState::keep_ticked);
        let (button, line, n) = self.totals();
        let bad = self.tabs.iter().filter_map(|s| s.state.as_ref()).find_map(TabState::bad_name).or(self.bad_save());
        let loading = self.tabs.iter().any(|s| s.loading.is_some());
        let can_ok = (self.setup || n > 0) && bad.is_none() && self.edit.is_none() && !loading;
        if can_ok && ctx.input(|i| i.key_pressed(egui::Key::Enter)) && ctx.memory(|m| m.focused().is_none()) {
            self.done(&ctx);
            return;
        }
        let margin = egui::Frame::central_panel(ui.style()).inner_margin(14.0);
        let host = host_name();

        let mut preset_clicked = None;
        if let Some(p) = &self.profile {
            egui::Panel::top("profile").frame(margin).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Profile {}:", p.name)).heading().strong());
                    for (i, (name, _)) in p.presets.iter().enumerate() {
                        if ui.selectable_label(self.picked == Some(i), RichText::new(name).heading()).clicked() {
                            preset_clicked = Some(i);
                        }
                    }
                    if p.presets.is_empty() {
                        ui.label(
                            RichText::new("no presets yet: tick what you need, then save it below").small().weak(),
                        );
                    }
                });
            });
        }
        if let Some(i) = preset_clicked {
            self.apply_preset(i);
            self.edit = None;
        }
        egui::Panel::top("head").frame(margin).show(ui, |ui| {
            if self.tabs.len() > 1 {
                ui.horizontal(|ui| {
                    for (i, t) in self.tabs.iter_mut().enumerate() {
                        let text = RichText::new(format!("{} ({})", t.name(), t.status())).heading();
                        if ui.selectable_label(self.active == i, text).clicked() {
                            self.active = i;
                            self.edit = None;
                            t.open(); // a tab that waited for this click loads now
                        }
                    }
                });
                ui.separator();
            }
            let Some(tab) = self.tabs[self.active].state.as_mut() else { return };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let title = match (self.setup, tab.chats, tab.code) {
                    (true, ..) => "Change the saved presets".to_string(),
                    (false, _, true) => format!("{host} wants to load source files"),
                    (false, true, _) => format!("{host} wants to load earlier chats"),
                    (false, false, _) => format!("{host} wants to load research"),
                };
                let names = tab.sections.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
                ui.label(RichText::new(&title).heading().strong());
                ui.label(RichText::new(" for ").heading());
                ui.label(RichText::new(names).heading().strong());
            });
            ui.label(if self.setup {
                "Tick what each should contain, then press Save presets. Nothing is loaded.".to_string()
            } else {
                format!(
                    "Tick what this session needs, then press Load. Nothing is sent to {} until then; \
                     Cancel loads nothing.",
                    host_short()
                )
            });
            if !self.setup && !self.command.is_empty() {
                ui.label(RichText::new(format!("Asked by: {}", self.command)).small().monospace());
            }
            ui.add_space(4.0);
            if !tab.topics.is_empty() {
                // research: the topics, not the time (when research was done is not this window's job)
                ui.horizontal_wrapped(|ui| {
                    let text = format!("{} ({})", Chip::All.label(), tab.topic_count(None));
                    if ui.selectable_label(tab.topic.is_none(), text).clicked() {
                        tab.topic = None;
                    }
                    for i in 0..tab.topics.len() {
                        let text = format!("{} ({})", tab.topics[i].0, tab.topic_count(Some(i)));
                        if ui.selectable_label(tab.topic == Some(i), text).clicked() {
                            tab.topic = Some(i);
                        }
                    }
                });
            } else if tab.timed {
                ui.horizontal(|ui| {
                    for chip in Chip::EVERY {
                        let text = format!("{} ({})", chip.label(), tab.chip_count(chip, &now));
                        if ui.selectable_label(tab.chip == chip, text).clicked() {
                            tab.chip = chip;
                        }
                    }
                    if tab.chats {
                        let text = format!("{} ({})", Chip::Marked.label(), tab.marked_count());
                        if ui.selectable_label(tab.chip == Chip::Marked, text).clicked() {
                            tab.chip = Chip::Marked;
                        }
                    }
                    ui.add_space(16.0);
                    ui.label("Group by:");
                    if ui.selectable_label(tab.by_time, "time").clicked() {
                        tab.by_time = true;
                    }
                    if ui.selectable_label(!tab.by_time, "folder").clicked() {
                        tab.by_time = false;
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Filter:");
                ui.add(
                    egui::TextEdit::singleline(&mut tab.filter)
                        .hint_text(if tab.code {
                            "words from the path"
                        } else if tab.chats {
                            "words from the name, the first prompt or the folder"
                        } else {
                            "words from the name or the id"
                        })
                        .desired_width(ui.available_width() - 70.0),
                );
                if !tab.filter.is_empty() && ui.button("Clear").clicked() {
                    tab.filter.clear();
                }
            });
        });

        let mut ok_clicked = false;
        let mut cancel_clicked = false;
        egui::Panel::bottom("bar").frame(margin).show(ui, |ui| {
            ui.label(RichText::new(&line).strong());
            if self.profile.is_some() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.save, "Save these ticks as the profile preset");
                    ui.add(egui::TextEdit::singleline(&mut self.save_name).desired_width(160.0))
                        .on_hover_text("An existing name is replaced");
                });
            }
            if let Some(b) = &bad {
                ui.label(RichText::new(b).color(Color32::from_rgb(0xff, 0x66, 0x66)));
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = egui::Button::new(RichText::new(&button).strong()).fill(if can_ok {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().widgets.inactive.weak_bg_fill
                });
                ok_clicked = ui.add_enabled(can_ok, ok).clicked();
                cancel_clicked =
                    ui.button(if self.setup { "Close without saving" } else { "Cancel (load nothing)" }).clicked();
            });
        });

        let active = self.active;
        let setup = self.setup;
        let mut start: Option<(usize, String, String)> = None;
        let mut commit: Option<(usize, String, String)> = None;
        let mut toggled: Option<(String, bool)> = None;
        egui::CentralPanel::default().frame(margin).show(ui, |ui| {
            let slot = &mut self.tabs[active];
            let Some(tab) = slot.state.as_mut() else {
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if slot.loading.is_some() {
                        ui.spinner();
                        let what =
                            if slot.chats { "earlier chats (the first time can take a while)" } else { "research" };
                        ui.label(format!("Loading {what}…"));
                    } else {
                        ui.label(if slot.chats {
                            "No earlier chats to show."
                        } else {
                            "No research to show: set `default_set` (and a library) in the config."
                        });
                    }
                });
                return;
            };
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let filter = tab.filter.trim().to_lowercase();
                let (chip, by_time, chats, code, no_remember) =
                    (tab.chip, tab.by_time, tab.chats, tab.code, tab.no_remember);
                let topic: Option<BTreeSet<String>> = tab.topic.map(|i| tab.topics[i].1.clone());
                let narrowed = !filter.is_empty() || chip != Chip::All || topic.is_some();
                for (si, sec) in tab.sections.iter_mut().enumerate() {
                    let mut editing = self.edit.as_mut().filter(|e| e.tab == active && e.sec == si);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if let Some(e) = editing.as_deref_mut().filter(|e| e.doc.is_empty()) {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut e.buf)
                                    .hint_text("empty = its own name again")
                                    .desired_width(300.0),
                            );
                            if e.focus {
                                resp.request_focus();
                                e.focus = false;
                            }
                            if resp.lost_focus() {
                                sec.title = util::py_strip(&e.buf).to_string();
                                commit = Some((si, String::new(), String::new()));
                            }
                        } else {
                            let shown = if sec.title.is_empty() { &sec.name } else { &sec.title };
                            ui.label(RichText::new(shown).heading().strong());
                            if !sec.title.is_empty() {
                                ui.label(RichText::new(&sec.name).small().weak().monospace());
                            }
                            if !chats
                                && !code
                                && ui.small_button("rename").on_hover_text("Give this set a display name").clicked()
                            {
                                start = Some((si, String::new(), sec.title.clone()));
                            }
                        }
                    });
                    ui.label(RichText::new(&sec.sub).small());
                    let in_view = |r: &Row| {
                        chip_shows(chip, &now, r)
                            && topic_shows(topic.as_ref(), r)
                            && (filter.is_empty()
                                || format!("{} {} {}", r.shown(&tab.renames, false), r.folder, r.doc)
                                    .to_lowercase()
                                    .contains(&filter))
                    };
                    // a folded "other" list shows nothing (a filter always unfolds it)
                    let other_rows = if narrowed && !sec.other_open && filter.is_empty() { 0 } else { sec.other.len() };
                    ui.horizontal(|ui| {
                        // with a filter or a chip on, the buttons act on the rows that show
                        if ui.button(if narrowed { "Select shown" } else { "Select all" }).clicked() {
                            let rows = sec.main.iter_mut().chain(sec.other.iter_mut().take(other_rows));
                            rows.filter(|r| in_view(r)).for_each(|r| r.on = r.readable);
                        }
                        if ui.button(if narrowed { "Unselect shown" } else { "Select none" }).clicked() {
                            let rows = sec.main.iter_mut().chain(sec.other.iter_mut().take(other_rows));
                            rows.filter(|r| in_view(r)).for_each(|r| r.on = false);
                        }
                        if !no_remember
                            && ui.add_enabled(!sec.first, egui::Button::new("Back to saved preset")).clicked()
                        {
                            let saved = sec.saved.clone();
                            sec.rows_mut().for_each(|r| r.on = r.readable && saved.contains(&r.doc));
                        }
                    });
                    let mut view = View {
                        filter: &filter,
                        chip,
                        topic: topic.as_ref(),
                        by_time,
                        chats,
                        code,
                        now: &now,
                        renames: &tab.renames,
                        sizes: &tab.sizes,
                        editing: editing.filter(|e| !e.doc.is_empty()),
                    };
                    let mut asks = vec![draw_rows(ui, &mut sec.main, &mut view, 12.0)];
                    if !sec.other.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let id = ui.make_persistent_id(("other", chats, &sec.name));
                            let folded = egui::CollapsingHeader::new(&sec.other_label)
                                .id_salt(id)
                                .default_open(sec.other_open)
                                .open((!filter.is_empty()).then_some(true))
                                .show(ui, |ui| asks.push(draw_rows(ui, &mut sec.other, &mut view, 0.0)));
                            sec.other_open = folded.openness > 0.0; // for the buttons in the next frame
                        });
                    }
                    for a in asks {
                        if let Some((doc, shown)) = a.start {
                            start = Some((si, doc, shown));
                        }
                        if let Some((doc, name)) = a.commit {
                            commit = Some((si, doc, name));
                        }
                        if a.mark.is_some() {
                            toggled = a.mark;
                        }
                    }
                    if no_remember {
                        continue;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        let what = if chats {
                            "Remember this choice as the preset"
                        } else {
                            "Remember this choice as the preset for"
                        };
                        let label = if chats { what.to_string() } else { format!("{what} {}", sec.name) };
                        ui.add_enabled(!setup, egui::Checkbox::new(&mut sec.remember, label));
                        if chats && (sec.remember || setup) {
                            ui.label("named");
                            ui.add(egui::TextEdit::singleline(&mut sec.save_as).desired_width(160.0))
                                .on_hover_text("Renaming moves the saved ticks to the new name");
                        }
                    });
                }
            });
        });

        if let Some((si, doc, buf)) = start {
            self.edit = Some(Edit { tab: active, sec: si, doc, buf, focus: true });
        }
        if let Some((doc, on)) = toggled
            && let Some(t) = self.tabs[active].state.as_mut()
        {
            t.set_mark(&doc, on);
        }
        if let Some((_, doc, name)) = commit {
            if !doc.is_empty()
                && let Some(t) = self.tabs[active].state.as_mut()
            {
                t.renames.insert(doc, name);
            }
            self.edit = None;
        }
        if cancel_clicked {
            self.finish(&ctx, Outcome::Cancelled);
        } else if ok_clicked {
            self.done(&ctx);
        }
    }
}

/// Why a window could not be shown.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PopupError {
    /// No `DISPLAY` or `WAYLAND_DISPLAY`: the caller falls back to the saved choices.
    #[error("no display")]
    #[cfg_attr(
        not(all(unix, not(target_os = "macos"))),
        expect(dead_code, reason = "only X11/Wayland builds can lack a display")
    )]
    NoDisplay,
    /// The window system or the graphics stack refused to start.
    #[error("{0}")]
    Window(#[from] eframe::Error),
}

/// Why a screenshot was not saved.
#[derive(Debug, thiserror::Error)]
enum ScreenshotError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Encode(#[from] png::EncodingError),
}

/// Ok when a window can be shown at all.
#[cfg(all(unix, not(target_os = "macos")))]
fn have_display() -> Result<(), PopupError> {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        return Err(PopupError::NoDisplay);
    }
    Ok(())
}

/// Windows and macOS always have a display.
#[cfg(not(all(unix, not(target_os = "macos"))))]
#[expect(clippy::unnecessary_wraps, reason = "same signature as the X11/Wayland check")]
fn have_display() -> Result<(), PopupError> {
    Ok(())
}

fn tab_state(t: &Tab) -> TabState {
    let look = &t.look;
    let sections = t
        .sections
        .iter()
        .map(|sec| {
            // a load window opens with everything in view (the chips narrow it, not a fold)
            let other_open = sec.main.is_empty() || !look.topics.is_empty() || look.start_empty;
            SectionState {
                name: sec.name.clone(),
                title: look.titles.get(&sec.name).cloned().unwrap_or_default(),
                save_as: sec.name.clone(),
                sub: if look.no_remember {
                    // a profile tab: no saved preset of its own
                    let noun = if look.code {
                        "files under the profile root"
                    } else if look.chats {
                        "chats"
                    } else {
                        "documents in your library"
                    };
                    format!("{} {noun}; a profile preset above ticks them", sec.docs.len())
                } else {
                    subtitle(sec, look.chats)
                },
                main: rows(&sec.main, sec, &t.sizes, look),
                other: rows(&sec.other, sec, &t.sizes, look),
                other_label: match (other_open, look.chats) {
                    (true, true) => "Your chats: tick the ones to load".into(),
                    (true, false) => "Your library: tick the research to use".into(),
                    (false, true) => format!("Add other chats ({} more)", sec.other.len()),
                    (false, false) => format!("Add other research from your library ({} more)", sec.other.len()),
                },
                other_open,
                saved: sec.ticked.clone(),
                first: sec.first,
                // starting empty, a one-off pick must not replace a saved preset unasked
                remember: sec.remember && (!look.start_empty || sec.first),
            }
        })
        .collect();
    TabState {
        chats: look.chats,
        code: look.code,
        no_remember: look.no_remember,
        sections,
        sizes: t.sizes.clone(),
        filter: String::new(),
        chip: look.chip,
        by_time: look.by_time,
        timed: !look.times.is_empty(),
        topics: look.topics.clone(),
        topic: None,
        renames: BTreeMap::new(),
        marks: BTreeMap::new(),
        marked0: look.marks.keys().cloned().collect(),
        titles0: look.titles.clone(),
        taken: look.taken.clone(),
    }
}

/// The window's state, before it runs (the start tab opened, so loaded if it waited).
fn new_app(
    tabs: Vec<TabSlot>,
    start: usize,
    setup: bool,
    command: &str,
    profile: Option<ProfileUi>,
    result: Arc<Mutex<Option<Outcome>>>,
) -> App {
    let active = start.min(tabs.len().saturating_sub(1));
    let selected = profile.as_ref().and_then(|p| p.selected);
    let mut app = App {
        tabs: tabs.into_iter().map(Slot::new).collect(),
        active,
        profile,
        picked: None,
        save: false,
        save_name: String::new(),
        setup,
        command: command.to_string(),
        edit: None,
        until: Instant::now() + remaining(),
        shot: Shot::from_env(),
        result,
        closing: false,
    };
    if let Some(slot) = app.tabs.get_mut(active) {
        slot.open(); // --start on the other side: that tab is wanted, load it now
    }
    if let Some(i) = selected {
        app.apply_preset(i); // the preset named on the command line
    }
    app
}

/// Show the chooser on tab `start` and wait for the user. Err when no window can be shown.
///
/// # Errors
/// [`PopupError`] when there is no display or the window can not start.
pub(crate) fn popup(
    tabs: Vec<TabSlot>,
    start: usize,
    setup: bool,
    command: &str,
    profile: Option<ProfileUi>,
) -> Result<Outcome, PopupError> {
    have_display()?;
    let result = Arc::new(Mutex::new(None));
    let what = match (tabs.len(), &tabs.first()) {
        (1, Some(TabSlot::Ready(t))) if t.look.chats => "choose chats to load",
        (1, _) => "choose research to load",
        _ => "choose chats and research to load",
    };
    let what = if profile.is_some() { "choose code, chats and research to load" } else { what };
    let app = new_app(tabs, start, setup, command, profile, Arc::clone(&result));
    let title = format!("The Researcher - {}", if setup { "change saved presets" } else { what });
    let size = if app.shot.is_some() { [720.0, 560.0] } else { [760.0, 800.0] };
    run(&title, size, Box::new(app))?;
    let out = result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    Ok(out.unwrap_or(Outcome::Cancelled))
}

#[cfg(test)]
mod tab_tests {
    use super::*;

    fn tab(docs: &[(&str, Option<i64>, bool)], chip: Chip) -> TabState {
        let row = |(d, w, on): &(&str, Option<i64>, bool)| Row {
            doc: d.to_string(),
            label: None,
            default: None,
            note: String::new(),
            folder: String::new(),
            when: *w,
            on: *on,
            kept: *on,
            readable: true,
            new: false,
            marked: false,
            mark_note: String::new(),
        };
        TabState {
            chats: true,
            code: false,
            no_remember: false,
            sections: vec![SectionState {
                name: "a".into(),
                title: String::new(),
                save_as: "a".into(),
                sub: String::new(),
                main: docs.iter().map(row).collect(),
                other: Vec::new(),
                other_label: String::new(),
                other_open: false,
                saved: BTreeSet::new(),
                first: false,
                remember: false,
            }],
            sizes: Sizes::new(),
            filter: String::new(),
            chip,
            topics: Vec::new(),
            topic: None,
            by_time: true,
            timed: true,
            renames: BTreeMap::new(),
            marks: BTreeMap::new(),
            marked0: BTreeSet::new(),
            titles0: BTreeMap::new(),
            taken: ["b".to_string()].into(),
        }
    }

    #[test]
    fn research_opens_with_nothing_ticked_but_keeps_the_saved_preset() {
        let sec = Section {
            name: "linux".into(),
            kind: crate::library::SetKind::Set,
            docs: vec!["a".into(), "b".into()],
            main: vec!["a".into(), "b".into()],
            other: Vec::new(),
            new: BTreeSet::new(),
            ticked: ["a".to_string(), "b".to_string()].into(),
            remember: true,
            first: false,
        };
        let sizes: Sizes = [("a".to_string(), 10), ("b".to_string(), 10)].into();
        let tab = |start_empty| Tab {
            sections: vec![sec.clone()],
            sizes: sizes.clone(),
            look: Look { start_empty, ..Look::default() },
        };
        let t = tab_state(&tab(true));
        assert!(t.chosen().is_empty());
        assert_eq!(t.sections[0].saved.len(), 2); // "Back to saved preset" still ticks them
        assert!(!t.sections[0].remember); // a one-off pick does not overwrite the preset
        assert_eq!(tab_state(&tab(false)).chosen().len(), 2); // the preset window shows them
    }

    #[test]
    fn topic_chips_count_and_filter_and_ticked_rows_stay_in_view() {
        let mut t = tab(&[("linux/a", None, false), ("linux/b", None, false), ("web/c", None, true)], Chip::All);
        t.topics = vec![
            ("linux".into(), ["linux/a".to_string(), "linux/b".to_string()].into()),
            ("web".into(), ["web/c".to_string()].into()),
        ];
        assert_eq!((t.topic_count(None), t.topic_count(Some(0)), t.topic_count(Some(1))), (3, 2, 1));
        let shows = |t: &TabState, i: Option<usize>| -> Vec<String> {
            let topic = i.map(|i| &t.topics[i].1);
            t.sections[0].rows().filter(|r| topic_shows(topic, r)).map(|r| r.doc.clone()).collect()
        };
        assert_eq!(shows(&t, None).len(), 3);
        // the ticked web row stays in view under linux: what will load can always be seen
        assert_eq!(shows(&t, Some(0)), ["linux/a", "linux/b", "web/c"]);
        t.sections[0].main[2].kept = false;
        assert_eq!(shows(&t, Some(0)), ["linux/a", "linux/b"]);
        assert_eq!(shows(&t, Some(1)), ["web/c"]);
    }

    #[test]
    fn ticks_survive_a_chip_switch_and_ticked_rows_stay_in_view() {
        let now = ZonedDateTime::now();
        let old = now.timestamp().as_second() - 40 * 86400;
        let mut t = tab(
            &[
                ("new", Some(now.timestamp().as_second()), true),
                ("old", Some(old), true),
                ("none", None, false),
                ("gone", Some(old), false),
            ],
            Chip::Week,
        );
        assert_eq!(t.chosen().len(), 2);
        assert_eq!(t.chip_count(Chip::Week, &now), 1);
        assert_eq!(t.chip_count(Chip::All, &now), 4);
        let shows = |t: &TabState| -> Vec<String> {
            t.sections[0].rows().filter(|r| chip_shows(t.chip, &now, r)).map(|r| r.doc.clone()).collect()
        };
        // the old ticked row is outside the week but would load: it shows
        assert_eq!(shows(&t), ["new", "old"]);
        // unticked, it stays in view (a misclick can be undone); a row never ticked does not
        t.sections[0].main[1].on = false;
        t.keep_ticked();
        assert_eq!(shows(&t), ["new", "old"]);
        assert_eq!(t.chosen().len(), 1);
        t.chip = Chip::All;
        assert_eq!(t.chosen().len(), 1);
    }

    #[test]
    fn preset_names_are_checked_before_saving() {
        let mut t = tab(&[], Chip::All);
        assert_eq!(t.bad_name(), None); // Remember off: nothing is saved
        t.sections[0].remember = true;
        assert_eq!(t.bad_name(), None);
        t.sections[0].save_as = "Bad Name".into();
        assert!(t.bad_name().unwrap().contains("cannot be a preset name"));
        t.sections[0].save_as = "b".into();
        assert!(t.bad_name().unwrap().contains("exists already"));
    }

    #[test]
    fn a_later_tab_loads_only_when_opened() {
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let load: Loader = Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            Some(Tab { sections: Vec::new(), sizes: Sizes::new(), look: Look { chats: true, ..Look::default() } })
        });
        let mut slot = Slot::new(TabSlot::Later { chats: true, code: false, load });
        assert_eq!(slot.status(), "click to load");
        assert!(!slot.poll());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!called.load(Ordering::SeqCst)); // nothing ran before the click
        slot.open();
        let t0 = Instant::now();
        while !slot.poll() {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(called.load(Ordering::SeqCst));
        assert_eq!(slot.status(), "0 ticked");
        slot.open(); // a second click loads nothing again
        assert!(slot.loading.is_none());
    }

    fn section(name: &str, docs: &[&str], ticked: &[&str]) -> Section {
        let docs: Vec<String> = docs.iter().map(std::string::ToString::to_string).collect();
        Section {
            name: name.into(),
            kind: SetKind::Set,
            main: docs.clone(),
            docs,
            other: Vec::new(),
            new: BTreeSet::new(),
            ticked: ticked.iter().map(std::string::ToString::to_string).collect(),
            remember: false,
            first: false,
        }
    }

    /// The real window, driven headless by egui's test harness (nothing shows on screen): the
    /// Chats tab is only listed until its button is clicked, then it waits for its loader.
    #[test]
    fn the_window_loads_the_other_tab_only_on_its_click() {
        use egui_kittest::kittest::Queryable;
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let load: Loader = Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300)); // a slow scan
            let mut look = Look { chats: true, by_time: false, ..Look::default() };
            look.labels.insert("chat-1".into(), "Fix the popup crash".into());
            look.groups.insert("chat-1".into(), "~/work".into());
            Some(Tab {
                sections: vec![section("default", &["chat-1"], &["chat-1"])],
                sizes: [("chat-1".to_string(), 2400)].into(),
                look,
            })
        });
        let research = Tab {
            sections: vec![section("rust", &["rust/linux"], &["rust/linux"])],
            sizes: [("rust/linux".to_string(), 4800)].into(),
            look: Look::default(),
        };
        let tabs = vec![TabSlot::Later { chats: true, code: false, load }, TabSlot::Ready(Box::new(research))];
        let result = Arc::new(Mutex::new(None));
        let app = new_app(tabs, 1, false, "researcher rust", None, Arc::clone(&result));
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(10);
        // opened on Research: its row shows, the Chats tab waits and its loader has not run
        assert!(h.query_by_label_contains("rust/linux").is_some());
        assert!(h.query_by_label("Chats (click to load)").is_some());
        assert!(h.query_by_label("Load 1 docs").is_some());
        std::thread::sleep(Duration::from_millis(400));
        h.run_steps(5);
        assert!(!called.load(Ordering::SeqCst), "the chats loaded before the click");
        // the click starts the load; the window keeps drawing and says it is loading
        h.get_by_label("Chats (click to load)").click();
        h.run_steps(3);
        assert!(called.load(Ordering::SeqCst) || h.query_by_label("Chats (loading…)").is_some());
        assert!(h.query_by_label_contains("Loading earlier chats").is_some(), "no loading message");
        let t0 = Instant::now();
        while h.query_by_label_contains("Fix the popup crash").is_none() {
            assert!(t0.elapsed() < Duration::from_secs(10), "the chats never showed");
            std::thread::sleep(Duration::from_millis(20));
            h.run_steps(1);
        }
        assert!(called.load(Ordering::SeqCst));
        assert!(h.query_by_label("Chats (1 ticked)").is_some());
        assert!(h.query_by_label("Load 1 chats + 1 docs").is_some());
        assert!(result.lock().unwrap().is_none()); // nothing loaded or cancelled by the test
    }

    /// "Select shown" with a chip on ticks only the rows that show: not the chats inside the
    /// folded "other chats" list.
    #[test]
    fn select_shown_leaves_a_folded_list_alone() {
        use egui_kittest::kittest::Queryable;
        let now = jiff::Timestamp::now().as_second();
        let mut look = Look { chats: true, chip: Chip::Week, by_time: false, ..Look::default() };
        for c in ["chat-1", "chat-2"] {
            look.times.insert(c.into(), now);
        }
        let mut sec = section("default", &["chat-1"], &[]);
        sec.other = vec!["chat-2".into()];
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into(); // a size = readable
        let chats = Tab { sections: vec![sec], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app = new_app(vec![TabSlot::Ready(Box::new(chats))], 0, false, "researcher --context", None, result);
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(5);
        h.get_by_label("Select shown").click();
        h.run_steps(3);
        assert!(h.query_by_label("Load 1 chats").is_some(), "the folded chat was ticked too");
    }

    /// The bug of 24 Nov: the Chats tab opened on its saved Day chip with a preset chat from days
    /// ago ticked. It loaded, but the chip hid it, so it could not be unticked. Now it shows, and
    /// unticking it leaves nothing to load.
    #[test]
    fn a_ticked_chat_outside_the_chip_shows_and_can_be_unticked() {
        use egui_kittest::kittest::Queryable;
        let old = jiff::Timestamp::now().as_second() - 3 * 86400;
        let mut look = Look { chats: true, chip: Chip::Day, by_time: true, ..Look::default() };
        look.labels.insert("chat-1".into(), "The sysmon thing".into());
        look.labels.insert("chat-2".into(), "Some other chat".into());
        look.times.insert("chat-1".into(), old);
        look.times.insert("chat-2".into(), old);
        let mut sec = section("default", &["chat-1"], &["chat-1"]);
        sec.other = vec!["chat-2".into()];
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into();
        let chats = Tab { sections: vec![sec], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app = new_app(vec![TabSlot::Ready(Box::new(chats))], 0, false, "researcher --context", None, result);
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(5);
        assert!(h.query_by_label("Load 1 chats").is_some());
        assert!(h.query_by_label_contains("Some other chat").is_none(), "an unticked old chat showed");
        h.get_by_label("The sysmon thing").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("0 chats, ~0k tokens").is_some(), "the hidden chat stayed ticked");
        assert!(h.query_by_label("The sysmon thing").is_some(), "the unticked chat vanished");
    }

    /// The Marked chip shows the set-apart chats whatever their age, a click on mark / marked
    /// places or takes the mark off, and the changes come back with the picks.
    #[test]
    fn the_marked_chip_finds_marked_chats_and_marks_come_back() {
        use egui_kittest::kittest::Queryable;
        let old = jiff::Timestamp::now().as_second() - 3 * 86400;
        let mut look = Look { chats: true, chip: Chip::Day, by_time: true, ..Look::default() };
        look.labels.insert("chat-1".into(), "The long refactor".into());
        look.labels.insert("chat-2".into(), "Some other chat".into());
        look.times.insert("chat-1".into(), old);
        look.times.insert("chat-2".into(), old);
        look.marks.insert("chat-1".into(), "days of work".into());
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into();
        let chats = Tab { sections: vec![section("default", &["chat-1", "chat-2"], &[])], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app =
            new_app(vec![TabSlot::Ready(Box::new(chats))], 0, false, "researcher --context", None, result.clone());
        let mut h = egui_kittest::Harness::builder().with_size([900.0, 800.0]).build_eframe(|_| app);
        h.run_steps(5);
        // the Day chip hides both 3-day-old chats; Marked finds the marked one
        assert!(h.query_by_label_contains("The long refactor").is_none());
        h.get_by_label("Marked (1)").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("The long refactor").is_some(), "the marked chat did not show");
        assert!(h.query_by_label_contains("days of work").is_some(), "its note did not show");
        assert!(h.query_by_label_contains("Some other chat").is_none(), "an unmarked chat showed");
        // take the mark off, then (under All) place one on the other chat and tick it
        h.get_by_label("marked").click();
        h.run_steps(3);
        assert!(h.query_by_label("Marked (0)").is_some());
        h.get_by_label("All (2)").click();
        h.run_steps(3);
        h.get_all_by_label("mark").last().expect("a mark button").click(); // the second row
        h.run_steps(3);
        assert!(h.query_by_label("Marked (1)").is_some());
        h.get_by_label("Some other chat").click();
        h.run_steps(3);
        h.get_by_label("Load 1 chats").click();
        h.run_steps(3);
        match result.lock().unwrap().take() {
            Some(Outcome::Picked(tabs, _)) => {
                let t = tabs.into_iter().next().unwrap().unwrap();
                assert_eq!(t.marks, BTreeMap::from([("chat-1".to_string(), false), ("chat-2".to_string(), true)]));
            }
            _ => panic!("the window did not load"),
        }
    }

    /// A profile preset ticks every tab at once and loads the waiting Chats tab it needs.
    #[test]
    fn a_profile_preset_ticks_all_tabs_and_loads_what_it_needs() {
        use egui_kittest::kittest::Queryable;
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let load: Loader = Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            let mut look = Look { chats: true, no_remember: true, ..Look::default() };
            look.labels.insert("chat-1".into(), "GUI work".into());
            look.groups.insert("chat-1".into(), "~/app".into());
            Some(Tab {
                sections: vec![section("app", &["chat-1", "chat-2"], &[])],
                sizes: [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into(),
                look,
            })
        });
        let code = Tab {
            sections: vec![section("code", &["src/gui.rs", "src/main.rs"], &[])],
            sizes: [("src/gui.rs".to_string(), 100), ("src/main.rs".to_string(), 100)].into(),
            look: Look { code: true, no_remember: true, ..Look::default() },
        };
        let set = |ids: &[&str]| ids.iter().map(std::string::ToString::to_string).collect::<BTreeSet<String>>();
        let profile = ProfileUi {
            name: "app".into(),
            presets: vec![("gui".into(), vec![set(&["src/gui.rs"]), set(&["chat-1"])])],
            selected: None,
        };
        let tabs = vec![TabSlot::Ready(Box::new(code)), TabSlot::Later { chats: true, code: false, load }];
        let result = Arc::new(Mutex::new(None));
        let app = new_app(tabs, 0, false, "researcher --profile app", Some(profile), Arc::clone(&result));
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(5);
        assert!(h.query_by_label("Code (0 ticked)").is_some());
        assert!(h.query_by_label("Chats (click to load)").is_some());
        assert!(!called.load(Ordering::SeqCst));
        h.get_by_label("gui").click(); // the preset button
        h.run_steps(2);
        assert!(h.query_by_label("Code (1 ticked)").is_some());
        let t0 = Instant::now();
        while h.query_by_label("Chats (1 ticked)").is_none() {
            assert!(t0.elapsed() < Duration::from_secs(10), "the preset's chats never loaded");
            std::thread::sleep(Duration::from_millis(20));
            h.run_steps(1);
        }
        assert!(called.load(Ordering::SeqCst));
        assert!(h.query_by_label("Load 1 files + 1 chats").is_some());
        // save the ticks back as the preset, then Load
        h.get_by_label("Save these ticks as the profile preset").click();
        h.run_steps(2);
        h.get_by_label("Load 1 files + 1 chats").click();
        h.run_steps(3);
        match result.lock().unwrap().take() {
            Some(Outcome::Picked(tabs, save)) => {
                assert_eq!(save.as_deref(), Some("gui"));
                let ticked: Vec<BTreeSet<String>> =
                    tabs.into_iter().map(|t| t.unwrap().picks.into_iter().flat_map(|p| p.ticked).collect()).collect();
                assert_eq!(ticked, [set(&["src/gui.rs"]), set(&["chat-1"])]);
            }
            _ => panic!("the window did not load"),
        }
    }

    #[test]
    fn a_cleared_name_falls_back() {
        let mut renames = BTreeMap::new();
        let r = Row {
            doc: "rust/linux".into(),
            label: Some("Saved".into()),
            default: None,
            note: String::new(),
            folder: "rust/".into(),
            when: None,
            on: false,
            kept: false,
            readable: true,
            new: false,
            marked: false,
            mark_note: String::new(),
        };
        assert_eq!(r.shown(&renames, true), "Saved");
        renames.insert("rust/linux".to_string(), "New".to_string());
        assert_eq!(r.shown(&renames, true), "New");
        renames.insert("rust/linux".to_string(), String::new());
        assert_eq!(r.shown(&renames, true), "linux");
        assert_eq!(r.shown(&renames, false), "rust/linux");
    }
}

// ---------------------------------------------------------------- shared window plumbing

/// Seconds since the epoch at which every popup of this load gives up. A restarted run
/// (after the first-use window) is handed the value in `RESEARCHER_DEADLINE`, see
/// [`deadline_secs`]; the process environment itself is never changed.
static DEADLINE: LazyLock<u64> = LazyLock::new(|| {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());

    std::env::var("RESEARCHER_DEADLINE")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|d| *d > now && *d <= now + POPUP_TIMEOUT)
        .unwrap_or(now + POPUP_TIMEOUT)
});

/// The deadline as epoch seconds, to hand to a restarted run through `Command::env`.
pub(crate) fn deadline_secs() -> u64 {
    *DEADLINE
}

/// Time left until the deadline (fixes the deadline on first use).
pub(crate) fn remaining() -> Duration {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Duration::from_secs(DEADLINE.saturating_sub(now))
}

fn run(title: &str, size: [f32; 2], app: Box<dyn eframe::App>) -> Result<(), PopupError> {
    have_display()?;
    let left = remaining();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_app_id("researcher").with_inner_size(size),
        ..Default::default()
    };
    // A last guard: if the window never answers (a stuck compositor), stop well inside the
    // skill's 600 s limit instead of being killed without a word.
    std::thread::spawn(move || {
        std::thread::sleep(left + Duration::from_secs(20));
        println!("TIMEOUT: popup closed after {POPUP_TIMEOUT} s without a choice, nothing loaded");
        std::process::exit(4);
    });
    eframe::run_native(
        "researcher",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(app)
        }),
    )?;
    Ok(())
}

/// `RESEARCHER_SCREENSHOT=FILE.png`: save the window as a PNG after it has settled, then close
/// it as Cancel (nothing loaded, nothing saved). Used by tools/screenshots.sh for the README.
struct Shot {
    path: String,
    frames: u32,
    requested: bool,
    done: Arc<AtomicBool>,
}

impl Shot {
    fn from_env() -> Option<Shot> {
        let path = std::env::var("RESEARCHER_SCREENSHOT").ok().filter(|p| !p.is_empty())?;
        Some(Shot { path, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)) })
    }
}

/// Drives a screenshot; true once the picture is written.
fn shot_taken(shot: &mut Option<Shot>, ctx: &egui::Context) -> bool {
    let Some(s) = shot else { return false };
    s.frames += 1;
    if !s.requested && s.frames >= 20 {
        s.requested = true;
        let (path, done) = (s.path.clone(), Arc::clone(&s.done));
        ctx.request_screenshot(move |img| {
            if let Err(e) = save_png(&path, &img) {
                eprintln!("screenshot {path}: {e}");
            }
            done.store(true, Ordering::SeqCst);
        });
        ctx.request_repaint();
    }
    s.done.load(Ordering::SeqCst)
}

fn save_png(path: &str, img: &egui::ColorImage) -> Result<(), ScreenshotError> {
    let [w, h] = img.size;
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img.pixels.iter().flat_map(eframe::egui::Color32::to_array).collect();
    enc.write_header().and_then(|mut wr| wr.write_image_data(&data))?;
    Ok(())
}

// ---------------------------------------------------------------- first use: the research folder

/// What the first-use window gives back.
pub(crate) enum FirstUse {
    Folder(String),
    Cancelled,
    Timeout,
}

struct FolderApp {
    path: String,
    config: String,
    error: Option<String>,
    until: Instant,
    shot: Option<Shot>,
    result: Arc<Mutex<Option<FirstUse>>>,
    closing: bool,
}

impl FolderApp {
    fn finish(&mut self, ctx: &egui::Context, value: FirstUse) {
        let mut slot = self.result.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(value);
        }
        drop(slot);
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn confirm(&mut self, ctx: &egui::Context) {
        let full = util::user_path(util::py_strip(&self.path));
        if util::py_strip(&self.path).is_empty() {
            self.error = Some("Type a folder or choose one.".into());
        } else if std::path::Path::new(&full).exists() && !std::path::Path::new(&full).is_dir() {
            self.error = Some(format!("{full} is a file, not a folder."));
        } else {
            self.finish(ctx, FirstUse::Folder(full));
        }
    }
}

impl eframe::App for FolderApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.closing && Instant::now() >= self.until {
            self.finish(ctx, FirstUse::Timeout);
        }
        if !self.closing && (ctx.input(|i| i.viewport().close_requested()) || shot_taken(&mut self.shot, ctx)) {
            self.finish(ctx, FirstUse::Cancelled);
        }
        ctx.request_repaint_after(Duration::from_millis(if self.shot.is_some() { 50 } else { 1000 }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.closing {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.finish(&ctx, FirstUse::Cancelled);
            return;
        }
        let margin = egui::Frame::central_panel(ui.style()).inner_margin(14.0);
        egui::CentralPanel::default().frame(margin).show(ui, |ui| {
            ui.label(RichText::new("Where is your research?").heading().strong());
            ui.add_space(6.0);
            ui.label(
                "Choose the folder that holds your research documents (.html, .md, .txt, .pdf), \
                 or the folder where you will make or copy them from now on. Subfolders become \
                 groups. The Researcher only reads this folder; it never changes or moves your files.",
            );
            ui.add_space(10.0);
            let mut enter = false;
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.path).desired_width(ui.available_width() - 140.0);
                let resp = ui.add(edit);
                if resp.changed() {
                    self.error = None;
                }
                enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Choose folder…").clicked() {
                    let start = util::user_path(util::py_strip(&self.path));
                    let mut dialog = rfd::FileDialog::new().set_title("Your research folder");
                    let existing = std::iter::successors(Some(std::path::PathBuf::from(&start)), |p| {
                        p.parent().map(std::path::Path::to_path_buf)
                    })
                    .find(|p| p.is_dir());
                    if let Some(dir) = existing {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(dir) = dialog.pick_folder() {
                        self.path = util::tilde(&dir.to_string_lossy());
                        self.error = None;
                    }
                }
            });
            let full = util::user_path(util::py_strip(&self.path));
            let note = if util::py_strip(&self.path).is_empty() {
                String::new()
            } else if std::path::Path::new(&full).is_dir() {
                "This folder exists; its documents show up in the next window.".into()
            } else {
                "This folder does not exist yet; it will be made, empty. Save or copy research into it.".into()
            };
            ui.label(RichText::new(note).small());
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(Color32::from_rgb(0xff, 0x66, 0x66)));
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "This is saved as your library in {}; you can change it there any time.",
                    self.config
                ))
                .small(),
            );
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let ok =
                    egui::Button::new(RichText::new("Use this folder").strong()).fill(ui.visuals().selection.bg_fill);
                if ui.add(ok).clicked() || enter {
                    self.confirm(&ctx);
                }
                if ui.button("Cancel (load nothing)").clicked() {
                    self.finish(&ctx, FirstUse::Cancelled);
                }
            });
        });
    }
}

/// Ask for the research folder on first use. Err when no window can be shown.
///
/// # Errors
/// [`PopupError`] when there is no display or the window can not start.
pub(crate) fn first_use(default: &str, config: &str) -> Result<FirstUse, PopupError> {
    let result = Arc::new(Mutex::new(None));
    let app = FolderApp {
        path: util::tilde(default),
        config: util::tilde(config),
        error: None,
        until: Instant::now() + remaining(),
        shot: Shot::from_env(),
        result: Arc::clone(&result),
        closing: false,
    };
    run("The Researcher - choose your research folder", [640.0, 270.0], Box::new(app))?;
    let out = result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    Ok(out.unwrap_or(FirstUse::Cancelled))
}

/// The program that asked for the load, for the popup text: `RESEARCHER_HOST` if set, `opencode` when
/// opencode started us (it sets `OPENCODE=1` for its tools), otherwise Claude Code.
pub(crate) fn host_name() -> String {
    host_from(std::env::var("RESEARCHER_HOST").ok(), std::env::var_os("OPENCODE").is_some())
}

/// Same, for "Nothing is sent to ..." ("Claude" for Claude Code).
fn host_short() -> String {
    match host_name().as_str() {
        "Claude Code" => "Claude".to_string(),
        other => other.to_string(),
    }
}

fn host_from(over: Option<String>, opencode: bool) -> String {
    match over.map(|h| h.trim().to_string()) {
        Some(h) if !h.is_empty() => h,
        _ if opencode => "opencode".to_string(),
        _ => "Claude Code".to_string(),
    }
}

#[cfg(test)]
mod host_tests {
    use super::host_from;

    #[test]
    fn host_follows_override_then_opencode() {
        assert_eq!(host_from(None, false), "Claude Code");
        assert_eq!(host_from(None, true), "opencode");
        assert_eq!(host_from(Some("Zed".into()), true), "Zed");
        assert_eq!(host_from(Some("  ".into()), true), "opencode");
    }
}
