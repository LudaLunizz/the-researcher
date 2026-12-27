// SPDX-License-Identifier: MIT
// The Researcher. Copyright (c) 2026 LudaLunizz
// Licensed under the MIT License; see the file LICENSE for details.
//! The command line: argument parsing and the flow of one load.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};

use clap::Parser;
use serde_json::{Value, json};

use crate::bands::Chip;
use crate::kinds::{Grouping, Mode, Role, TabKind};
use crate::library::{self, ConfigError, SetKind};
use crate::popup::{self, FirstUse, Outcome, POPUP_TIMEOUT, TabPick};
use crate::text::{self, Texts};
use crate::usage::{self, CHARS_PER_K};
use crate::{APP, EXIT_NAME, code, config_edit, sessions, state, util};

/// Up to this many left-out documents are named in the output; more are only counted.
const SKIPPED_NAMED: usize = 20;

#[derive(Parser, Clone)]
#[command(group(clap::ArgGroup::new("dry_run_for").args(["usage_send", "retitle"]).multiple(true)))]
// --mark and --unmark exclude each other; --chat means nothing without one of them
#[command(group(clap::ArgGroup::new("mark_action").args(["mark", "unmark"])))]
#[command(
    name = "researcher",
    version,
    about = "A research and context loader for AI agents: load saved research and past chats into an agent session."
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent on/off option of the window or the command line"
)]
struct Args {
    #[arg(value_name = "SET")]
    sets: Vec<String>,
    /// change saved defaults, load nothing
    #[arg(long)]
    setup: bool,
    /// use the saved defaults, ask nothing (same as `RESEARCHER_NO_POPUP=1`)
    #[arg(long)]
    no_popup: bool,
    /// list sets and saved defaults
    #[arg(long)]
    list: bool,
    /// list tracked closed sessions (needs [sessions] enabled = true)
    #[arg(long)]
    sessions: bool,
    /// rename a tracked session
    #[arg(long, num_args = 2, value_names = ["ID", "NAME"], allow_hyphen_values = true)]
    rename: Option<Vec<String>>,
    /// print the command that resumes a session
    #[arg(long, value_name = "ID")]
    resume: Option<String>,
    /// write a tracked session's conversation as a .txt to load as context
    #[arg(long, value_name = "ID")]
    session_load: Option<String>,
    /// pick earlier Claude Code chats (all folders) to load as context; SET names are presets
    #[arg(long)]
    context: bool,
    /// the tab the window opens on (default: chats with --context, code with --profile, research
    /// otherwise)
    #[arg(long, value_name = "code|chats|research", value_parser = ["code", "chats", "research"])]
    start: Option<String>,
    /// a project profile: code, chats and research in one window, with presets; SET = the preset
    #[arg(long, value_name = "NAME", conflicts_with_all = ["setup", "context"])]
    profile: Option<String>,
    /// set this chat apart ("marked"): it gets a Marked chip in the chat window; NOTE is optional
    /// (one starting with `-` goes as `--mark=NOTE`)
    #[arg(long, value_name = "NOTE", num_args = 0..=1, default_missing_value = "")]
    mark: Option<String>,
    /// take the mark off this chat (or the one named by --chat)
    #[arg(long)]
    unmark: bool,
    /// list the marked chats
    #[arg(long)]
    marked: bool,
    /// with --mark / --unmark: the chat to use instead of the one running this (an id or a prefix)
    #[arg(long, value_name = "ID", requires = "mark_action")]
    chat: Option<String>,
    /// sessions shown by --sessions
    #[arg(long, default_value_t = 30)]
    limit: usize,
    /// write a starter config
    #[arg(long, value_name = "LIBRARY", num_args = 0..=1, default_missing_value = "")]
    init: Option<String>,
    /// config.toml path (default: researcher/config.toml in your config folder)
    #[arg(long)]
    config: Option<PathBuf>,
    /// library folder (overrides config and `RESEARCHER_LIBRARY`)
    #[arg(long)]
    library: Option<String>,
    /// make or refresh the plain-text copy of the whole library, load nothing
    #[arg(long, conflicts_with_all = ["context", "profile"])]
    sync: bool,
    /// write catalog.md (every library document, one path per line) into the text folder, load nothing
    #[arg(long, conflicts_with_all = ["context", "profile", "sync"])]
    catalog: bool,
    /// with --sync: also remove the copies of documents whose source file is gone
    #[arg(long, requires = "sync")]
    prune: bool,
    /// print the local usage totals (characters and estimated tokens saved)
    #[arg(long)]
    usage: bool,
    /// write the anonymous usage records to FILE to look at; nothing is sent
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "researcher-usage.json")]
    usage_export: Option<PathBuf>,
    /// share the anonymous usage counts with the project (on) or not (off); saved in the config
    #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
    usage_share: Option<String>,
    /// how you read research before the researcher (pdf, html), counted against in the
    /// conversion saving; none = the format of each file loaded. Saved in the config
    #[arg(long, value_name = "pdf|html|none", value_parser = ["pdf", "html", "none"])]
    usage_before: Option<String>,
    /// send the usage records not sent yet (only when sharing is on)
    #[arg(long)]
    usage_send: bool,
    /// give documents house-style file names and bring in new ones (needs a [retitle] section)
    #[arg(long, conflicts_with_all = ["context", "profile", "sync"])]
    retitle: bool,
    /// with --usage-send: print what would be sent, send nothing; with --retitle: print the renames,
    /// change nothing
    #[arg(long, requires = "dry_run_for")]
    dry_run: bool,
    /// the researcher's text folder (default: researcher/text in your data folder, or `text_dir` in the
    /// config); session loads go to researcher/ in your cache folder
    #[arg(long)]
    out: Option<PathBuf>,
    /// internal: the built-in PDF reader, run as its own process for each PDF
    #[arg(long, value_name = "FILE", hide = true)]
    pdf_text: Option<PathBuf>,
}

fn env_or_dir(var: &str, d: Option<PathBuf>, fallback: &str) -> PathBuf {
    let base = util::xdg_override(var).map(PathBuf::from).or(d).unwrap_or_else(|| util::expanduser(fallback));
    util::join(&base, APP)
}

fn config_home() -> PathBuf {
    env_or_dir("XDG_CONFIG_HOME", dirs::config_dir(), "~/.config")
}

fn cache_home() -> PathBuf {
    env_or_dir("XDG_CACHE_HOME", dirs::cache_dir(), "~/.cache")
}

/// The researcher's own folder: a plain-text copy of every library document.
fn text_home() -> PathBuf {
    util::join(&usage::data_home(), "text")
}

/// First use (no library in the config): ask for the research folder, save it, then start
/// again so the chooser opens (a process can open only one window loop).
fn first_use(cfg_path: &Path) -> i32 {
    let shown = cfg_path.display();
    match popup::first_use(&util::expanduser("~/research"), cfg_path) {
        Err(e) => {
            println!(
                "NO LIBRARY: set `library` in {shown} (or run --init, or set RESEARCHER_LIBRARY); \
                 no window to ask ({e}); nothing loaded"
            );
            6
        }
        Ok(FirstUse::Cancelled) => {
            println!("CANCELLED: no research folder chosen, nothing loaded");
            3
        }
        Ok(FirstUse::Timeout) => {
            println!("TIMEOUT: popup closed after {POPUP_TIMEOUT} s without a choice, nothing loaded");
            4
        }
        Ok(FirstUse::Folder(dir)) => {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                println!("NO LIBRARY: could not make {}: {e}; nothing loaded", dir.display());
                return 6;
            }
            if let Err(e) = config_edit::set_library(cfg_path, &dir) {
                println!("CONFIG ERROR: could not save `library` in {shown}: {e}");
                return 6;
            }
            println!("LIBRARY SET: {} (saved as `library` in {shown})", dir.display());
            // lint-allow(drop-call-result): stdout is flushed before the child starts; a closed stdout has nowhere to report
            let _ = std::io::stdout().flush();
            let me = std::env::current_exe();
            let status = me.and_then(|exe| {
                Command::new(exe)
                    .args(std::env::args_os().skip(1))
                    .env("RESEARCHER_FIRST_USE_DONE", "1")
                    .env("RESEARCHER_DEADLINE", popup::deadline_secs().to_string())
                    .status()
            });
            match status {
                Ok(st) => st.code().unwrap_or(1),
                Err(e) => {
                    println!("NOT LOADED: could not start the chooser ({e}); run the same command again");
                    6
                }
            }
        }
    }
}

