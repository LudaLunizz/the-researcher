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
