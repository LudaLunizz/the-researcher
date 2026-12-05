// SPDX-License-Identifier: MIT
//! Source files of a project profile, for the Code tab: found under the profile's `root`,
//! matched by its `code` globs. They are loaded by path (Claude reads the source itself): no text
//! copy, and no usage record.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::library::Glob;
use crate::util;

/// Folders never walked into (besides hidden ones): build output and dependencies.
const SKIP_DIRS: [&str; 6] = ["target", "node_modules", "__pycache__", "dist", "build", "venv"];
/// Bigger files are left out: generated or data, not source to read.
const MAX_BYTES: u64 = 1_000_000;

pub(crate) struct File {
    pub path: PathBuf,
    pub bytes: u64,
    pub mtime: i64,
}

/// Text files under `root` whose path (relative, `/`-separated) matches one of `globs`, by
/// relative path. Hidden files and folders, symlinks, binaries and files over 1 MB are left out.
/// A hidden or build folder (`.github`, `src/build`) is still walked when a glob spells out its
/// path before the first wildcard (`.github/workflows/*.yml`, `src/build/**`).
pub(crate) fn scan(root: &Path, globs: &[String]) -> BTreeMap<String, File> {
    let fixed: Vec<&str> = globs.iter().map(|g| fixed_start(g)).collect();
    let globs: Vec<Glob> = globs.iter().map(|g| Glob::new(g)).collect();
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        // lint-allow(swallowed-error): a folder that cannot be listed is skipped, the others are still scanned
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // lint-allow(swallowed-error): an entry whose type cannot be read is skipped, the others are still scanned
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = e.path();
            let id = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if ft.is_dir() {
                let left_out = name.starts_with('.') || SKIP_DIRS.contains(&name.as_str());
                if !left_out || spelled_out(&fixed, &id) {
                    stack.push((path, id));
                }
                continue;
            }
            if name.starts_with('.') || !ft.is_file() {
                continue; // a pipe or socket would block the read in is_text
            }
            // lint-allow(swallowed-error): an entry whose size cannot be read is skipped, the others are still scanned
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() > MAX_BYTES || !globs.iter().any(|g| g.matches(&id)) || !is_text(&path) {
                continue;
            }
            out.insert(id, File { path, bytes: meta.len(), mtime: util::mtime_secs(&meta) as i64 });
        }
    }
    out
}

/// The part of a glob before its first wildcard: `src/build/**` → `src/build/`.
fn fixed_start(glob: &str) -> &str {
    &glob[..glob.find(['*', '?', '[']).unwrap_or(glob.len())]
}

/// True when one of the globs' fixed starts runs through the folder `id`, so the user asked
/// for what is in it by name.
fn spelled_out(fixed: &[&str], id: &str) -> bool {
    fixed.iter().any(|f| f.strip_prefix(id).is_some_and(|rest| rest.starts_with('/')))
}

/// No NUL byte in the first 8 KB.
fn is_text(path: &Path) -> bool {
    use std::io::Read;
    let mut buf = [0u8; 8192];
    fs::File::open(path).and_then(|mut f| f.read(&mut buf)).is_ok_and(|n| !buf[..n].contains(&0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_text_source_and_skips_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().to_path_buf();
        let w = |p: &str, b: &[u8]| {
            let f = d.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b).unwrap();
        };
        w("src/main.rs", b"fn main() {}");
        w("src/gui/popup.rs", b"// popup");
        w("README.md", b"# x");
        w("target/debug/x.rs", b"built");
        w(".git/config", b"x");
        w("src/blob.rs", b"a\0b");
        let root = d.as_path();
        let all: Vec<String> = scan(root, &["*".into()]).into_keys().collect();
        assert_eq!(all, ["README.md", "src/gui/popup.rs", "src/main.rs"]);
        let src: Vec<String> = scan(root, &["src/*".into()]).into_keys().collect();
        assert_eq!(src, ["src/gui/popup.rs", "src/main.rs"]); // `*` crosses folders
        assert_eq!(scan(root, &["src/gui/*".into()]).len(), 1);
    }

    #[test]
    fn a_left_out_folder_is_walked_when_a_glob_names_it() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().to_path_buf();
        for p in ["src/main.rs", "src/build/mod.rs", "target/debug/x.rs", ".github/workflows/ci.yml", ".env"] {
            let f = d.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, "x").unwrap();
        }
        let keys = |globs: &[&str]| -> Vec<String> {
            scan(&d, &globs.iter().map(|g| (*g).to_string()).collect::<Vec<_>>()).into_keys().collect()
        };
        // left out by name when nothing names them
        assert_eq!(keys(&["*"]), ["src/main.rs"]);
        assert_eq!(keys(&["**/*.rs"]), ["src/main.rs"]);
        // walked when a glob spells out the folder before its first wildcard
        assert_eq!(keys(&["src/*.rs", "src/build/*.rs"]), ["src/build/mod.rs", "src/main.rs"]);
        assert_eq!(keys(&[".github/workflows/*.yml"]), [".github/workflows/ci.yml"]);
        assert_eq!(keys(&["src/build/mod.rs"]), ["src/build/mod.rs"]); // no wildcard at all
        // a name that only starts the same is not the folder; hidden files stay out
        assert_eq!(keys(&["src/buildx/*"]), Vec::<String>::new());
        assert_eq!(keys(&[".env", ".*"]), Vec::<String>::new());
    }
}
