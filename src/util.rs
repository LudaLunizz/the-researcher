// SPDX-License-Identifier: MIT
//! Small helpers that behave like the Python standard library calls the original script used,
//! so the files and text copies stay the same as that first version wrote them.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

/// Python's `str.isspace()` for one character: Unicode `White_Space` plus \x1c-\x1f.
pub(crate) fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Trim both ends by Python's whitespace set (`py_space`), which Rust's `trim` does not match.
pub(crate) fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

/// Trim the end by Python's whitespace set (`py_space`), which Rust's `trim_end` does not match.
pub(crate) fn py_rstrip(s: &str) -> &str {
    s.trim_end_matches(py_space)
}

/// `str.splitlines()` (no line ends kept, no empty last item after a final break).
pub(crate) fn py_splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(
            c,
            '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if brk {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r'
                && let Some(&(j, '\n')) = it.peek()
            {
                it.next();
                end = j + 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Number of characters (Python `len()` of a str).
pub(crate) fn chars(s: &str) -> usize {
    s.chars().count()
}

/// The first `n` characters of `s`.
pub(crate) fn take_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// A load that ends here with this exit code; the reason was already printed.
#[derive(Debug, thiserror::Error)]
#[error("stopped with exit code {0}")]
pub(crate) struct Exit(pub i32);

/// A regex from a pattern that is known to be valid (a literal in the source, or a
/// `regex::escape`d string); a bad pattern is a bug in this program, not bad input.
#[expect(clippy::expect_used, reason = "the pattern is fixed in the source or escaped, so it always compiles")]
pub(crate) fn regex(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).expect("static pattern is valid")
}

/// The last `n` characters of `s`.
#[expect(clippy::expect_used, reason = "`total - n` is below the character count, so the index exists")]
pub(crate) fn last_chars(s: &str, n: usize) -> &str {
    let total = chars(s);
    if n >= total {
        return s;
    }
    let (i, _) = s.char_indices().nth(total - n).expect("index inside the string");
    &s[i..]
}

/// Universal newlines, as Python's text mode reads a file: \r\n and \r become \n.
pub(crate) fn universal_newlines(s: &str) -> String {
    if s.contains('\r') { s.replace("\r\n", "\n").replace('\r', "\n") } else { s.to_string() }
}

/// An `XDG_*` folder override. Only read on Windows, where `dirs` ignores it; on Linux `dirs`
/// already honours it and on macOS it is left alone so existing installs keep their folders.
#[cfg(windows)]
pub(crate) fn xdg_override(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|v| !v.is_empty())
}

#[cfg(not(windows))]
pub(crate) fn xdg_override(_var: &str) -> Option<String> {
    None
}

/// The app's data folder: text copies, the usage log and the retitle ledger.
pub(crate) fn data_home() -> PathBuf {
    let base = xdg_override("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| expanduser("~/.local/share"));
    join(&base, crate::APP)
}

/// `os.path.expanduser` for `~` and `~/...` (not `~user`).
pub(crate) fn expanduser(p: &str) -> PathBuf {
    if p == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(p));
    }
    for sep in ["~/", "~\\"] {
        if let Some(rest) = p.strip_prefix(sep)
            && let Some(h) = dirs::home_dir()
        {
            return join(&h, rest);
        }
    }
    PathBuf::from(p)
}

/// `os.path.abspath`: absolute and lexically normalised (`.`, `..`, doubled separators).
pub(crate) fn abspath(path: &Path) -> PathBuf {
    let full =
        if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for c in full.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::RootDir | Component::Prefix(_)) | None) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A path for people to read: the home folder shown as `~`.
pub(crate) fn tilde(p: &Path) -> String {
    let shown = p.to_string_lossy().into_owned();
    if let Some(home) = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).filter(|h| h.len() > 1) {
        if shown == home {
            return "~".into();
        }
        for sep in ['/', std::path::MAIN_SEPARATOR] {
            if let Some(rest) = shown.strip_prefix(&format!("{home}{sep}")) {
                return format!("~{sep}{rest}");
            }
        }
    }
    shown
}

/// `os.path.abspath(os.path.expanduser(p))`.
pub(crate) fn user_path(p: &str) -> PathBuf {
    abspath(&expanduser(p))
}