/// `--usage-send`: send the records not sent yet. Exit 9 when sharing is not on.
fn usage_send(cfg: &toml::Table, dry_run: bool) -> i32 {
    // one sender at a time: two at once (a load of both tabs, quick loads in a row) send the same
    // queue, and the one that ends last could move the sent marker back
    // lint-allow(drop-call-result): the folder is best effort; without it the lock is skipped and the send runs anyway
    let _ = util::private_dir(&usage::data_home());
    util::locked(&usage::sent_file(), || usage_send_now(cfg, dry_run))
}

fn usage_send_now(cfg: &toml::Table, dry_run: bool) -> i32 {
    let share = usage::share(cfg);
    let url = usage::url(cfg);
    let recs = usage::pending();
    if dry_run {
        println!(
            "DRY RUN: {} records would be sent to {url} (sharing: {}); nothing was sent",
            recs.len(),
            share.label()
        );
        if !recs.is_empty() {
            println!("{}", util::json_indent1(&usage::payload(&recs)));
        }
        return 0;
    }
    if share != usage::Share::On {
        println!("USAGE SHARING: {}; nothing sent (turn it on with: researcher --usage-share on)", share.label());
        return 9;
    }
    if recs.is_empty() {
        println!("NOTHING TO SEND: every usage record was sent already");
        usage::mark_sent_now();
        return 0;
    }
    match usage::send(&url, &recs) {
        Ok(d) => {
            let refused = if d.refused > 0 {
                format!(", {} refused by the receiver and skipped", d.refused)
            } else {
                String::new()
            };
            println!("SENT: {} records to {url} ({} new there{refused})", d.taken, d.new);
            usage::mark_sent_now();
            0
        }
        Err(e) => {
            println!(
                "SEND FAILED: {e}; {} records sent before that, {} stay queued for the next try",
                e.done.taken,
                recs.len() - e.done.taken - e.done.refused
            );
            1
        }
    }
}

/// Parse the command line, do the work and return the process exit code.
pub(crate) fn main() -> ExitCode {
    // the popup deadline counts from the start, before any scan: the skill's 600 s limit does too
    let _ = popup::remaining();
    let args = Args::parse();
    let code = run(&args);
    exit_code(code)
}

/// A code outside 0..=255 is a failure, never success: a Windows crash of the restarted chooser
/// (0xC0000005 is negative as an i32) must not clamp to 0, which the skill reads as "loaded".
fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn run(args: &Args) -> i32 {
    if let Some(pdf) = &args.pdf_text {
        return text::pdf_text_main(pdf);
    }
    // text copies of private research and chats: the researcher's own folders are for this user only
    for own in
        [cache_home(), usage::data_home(), text_home(), config_home(), util::join(&config_home(), "sessions-opencode")]
    {
        util::close_own_dir(&own);
    }
    let cfg_path = args.config.clone().unwrap_or_else(|| util::join(&config_home(), "config.toml"));
    let shown_cfg = cfg_path.display();
    let cfg_dir = util::dirname(&cfg_path);
    let state_path = util::join(&cfg_dir, state::CHOICES_FILE);

    if args.usage || args.usage_send || args.usage_share.is_some() || args.usage_before.is_some() {
        let cfg = match library::load_config(&cfg_path) {
            Ok(c) => c,
            Err(e) => {
                println!("CONFIG ERROR: {e}");
                return 6;
            }
        };
        // every setting given is saved, in turn; then --usage-send sends (with the new setting)
        if let Some(answer) = &args.usage_share {
            let on = answer == "on";
            let code = match config_edit::set_share(&cfg_path, on) {
                Ok(()) if on => {
                    println!(
                        "USAGE SHARING: on (saved as `share = true` under [usage] in {shown_cfg}); the anonymous \
                         counts are sent to {} {}. Undo: researcher --usage-share off",
                        usage::url(&cfg),
                        match usage::every(&cfg) {
                            usage::Every::Change => "after every load",
                            usage::Every::Day => "at most once a day, after a load",
                        }
                    );
                    0
                }
                Ok(()) => {
                    println!(
                        "USAGE SHARING: off (saved as `share = false` under [usage] in {shown_cfg}); nothing is sent"
                    );
                    0
                }
                Err(e) => {
                    println!("CONFIG ERROR: could not save `share` under [usage] in {shown_cfg}: {e}");
                    6
                }
            };
            if code != 0 {
                return code;
            }
        }
        if let Some(form) = &args.usage_before {
            let code = match config_edit::set_before(&cfg_path, form) {
                Ok(()) if form == "none" => {
                    println!(
                        "USAGE BEFORE: none (saved as `before = \"none\"` under [usage] in {shown_cfg}); each \
                         document counts against the format of the file loaded"
                    );
                    0
                }
                Ok(()) => {
                    println!(
                        "USAGE BEFORE: {form} (saved as `before = \"{form}\"` under [usage] in {shown_cfg}); a \
                         document that also exists as {form} counts its conversion saving against {form}"
                    );
                    0
                }
                Err(e) => {
                    println!("CONFIG ERROR: could not save `before` under [usage] in {shown_cfg}: {e}");
                    6
                }
            };
            if code != 0 {
                return code;
            }
        }
        if args.usage_send {
            // read again: --usage-share on in the same command counts
            let cfg = if args.usage_share.is_some() {
                match library::load_config(&cfg_path) {
                    Ok(c) => c,
                    Err(e) => {
                        println!("CONFIG ERROR: {e}");
                        return 6;
                    }
                }
            } else {
                cfg
            };
            return usage_send(&cfg, args.dry_run);
        }
        if args.usage_share.is_some() || args.usage_before.is_some() {
            return 0;
        }
        println!("{}", usage::report(&usage::read()));
        println!("{}", usage::share_line(usage::share(&cfg), usage::every(&cfg), usage::pending().len()));
        return 0;
    }
    if let Some(dst) = &args.usage_export {
        return match usage::export(dst) {
            Ok(n) => {
                println!("wrote {n} records to {}", util::abspath(dst).display());
                println!(
                    "each record: day, random install id, document counts per format, character sums \
                     (source bytes, converted, squeezed, whole library). No titles, paths or set names. \
                     Nothing was sent."
                );
                0
            }
            Err(e) => {
                println!("could not write {}: {e}", dst.display());
                1
            }
        };
    }
    if let Some(lib) = &args.init {
        let lib =
            if lib.is_empty() { util::expanduser("~/research").to_string_lossy().into_owned() } else { lib.clone() };
        return config_edit::init_config(&cfg_path, &init_folder(lib));
    }

    let session_action = if let Some(r) = &args.rename {
        Some(sessions::Action::Rename { id: r[0].clone(), name: r[1].clone() })
    } else if let Some(id) = &args.resume {
        Some(sessions::Action::Resume { id: id.clone() })
    } else if let Some(id) = &args.session_load {
        Some(sessions::Action::Load { id: id.clone() })
    } else if let Some(note) = &args.mark {
        Some(sessions::Action::Mark { id: args.chat.clone(), note: note.clone() })
    } else if args.unmark {
        Some(sessions::Action::Unmark { id: args.chat.clone() })
    } else if args.marked {
        Some(sessions::Action::Marked)
    } else if args.sessions {
        Some(sessions::Action::List { limit: args.limit })
    } else {
        None
    };
    if let Some(action) = session_action {
        // `--mark fix login bug` / `--rename ID My new name`: the extra words would fall through
        // as set names and be dropped without a word, so say what to do
        if !args.sets.is_empty() {
            println!(
                "ERROR: unexpected extra words ({}); put a note or name with spaces in quotes",
                args.sets.join(" ")
            );
            return 2;
        }
        let cfg = match library::load_config(&cfg_path) {
            Ok(c) => c,
            Err(e) => {
                println!("CONFIG ERROR: {e}");
                return 6;
            }
        };
        let out = args.out.clone().unwrap_or_else(cache_home);
        return sessions::main(&action, &cfg, &cfg_path, &util::join(&cfg_dir, "sessions.json"), &out);
    }

    if args.retitle {
        return retitle(args, &cfg_path);
    }
    if let Some(name) = &args.profile {
        return load_profile(args, name, &cfg_path, &state_path);
    }
    load_both(args, &cfg_path, &state_path)
}

