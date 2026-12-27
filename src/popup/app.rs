// SPDX-License-Identifier: MIT
//! The chooser window itself and its entry point.

use super::{
    Edit, Outcome, PRESET_RULE, Pick, PopupError, ProfileUi, Shot, Slot, TabPick, TabSlot, TabState, View, draw_rows,
    hand_back, have_display, host_name, host_short, remaining, run, shot_taken, valid_preset,
};
use crate::bands::Chip;
use crate::kinds::{Grouping, Mode, TabKind};
use crate::usage::CHARS_PER_K;
use crate::util;
use eframe::egui::{self, Color32, RichText};
use jiff::ZonedDateTime;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) struct App {
    pub(super) tabs: Vec<Slot>,
    pub(super) active: usize,
    pub(super) profile: Option<ProfileUi>,
    /// The profile preset last clicked.
    pub(super) picked: Option<usize>,
    /// Save the ticks as a profile preset, under `save_name`.
    pub(super) save: bool,
    pub(super) save_name: String,
    pub(super) mode: Mode,
    pub(super) command: String,
    pub(super) edit: Option<Edit>,
    pub(super) until: Instant,
    pub(super) shot: Option<Shot>,
    pub(super) result: Arc<Mutex<Option<Outcome>>>,
    pub(super) closing: bool,
    /// A text field had the focus at the end of the last frame (egui drops it on Esc before
    /// this frame is drawn).
    pub(super) typing: bool,
}

impl App {
    pub(super) fn finish(&mut self, ctx: &egui::Context, value: Outcome) {
        hand_back(&self.result, &mut self.closing, ctx, value);
    }

    pub(super) fn done(&mut self, ctx: &egui::Context) {
        let tabs = self
            .tabs
            .iter()
            .map(|slot| {
                slot.state.as_ref().map(|t| TabPick {
                    kind: slot.kind,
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
                    group: t.group,
                })
            })
            .collect();
        let save = (self.profile.is_some() && self.save).then(|| self.save_name.trim().to_string());
        self.finish(ctx, Outcome::Picked(tabs, save));
    }

    /// Tick what profile preset `i` holds, in every tab (loading the tabs it needs).
    pub(super) fn apply_preset(&mut self, i: usize) {
        let Some((name, sets)) = self.profile.as_ref().and_then(|p| p.presets.get(i)).cloned() else { return };
        for (slot, want) in self.tabs.iter_mut().zip(&sets) {
            slot.apply(want);
        }
        self.picked = Some(i);
        self.save_name = name;
    }

    /// Why the profile preset cannot be saved, or None.
    pub(super) fn bad_save(&self) -> Option<String> {
        let n = self.save_name.trim();
        (self.profile.is_some() && self.save && !valid_preset(n))
            .then(|| format!("\"{n}\" cannot be a preset name: use {PRESET_RULE}"))
    }

