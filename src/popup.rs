// SPDX-License-Identifier: MIT
//! The chooser window, in egui (eframe): pure Rust, the same code on Linux, Windows and macOS.
//! One window, up to two tabs (Chats | Research), each with its own ticks, filter, time chips and
//! names; one Load button loads what is ticked in both.

mod app;
mod first_use;
mod host;
mod listing;
mod tabs;
mod types;
mod window;

pub(crate) use self::app::popup;
pub(crate) use self::first_use::{FirstUse, first_use};
pub(crate) use self::host::host_name;
use self::host::host_short;
use self::listing::{Edit, SectionState, View, draw_rows, rows, subtitle};
use self::tabs::{Slot, TabState};
pub(crate) use self::types::{
    Loader, Look, Outcome, PRESET_RULE, Pick, ProfileUi, Sizes, Tab, TabPick, TabSlot, valid_preset,
};
pub(crate) use self::window::{POPUP_TIMEOUT, PopupError, deadline_secs, remaining};
use self::window::{Shot, hand_back, have_display, run, shot_taken};

#[cfg(test)]
mod tab_tests {
    use super::listing::{Row, chip_shows, topic_shows};
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use crate::bands::Chip;
    use crate::kinds::{Grouping, Mode, Naming, TabKind};
    use crate::library::{Section, SetKind};

