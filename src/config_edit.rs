// SPDX-License-Identifier: MIT
//! Writing the config file: the starter config (`--init`, first use) and the single-line edits
//! (`library`, `[usage] share|before`) that keep the user's comments.

use std::path::Path;

use crate::{library, usage, util};

/// Why a config edit was not saved.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigEditError {
    /// The config could not be read, or the new one could not be written.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The edited text is not valid TOML.
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    /// The edited config does not read back the value that was set (the carried word names it).
    #[error("the config would not read back the same {0}")]
    NotKept(&'static str),
    /// The folder name is not valid UTF-8, which a TOML config can not hold.
    #[error("the folder name is not valid UTF-8, which the config file needs")]
    NotUtf8,
}

const STARTER: &str = r#"# The Researcher: config
# The folder that holds your research documents (.html, .md, .txt, .pdf).
library = "{library}"

# Where the plain-text copy of your library is kept (default ~/.local/share/researcher/text).
# Your own files are only read, never changed; Claude reads these copies instead.
# text_dir = "~/.local/share/researcher/text"

# Documents to leave out of the library entirely (id globs).
# exclude = ["scratch/*", "drafts/*"]

# Used when /researcher is run without a set name.
# default_set = "main"

# Short names for sets.
# [aliases]
# rs = "rust"

# A set is a list of document ids (path inside the library, no extension).
# Globs work: "rust/*". `include` pulls in other sets.
# [sets.rust]
# docs = ["rust/linux-notes", "rust/memory-*"]
#
# [sets.myapp]
# include = ["rust"]
# docs = ["myapp/roadmap"]

# A local, anonymous usage log (counts and character sums, never titles or paths) feeds
# `researcher --usage`. `share = true` (or `researcher --usage-share on`) also sends those
# counts to the project; nothing is sent unless you set it. Switch the log off with:
# [usage]
# log = false
# share = false
# How you read research before (pdf or html): a document that also exists in that format
# counts its conversion saving against it (`researcher --usage-before pdf|html|none`).
# before = "pdf"
"#;

pub(crate) fn init_config(path: &Path, library: &str) -> i32 {
    if path.exists() {
        println!("CONFIG ERROR: {} already exists; not overwriting", path.display());
        return 6;
    }
    let escaped = library.replace('\\', "\\\\").replace('"', "\\\"");
    let res = util::make_parent(path)
        .and_then(|()| util::write_atomic(path, STARTER.replace("{library}", &escaped).as_bytes()));
    match res {
        Ok(()) => {
            println!("wrote {}", path.display());
            0
        }
        Err(e) => {
            println!("CONFIG ERROR: {}: {e}", path.display());
            6
        }
    }
}

/// Put `library = "DIR"` into the config: a starter config when there is none, otherwise the
/// existing `library` line is replaced or a new one goes on top (comments are kept).
///
/// # Errors
/// [`ConfigEditError`] when the config can't be read or written, or would not read back right.
pub(crate) fn set_library(cfg_path: &Path, dir: &Path) -> Result<(), ConfigEditError> {
    let dir = dir.to_str().ok_or(ConfigEditError::NotUtf8)?;
    let line = format!("library = \"{}\"", dir.replace('\\', "\\\\").replace('"', "\\\""));
    let body = match std::fs::read_to_string(cfg_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => STARTER.replace("library = \"{library}\"", &line),
        Err(e) => return Err(e.into()),
        Ok(old) => {
            let re = util::regex(r"(?m)^[ \t]*library[ \t]*=.*$");
            let top_level = old.parse::<library::Config>().is_ok_and(|c| c.contains_key("library"));
            if top_level && re.is_match(&old) {
                re.replace(&old, regex::NoExpand(&line)).into_owned()
            } else {
                format!("{line}\n{old}")
            }
        }
    };
    let parsed: library::Config = body.parse()?;
    if parsed.get("library").and_then(toml::Value::as_str) != Some(dir) {
        return Err(ConfigEditError::NotKept("folder"));
    }
    util::make_parent(cfg_path)?;
    util::write_atomic(cfg_path, body.as_bytes())?;
    Ok(())
}

