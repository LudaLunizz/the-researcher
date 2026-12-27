// SPDX-License-Identifier: MIT
// The Researcher. Copyright (c) 2026 LudaLunizz
// Licensed under the MIT License; see the file LICENSE for details.
//! The Researcher: a research and context loader for AI agents (saved research and past chats into an agent session).
//!
//! A "library" is a folder of documents (.html, .md, .txt, .pdf). A "set" is a named list of
//! documents from it, defined in config.toml. A popup lets the user tick what to load, so no
//! tokens are spent on documents that are not needed. The ticked documents are read from a
//! plain-text copy in the researcher's own folder (made once per document, redone when the
//! source changes; PDF and HTML are squeezed for tokens) and their paths are printed, so the
//! skill can Read them in full. Nothing in the library is ever changed or moved, except by
//! `--retitle`, which only runs when the config has a `[retitle]` section.

mod bands;
mod cli;
mod code;
mod config_edit;
mod kinds;
mod library;
mod marks;
mod popup;
mod retitle;
mod sessions;
mod state;
mod text;
mod usage;
mod util;

use std::process::ExitCode;

/// The program's name, as used for its folders (`.../researcher`) and in messages.
pub(crate) const APP: &str = "researcher";

/// Exit code for a set, preset or profile name that is not valid or not known. Not 2: clap's own
/// usage errors (a mistyped flag) exit 2, and an agent must be able to tell the two apart.
pub(crate) const EXIT_NAME: i32 = 10;

/// Run the `researcher` command line from the process arguments and return its exit code (the
/// manual's "Exit codes" table). Some paths end the process from inside: a bad flag or `--help`,
/// a window timeout, and a closed stdout (exit 141, through the panic hook this installs).
#[allow(
    clippy::must_use_candidate,
    reason = "ExitCode is already must_use; newer clippy calls an extra attribute redundant"
)]
pub fn run() -> ExitCode {
    quiet_on_closed_stdout();
    cli::main()
}

/// `researcher ... | head` closes the pipe early: every later `println!` then fails, and Rust
/// turns that into a panic with a backtrace hint. Stop quietly instead, with the exit code a shell
/// gives a program ended by SIGPIPE (128 + 13). Other panics keep the normal report.
fn quiet_on_closed_stdout() {
    let normal = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let p = info.payload();
        let msg = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied());
        if msg.is_some_and(|m| m.starts_with("failed printing to stdout")) {
            std::process::exit(141);
        }
        normal(info);
    }));
}