    use super::app::new_app;
    use super::tabs::tab_state;
    use jiff::ZonedDateTime;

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
            kind: TabKind::Chats,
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
            group: Grouping::Time,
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
            asked: true,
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
            Some(Tab {
                sections: Vec::new(),
                sizes: Sizes::new(),
                look: Look { kind: TabKind::Chats, ..Look::default() },
            })
        });
        let mut slot = Slot::new(TabSlot::Later { kind: TabKind::Chats, load });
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
            asked: !ticked.is_empty(),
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
            let mut look = Look { kind: TabKind::Chats, group: Grouping::Folder, ..Look::default() };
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
        let tabs = vec![TabSlot::Later { kind: TabKind::Chats, load }, TabSlot::Ready(Box::new(research))];
        let result = Arc::new(Mutex::new(None));
        let app = new_app(tabs, 1, Mode::Load, "researcher rust", None, Arc::clone(&result));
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

    #[test]
    fn the_title_names_the_tabs_there_are() {
        use self::app::choose_what;
        assert_eq!(choose_what(&[TabKind::Code, TabKind::Research]), "choose code and research to load");
        assert_eq!(choose_what(&[TabKind::Chats]), "choose chats to load");
        let all = [TabKind::Code, TabKind::Chats, TabKind::Research];
        assert_eq!(choose_what(&all), "choose code, chats and research to load");
    }

    /// "Select shown" with a chip on ticks only the rows that show: not the chats inside the
    /// folded "other chats" list.
    #[test]
    fn select_shown_leaves_a_folded_list_alone() {
        use egui_kittest::kittest::Queryable;
        let now = jiff::Timestamp::now().as_second();
        let mut look = Look { kind: TabKind::Chats, chip: Chip::Week, group: Grouping::Folder, ..Look::default() };
        for c in ["chat-1", "chat-2"] {
            look.times.insert(c.into(), now);
        }
        let mut sec = section("default", &["chat-1"], &[]);
        sec.other = vec!["chat-2".into()];
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into(); // a size = readable
        let chats = Tab { sections: vec![sec], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app = new_app(vec![TabSlot::Ready(Box::new(chats))], 0, Mode::Load, "researcher --context", None, result);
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
        let mut look = Look { kind: TabKind::Chats, chip: Chip::Day, group: Grouping::Time, ..Look::default() };
        look.labels.insert("chat-1".into(), "The sysmon thing".into());
        look.labels.insert("chat-2".into(), "Some other chat".into());
        look.times.insert("chat-1".into(), old);
        look.times.insert("chat-2".into(), old);
        let mut sec = section("default", &["chat-1"], &["chat-1"]);
        sec.other = vec!["chat-2".into()];
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into();
        let chats = Tab { sections: vec![sec], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app = new_app(vec![TabSlot::Ready(Box::new(chats))], 0, Mode::Load, "researcher --context", None, result);
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(5);
        assert!(h.query_by_label("Load 1 chats").is_some());
        assert!(h.query_by_label_contains("Some other chat").is_none(), "an unticked old chat showed");
        h.get_by_label("The sysmon thing").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("0 chats, ~0k tokens").is_some(), "the hidden chat stayed ticked");
        assert!(h.query_by_label("The sysmon thing").is_some(), "the unticked chat vanished");
    }

    /// The Marked chip shows the set-apart chats whatever their age, a click on mark / unmark
    /// places or takes the mark off, and the changes come back with the picks.
    #[test]
    fn the_marked_chip_finds_marked_chats_and_marks_come_back() {
        use egui_kittest::kittest::Queryable;
        let old = jiff::Timestamp::now().as_second() - 3 * 86400;
        let mut look = Look { kind: TabKind::Chats, chip: Chip::Day, group: Grouping::Time, ..Look::default() };
        look.labels.insert("chat-1".into(), "The long refactor".into());
        look.labels.insert("chat-2".into(), "Some other chat".into());
        look.times.insert("chat-1".into(), old);
        look.times.insert("chat-2".into(), old);
        look.marks.insert("chat-1".into(), "days of work".into());
        let sizes = [("chat-1".to_string(), 2400), ("chat-2".to_string(), 2400)].into();
        let chats = Tab { sections: vec![section("default", &["chat-1", "chat-2"], &[])], sizes, look };
        let result = Arc::new(Mutex::new(None));
        let app =
            new_app(vec![TabSlot::Ready(Box::new(chats))], 0, Mode::Load, "researcher --context", None, result.clone());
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
        h.get_by_label("unmark").click();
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
            let mut look = Look { kind: TabKind::Chats, no_remember: true, ..Look::default() };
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
            look: Look { kind: TabKind::Code, no_remember: true, ..Look::default() },
        };
        let set = |ids: &[&str]| ids.iter().map(std::string::ToString::to_string).collect::<BTreeSet<String>>();
        let profile = ProfileUi {
            name: "app".into(),
            presets: vec![("gui".into(), vec![set(&["src/gui.rs"]), set(&["chat-1"])])],
            selected: None,
        };
        let tabs = vec![TabSlot::Ready(Box::new(code)), TabSlot::Later { kind: TabKind::Chats, load }];
        let result = Arc::new(Mutex::new(None));
        let app = new_app(tabs, 0, Mode::Load, "researcher --profile app", Some(profile), Arc::clone(&result));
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
                let kinds: Vec<_> = tabs.iter().map(|t| t.as_ref().map(|t| t.kind)).collect();
                assert_eq!(kinds, [Some(TabKind::Code), Some(TabKind::Chats)], "a pick lost its tab");
                let ticked: Vec<BTreeSet<String>> =
                    tabs.into_iter().map(|t| t.unwrap().picks.into_iter().flat_map(|p| p.ticked).collect()).collect();
                assert_eq!(ticked, [set(&["src/gui.rs"]), set(&["chat-1"])]);
            }
            _ => panic!("the window did not load"),
        }
    }

    /// Esc in the Filter box only leaves the box; a second Esc cancels the window.
    #[test]
    fn esc_in_the_filter_leaves_the_field_then_cancels() {
        use egui_kittest::kittest::Queryable;
        let chats = Tab {
            sections: vec![section("default", &["chat-1"], &["chat-1"])],
            sizes: [("chat-1".to_string(), 2400)].into(),
            look: Look { kind: TabKind::Chats, ..Look::default() },
        };
        let result = Arc::new(Mutex::new(None));
        let app = new_app(vec![TabSlot::Ready(Box::new(chats))], 0, Mode::Load, "x", None, Arc::clone(&result));
        let mut h = egui_kittest::Harness::builder().with_size([760.0, 800.0]).build_eframe(|_| app);
        h.run_steps(3);
        h.get_by_role(eframe::egui::accesskit::Role::TextInput).focus();
        h.run_steps(2);
        h.key_press(eframe::egui::Key::Escape);
        h.run_steps(2);
        assert!(result.lock().unwrap().is_none(), "Esc in the filter closed the window");
        h.key_press(eframe::egui::Key::Escape);
        h.run_steps(2);
        assert!(matches!(result.lock().unwrap().take(), Some(Outcome::Cancelled)));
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
        assert_eq!(r.shown(&renames, Naming::Short), "Saved");
        renames.insert("rust/linux".to_string(), "New".to_string());
        assert_eq!(r.shown(&renames, Naming::Short), "New");
        renames.insert("rust/linux".to_string(), String::new());
        assert_eq!(r.shown(&renames, Naming::Short), "linux");
        assert_eq!(r.shown(&renames, Naming::Full), "rust/linux");
    }
}
