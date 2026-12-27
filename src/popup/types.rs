// SPDX-License-Identifier: MIT
//! What the window takes and gives back: picks, outcome, look, tabs and tab slots.

use crate::bands::Chip;
use crate::kinds::{Grouping, TabKind};
use crate::library::Section;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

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
    /// The tab this came from, so callers never rebuild it from the tab order.
    pub kind: TabKind,
    pub picks: Vec<Pick>,
    /// Row id → new name ("" = back to the automatic name).
    pub renames: BTreeMap<String, String>,
    /// Row id → marked (true) or unmarked (false) in this window (chats).
    pub marks: BTreeMap<String, bool>,
    pub chip: Chip,
    pub group: Grouping,
}

/// What the user did: one `TabPick` per tab, in the order the tabs were given (None: a tab with
/// nothing loaded: never opened, or its loader found nothing or failed).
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
    /// What the tab lists: research documents, chats or a profile's source files (no renaming, no
    /// Remember).
    pub kind: TabKind,
    /// No Remember box (a profile saves its presets itself).
    pub no_remember: bool,
    pub chip: Chip,
    pub group: Grouping,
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
            kind: TabKind::Research,
            no_remember: false,
            chip: Chip::All,
            group: Grouping::Folder,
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
    Later { kind: TabKind, load: Loader },
}

/// What `valid_preset` takes, for messages.
pub(crate) const PRESET_RULE: &str = "lowercase letters, digits, . _ -";

/// A preset name: lowercase letters, digits, `.`, `_`, `-`.
pub(crate) fn valid_preset(n: &str) -> bool {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| crate::util::regex(r"^[a-z0-9][a-z0-9._-]*$"));
    RE.is_match(n)
}
