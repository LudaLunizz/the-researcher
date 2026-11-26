// SPDX-License-Identifier: MIT
//! Small enums that stand in for `bool` flags in signatures, so a call reads
//! `prep(.., Role::Secondary)` instead of `prep(.., true)`.

/// Which tab of the window a load is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// The tab the command line asked for: it may print, open the first-use window and save.
    Primary,
    /// The other tab: quiet, and only loaded when its tab is clicked and something is ticked.
    Secondary,
}

impl Role {
    /// True for the quiet second tab.
    pub(crate) fn is_secondary(self) -> bool {
        self == Role::Secondary
    }
}

/// What the window is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Pick what to load now.
    Load,
    /// `--setup`: change the saved defaults and load nothing.
    Setup,
}

impl Mode {
    /// From the `--setup` flag.
    pub(crate) fn of(setup: bool) -> Mode {
        if setup { Mode::Setup } else { Mode::Load }
    }

    /// True for `--setup`.
    pub(crate) fn is_setup(self) -> bool {
        self == Mode::Setup
    }
}

/// What a tab of the window lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TabKind {
    /// Documents of the research library.
    #[default]
    Research,
    /// Earlier chats.
    Chats,
    /// Source files of a project profile (no renaming, no Remember).
    Code,
}

impl TabKind {
    /// True for the chats tab.
    pub(crate) fn is_chats(self) -> bool {
        self == TabKind::Chats
    }

    /// True for the code tab.
    pub(crate) fn is_code(self) -> bool {
        self == TabKind::Code
    }
}

/// How the rows of a tab are grouped under headings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grouping {
    /// Under their folder (research default).
    #[default]
    Folder,
    /// Under Today, Yesterday, ... (chats default).
    Time,
}

impl Grouping {
    /// True when rows are grouped by time.
    pub(crate) fn is_time(self) -> bool {
        self == Grouping::Time
    }
}

/// How a document row is named when it has no name of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Naming {
    /// The whole id (`rust/linux`).
    Full,
    /// Only the last part, when the row sits under its folder heading (`linux`).
    Short,
}