/// `os.path.join(a, b)` for a name or relative path `b`: a leading separator in `b` never makes
/// the result leave `a` (`join("/out", "/x")` is `/out/x`, not `/x`).
pub(crate) fn join(a: &Path, b: &str) -> PathBuf {
    a.join(b.trim_start_matches(['/', std::path::MAIN_SEPARATOR]))
}

/// The folder part of a path (`os.path.dirname`).
pub(crate) fn dirname(p: &Path) -> PathBuf {
    p.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Lower-case extension with its dot (`os.path.splitext(p)[1].lower()`), or "".
pub(crate) fn ext_lower(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    split_ext(&name).1.to_lowercase()
}

/// `os.path.splitext` of a file name: (stem, ".ext"); leading dots are not an extension.
pub(crate) fn split_ext(name: &str) -> (&str, &str) {
    let lead = name.len() - name.trim_start_matches('.').len();
    match name[lead..].rfind('.') {
        Some(i) => (&name[..lead + i], &name[lead + i..]),
        None => (name, ""),
    }
}

/// Write a file through a temporary name and a rename, so a reader never sees half of it. The
/// temporary name holds the process id: two runs at once never write into the same one.
///
/// # Errors
/// The I/O error from writing the temporary file or renaming it over `path`.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    // a symlinked file (dotfiles) stays a link: write where it points, and keep its permissions
    // lint-allow(swallowed-error): a path that cannot be resolved is written as given
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // lint-allow(swallowed-error): a file that cannot be stat'ed has no permissions to keep
    let perms = fs::metadata(path).ok().map(|m| m.permissions());
    let tmp = with_suffix(path, &format!(".{}.tmp", std::process::id()));
    {
        let mut f = fs::File::create(&tmp)?;
        if let Err(e) = f.write_all(data) {
            drop(f);
            remove_noted(&tmp);
            return Err(e);
        }
        if let Some(p) = perms
            && let Err(e) = f.set_permissions(p.clone())
        {
            // a file system that can not chmod (exFAT) keeps one fixed mode, which the new file
            // already has; anywhere else a failed chmod must not leave a private file open
            if !f.metadata().is_ok_and(|m| m.permissions() == p) {
                drop(f);
                remove_noted(&tmp);
                return Err(e);
            }
        }
        // on disk before the rename, so a crash can not leave an empty file behind (XFS, exFAT)
        // lint-allow(drop-call-result): a file system that cannot sync still gets the rename; the data is written either way
        let _ = f.sync_all();
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        remove_noted(&tmp);
    })
}

/// Remove a file that is only a leftover (a lock, a half-written copy): one that is already gone
/// is fine, any other failure is said on stderr, since a file that stays behind is stale state.
pub(crate) fn remove_noted(path: impl AsRef<Path>) {
    let path = path.as_ref();
    if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        eprintln!("NOTE: {} could not be removed: {e}", path.display());
    }
}

/// `path` with `suffix` appended to its last component (`a/b.json` + `.bad` = `a/b.json.bad`).
pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Run `f` (read, change, write a state file) while holding `PATH.lock`, so two processes (a
/// `/mark` in one chat and the window's Load in another) can not both read the old file and the
/// last write win. Best effort: when the lock file can not be made, `f` runs unlocked (one write
/// still lands whole). Not re-entrant: a nested call on the same path in one thread blocks.
pub(crate) fn locked<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let lock_path = with_suffix(path, ".lock");
    // lint-allow(drop-call-result): the lock is best effort; without the folder the open below fails and `f` runs unlocked
    let _ = make_parent(&lock_path);
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path);
    let held = file.as_ref().is_ok_and(|f| f.lock().is_ok());
    let out = f();
    if held && let Ok(f) = &file {
        let _ = f.unlock();
    }
    out
}

/// A state file that exists but does not parse is kept as `PATH.bad` before the next save
/// overwrites it with an empty state.
pub(crate) fn set_aside(path: &Path) {
    let bad = with_suffix(path, ".bad");
    if fs::metadata(path).is_ok_and(|m| m.is_file()) && fs::rename(path, &bad).is_ok() {
        eprintln!("NOTE: {} could not be read; kept as {}, starting empty", path.display(), bad.display());
    }
}

