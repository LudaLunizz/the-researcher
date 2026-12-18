// SPDX-License-Identifier: MIT
//! The `[sessions]` settings and the small constants the chat code shares.

use std::path::PathBuf;

use crate::library::Config;
use crate::util::{self};
use regex::Regex;
use std::sync::LazyLock;

pub(super) static SESSION_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| util::regex(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"));

pub(super) const NAME_MAX: usize = 80;

/// Characters; a longer session keeps its start and its end.
pub(super) const SESSION_LOAD_MAX: usize = 200_000;

pub(crate) struct Settings {
    pub(super) idle_minutes: f64,
    pub(super) projects_dir: PathBuf,
    /// More folders with moved chats (`extra_dirs`): each holds project folders, or folders that
    /// hold a `projects` folder (one per moved session).
    pub(super) extra_dirs: Vec<PathBuf>,
    /// Also list opencode's chats (opt-in, asks the `opencode` program).
    pub(super) opencode: bool,
    pub(super) opencode_cmd: String,
    /// `--context` starts its output with `LOAD ONLY`, so the skill replies in one line (opt-in).
    pub(super) load_only: bool,
}

/// The `[sessions]` settings, or None when sessions are off.
pub(crate) fn settings(cfg: &Config) -> Option<Settings> {
    let Some(toml::Value::Table(sec)) = cfg.get("sessions") else { return None };
    if !util::truthy_toml(sec.get("enabled")) {
        return None;
    }
    let idle_minutes = match sec.get("idle_minutes") {
        Some(toml::Value::Integer(i)) => *i as f64,
        Some(toml::Value::Float(f)) => *f,
        // lint-allow(result-to-default): an idle time that is not a number keeps the default of 10 minutes
        Some(toml::Value::String(s)) => s.trim().parse().unwrap_or(10.0),
        _ => 10.0,
    };
    let dir = match sec.get("projects_dir") {
        Some(toml::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => "~/.claude/projects".into(),
    };
    let extra_dirs = match sec.get("extra_dirs") {
        Some(toml::Value::String(s)) if !s.trim().is_empty() => vec![util::user_path(s.trim())],
        Some(toml::Value::Array(a)) => a
            .iter()
            .filter_map(toml::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(|s| util::user_path(s.trim()))
            .collect(),
        _ => Vec::new(),
    };
    let opencode = util::truthy_toml(sec.get("opencode"));
    let opencode_cmd = match sec.get("opencode_cmd") {
        Some(toml::Value::String(c)) if !c.trim().is_empty() => {
            util::expanduser(c.trim()).to_string_lossy().into_owned()
        }
        _ => "opencode".into(),
    };
    let load_only = util::truthy_toml(sec.get("load_only"));
    Some(Settings { idle_minutes, projects_dir: util::user_path(&dir), extra_dirs, opencode, opencode_cmd, load_only })
}
