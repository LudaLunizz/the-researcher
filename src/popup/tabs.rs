// SPDX-License-Identifier: MIT
//! One tab: its loader slot (a tab can load on its first click) and its state.

use super::{Loader, SectionState, Sizes, Tab, TabSlot, rows, subtitle, valid_preset};
use crate::bands::{self, Chip};
use jiff::ZonedDateTime;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// One tab of the window as it runs.
pub(super) struct Slot {
    pub(super) chats: bool,
    pub(super) code: bool,
    /// Ticks a profile preset asked for before the tab was loaded.
    pub(super) want: Option<BTreeSet<String>>,
    pub(super) state: Option<TabState>,
    pub(super) load: Option<Loader>,
    pub(super) loading: Option<std::sync::mpsc::Receiver<Option<Tab>>>,
}

impl Slot {
    pub(super) fn new(t: TabSlot) -> Slot {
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
    pub(super) fn open(&mut self) {
        if let Some(load) = self.load.take() {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(load());
            });
            self.loading = Some(rx);
        }
    }

    /// Pick up a finished load; true when one came in.
    pub(super) fn poll(&mut self) -> bool {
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
    pub(super) fn apply(&mut self, want: &BTreeSet<String>) {
        if let Some(t) = self.state.as_mut() {
            t.tick_only(want);
        } else {
            if !want.is_empty() {
                self.open();
            }
            self.want = Some(want.clone());
        }
    }

    pub(super) fn name(&self) -> &'static str {
        if self.code {
            "Code"
        } else if self.chats {
            "Chats"
        } else {
            "Research"
        }
    }

    /// What the tab button says after the name.
    pub(super) fn status(&self) -> String {
        match (&self.state, &self.load, &self.loading) {
            (Some(t), ..) => format!("{} ticked", t.chosen().len()),
            (None, Some(_), _) => "click to load".into(),
            (None, None, Some(_)) => "loading…".into(),
            _ => "nothing to show".into(),
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
pub(super) struct TabState {
    pub(super) chats: bool,
    pub(super) code: bool,
    pub(super) no_remember: bool,
    pub(super) sections: Vec<SectionState>,
    pub(super) sizes: Sizes,
    pub(super) filter: String,
    pub(super) chip: Chip,
    pub(super) by_time: bool,
    /// Some row has a time: the chips show.
    pub(super) timed: bool,
    /// Research topics (label, ids); when there are any they replace the time chips.
    pub(super) topics: Vec<(String, BTreeSet<String>)>,
    /// The topic chip that is on (None = All).
    pub(super) topic: Option<usize>,
    pub(super) renames: BTreeMap<String, String>,
    /// Marks placed or taken off in this window (applied when it closes with Load).
    pub(super) marks: BTreeMap<String, bool>,
    /// The chats that were marked when the window opened (a mark put back as it was is no change).
    pub(super) marked0: BTreeSet<String>,
    pub(super) titles0: BTreeMap<String, String>,
    pub(super) taken: BTreeSet<String>,
}

impl TabState {
    pub(super) fn tick_only(&mut self, want: &BTreeSet<String>) {
        for s in &mut self.sections {
            s.rows_mut().for_each(|r| r.on = r.readable && want.contains(&r.doc));
        }
    }

    pub(super) fn chosen(&self) -> BTreeSet<String> {
        self.sections.iter().flat_map(SectionState::rows).filter(|r| r.on).map(|r| r.doc.clone()).collect()
    }

    /// Every ticked row is kept in view from now on (ticks come from clicks, the buttons, the
    /// saved preset and profile presets: marking them once a frame covers them all).
    pub(super) fn keep_ticked(&mut self) {
        for s in &mut self.sections {
            s.rows_mut().filter(|r| r.on).for_each(|r| r.kept = true);
        }
    }

    /// Rows inside each chip (each id once).
    pub(super) fn chip_count(&self, chip: Chip, now: &ZonedDateTime) -> usize {
        let docs: BTreeMap<&String, Option<i64>> =
            self.sections.iter().flat_map(SectionState::rows).map(|r| (&r.doc, r.when)).collect();
        docs.values().filter(|w| chip == Chip::All || w.is_some_and(|w| chip.holds(now, &bands::local(w)))).count()
    }

    /// Rows inside a topic, or in the whole tab for None (each id once).
    pub(super) fn topic_count(&self, topic: Option<usize>) -> usize {
        self.sections
            .iter()
            .flat_map(SectionState::rows)
            .map(|r| &r.doc)
            .filter(|d| topic.is_none_or(|i| self.topics[i].1.contains(*d)))
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Chats with a mark (each id once).
    pub(super) fn marked_count(&self) -> usize {
        self.sections
            .iter()
            .flat_map(SectionState::rows)
            .filter(|r| r.marked)
            .map(|r| &r.doc)
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Place or take off the mark of one chat in every section that lists it.
    pub(super) fn set_mark(&mut self, doc: &str, on: bool) {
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
    pub(super) fn bad_name(&self) -> Option<String> {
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

    pub(super) fn noun(&self) -> &'static str {
        if self.code {
            "files"
        } else if self.chats {
            "chats"
        } else {
            "documents"
        }
    }
}

pub(super) fn tab_state(t: &Tab) -> TabState {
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