/// A folder only this user can open (0700 on Unix), made with its missing parents. A folder that
/// already exists keeps its permissions: it may be one the user picked (`--out`, `text_dir`).
///
/// # Errors
/// The I/O error when the folder can not be made or its mode can not be set.
pub(crate) fn private_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)
    }
}

/// The researcher's own folders (`<cache>/researcher`, `<data>/researcher`) hold text copies of
/// private research and chats: an existing one that others could open is closed to 0700. Only a
/// real folder is changed, never a link; one owned by someone else simply refuses.
pub(crate) fn close_own_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = fs::symlink_metadata(path)
            && m.is_dir()
            && m.permissions().mode() & 0o077 != 0
        {
            // lint-allow(drop-call-result): a folder owned by someone else refuses the chmod and stays as it is
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Whether `path` (followed through any links) lies inside `root` (also followed). A link in the
/// library that points out of it is not read.
pub(crate) fn inside(path: &Path, root: &Path) -> bool {
    // the root too: a library reached through a link (macOS `/tmp`) would hold nothing otherwise
    // lint-allow(swallowed-error): a root that cannot be resolved is compared as given
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    fs::canonicalize(path).is_ok_and(|p| p.starts_with(&root))
}

/// `os.makedirs(dirname(path), exist_ok=True)`.
///
/// # Errors
/// The I/O error when the parent folder can not be made.
pub(crate) fn make_parent(path: &Path) -> io::Result<()> {
    let d = dirname(path);
    if d.as_os_str().is_empty() { Ok(()) } else { fs::create_dir_all(d) }
}

/// A copy of `v` with every object's keys in sorted order (Python's `sort_keys=True`).
pub(crate) fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), sorted(&m[k]));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// JSON with a one-space indent, like Python's `json.dump(..., indent=1)`.
#[expect(clippy::expect_used, reason = "a JSON value always serialises, and serde_json writes UTF-8")]
pub(crate) fn json_indent1(v: &Value) -> String {
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).expect("a JSON value always serialises");
    String::from_utf8(buf).expect("serde_json writes UTF-8")
}

/// Python truthiness of a JSON value (`if x:`).
pub(crate) fn truthy_json(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Python truthiness of a TOML value.
pub(crate) fn truthy_toml(v: Option<&toml::Value>) -> bool {
    match v {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(toml::Value::Integer(i)) => *i != 0,
        Some(toml::Value::Float(f)) => *f != 0.0,
        Some(toml::Value::String(s)) => !s.is_empty(),
        Some(toml::Value::Array(a)) => !a.is_empty(),
        Some(toml::Value::Table(t)) => !t.is_empty(),
        Some(toml::Value::Datetime(_)) => true,
    }
}

/// Modification time in nanoseconds since the epoch (`st_mtime_ns`).
pub(crate) fn mtime_ns(meta: &fs::Metadata) -> i64 {
    use std::time::UNIX_EPOCH;
    match meta.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i64,
            Err(e) => -(e.duration().as_nanos() as i64),
        },
        Err(_) => 0,
    }
}

/// Modification time in seconds as a float (`os.path.getmtime`).
pub(crate) fn mtime_secs(meta: &fs::Metadata) -> f64 {
    let ns = mtime_ns(meta);
    let (sec, nsec) = (ns.div_euclid(1_000_000_000), ns.rem_euclid(1_000_000_000));
    sec as f64 + nsec as f64 * 1e-9
}

/// `shlex.quote`.
pub(crate) fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// `s` as a PowerShell single-quoted string. PowerShell takes the curly quotes ‘ ’ ‚ ‛ for single
/// quotes too, so a folder named `Sam’s notes` would end the string early: each quote of any of
/// these kinds is doubled, which PowerShell reads back as that one character.
pub(crate) fn ps_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// The line that goes to a folder and runs a command there: `cd DIR && CMD` for a Unix shell;
/// on Windows `cd 'DIR'; CMD` for PowerShell (5.1 has no `&&`), which Git Bash also runs as long
/// as the folder name has no quotes.
pub(crate) fn cd_then(dir: &Path, cmd: &str) -> String {
    let dir = dir.to_string_lossy();
    if cfg!(windows) { format!("cd {}; {cmd}", ps_quote(&dir)) } else { format!("cd {} && {cmd}", shell_quote(&dir)) }
}