/// Put `share = true|false` under `[usage]` in the config (comments and everything else kept).
///
/// # Errors
/// [`ConfigEditError`], as for [`set_library`].
pub(crate) fn set_share(cfg_path: &Path, on: bool) -> Result<(), ConfigEditError> {
    let want = if on { usage::Share::On } else { usage::Share::Off };
    set_usage(cfg_path, "share", &on.to_string(), |c| usage::share(c) == want)
}

/// Put `before = "pdf"|"html"|"none"` under `[usage]` in the config.
///
/// # Errors
/// [`ConfigEditError`], as for [`set_library`].
pub(crate) fn set_before(cfg_path: &Path, form: &str) -> Result<(), ConfigEditError> {
    let want = if form == "none" { None } else { Some(form) };
    set_usage(cfg_path, "before", &format!("\"{form}\""), |c| usage::before(c) == want)
}

/// Put `key = value` under `[usage]` in the config (comments and everything else kept);
/// `check` must hold for the config as it would be written.
fn set_usage(
    cfg_path: &Path,
    key: &str,
    value: &str,
    check: impl Fn(&library::Config) -> bool,
) -> Result<(), ConfigEditError> {
    let line = format!("{key} = {value}");
    let body = match std::fs::read_to_string(cfg_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => format!("[usage]\n{line}\n"),
        Err(e) => return Err(e.into()),
        Ok(old) => {
            let header = util::regex(r"(?m)^[ \t]*\[usage\][ \t]*(#[^\r\n]*)?\r?$");
            match header.find(&old) {
                // no [usage] table yet: a new one at the end, after a blank line
                None if old.trim().is_empty() => format!("[usage]\n{line}\n"),
                None => {
                    format!("{}\n[usage]\n{line}\n", if old.ends_with('\n') { old.clone() } else { old.clone() + "\n" })
                }
                Some(h) => {
                    let start = old[h.end()..].find('\n').map_or(old.len(), |i| h.end() + i + 1);
                    let next = util::regex(r"(?m)^[ \t]*\[");
                    let end = next.find(&old[start..]).map_or(old.len(), |m| start + m.start());
                    let key = util::regex(&format!(r"(?m)^[ \t]*{}[ \t]*=.*$", regex::escape(key)));
                    let section = &old[start..end];
                    let section = if key.is_match(section) {
                        key.replace(section, regex::NoExpand(&line)).into_owned()
                    } else {
                        format!("{line}\n{section}")
                    };
                    // the header can be the last line, without a newline
                    let head = if old[..start].ends_with('\n') {
                        old[..start].to_string()
                    } else {
                        format!("{}\n", &old[..start])
                    };
                    format!("{head}{section}{}", &old[end..])
                }
            }
        }
    };
    let parsed: library::Config = body.parse()?;
    if !check(&parsed) {
        return Err(ConfigEditError::NotKept("answer"));
    }
    util::make_parent(cfg_path)?;
    util::write_atomic(cfg_path, body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::set_library;

    fn tmp() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        (d, p)
    }

    fn lib_of(path: &Path) -> String {
        let c: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
        c["library"].as_str().unwrap().to_string()
    }

    #[test]
    fn new_config_is_the_starter() {
        let (_dir, p) = tmp();
        set_library(&p, Path::new("/r/my \"odd\" \\ dir")).unwrap();
        assert_eq!(lib_of(&p), "/r/my \"odd\" \\ dir");
        assert!(std::fs::read_to_string(&p).unwrap().contains("# [sets.rust]"));
    }

    #[test]
    fn existing_config_keeps_its_comments_and_sets() {
        let (_dir, p) = tmp();
        std::fs::write(&p, "# mine\ndefault_set = \"a\"\n[sets.a]\ndocs = [\"x\"]\nlibrary = \"in a table\"\n")
            .unwrap();
        set_library(&p, Path::new("/r")).unwrap();
        let body = std::fs::read_to_string(&p).unwrap();
        assert!(body.starts_with("library = \"/r\"\n# mine"));
        assert!(body.contains("library = \"in a table\""));
        assert_eq!(lib_of(&p), "/r");
    }

    #[test]
    fn empty_library_line_is_replaced() {
        let (_dir, p) = tmp();
        std::fs::write(&p, "library = \"\"\ndefault_set = \"a\"\n").unwrap();
        set_library(&p, Path::new("/r")).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "library = \"/r\"\ndefault_set = \"a\"\n");
    }
}