    /// The Load button's text and the summary line.
    pub(super) fn totals(&self) -> (String, String, usize) {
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
                    match t.kind {
                        TabKind::Code => "files",
                        TabKind::Chats => "chats",
                        TabKind::Research => "docs",
                    }
                ));
            }
        }
        let k = k + 0.0; // an empty f64 sum is -0.0
        let what = if parts.is_empty() { "nothing ticked".to_string() } else { parts.join(" + ") };
        let tail = if self.mode.is_setup() { "" } else { " will be loaded" };
        let line = format!("{what}, ~{k:.0}k tokens{tail}");
        let button = if self.mode.is_setup() {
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
        // Esc undoes a rename in progress, or only leaves the field being typed in; otherwise it
        // is Cancel
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.edit.take().is_none() && !self.typing {
            self.finish(&ctx, Outcome::Cancelled);
            return;
        }
        let now = ZonedDateTime::now();
        self.tabs.iter_mut().filter_map(|s| s.state.as_mut()).for_each(TabState::keep_ticked);
        let (mut button, line, n) = self.totals();
        // marks placed or names changed with nothing ticked: Load saves them and loads nothing
        // (before, it stayed grey and Cancel threw the changes away)
        let edits =
            self.tabs.iter().filter_map(|s| s.state.as_ref()).any(|t| !t.marks.is_empty() || !t.renames.is_empty());
        if n == 0 && edits && !self.mode.is_setup() {
            button = "Save marks and names".to_string();
        }
        let bad = self.tabs.iter().filter_map(|s| s.state.as_ref()).find_map(TabState::bad_name).or(self.bad_save());
        let loading = self.tabs.iter().any(|s| s.loading.is_some());
        let can_ok = (self.mode.is_setup() || n > 0 || edits) && bad.is_none() && self.edit.is_none() && !loading;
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
                let title = match (self.mode.is_setup(), tab.kind) {
                    (true, _) => "Change the saved presets".to_string(),
                    (false, TabKind::Code) => format!("{host} wants to load source files"),
                    (false, TabKind::Chats) => format!("{host} wants to load earlier chats"),
                    (false, TabKind::Research) => format!("{host} wants to load research"),
                };
                let names = tab.sections.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
                ui.label(RichText::new(&title).heading().strong());
                ui.label(RichText::new(" for ").heading());
                ui.label(RichText::new(names).heading().strong());
            });
            ui.label(if self.mode.is_setup() {
                "Tick what each should contain, then press Save presets. Nothing is loaded.".to_string()
            } else {
                format!(
                    "Tick what this session needs, then press Load. Nothing is sent to {} until then; \
                     Cancel loads nothing.",
                    host_short()
                )
            });
            if !self.mode.is_setup() && !self.command.is_empty() {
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
                    if tab.kind.is_chats() {
                        let text = format!("{} ({})", Chip::Marked.label(), tab.marked_count());
                        if ui.selectable_label(tab.chip == Chip::Marked, text).clicked() {
                            tab.chip = Chip::Marked;
                        }
                    }
                    ui.add_space(16.0);
                    ui.label("Group by:");
                    if ui.selectable_label(tab.group.is_time(), "time").clicked() {
                        tab.group = Grouping::Time;
                    }
                    if ui.selectable_label(!tab.group.is_time(), "folder").clicked() {
                        tab.group = Grouping::Folder;
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Filter:");
                ui.add(
                    egui::TextEdit::singleline(&mut tab.filter)
                        .hint_text(match tab.kind {
                            TabKind::Code => "words from the path",
                            TabKind::Chats => "words from the name, the first prompt or the folder",
                            TabKind::Research => "words from the name or the id",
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
                cancel_clicked = ui
                    .button(if self.mode.is_setup() { "Close without saving" } else { "Cancel (load nothing)" })
                    .clicked();
            });
        });

        let active = self.active;
        let setup = self.mode.is_setup();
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
                        let what = if slot.kind.is_chats() {
                            "earlier chats (the first time can take a while)"
                        } else {
                            "research"
                        };
                        ui.label(format!("Loading {what}…"));
                    } else {
                        ui.label(if slot.kind.is_chats() {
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
                let (chip, group, kind, no_remember) = (tab.chip, tab.group, tab.kind, tab.no_remember);
                let (chats, code) = (kind.is_chats(), kind.is_code());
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
                    let mut view = View {
                        filter: &filter,
                        chip,
                        topic: topic.as_ref(),
                        group,
                        kind,
                        now: &now,
                        renames: &tab.renames,
                        sizes: &tab.sizes,
                        editing: editing.filter(|e| !e.doc.is_empty()),
                    };
                    // a folded "other" list shows nothing (a filter always unfolds it)
                    let other_rows = if narrowed && !sec.other_open && filter.is_empty() { 0 } else { sec.other.len() };
                    ui.horizontal(|ui| {
                        // with a filter or a chip on, the buttons act on the rows that show
                        if ui.button(if narrowed { "Select shown" } else { "Select all" }).clicked() {
                            let rows = sec.main.iter_mut().chain(sec.other.iter_mut().take(other_rows));
                            rows.filter(|r| view.visible(r)).for_each(|r| r.on = r.readable);
                        }
                        if ui.button(if narrowed { "Unselect shown" } else { "Select none" }).clicked() {
                            let rows = sec.main.iter_mut().chain(sec.other.iter_mut().take(other_rows));
                            rows.filter(|r| view.visible(r)).for_each(|r| r.on = false);
                        }
                        if !no_remember
                            && ui.add_enabled(!sec.first, egui::Button::new("Back to saved preset")).clicked()
                        {
                            let saved = sec.saved.clone();
                            sec.rows_mut().for_each(|r| r.on = r.readable && saved.contains(&r.doc));
                        }
                    });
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
        self.typing = ctx
            .memory(egui::Memory::focused)
            .is_some_and(|id| egui::text_edit::TextEditState::load(&ctx, id).is_some());
        if cancel_clicked {
            self.finish(&ctx, Outcome::Cancelled);
        } else if ok_clicked {
            self.done(&ctx);
        }
    }
}

/// The window's state, before it runs (the start tab opened, so loaded if it waited).
pub(super) fn new_app(
    tabs: Vec<TabSlot>,
    start: usize,
    mode: Mode,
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
        mode,
        command: command.to_string(),
        edit: None,
        until: Instant::now() + remaining(),
        shot: Shot::from_env(),
        result,
        closing: false,
        typing: false,
    };
    if let Some(slot) = app.tabs.get_mut(active) {
        slot.open(); // --start on the other side: that tab is wanted, load it now
    }
    if let Some(i) = selected {
        app.apply_preset(i); // the preset named on the command line
    }
    app
}

/// The window title for these tabs: "choose code, chats and research to load".
pub(super) fn choose_what(kinds: &[TabKind]) -> String {
    let words: Vec<&str> = kinds
        .iter()
        .map(|k| match k {
            TabKind::Code => "code",
            TabKind::Chats => "chats",
            TabKind::Research => "research",
        })
        .collect();
    let list = match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    };
    format!("choose {list} to load")
}

/// Show the chooser on tab `start` and wait for the user. Err when no window can be shown.
///
/// # Errors
/// [`PopupError`] when there is no display or the window can not start.
pub(crate) fn popup(
    tabs: Vec<TabSlot>,
    start: usize,
    mode: Mode,
    command: &str,
    profile: Option<ProfileUi>,
) -> Result<Outcome, PopupError> {
    have_display()?;
    let result = Arc::new(Mutex::new(None));
    let kinds: Vec<TabKind> = tabs
        .iter()
        .map(|t| match t {
            TabSlot::Ready(t) => t.look.kind,
            TabSlot::Later { kind, .. } => *kind,
        })
        .collect();
    let what = choose_what(&kinds);
    let app = new_app(tabs, start, mode, command, profile, Arc::clone(&result));
    let title = format!("The Researcher - {}", if mode.is_setup() { "change saved presets" } else { &what });
    let size = if app.shot.is_some() { [720.0, 560.0] } else { [760.0, 800.0] };
    run(&title, size, Box::new(app))?;
    let out = result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    Ok(out.unwrap_or(Outcome::Cancelled))
}
