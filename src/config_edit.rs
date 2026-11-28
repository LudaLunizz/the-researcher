// SPDX-License-Identifier: MIT
//! Writing the config file: the starter config (`--init`, first use) and the single-line edits
//! (`library`, `[usage] share|before`) that keep the user's comments.

use std::path::Path;

use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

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
    /// The existing config is not valid TOML, so it can not be edited.
    #[error("{0}")]
    Edit(#[from] toml_edit::TomlError),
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
    // toml_edit writes the string with every escape it needs (a newline, a tab, a control
    // character in a folder name); the result is read back before it is written
    let quoted = Value::from(library).decorated("", "").to_string();
    let body = STARTER.replace("\"{library}\"", &quoted);
    if body.parse::<library::Config>().ok().and_then(|c| c.get("library").and_then(|v| v.as_str().map(String::from)))
        != Some(library.to_string())
    {
        println!("CONFIG ERROR: {library:?} can not be written as the library folder; nothing written");
        return 6;
    }
    let res = util::make_parent(path).and_then(|()| util::write_atomic(path, body.as_bytes()));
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

/// A config being edited: the document (comments and layout are kept) and whether the file
/// used Windows line endings, which `toml_edit` writes back as plain `\n`.
struct Config {
    doc: DocumentMut,
    crlf: bool,
}

/// The config as an editable document, or None when there is no config file yet.
fn read_doc(cfg_path: &Path) -> Result<Option<Config>, ConfigEditError> {
    match std::fs::read_to_string(cfg_path) {
        Ok(text) => Ok(Some(Config { crlf: text.contains("\r\n"), doc: text.parse()? })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Set `key` in `table` to `new`. An existing key keeps its place, its comment and its spacing;
/// returns false when there was none (nothing was changed).
fn replace_value(table: &mut dyn TableLike, key: &str, new: Value) -> bool {
    let Some(item) = table.get_mut(key) else { return false };
    match item.as_value_mut() {
        Some(old) => {
            let mut new = new;
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => *item = Item::Value(new),
    }
    true
}

/// Put a new `key = value` as the first line of `table` (the way it has always been placed).
fn insert_first(table: &mut Table, key: &str, new: Value) {
    table.insert(key, Item::Value(new));
    // sort_by is stable: only the new key moves
    table.sort_values_by(|k1, _, k2, _| (k2.get() == key).cmp(&(k1.get() == key)));
}

/// Check the edited text with the real config reader, then write it.
fn save_checked(
    cfg_path: &Path,
    cfg: &Config,
    check: impl Fn(&library::Config) -> bool,
    what: &'static str,
) -> Result<(), ConfigEditError> {
    let mut body = cfg.doc.to_string();
    if cfg.crlf {
        body = body.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    let parsed: library::Config = body.parse()?;
    if !check(&parsed) {
        return Err(ConfigEditError::NotKept(what));
    }
    util::make_parent(cfg_path)?;
    util::write_atomic(cfg_path, body.as_bytes())?;
    Ok(())
}

/// Put `library = "DIR"` into the config: a starter config when there is none, otherwise the
/// top-level `library` line is replaced or a new one goes on top (comments are kept).
///
/// # Errors
/// [`ConfigEditError`] when the config can't be read or written, or would not read back right.
pub(crate) fn set_library(cfg_path: &Path, dir: &Path) -> Result<(), ConfigEditError> {
    let dir = dir.to_str().ok_or(ConfigEditError::NotUtf8)?;
    let mut cfg = match read_doc(cfg_path)? {
        Some(cfg) => cfg,
        None => Config { doc: STARTER.parse()?, crlf: false },
    };
    let table = cfg.doc.as_table_mut();
    if !replace_value(table, "library", Value::from(dir)) {
        insert_first(table, "library", Value::from(dir));
    }
    save_checked(cfg_path, &cfg, |c| c.get("library").and_then(toml::Value::as_str) == Some(dir), "folder")
}

/// Put `share = true|false` under `[usage]` in the config (comments and everything else kept).
///
/// # Errors
/// [`ConfigEditError`], as for [`set_library`].
pub(crate) fn set_share(cfg_path: &Path, on: bool) -> Result<(), ConfigEditError> {
    let want = if on { usage::Share::On } else { usage::Share::Off };
    set_usage(cfg_path, "share", Value::from(on), |c| usage::share(c) == want)
}

/// Put `before = "pdf"|"html"|"none"` under `[usage]` in the config.
///
/// # Errors
/// [`ConfigEditError`], as for [`set_library`].
pub(crate) fn set_before(cfg_path: &Path, form: &str) -> Result<(), ConfigEditError> {
    let want = if form == "none" { None } else { Some(form) };
    set_usage(cfg_path, "before", Value::from(form), |c| usage::before(c) == want)
}

/// Put `key = value` under `[usage]` in the config (comments and everything else kept);
/// `check` must hold for the config as it would be written.
fn set_usage(
    cfg_path: &Path,
    key: &str,
    value: Value,
    check: impl Fn(&library::Config) -> bool,
) -> Result<(), ConfigEditError> {
    let mut cfg = read_doc(cfg_path)?.unwrap_or_else(|| Config { doc: DocumentMut::new(), crlf: false });
    let doc = &mut cfg.doc;
    match doc.get_mut("usage") {
        Some(Item::Table(table)) => {
            if !replace_value(table, key, value.clone()) {
                insert_first(table, key, value);
            }
        }
        Some(item) => match item.as_table_like_mut() {
            // an inline table: `usage = { log = false }`
            Some(table) => {
                if !replace_value(table, key, value.clone()) {
                    table.insert(key, Item::Value(value));
                }
            }
            None => return Err(ConfigEditError::NotKept("answer")),
        },
        None => {
            let mut table = Table::new();
            table.insert(key, Item::Value(value));
            if doc.to_string().trim().is_empty() {
                doc.set_trailing("");
            } else {
                // the comments that close the file stay above the new table, after a blank line
                let mut prefix = doc.trailing().as_str().unwrap_or("").to_string();
                if !prefix.is_empty() && !prefix.ends_with('\n') {
                    prefix.push('\n');
                }
                prefix.push('\n');
                doc.set_trailing("");
                table.decor_mut().set_prefix(prefix);
            }
            doc.insert("usage", Item::Table(table));
        }
    }
    save_checked(cfg_path, &cfg, check, "answer")
}

/// Rename document ids in the `docs` lists of every `[sets.*]` (comments and layout kept).
/// Globs are left alone: they match the new name or not, as written. Returns how many entries
/// changed; the file is only written when one did.
///
/// # Errors
/// [`ConfigEditError`], as for [`set_library`].
pub(crate) fn rename_doc_ids(
    cfg_path: &Path,
    ids: &std::collections::BTreeMap<String, String>,
) -> Result<usize, ConfigEditError> {
    let Some(mut cfg) = read_doc(cfg_path)? else { return Ok(0) };
    let mut n = 0;
    // what each rewritten list must read back as (a chain a→c, b→a leaves a legitimate "a")
    let mut expected: Vec<(String, Vec<Option<String>>)> = Vec::new();
    if let Some(sets) = cfg.doc.get_mut("sets").and_then(Item::as_table_like_mut) {
        for (name, set) in sets.iter_mut() {
            let Some(docs) = set.as_table_like_mut().and_then(|t| t.get_mut("docs")).and_then(Item::as_array_mut)
            else {
                continue;
            };
            for v in docs.iter_mut() {
                if let Some(new) = v.as_str().and_then(|old| ids.get(old)) {
                    let mut nv = Value::from(new.as_str());
                    *nv.decor_mut() = v.decor().clone();
                    *v = nv;
                    n += 1;
                }
            }
            expected.push((name.to_string(), docs.iter().map(|v| v.as_str().map(str::to_string)).collect()));
        }
    }
    if n > 0 {
        let as_expected = |c: &library::Config| {
            let sets = c.get("sets").and_then(toml::Value::as_table);
            expected.iter().all(|(name, want)| {
                sets.and_then(|t| t.get(name))
                    .and_then(|s| s.get("docs"))
                    .and_then(toml::Value::as_array)
                    .is_some_and(|d| d.iter().map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>() == *want)
            })
        };
        save_checked(cfg_path, &cfg, as_expected, "document ids")?;
    }
    Ok(n)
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

    fn edit_share(text: &str, on: bool) -> String {
        let (_dir, p) = tmp();
        std::fs::write(&p, text).unwrap();
        super::set_share(&p, on).unwrap();
        std::fs::read_to_string(&p).unwrap()
    }

    #[test]
    fn share_replaces_in_place_and_keeps_the_comment() {
        let out = edit_share("[usage]\nshare = false # asked later\nlog = true\n", true);
        assert_eq!(out, "[usage]\nshare = true # asked later\nlog = true\n");
    }

    #[test]
    fn share_goes_on_top_of_an_existing_table() {
        let out = edit_share("# mine\n[usage] # counts\nlog = true\n[sets.web]\ndocs = [\"a\"]\n", true);
        assert_eq!(out, "# mine\n[usage] # counts\nshare = true\nlog = true\n[sets.web]\ndocs = [\"a\"]\n");
    }

    #[test]
    fn a_new_usage_table_comes_last_after_a_blank_line() {
        assert_eq!(edit_share("default_set = \"a\"\n", false), "default_set = \"a\"\n\n[usage]\nshare = false\n");
        // the last line has no newline, and a file of only comments
        assert_eq!(edit_share("default_set = \"a\"", true), "default_set = \"a\"\n\n[usage]\nshare = true\n");
        assert_eq!(edit_share("# nothing yet\n", true), "# nothing yet\n\n[usage]\nshare = true\n");
        assert_eq!(edit_share("", true), "[usage]\nshare = true\n");
    }

    #[test]
    fn the_header_may_be_the_last_line_and_the_table_may_be_inline() {
        assert_eq!(edit_share("[usage]", true), "[usage]\nshare = true\n");
        let inline: toml::Table = edit_share("usage = { log = false }\n", true).parse().unwrap();
        assert_eq!(inline["usage"]["share"].as_bool(), Some(true));
        assert_eq!(inline["usage"]["log"].as_bool(), Some(false));
        assert_eq!(edit_share("usage = { share = false }\n", true), "usage = { share = true }\n");
    }

    #[test]
    fn windows_line_endings_stay() {
        let out = edit_share("[usage]\r\nshare = false\r\nlog = true\r\n", true);
        assert_eq!(out, "[usage]\r\nshare = true\r\nlog = true\r\n");
    }

    #[test]
    fn a_config_that_is_not_toml_is_refused_and_left_alone() {
        let (_dir, p) = tmp();
        std::fs::write(&p, "library = [broken\n").unwrap();
        assert!(super::set_share(&p, true).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "library = [broken\n");
    }

    #[test]
    fn rename_chain_is_written() {
        let (_dir, p) = tmp();
        std::fs::write(&p, "[sets.x]\ndocs = [\"a\", \"b\", \"z*\"]\n").unwrap();
        let ids: std::collections::BTreeMap<String, String> =
            [("a", "c"), ("b", "a")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(super::rename_doc_ids(&p, &ids).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[sets.x]\ndocs = [\"c\", \"a\", \"z*\"]\n");
    }
}