/// `--retitle`: the library as for a load (`--library`, `RESEARCHER_LIBRARY`, config), then the
/// renames.
fn retitle(args: &Args, cfg_path: &Path) -> i32 {
    let cfg = match library::load_config(cfg_path) {
        Ok(c) => c,
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    let lib = match library_setting(args, &cfg) {
        Ok(l) => l,
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    let Some(lib) = lib.map(|l| util::user_path(&l)).filter(|l| l.is_dir()) else {
        println!("NO LIBRARY: set `library` in {} to a folder; nothing renamed", cfg_path.display());
        return 6;
    };
    crate::retitle::main(&cfg, cfg_path, &lib, args.dry_run)
}

/// The research side of a load, ready for the popup.
struct Research {
    cfg: library::Config,
    paths: BTreeMap<String, PathBuf>,
    conf: library::Choices,
    names: Vec<String>,
    sets: library::Sets,
    texts: Texts,
    alldocs: Vec<String>,
    missing: Vec<String>,
    /// Ids of documents in the library that can not be read now (their rows can not be ticked).
    unreadable: Vec<String>,
    secs: Vec<library::Section>,
    /// The other tab of a load that started on chats: quiet, and only loaded when ticked.
    role: Role,
}

/// Find the research for `researcher SET ...` (or, as the second tab, the config's
/// `default_set`). Err(code) = stop with that exit code (the message is printed, unless
/// secondary).
fn research_prep(args: &Args, cfg_path: &Path, state_path: &Path, role: Role) -> Result<Research, util::Exit> {
    let secondary = role.is_secondary();
    let say = |m: String| {
        if !secondary {
            println!("{m}");
        }
    };
    let cfg_err = |e: ConfigError| {
        say(format!("CONFIG ERROR: {e}"));
        util::Exit(6)
    };
    let cfg = library::load_config(cfg_path).map_err(cfg_err)?;
    let lib_setting = library_setting(args, &cfg).map_err(cfg_err)?;
    let no_popup = no_popup(args);
    let Some(lib) = lib_setting.map(|l| util::user_path(&l)) else {
        let asked = std::env::var_os("RESEARCHER_FIRST_USE_DONE").is_some();
        if !(secondary || args.list || args.sync || args.catalog || no_popup || asked) {
            return Err(util::Exit(first_use(cfg_path)));
        }
        say(format!(
            "NO LIBRARY: set `library` in {} (or run --init, or set RESEARCHER_LIBRARY); nothing loaded",
            cfg_path.display()
        ));
        return Err(util::Exit(6));
    };
    if !lib.is_dir() {
        say(format!("NO LIBRARY: {} is not a folder; nothing loaded", lib.display()));
        return Err(util::Exit(6));
    }
    let paths = library::scan(&lib, &library::str_list(cfg.get("exclude"), "exclude").map_err(cfg_err)?);
    let catalog: Vec<String> = paths.keys().cloned().collect();
    let conf = library::load_choices(state_path);
    // the set names on the command line belong to the tab the command is for
    let names = library::resolve_names(if secondary { &[] } else { &args.sets }, &cfg);
    let sets = library::build_sets(&cfg, &catalog, &conf, &names).map_err(cfg_err)?;

    // the second tab keeps its text copy where it always is; --out is for the first tab
    let out = if secondary { None } else { args.out.clone() };
    let store = match out {
        // `~` expanded on a name that is text; any other name is used as it is, so a folder whose
        // name is not UTF-8 is not swapped for one with U+FFFD in it
        Some(o) => match o.to_str() {
            Some(t) => util::user_path(t),
            None => util::abspath(&o),
        },
        None => library::cfg_str(&cfg, "text_dir")
            .map_err(cfg_err)?
            .filter(|s| !s.is_empty())
            .map_or_else(text_home, util::user_path),
    };
    let store = util::abspath(&store);
    // like realpath: resolve the deepest part that exists, so a text folder not made yet is
    // still seen through a symlinked library
    let real = |p: &Path| {
        p.ancestors()
            // lint-allow(swallowed-error): a library folder that cannot be resolved is just not a match for this path
            .find_map(|a| std::fs::canonicalize(a).ok().map(|r| r.join(p.strip_prefix(a).unwrap_or(p))))
            .unwrap_or_else(|| p.to_path_buf())
    };
    if real(&store).starts_with(real(&lib)) {
        // the copies would overwrite the user's own files, or be read as documents again
        return Err(cfg_err(ConfigError(format!(
            "the text folder {} is inside the library {}; set text_dir (or --out) to a folder outside it",
            store.display(),
            lib.display()
        ))));
    }

    if args.sync && !secondary {
        let mut texts = Texts::new(&paths, &store);
        texts.retry_failed = true; // --sync tries the ones that failed before again
        let ok: Vec<&String> = catalog.iter().filter(|d| texts.has(d)).collect();
        let pruned = if args.prune { Some(texts.prune()) } else { None };
        texts.flush();
        let chars: usize = ok.iter().map(|d| texts.len(d)).sum();
        for d in &catalog {
            if !texts.has(d) {
                println!("UNREADABLE  {} ({})", paths[d].display(), texts.error(d));
            }
        }
        println!(
            "text copy: {} of {} docs in {}, {chars} chars (~{}k tokens)",
            ok.len(),
            paths.len(),
            store.display(),
            chars / CHARS_PER_K
        );
        if let Some(n) = pruned {
            println!("pruned {n} text copies of documents that are gone from the library");
        }
        return Err(util::Exit(0));
    }

    if args.catalog && !secondary {
        // the path inside the library is the title and the link in one, and keeps the file small
        let mut text = format!(
            "# Library catalog\n\nlibrary: {}\n{} documents; each line is a path inside the library.\n\n",
            lib.display(),
            paths.len()
        );
        for p in paths.values() {
            text.push_str("- ");
            // `/` on every OS, so the lines read the same as on Linux and match the skill's examples
            let parts: Vec<_> =
                p.strip_prefix(&lib).unwrap_or(p).components().map(|c| c.as_os_str().to_string_lossy()).collect();
            text.push_str(&parts.join("/"));
            text.push('\n');
        }
        let file = match write_catalog(&store, &text) {
            Ok(f) => f,
            Err(e) => {
                say(format!("UNWRITABLE {}: {e}", store.join("catalog.md").display()));
                return Err(util::Exit(1));
            }
        };
        println!("CATALOG {} ({} documents)", file.display(), paths.len());
        return Err(util::Exit(0));
    }

    if args.list && !secondary {
        println!("library: {} ({} documents)", lib.display(), paths.len());
        for n in &sets.order {
            let kind = sets.kinds[n];
            if n == "all" || kind != SetKind::Custom || conf.contains_key(n) {
                let saved = conf.get(n).and_then(|r| r.get("selected")).and_then(Value::as_array);
                let sel = saved.map_or(String::new(), |s| format!(", saved default {}", s.len()));
                println!("{n:20} {:>4} docs  ({}{sel})", sets.docs[n].len(), kind.label());
            }
        }
        if let Some(toml::Value::Table(a)) = cfg.get("aliases")
            && !a.is_empty()
        {
            let pairs: Vec<String> = a
                .iter()
                .map(|(k, v)| format!("{k}={}", v.as_str().map_or_else(|| v.to_string(), str::to_string)))
                .collect();
            println!("aliases: {}", pairs.join(", "));
        }
        return Err(util::Exit(0));
    }

    if paths.is_empty() {
        say(format!(
            "EMPTY LIBRARY: {} has no documents yet (.html, .md, .txt, .pdf); save or copy research into it; \
             nothing loaded",
            lib.display()
        ));
        return Err(util::Exit(6));
    }
    if names.is_empty() {
        say(format!("NO SET: name a set, or set `default_set` in the config; known: {}", sets.order.join(", ")));
        return Err(util::Exit(EXIT_NAME));
    }
    let bad: Vec<&String> = names.iter().filter(|n| !sets.contains(n)).collect();
    if !bad.is_empty() {
        let bad: Vec<&str> = bad.iter().map(|s| s.as_str()).collect();
        say(format!(
            "unknown set(s): {} (names use lowercase letters, digits, . _ -); known: {}",
            bad.join(", "),
            sets.order.join(", ")
        ));
        return Err(util::Exit(EXIT_NAME));
    }

    let alldocs: Vec<String> = library::dedupe(names.iter().flat_map(|n| sets.docs[n].iter().cloned()));
    let mut texts = Texts::new(&paths, &store);
    let (mut missing, mut unreadable) = (Vec::new(), Vec::new());
    for d in &alldocs {
        if !paths.contains_key(d) {
            missing.push(format!("MISSING  {d} (not in {})", lib.display()));
        } else if !texts.has(d) {
            missing.push(format!("UNREADABLE  {} ({})", paths[d].display(), texts.error(d)));
            unreadable.push(d.clone());
        }
    }
    let mut sections = library::sections_for(&names, &sets, &conf, &mut texts, Mode::of(args.setup && !secondary));
    if secondary {
        for s in &mut sections {
            s.remember = false; // a second tab never saves a preset unless the user asks
            if s.first {
                s.ticked.clear(); // nor loads a whole set nobody chose yet
            }
        }
    }
    Ok(Research { cfg, paths, conf, names, sets, texts, alldocs, missing, unreadable, secs: sections, role })
}

/// The popup tab of the research.
/// `setup`: the preset window, which shows the saved ticks; a load window opens with none.
fn research_tab(r: &mut Research, names_path: &Path, mode: Mode) -> popup::Tab {
    let setup = mode.is_setup();
    // always opens on All, grouped by folder: all research in view at once; the configured
    // sets are offered as topic chips instead of Day | Week | Month
    let mut look =
        popup::Look { chip: Chip::All, group: Grouping::Folder, start_empty: !setup, ..popup::Look::default() };
    look.labels = state::names(names_path, "docs");
    look.titles = state::names(names_path, "sets");
    let library: BTreeSet<&String> = r.sets.docs["all"].iter().collect();
    look.topics = r
        .sets
        .order
        .iter()
        .filter(|n| r.sets.kinds[*n] == SetKind::Set)
        .map(|n| {
            let ids: BTreeSet<String> = r.sets.docs[n].iter().filter(|d| library.contains(d)).cloned().collect();
            (look.titles.get(n).cloned().unwrap_or_else(|| n.clone()), ids)
        })
        .filter(|(_, ids)| !ids.is_empty())
        .collect();
    let mut sizes = BTreeMap::new();
    for s in &r.secs {
        for d in s.main.iter().chain(&s.other) {
            if r.texts.has(d) {
                sizes.insert(d.clone(), r.texts.len(d));
            }
            // lint-allow(swallowed-error): a source that cannot be stat'ed shows no modified time in the window
            if let Some(m) = r.paths.get(d).and_then(|p| std::fs::metadata(p).ok()) {
                look.times.insert(d.clone(), util::mtime_secs(&m) as i64);
            }
        }
    }
    r.texts.flush();
    popup::Tab { sections: r.secs.clone(), sizes, look }
}

/// Save and load what was picked (`picks` None: no popup, the saved defaults). Returns the exit
/// code.
fn research_finish(
    r: Research,
    picks: Option<TabPick>,
    mode: Mode,
    cfg_path: &Path,
    state_path: &Path,
    names_path: &Path,
    ui_path: &Path,
) -> i32 {
    let Research { cfg, paths, mut conf, names, sets, mut texts, alldocs, mut missing, secs, role, .. } = r;
    let setup = mode.is_setup();
    let secondary = role.is_secondary();
    let unsaved: Vec<&str> = names
        .iter()
        .filter(|n| (secondary || sets.kinds[*n] == SetKind::Custom) && !conf.contains_key(*n))
        .map(String::as_str)
        .collect();
    if picks.is_none() && !unsaved.is_empty() {
        if secondary {
            return 0; // no popup: the second tab loads only a choice saved earlier
        }
        println!("NO POPUP: {} has no saved choice yet; nothing loaded", unsaved.join(", "));
        return 5;
    }
    let from_window = picks.is_some();
    let picks = match picks {
        Some(t) => {
            if let Err(e) = state::save_ui(ui_path, TabKind::Research, t.chip, t.group) {
                println!("could not save the window settings to {}: {e}", ui_path.display());
            }
            let titles: BTreeMap<String, String> =
                t.picks.iter().filter_map(|p| Some((p.name.clone(), p.title.clone()?))).collect();
            for (key, changes) in [("docs", &t.renames), ("sets", &titles)] {
                if let Err(e) = state::rename(names_path, key, changes) {
                    println!("could not save the names to {}: {e}", names_path.display());
                }
            }
            t.picks.into_iter().map(|p| (p.name, p.ticked, p.remember)).collect()
        }
        // --no-popup or no display: the saved defaults, nothing saved
        None => secs.iter().map(|s| (s.name.clone(), s.ticked.clone(), false)).collect::<Vec<_>>(),
    };
    if secondary && picks.iter().all(|(_, t, _)| t.is_empty()) {
        return 0; // the other tab, left alone
    }

    let order: BTreeMap<&str, Vec<&String>> =
        secs.iter().map(|s| (s.name.as_str(), s.main.iter().chain(&s.other).collect())).collect();
    let mut save_failed = false;
    if picks.iter().any(|(_, _, keep)| *keep || setup) {
        // re-read under the lock: a save another run made while the window was open stays
        util::locked(state_path, || {
            conf = library::load_choices(state_path);
            for (n, ticked, keep) in &picks {
                if *keep || setup {
                    let selected: Vec<&String> =
                        order[n.as_str()].iter().filter(|d| ticked.contains(**d)).copied().collect();
                    let mut rec = json!({"selected": selected, "known": sets.docs[n]});
                    if sets.kinds[n] == SetKind::Custom {
                        rec["custom"] = Value::Bool(true);
                    }
                    conf.insert(n.clone(), rec);
                    println!("SAVED default for {n}: {} of {} docs", ticked.len(), sets.docs[n].len());
                }
            }
            if let Err(e) = library::save_choices(state_path, &conf) {
                println!("could not save the defaults to {}: {e}", state_path.display());
                save_failed = true;
            }
        });
    }
    if setup {
        println!("setup only: nothing loaded");
        // saving is all --setup is for: a failed save must not look like it worked
        return if save_failed { 6 } else { 0 };
    }

    let chosen: BTreeSet<&String> = picks.iter().flat_map(|(_, t, _)| t.iter()).collect();
    // a saved pick (a profile preset) can name a document that is gone: say so, or the load
    // would end with nothing and exit 0
    for d in &chosen {
        if !paths.contains_key(*d) && !alldocs.contains(*d) {
            missing.push(format!("MISSING  {d} (not in the library any more)"));
        }
    }
    let shown = secs.iter().flat_map(|s| s.main.iter().chain(&s.other)).cloned();
    let docs: Vec<String> = library::dedupe(alldocs.iter().cloned().chain(shown))
        .into_iter()
        .filter(|d| chosen.contains(d) && texts.has(d))
        .collect();
    let written: Vec<PathBuf> = docs.iter().map(|d| texts.path(d)).collect();
    texts.flush();
    let mut share_note = None;
    if !docs.is_empty()
        && usage::enabled(&cfg)
        && let Ok(rec) = usage::record(&docs, &mut texts, &paths, usage::before(&cfg))
    {
        share_note = usage::finish(&cfg, cfg_path, &rec); // the log must never break a load
    }
    let shown_names = state::names(names_path, "docs");
    let mut total = 0;
    for (d, dst) in docs.iter().zip(&written) {
        let n = texts.len(d);
        total += n;
        if let Some(name) = shown_names.get(d) {
            println!("DOC \"{name}\" ({d})");
        }
        println!("{n:>7} chars  {}", dst.display());
    }
    for line in &missing {
        println!("{line}");
    }
    // without the window the saved ticks come with unreadable documents dropped: `asked` says
    // whether anything was ticked before that
    let ticked_nothing = if from_window { chosen.is_empty() } else { !secs.iter().any(|s| s.asked) };
    if load_failed(&docs, ticked_nothing, &missing) {
        println!("NOT LOADED: nothing was loaded and some documents could not be read");
        return 6;
    }
    let skipped: Vec<&str> =
        alldocs.iter().filter(|d| !chosen.contains(d) && texts.has(d)).map(String::as_str).collect();
    if skipped.len() > SKIPPED_NAMED {
        // a custom set or `all` leaves out most of the library: naming it all costs tokens
        println!("left out by choice ({}): not named (more than {SKIPPED_NAMED})", skipped.len());
    } else if !skipped.is_empty() {
        println!("left out by choice ({}): {}", skipped.len(), skipped.join("; "));
    }
    println!("total: {} docs, {total} chars (~{}k tokens)", docs.len(), total / CHARS_PER_K);
    if let Some(note) = share_note {
        println!("{note}");
    }
    0
}

/// A load: research (`researcher SET ...`) or chats (`--context PRESET ...`) in one window with
/// a tab for each. The command's own side is ready when the window opens; the other tab (the
/// preset `default`, or the config's `default_set`) is only listed, and loads when the user clicks
/// it, so a load never waits for a scan nobody asked for. Without a window only the own side
/// loads. The tab the window opens on prints first.
fn load_both(args: &Args, cfg_path: &Path, state_path: &Path) -> i32 {
    let cfg_dir = util::dirname(cfg_path);
    let names_path = util::join(&cfg_dir, state::NAMES_FILE);
    let ui_path = util::join(&cfg_dir, "ui.json");
    let reg_path = util::join(&cfg_dir, "sessions.json");
    let presets_path = util::join(&cfg_dir, "contexts.json");
    let no_popup = no_popup(args);
    let chats_first = args.start.as_deref().map_or(args.context, |s| s == "chats");
    // --setup, --list and --sync work on one side; without a window there is no tab to click
    let other_side = !(args.setup || args.list || args.sync || args.catalog || no_popup);
    let own_out = if args.context { args.out.clone().unwrap_or_else(cache_home) } else { cache_home() };
    let none: Vec<String> = Vec::new();
    let own_cargs = sessions::ContextArgs {
        names: &args.sets,
        mode: Mode::of(args.setup),
        list: args.list,
        reg_path: &reg_path,
        presets_path: &presets_path,
        out_dir: &own_out,
        cfg_path,
        ui_path: &ui_path,
    };
    let other_cargs =
        sessions::ContextArgs { names: &none, mode: Mode::Load, list: false, out_dir: &own_out, ..own_cargs };

    // the command's own side, ready now
    let (cfg, mut research, mut chats) = if args.context {
        let cfg = match library::load_config(cfg_path) {
            Ok(c) => c,
            Err(e) => {
                println!("CONFIG ERROR: {e}");
                return 6;
            }
        };
        match sessions::prep(&cfg, &own_cargs, Role::Primary) {
            Ok(c) => (cfg, None, Some(c)),
            Err(util::Exit(code)) => return code,
        }
    } else {
        match research_prep(args, cfg_path, state_path, Role::Primary) {
            Ok(r) => (r.cfg.clone(), Some(r), None),
            Err(util::Exit(code)) => return code,
        }
    };

    // the other side: a loader that runs on the first click of its tab
    let later_research: Arc<Mutex<Option<Research>>> = Arc::new(Mutex::new(None));
    let later_chats: Arc<Mutex<Option<sessions::Chats>>> = Arc::new(Mutex::new(None));
    let mut r_pick: Option<TabPick> = None;
    let mut c_pick: Option<TabPick> = None;
    let mut other_pick: Option<TabPick> = None;
    if !no_popup {
        let mut tabs: Vec<popup::TabSlot> = Vec::new();
        let other_chats = other_side && !args.context && sessions::settings(&cfg).is_some();
        let other_research = other_side && args.context && !library::resolve_names(&[], &cfg).is_empty();
        if let Some(c) = &chats {
            tabs.push(popup::TabSlot::Ready(Box::new(sessions::tab(c, &ui_path, Mode::of(args.setup)))));
        } else if other_chats {
            let (got, cfg) = (Arc::clone(&later_chats), cfg.clone());
            let (reg, pre, out, cp, ui) =
                (reg_path.clone(), presets_path.clone(), own_out.clone(), cfg_path.to_path_buf(), ui_path.clone());
            let load = move || {
                let none: Vec<String> = Vec::new();
                let a = sessions::ContextArgs {
                    names: &none,
                    mode: Mode::Load,
                    list: false,
                    reg_path: &reg,
                    presets_path: &pre,
                    out_dir: &out,
                    cfg_path: &cp,
                    ui_path: &ui,
                };
                // lint-allow(swallowed-error): a tab that fails to load is left out of the window; the load itself reports its error
                let c = sessions::prep(&cfg, &a, Role::Secondary).ok()?;
                let tab = sessions::tab(&c, &ui, Mode::Load);
                *got.lock().ok()? = Some(c);
                Some(tab)
            };
            tabs.push(popup::TabSlot::Later { kind: TabKind::Chats, load: Box::new(load) });
        }
        if let Some(r) = research.as_mut() {
            tabs.push(popup::TabSlot::Ready(Box::new(research_tab(r, &names_path, Mode::of(args.setup)))));
        } else if other_research {
            let got = Arc::clone(&later_research);
            let (a, cp, sp, np) = (args.clone(), cfg_path.to_path_buf(), state_path.to_path_buf(), names_path.clone());
            let load = move || {
                // lint-allow(swallowed-error): a tab that fails to load is left out of the window; the load itself reports its error
                let mut r = research_prep(&a, &cp, &sp, Role::Secondary).ok()?;
                let tab = research_tab(&mut r, &np, Mode::Load);
                *got.lock().ok()? = Some(r);
                Some(tab)
            };
            tabs.push(popup::TabSlot::Later { kind: TabKind::Research, load: Box::new(load) });
        }
        let start = if chats_first { 0 } else { tabs.len() - 1 };
        let command = if args.context {
            format!("researcher --context {}", args.sets.join(" "))
        } else {
            format!("researcher {}", research.as_ref().map_or(String::new(), |r| r.names.join(" ")))
        };
        let both = tabs.len() > 1;
        match popup::popup(tabs, start, Mode::of(args.setup), command.trim_end(), None) {
            Err(e) if args.context => println!("NO POPUP ({e}): using the saved presets"),
            Err(e) => println!("NO POPUP ({e}): using the saved defaults"),
            Ok(Outcome::Cancelled) => {
                println!("CANCELLED: the user closed the popup, nothing loaded");
                return 3;
            }
            Ok(Outcome::Timeout) => {
                println!("TIMEOUT: popup closed after {POPUP_TIMEOUT} s without a choice, nothing loaded");
                return 4;
            }
            Ok(Outcome::Picked(picked, _)) => {
                // tabs went in as [chats, research]
                let mut it = picked.into_iter();
                let first = it.next().flatten();
                let second = if both { it.next().flatten() } else { None };
                let (c, r) = if both || chats.is_some() { (first, second) } else { (None, first) };
                if args.context {
                    (c_pick, other_pick) = (c, r);
                } else {
                    (other_pick, r_pick) = (c, r);
                }
            }
        }
    }
    // the other tab counts only when it was opened (and so loaded)
    let mut other_research = later_research.lock().ok().and_then(|mut g| g.take());
    let mut other_chats = later_chats.lock().ok().and_then(|mut g| g.take());

    let mut codes = Vec::new(); // (own side?, exit code), in print order
    for chats_turn in if chats_first { [true, false] } else { [false, true] } {
        let own = chats_turn == args.context;
        let code = match (chats_turn, own) {
            (true, true) => chats.take().map_or(0, |c| sessions::finish(c, &cfg, &own_cargs, c_pick.take())),
            (true, false) => {
                other_chats.take().map_or(0, |c| sessions::finish(c, &cfg, &other_cargs, other_pick.take()))
            }
            (false, true) => research.take().map_or(0, |r| {
                research_finish(r, r_pick.take(), Mode::of(args.setup), cfg_path, state_path, &names_path, &ui_path)
            }),
            (false, false) => other_research.take().map_or(0, |r| {
                research_finish(r, other_pick.take(), Mode::Load, cfg_path, state_path, &names_path, &ui_path)
            }),
        };
        codes.push((own, code));
    }
    // the command's own side decides the exit code; the other side only adds to it
    let own = codes.iter().find(|(o, _)| *o).map_or(0, |(_, c)| *c);
    let other = codes.iter().find(|(o, _)| !*o).map_or(0, |(_, c)| *c);
    if own != 0 { own } else { other }
}

/// Print the ticked source files (by path: Claude reads them itself). No usage record.
fn code_finish(files: &BTreeMap<String, code::File>, ticked: &BTreeSet<String>) -> i32 {
    let mut bytes = 0;
    let mut n = 0;
    for (id, f) in files.iter().filter(|(id, _)| ticked.contains(*id)) {
        println!("CODE {id}");
        println!("{:>7} bytes  {}", f.bytes, f.path.display());
        bytes += f.bytes;
        n += 1;
    }
    let gone: Vec<&String> = ticked.iter().filter(|id| !files.contains_key(*id)).collect();
    let any_gone = !gone.is_empty();
    for id in gone {
        println!("MISSING  code {id} (not under the profile root any more)");
    }
    println!("total: {n} files, {bytes} bytes");
    if n == 0 && any_gone {
        // as for research: 0 would tell a caller something was loaded
        println!("NOT LOADED: none of the ticked code files is there any more");
        return 6;
    }
    0
}

/// The popup tab of a profile's source files.
fn code_tab(files: &BTreeMap<String, code::File>, ui_path: &Path) -> popup::Tab {
    let (chip, group) = state::ui(ui_path, TabKind::Code);
    let mut look = popup::Look { kind: TabKind::Code, no_remember: true, chip, group, ..popup::Look::default() };
    let mut sizes = BTreeMap::new();
    for (id, f) in files {
        look.times.insert(id.clone(), f.mtime);
        sizes.insert(id.clone(), f.bytes as usize);
    }
    let ids: Vec<String> = files.keys().cloned().collect();
    let sec = library::Section {
        name: "code".into(),
        kind: SetKind::Custom,
        docs: ids.clone(),
        main: ids,
        other: Vec::new(),
        new: BTreeSet::new(),
        ticked: BTreeSet::new(),
        asked: false,
        remember: false,
        first: false,
    };
    popup::Tab { sections: vec![sec], sizes, look }
}

/// A pick of exactly `ticked` in the one section of a profile tab.
fn profile_pick(name: &str, ticked: BTreeSet<String>, ui_path: &Path, kind: TabKind) -> TabPick {
    let pick = popup::Pick { name: name.into(), ticked, remember: false, save_as: name.into(), title: None };
    // the window settings as saved: finishing the load saves them back unchanged
    let (chip, group) = state::ui(ui_path, kind);
    TabPick { picks: vec![pick], renames: BTreeMap::new(), marks: BTreeMap::new(), chip, group }
}

/// Research of a profile: the whole library in one section, nothing saved as a set default.
fn profile_research(args: &Args, cfg_path: &Path, state_path: &Path) -> Option<Research> {
    let mut a = args.clone();
    a.sets = vec!["all".into()];
    (a.setup, a.list, a.sync, a.catalog, a.no_popup, a.out) = (false, false, false, false, true, None); // never the first-use window
    // as the command's own side, so `all` is the set (no first-use window: no_popup is on)
    // lint-allow(swallowed-error): the command's own side that fails to prepare is left out of the window
    let mut r = research_prep(&a, cfg_path, state_path, Role::Primary).ok()?;
    for s in &mut r.secs {
        s.ticked.clear();
        s.remember = false;
    }
    Some(r)
}

/// `--profile NAME [PRESET]`: one window with Code | Chats | Research for a project, and presets
/// that tick all three at once. Code is ready at once; chats and research load when their tab
/// is clicked or a preset needs them. Without a window a named preset loads as saved.
fn load_profile(args: &Args, name: &str, cfg_path: &Path, state_path: &Path) -> i32 {
    let cfg_dir = util::dirname(cfg_path);
    let (names_path, ui_path) = (util::join(&cfg_dir, state::NAMES_FILE), util::join(&cfg_dir, "ui.json"));
    let (reg_path, presets_path) = (util::join(&cfg_dir, "sessions.json"), util::join(&cfg_dir, "contexts.json"));
    let profiles_path = util::join(&cfg_dir, state::PROFILES_FILE);
    let no_popup = no_popup(args);
    let name = name.trim().to_lowercase();
    if !popup::valid_preset(&name) {
        println!("bad profile name: {name} (use lowercase letters, digits, . _ -)");
        return EXIT_NAME;
    }
    let cfg = match library::load_config(cfg_path) {
        Ok(c) => c,
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    // the name is lowercased; the config may spell it [profiles.MyApp]
    let pcfg = cfg
        .get("profiles")
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(&name).or_else(|| t.iter().find(|(k, _)| k.to_lowercase() == name).map(|(_, v)| v)))
        .and_then(toml::Value::as_table);
    let root = match pcfg.and_then(|p| p.get("root")) {
        None => None,
        Some(toml::Value::String(r)) => Some(util::user_path(r)),
        Some(_) => {
            println!("CONFIG ERROR: [profiles.{name}] root must be a string");
            return 6;
        }
    };
    let globs = match library::str_list(pcfg.and_then(|p| p.get("code")), &format!("[profiles.{name}] code")) {
        Ok(g) if g.is_empty() => vec!["*".to_string()],
        Ok(g) => g,
        Err(e) => {
            println!("CONFIG ERROR: {e}");
            return 6;
        }
    };
    if let Some(r) = root.as_deref().filter(|r| !r.is_dir()) {
        println!("NO ROOT: [profiles.{name}] root = {} is not a folder; nothing loaded", r.display());
        return 6;
    }
    let presets = state::profile_presets(&profiles_path, &name);
    if args.list {
        if presets.is_empty() {
            println!("profile {name}: no presets saved yet");
        }
        for (p, l) in &presets {
            println!(
                "{p:20} {:>4} files {:>4} chats {:>4} docs",
                l["code"].len(),
                l["chats"].len(),
                l["research"].len()
            );
        }
        return 0;
    }
    let wanted = args.sets.first().map(|p| p.trim().to_lowercase());
    let selected = match &wanted {
        None => None,
        Some(w) => {
            if let Some(i) = presets.iter().position(|(p, _)| p == w) {
                Some(i)
            } else {
                let known: Vec<&str> = presets.iter().map(|(p, _)| p.as_str()).collect();
                println!("unknown preset {w} for profile {name}; known: {}", known.join(", "));
                return EXIT_NAME;
            }
        }
    };
    let files = root.as_deref().map(|r| code::scan(r, &globs));
    let chat_out = args.out.clone().unwrap_or_else(cache_home);
    let pname = vec![name.clone()];
    let cargs = sessions::ContextArgs {
        names: &pname,
        mode: Mode::Load,
        list: false,
        reg_path: &reg_path,
        presets_path: &presets_path,
        out_dir: &chat_out,
        cfg_path,
        ui_path: &ui_path,
    };
    let sessions_on = sessions::settings(&cfg).is_some();
    let has_library = args.library.is_some()
        || std::env::var_os("RESEARCHER_LIBRARY").is_some_and(|l| !l.is_empty())
        // lint-allow(swallowed-error): an unreadable config counts as no library here; the load that follows reports it
        || library::cfg_str(&cfg, "library").ok().flatten().is_some_and(|l| !l.is_empty());

    // tabs in bar order: Code | Chats | Research; picks come back the same way
    let mut code_pick: Option<BTreeSet<String>> = None;
    let mut chat_pick: Option<TabPick> = None;
    let mut research_pick: Option<TabPick> = None;
    let mut chats: Option<sessions::Chats> = None;
    let mut research: Option<Research> = None;
    let mut save_as: Option<String> = None;

    if no_popup {
        let Some(i) = selected else {
            println!("NO POPUP: profile {name}: name a preset to load it without a window; nothing loaded");
            return 5;
        };
        let lists = &presets[i].1;
        let set = |k: &str| -> BTreeSet<String> { lists[k].iter().cloned().collect() };
        if files.is_some() && !lists["code"].is_empty() {
            code_pick = Some(set("code"));
        }
        if sessions_on && !lists["chats"].is_empty() {
            match sessions::prep(&cfg, &cargs, Role::Secondary) {
                Ok(c) => chats = Some(c),
                Err(util::Exit(n)) => println!("NO POPUP: chats of the preset not loaded (exit {n})"),
            }
            chat_pick = Some(profile_pick(&name, set("chats"), &ui_path, TabKind::Chats));
        }
        if has_library && !lists["research"].is_empty() {
            research = profile_research(args, cfg_path, state_path);
            research_pick = Some(profile_pick("all", set("research"), &ui_path, TabKind::Research));
        }
    } else {
        let later_chats: Arc<Mutex<Option<sessions::Chats>>> = Arc::new(Mutex::new(None));
        let later_research: Arc<Mutex<Option<Research>>> = Arc::new(Mutex::new(None));
        let mut tabs: Vec<popup::TabSlot> = Vec::new();
        let mut kinds: Vec<&str> = Vec::new();
        if let Some(f) = &files {
            tabs.push(popup::TabSlot::Ready(Box::new(code_tab(f, &ui_path))));
            kinds.push("code");
        }
        if sessions_on {
            let (got, cfg) = (Arc::clone(&later_chats), cfg.clone());
            let (reg, pre, out, cp, ui, n) = (
                reg_path.clone(),
                presets_path.clone(),
                chat_out.clone(),
                cfg_path.to_path_buf(),
                ui_path.clone(),
                pname.clone(),
            );
            let load = move || {
                let a = sessions::ContextArgs {
                    names: &n,
                    mode: Mode::Load,
                    list: false,
                    reg_path: &reg,
                    presets_path: &pre,
                    out_dir: &out,
                    cfg_path: &cp,
                    ui_path: &ui,
                };
                // lint-allow(swallowed-error): a tab that fails to load is left out of the window; the load itself reports its error
                let mut c = sessions::prep(&cfg, &a, Role::Secondary).ok()?;
                for s in &mut c.secs {
                    s.ticked.clear();
                }
                let mut tab = sessions::tab(&c, &ui, Mode::Load);
                tab.look.no_remember = true;
                *got.lock().ok()? = Some(c);
                Some(tab)
            };
            tabs.push(popup::TabSlot::Later { kind: TabKind::Chats, load: Box::new(load) });
            kinds.push("chats");
        }
        if has_library {
            let got = Arc::clone(&later_research);
            let (a, cp, sp, np, title) = (
                args.clone(),
                cfg_path.to_path_buf(),
                state_path.to_path_buf(),
                names_path.clone(),
                format!("research for {name}"),
            );
            let load = move || {
                let mut r = profile_research(&a, &cp, &sp)?;
                let mut tab = research_tab(&mut r, &np, Mode::Load);
                tab.look.no_remember = true;
                tab.look.titles.entry("all".into()).or_insert(title);
                *got.lock().ok()? = Some(r);
                Some(tab)
            };
            tabs.push(popup::TabSlot::Later { kind: TabKind::Research, load: Box::new(load) });
            kinds.push("research");
        }
        if tabs.is_empty() {
            println!(
                "NOTHING TO SHOW: profile {name} has no root (code), sessions are off and there is no library; \
                 nothing loaded"
            );
            return 6;
        }
        let profile = popup::ProfileUi {
            name: name.clone(),
            presets: presets
                .iter()
                .map(|(p, l)| (p.clone(), kinds.iter().map(|k| l[*k].iter().cloned().collect()).collect()))
                .collect(),
            selected,
        };
        let start = args.start.as_deref().and_then(|s| kinds.iter().position(|k| *k == s)).unwrap_or(0);
        let command = format!("researcher --profile {name} {}", args.sets.join(" "));
        match popup::popup(tabs, start, Mode::Load, command.trim_end(), Some(profile)) {
            Err(e) => {
                println!("NO POPUP ({e}): run it with a preset name and --no-popup to load without a window");
                return 5;
            }
            Ok(Outcome::Cancelled) => {
                println!("CANCELLED: the user closed the popup, nothing loaded");
                return 3;
            }
            Ok(Outcome::Timeout) => {
                println!("TIMEOUT: popup closed after {POPUP_TIMEOUT} s without a choice, nothing loaded");
                return 4;
            }
            Ok(Outcome::Picked(picked, save)) => {
                save_as = save;
                for (k, p) in kinds.iter().zip(picked) {
                    match *k {
                        "code" => {
                            if let Some(t) = &p
                                && let Err(e) = state::save_ui(&ui_path, TabKind::Code, t.chip, t.group)
                            {
                                println!("could not save the window settings to {}: {e}", ui_path.display());
                            }
                            code_pick = p.map(|t| t.picks.into_iter().flat_map(|p| p.ticked).collect());
                        }
                        "chats" => chat_pick = p,
                        _ => research_pick = p,
                    }
                }
            }
        }
        chats = later_chats.lock().ok().and_then(|mut g| g.take());
        research = later_research.lock().ok().and_then(|mut g| g.take());
    }

    if let Some(preset) = &save_as {
        let ticked = |p: &Option<TabPick>| -> Vec<String> {
            p.as_ref().map_or_else(Vec::new, |t| t.picks.iter().flat_map(|p| p.ticked.iter().cloned()).collect())
        };
        // what the preset held: the one saved over, else the one the window opened with
        let old = presets.iter().find(|(p, _)| p == preset).or_else(|| selected.and_then(|i| presets.get(i)));
        let old_list = |k: &str| -> Vec<String> { old.map(|(_, l)| l[k].clone()).unwrap_or_default() };
        // a tab that never loaded keeps its list; a saved id the window could not show (a chat
        // on a drive that is away, a paper that is not there) keeps its tick, as the user could
        // not untick it
        let merged = |pick: &Option<TabPick>, k: &str, shown: &BTreeSet<String>, gone: &[String]| -> Vec<String> {
            if pick.is_none() {
                return old_list(k);
            }
            let mut v = ticked(pick);
            for d in old_list(k) {
                if (!shown.contains(&d) || gone.contains(&d)) && !v.contains(&d) {
                    v.push(d);
                }
            }
            v
        };
        let rows_of = |secs: &[library::Section]| -> BTreeSet<String> {
            secs.iter().flat_map(|s| s.main.iter().chain(&s.other).chain(&s.docs)).cloned().collect()
        };
        let chat_rows = chats.as_ref().map(|c| rows_of(&c.secs)).unwrap_or_default();
        let (doc_rows, doc_gone) = research
            .as_ref()
            // the ids, not the printed MISSING/UNREADABLE lines: those never matched an id
            .map(|r| (r.paths.keys().cloned().collect::<BTreeSet<_>>(), r.unreadable.clone()))
            .unwrap_or_default();
        let code_list = match &code_pick {
            Some(c) => c.iter().cloned().collect::<Vec<_>>(),
            None => old_list("code"),
        };
        let lists = BTreeMap::from([
            ("code".to_string(), code_list),
            ("chats".to_string(), merged(&chat_pick, "chats", &chat_rows, &[])),
            ("research".to_string(), merged(&research_pick, "research", &doc_rows, &doc_gone)),
        ]);
        match state::save_profile_preset(&profiles_path, &name, preset, &lists) {
            Ok(()) => println!(
                "SAVED profile preset {name}/{preset}: {} files, {} chats, {} docs",
                lists["code"].len(),
                lists["chats"].len(),
                lists["research"].len()
            ),
            Err(e) => println!("could not save the profile preset to {}: {e}", profiles_path.display()),
        }
    }

    // print order: the tab it opened on first, then the bar order (code, chats, research)
    let first = args.start.as_deref().unwrap_or("code");
    let mut order = vec!["code", "chats", "research"];
    order.sort_by_key(|k| *k != first);
    let mut code = 0;
    for k in order {
        let c = match k {
            "code" => match (&files, code_pick.take()) {
                (Some(f), Some(t)) if !t.is_empty() => code_finish(f, &t),
                _ => 0,
            },
            "chats" => match (chats.take(), chat_pick.take()) {
                // marks and names changed with nothing ticked are saved too (finish loads nothing then)
                (Some(c), Some(p))
                    if p.picks.iter().any(|p| !p.ticked.is_empty()) || !p.marks.is_empty() || !p.renames.is_empty() =>
                {
                    sessions::finish(c, &cfg, &cargs, Some(p))
                }
                // chats were picked but could not be read: say so, do not report success
                (None, Some(p)) if p.picks.iter().any(|p| !p.ticked.is_empty()) => {
                    println!("NOT LOADED: profile {name}: the chats could not be read");
                    6
                }
                _ => 0,
            },
            _ => match (research.take(), research_pick.take()) {
                (Some(r), Some(p)) if p.picks.iter().any(|p| !p.ticked.is_empty()) => {
                    research_finish(r, Some(p), Mode::Load, cfg_path, state_path, &names_path, &ui_path)
                }
                (None, Some(p)) if p.picks.iter().any(|p| !p.ticked.is_empty()) => {
                    println!("NOT LOADED: profile {name}: the research library could not be read");
                    6
                }
                _ => 0,
            },
        };
        if code == 0 {
            code = c;
        }
    }
    code
}

/// The `--init` folder as it is saved: a relative folder is made full now. Kept as it is, it
/// would be looked for under whatever folder a later run starts in (`~` and `~/...` stay: they
/// mean the same everywhere; so do `/x` and `C:x` on Windows, a folder on a drive).
fn init_folder(lib: String) -> String {
    let home = lib == "~" || lib.starts_with("~/") || lib.starts_with("~\\");
    let drive = cfg!(windows) && lib.as_bytes().get(1) == Some(&b':');
    if home || drive || Path::new(&lib).has_root() {
        return lib;
    }
    util::abspath(Path::new(&lib)).to_str().map_or(lib, str::to_string)
}

/// Every document asked for was missing or unreadable: 0 would tell a caller it loaded. Nothing
/// ticked (in the window or in the saved choice) asked for nothing, so unreadable documents in
/// its sets do not count.
fn load_failed(docs: &[String], ticked_nothing: bool, missing: &[String]) -> bool {
    docs.is_empty() && !ticked_nothing && !missing.is_empty()
}

/// Whether this run opens no window: `--no-popup` or `RESEARCHER_NO_POPUP`.
fn no_popup(args: &Args) -> bool {
    args.no_popup || std::env::var_os("RESEARCHER_NO_POPUP").is_some_and(|v| !v.is_empty())
}

/// The library folder setting: `--library`, else `RESEARCHER_LIBRARY`, else the config's `library`.
fn library_setting(args: &Args, cfg: &library::Config) -> Result<Option<String>, ConfigError> {
    match args.library.clone().filter(|s| !s.is_empty()) {
        Some(l) => Ok(Some(l)),
        None => match env_library()? {
            Some(l) => Ok(Some(l)),
            None => Ok(library::cfg_str(cfg, "library")?.filter(|s| !s.is_empty()).map(str::to_string)),
        },
    }
}

/// `--catalog`'s file in the text folder. That folder may be the user's own (`--out`,
/// `text_dir`): a `catalog.md` there that the researcher did not write is never written over.
fn write_catalog(store: &Path, text: &str) -> std::io::Result<PathBuf> {
    let file = store.join("catalog.md");
    if text::foreign_file(&file, b"# Library catalog") {
        return Err(std::io::Error::other("not a catalog the researcher made; not written over"));
    }
    util::private_dir(store)?;
    util::write_atomic(&file, text.as_bytes())?;
    Ok(file)
}

/// `RESEARCHER_LIBRARY`, when set. A value that is not UTF-8 is an error, not "not set": read as
/// unset, the config's library would load instead without a word.
fn env_library() -> Result<Option<String>, ConfigError> {
    match std::env::var("RESEARCHER_LIBRARY") {
        Ok(s) => Ok(Some(s).filter(|s| !s.is_empty())),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError(
            "RESEARCHER_LIBRARY is not valid UTF-8; give the folder with --library or as `library` in the config"
                .to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{exit_code, init_folder, load_failed};
    use std::path::Path;
    use std::process::ExitCode;

    #[test]
    fn nothing_ticked_is_not_a_failed_load() {
        let (broken, d) = (vec!["UNREADABLE  x.pdf".to_string()], "d".to_string());
        assert!(!load_failed(&[], true, &broken));
        assert!(load_failed(&[], false, &broken));
        assert!(!load_failed(&[d], false, &broken));
        assert!(!load_failed(&[], false, &[]));
    }

    #[test]
    fn init_makes_relative_folders_full() {
        // `a:b` is a drive path on Windows only
        let (kept, rel): (&[&str], &[&str]) = if cfg!(windows) {
            (&["~", "~/research", "/abs/lib", "a:b"], &["~notes", "lib"])
        } else {
            (&["~", "~/research", "/abs/lib"], &["a:b", "~notes", "lib"])
        };
        for &kept in kept {
            assert_eq!(init_folder(kept.to_string()), kept);
        }
        for &rel in rel {
            let full = init_folder(rel.to_string());
            assert!(Path::new(&full).is_absolute() && full.ends_with(rel), "{full}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_catalog_never_overwrites_a_users_file_and_makes_a_private_folder() {
        use super::write_catalog;
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("new");
        let file = write_catalog(&store, "# Library catalog\n\nv1\n").unwrap();
        assert_eq!(std::fs::metadata(&store).unwrap().permissions().mode() & 0o777, 0o700);
        write_catalog(&store, "# Library catalog\n\nv2\n").unwrap(); // its own file: replaced
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Library catalog\n\nv2\n");
        std::fs::write(&file, "my own notes").unwrap();
        assert!(write_catalog(&store, "# Library catalog\n").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "my own notes");
    }

    #[test]
    fn codes_out_of_range_are_failures() {
        assert_eq!(exit_code(0), ExitCode::SUCCESS);
        assert_eq!(exit_code(5), ExitCode::from(5));
        assert_eq!(exit_code(0xC000_0005_u32 as i32), ExitCode::from(1));
        assert_eq!(exit_code(-1), ExitCode::from(1));
        assert_eq!(exit_code(256), ExitCode::from(1));
    }
}