/// The program to start for `cmd`. On Windows a bare name is looked up on PATH with the PATHEXT
/// endings (.exe, .cmd, ...), because npm installs tools such as opencode as `opencode.cmd` and
/// `Command::new` only tries `.exe`. Elsewhere, or when nothing is found, `cmd` itself.
pub(crate) fn program(cmd: &str) -> String {
    if !cfg!(windows) || cmd.contains(['/', '\\']) || !split_ext(cmd).1.is_empty() {
        return cmd.to_string();
    }
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        for ext in exts.split(';').filter(|e| !e.is_empty()) {
            let p = dir.join(format!("{cmd}{}", ext.to_lowercase()));
            if p.is_file() {
                return p.to_string_lossy().into_owned();
            }
        }
    }
    cmd.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_like_python() {
        assert_eq!(py_splitlines("a\nb\r\nc\rd\u{2028}e\n"), vec!["a", "b", "c", "d", "e"]);
        assert_eq!(py_splitlines(""), Vec::<&str>::new());
        assert_eq!(py_splitlines("\n\n"), vec!["", ""]);
    }

    #[test]
    fn strip_includes_python_extra_spaces() {
        assert_eq!(py_strip("\u{1f} x\u{a0}"), "x");
    }

    #[test]
    fn splitext_like_python() {
        assert_eq!(split_ext("a.b.html"), ("a.b", ".html"));
        assert_eq!(split_ext(".hidden"), (".hidden", ""));
        assert_eq!(split_ext("noext"), ("noext", ""));
    }

    #[test]
    fn abspath_normalises() {
        #[cfg(unix)]
        {
            assert_eq!(abspath(Path::new("/a/./b//c/../d")), Path::new("/a/b/d"));
            assert_eq!(abspath(Path::new("/..")), Path::new("/"));
        }
        #[cfg(windows)]
        {
            assert_eq!(abspath(Path::new(r"C:\a\.\b\\c\..\d")), Path::new(r"C:\a\b\d"));
            assert_eq!(abspath(Path::new(r"C:\..")), Path::new(r"C:\"));
        }
    }

    #[test]
    fn quote_like_shlex() {
        assert_eq!(shell_quote("/work/app"), "/work/app");
        assert_eq!(shell_quote("/my dir/it's"), "'/my dir/it'\"'\"'s'");
    }

    #[test]
    fn cd_then_per_platform() {
        if cfg!(windows) {
            assert_eq!(cd_then(Path::new(r"C:\my dir\it's"), "claude"), r"cd 'C:\my dir\it''s'; claude");
        } else {
            assert_eq!(cd_then(Path::new("/my dir"), "claude"), "cd '/my dir' && claude");
        }
    }

    #[test]
    fn ps_quote_doubles_every_kind_of_single_quote() {
        assert_eq!(ps_quote(r"C:\plain"), r"'C:\plain'");
        assert_eq!(ps_quote("it's"), "'it''s'");
        // PowerShell ends a '...' string at ‘ ’ ‚ ‛ too
        assert_eq!(ps_quote("Sam\u{2019}s notes"), "'Sam\u{2019}\u{2019}s notes'");
        assert_eq!(ps_quote("\u{2018}a\u{201a}b\u{201b}"), "'\u{2018}\u{2018}a\u{201a}\u{201a}b\u{201b}\u{201b}'");
        assert_eq!(ps_quote("say \"hi\" $x"), "'say \"hi\" $x'"); // nothing else is special in '...'
    }

    #[test]
    fn program_keeps_paths_and_unix_names() {
        assert_eq!(program("/usr/bin/opencode"), "/usr/bin/opencode");
        assert_eq!(program(r"C:\tools\opencode.cmd"), r"C:\tools\opencode.cmd");
        if !cfg!(windows) {
            assert_eq!(program("opencode"), "opencode");
        }
    }

    #[test]
    fn char_slices() {
        assert_eq!(take_chars("héllo", 2), "hé");
        assert_eq!(last_chars("héllo", 4), "éllo");
    }
}
