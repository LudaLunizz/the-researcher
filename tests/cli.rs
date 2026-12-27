// SPDX-License-Identifier: MIT
//! End-to-end tests of the `researcher` binary, ported from `tests/test_researcher.py`.
//!
//! Every run sets `RESEARCHER_NO_POPUP=1` (tests must never open a window) and points all XDG
//! folders into a temporary directory (the usage log must never reach a real home).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use std::time::Instant;
use std::time::{Duration, SystemTime};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_researcher");
const SID1: &str = "11111111-1111-4111-8111-111111111111";
const SID2: &str = "22222222-2222-4222-8222-222222222222";
const SID3: &str = "33333333-3333-4333-8333-333333333333";

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// A filesystem path encoded as a TOML basic string (escapes Windows backslashes).
#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn toml_path(path: &Path) -> String {
    serde_json::to_string(&path.display().to_string()).unwrap()
}

struct Env {
    tmp: PathBuf,
    lib: PathBuf,
    conf_dir: PathBuf,
    out: PathBuf,
    data: PathBuf,
    cfg: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.tmp)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("cannot remove {}: {e}", self.tmp.display());
        }
    }
}

impl Env {
    #[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
    fn new() -> Env {
        static N: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let tmp = std::env::temp_dir().join(format!(
            "researcher-test-{}-{}-{nanos}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let lib = tmp.join("lib");
        write(&lib.join("rust/linux.html"), "<h1>Linux</h1><p>one</p><script>x()</script>");
        write(&lib.join("rust/memory-a.md"), "# A");
        write(&lib.join("rust/memory-b.txt"), "B");
        write(&lib.join("web/seo.md"), "seo");
        write(&lib.join("app/roadmap/index.html"), "<p>road</p>");
        write(&lib.join(".hidden/x.md"), "no");
        write(&lib.join("rust/notes.png"), "no");
        let conf_dir = tmp.join("conf");
        let cfg = conf_dir.join("config.toml");
        write(
            &cfg,
            &format!(
                "library = {}\ndefault_set = \"rust\"\n[aliases]\nrs = \"rust\"\n[sets.rust]\n\
                 docs = [\"rust/linux\", \"rust/memory-*\"]\n[sets.app]\ninclude = [\"rust\"]\n\
                 docs = [\"app/roadmap\", \"app/ghost\"]\n",
                toml_path(&lib)
            ),
        );
        Env { out: tmp.join("out"), data: tmp.join("data"), lib, conf_dir, cfg, tmp }
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(BIN);
        c.env("RESEARCHER_NO_POPUP", "1")
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_CONFIG_HOME", self.tmp.join("xdg-config"))
            .env("XDG_CACHE_HOME", self.tmp.join("xdg-cache"))
            .env_remove("RESEARCHER_LIBRARY")
            .env_remove("CLAUDE_CODE_SESSION_ID") // the tests may run inside Claude Code
            .env_remove("OPENCODE") // or inside opencode
            .env("TZ", "UTC"); // times are shown in local time
        c
    }

    /// (exit code, stdout) of `researcher --config CFG --out OUT ARGS...`
    fn run(&self, args: &[&str]) -> (i32, String) {
        self.run_with(args, &[])
    }

    /// `run` with extra environment variables.
    #[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
    fn run_with(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
        let mut c = self.cmd();
        c.envs(env.iter().copied());
        let o = c.arg("--config").arg(&self.cfg).arg("--out").arg(&self.out).args(args).output().unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned())
    }

    fn usage_file(&self) -> PathBuf {
        self.data.join("researcher/usage.jsonl")
    }

    #[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
    fn records(&self) -> Vec<Value> {
        read(&self.usage_file()).lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
    fn out_txts(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(&self.out)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|f| Path::new(f).extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")))
            .collect();
        v.sort();
        v
    }

    fn append_cfg(&self, text: &str) {
        write(&self.cfg, &(read(&self.cfg) + text));
    }
}

// ---------------------------------------------------------------- usage log

#[test]
fn load_logs_counts_only() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let recs = e.records();
    assert_eq!(recs.len(), 1);
    let r = &recs[0];
    assert_eq!(r["docs"], 3);
    assert_eq!(r["v"], 3);
    assert_eq!(r["fmt"], serde_json::json!({"pdf": 0, "html": 1, "md": 1, "txt": 1, "chat": 0}));
    // no [usage] before: every document counts against the format it was loaded from
    assert_eq!(r["vs_chars"], r["fmt_chars"]);
    // the loaded characters per format add up to the loaded characters
    let fc = r["fmt_chars"].as_object().unwrap();
    assert_eq!(fc.values().map(|v| v.as_u64().unwrap()).sum::<u64>(), r["chars"].as_u64().unwrap());
    assert_eq!(fc["chat"], 0);
    assert!(fc["html"].as_u64() > Some(0) && fc["md"].as_u64() > Some(0) && fc["pdf"] == 0);
    // only documents with a text copy are counted: the load converted the rust set, nothing more
    assert_eq!(r["lib_docs"], 3);
    assert_eq!(r["lib_chars"], r["chars"]);
    assert!(r["raw"].as_u64() >= r["chars"].as_u64());
    let id = r["id"].as_str().unwrap();
    assert!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_eq!(r["tk"], 2400);
}

#[test]
fn log_holds_no_names_paths_or_titles() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let raw = read(&e.usage_file()) + &read(&e.data.join("researcher/usage-id"));
    for word in ["rust", "linux", "memory", "roadmap", "seo", "ludalunizz"] {
        assert!(!raw.contains(word), "{word} in the log");
    }
    assert!(!raw.contains(&e.lib.display().to_string()));
    assert!(!raw.contains(&e.tmp.display().to_string()));
}

#[test]
fn same_install_id_every_load() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    e.run(&["--no-popup", "rs"]);
    let r = e.records();
    assert_eq!(r[0]["id"], r[1]["id"]);
}

#[test]
fn a_broken_install_id_is_replaced() {
    let e = Env::new();
    // 16 characters, but not lower-case hex: the receiver would refuse every record with it
    write(&e.data.join("researcher/usage-id"), "ABCDEF012345678Z\n");
    e.run(&["--no-popup", "rust"]);
    let id = e.records()[0]["id"].as_str().unwrap().to_string();
    assert!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{id}");
    assert_eq!(read(&e.data.join("researcher/usage-id")).trim(), id);
}

#[test]
fn log_can_be_switched_off() {
    let e = Env::new();
    e.append_cfg("\n[usage]\nlog = false\n");
    assert_eq!(e.run(&["--no-popup", "rust"]).0, 0);
    assert!(!e.usage_file().exists());
    assert!(!e.data.join("researcher/usage-id").exists());
}

#[test]
fn setup_sync_list_and_nothing_loaded_do_not_log() {
    let e = Env::new();
    e.run(&["--sync"]);
    e.run(&["--list"]);
    e.run(&["--no-popup", "newproj"]); // custom set, nothing chosen
    assert!(!e.usage_file().exists());
}

#[test]
fn unwritable_log_does_not_break_a_load() {
    let e = Env::new();
    write(&e.data.join("researcher"), "a file where the folder should be");
    assert_eq!(e.run(&["--no-popup", "rust"]).0, 0);
}

#[test]
fn usage_report_and_export() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let (code, out) = e.run(&["--usage"]);
    assert_eq!(code, 0);
    assert!(out.contains("1 loads"), "{out}");
    assert!(out.contains("squeezed away"));
    let dst = e.tmp.join("export.json");
    let (_, out) = e.run(&["--usage-export", dst.to_str().unwrap()]);
    assert!(out.contains("Nothing was sent"));
    let data: Value = serde_json::from_str(&read(&dst)).unwrap();
    assert_eq!(data["schema"], 1);
    assert_eq!(data["loads"].as_array().unwrap().len(), 1);
}

#[test]
fn usage_with_no_log() {
    let e = Env::new();
    assert!(e.run(&["--usage"]).1.contains("no usage recorded yet"));
}

#[test]
fn bad_usage_lines_skipped() {
    let e = Env::new();
    write(&e.usage_file(), "not json\n{\"v\": 99}\n{\"v\": 1, \"docs\": 1, \"day\": \"2026-11-16\"}\n");
    assert!(e.run(&["--usage"]).1.contains("1 loads on 1 days"));
}

// ---------------------------------------------------------------- sharing (opt-in sending)

/// A one-off local receiver: answers each request with the next (status, body) and hands the
/// request bodies back. Tests never reach the real receiver.
#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn receiver(replies: Vec<(u16, &'static str)>) -> (String, std::sync::mpsc::Receiver<Value>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/usage", listener.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let Ok((mut s, _)) = listener.accept() else { return };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut len = 0;
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
            }
            let mut buf = vec![0; len];
            r.read_exact(&mut buf).unwrap();
            let _ = tx.send(serde_json::from_slice(&buf).unwrap_or(Value::Null));
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(reply.as_bytes()).unwrap();
        }
    });
    (url, rx)
}

const REC: &str = r#"{"chars":5,"day":"2026-11-16","docs":1,"fmt":{"html":0,"md":1,"pdf":0,"txt":0},"id":"0123456789abcdef","lib_chars":9,"lib_docs":2,"raw":5,"src_bytes":5,"tk":2400,"v":1}"#;

impl Env {
    fn share_on(&self, url: &str) {
        self.append_cfg(&format!("\n[usage]\nshare = true\nurl = \"{url}\"\n"));
    }

    fn log_lines(&self, n: usize) {
        write(&self.usage_file(), &format!("{REC}\n").repeat(n));
    }

    fn sent_marker(&self) -> Option<String> {
        fs::read_to_string(self.data.join("researcher/usage-sent")).ok()
    }
}

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn seqs(body: &Value) -> Vec<u64> {
    body["loads"].as_array().unwrap().iter().map(|r| r["seq"].as_u64().unwrap()).collect()
}

#[test]
fn nothing_is_sent_until_the_user_says_yes() {
    let e = Env::new();
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0);
    assert!(out.trim_end().ends_with("USAGE SHARING: not decided (researcher --usage-share on|off)"), "{out}");
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 9, "{out}");
    assert!(out.contains("not decided; nothing sent"), "{out}");
    assert!(e.run(&["--usage"]).1.contains("sharing: not decided, nothing is sent"));
    assert!(e.sent_marker().is_none());

    e.run(&["--usage-share", "off"]);
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0);
    assert!(!out.contains("USAGE SHARING"), "{out}");
    assert_eq!(e.run(&["--usage-send"]).0, 9);
}

#[test]
fn usage_share_writes_one_line_and_keeps_the_rest() {
    let e = Env::new();
    e.append_cfg("# my note\n[usage] # counts\nlog = true\n[sets.web]\ndocs = [\"web/*\"]\n");
    let (code, out) = e.run(&["--usage-share", "on"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("USAGE SHARING: on"), "{out}");
    assert!(out.contains("at most once a day"), "{out}");
    let body = read(&e.cfg);
    assert!(body.contains("# my note\n[usage] # counts\nshare = true\nlog = true\n[sets.web]"), "{body}");
    e.run(&["--usage-share", "off"]);
    let body = read(&e.cfg);
    assert_eq!(body.matches("share =").count(), 1, "{body}");
    assert!(body.contains("share = false\nlog = true\n"), "{body}");
    assert_eq!(e.run(&["--list"]).0, 0); // the config still reads, sets and all

    let fresh = e.tmp.join("none/config.toml");
    let o = e.cmd().arg("--config").arg(&fresh).args(["--usage-share", "on"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(read(&fresh), "[usage]\nshare = true\n");
}

#[test]
fn usage_settings_given_together_are_all_saved() {
    let e = Env::new();
    let (code, out) = e.run(&["--usage-share", "off", "--usage-before", "pdf"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("USAGE SHARING: off") && out.contains("USAGE BEFORE: pdf"), "{out}");
    let body = read(&e.cfg);
    assert!(body.contains("share = false") && body.contains("before = \"pdf\""), "{body}");
    // the new setting counts for a send in the same command
    e.run(&["--no-popup", "rust"]);
    let (code, out) = e.run(&["--usage-share", "on", "--usage-send", "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("USAGE SHARING: on") && out.contains("(sharing: on)"), "{out}");
}

#[test]
fn sync_does_not_mix_with_context_or_profile() {
    let e = Env::new();
    assert_eq!(e.run(&["--sync", "--context"]).0, 2);
    assert_eq!(e.run(&["--sync", "--profile", "x"]).0, 2);
}

#[test]
fn dry_run_prints_the_exact_request_and_sends_nothing() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    e.run(&["--no-popup", "rust"]); // the same load twice: two records with their own seq
    let (code, out) = e.run(&["--usage-send", "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    let (first, json) = out.split_once('\n').unwrap();
    assert!(first.starts_with("DRY RUN: 2 records would be sent to https://"), "{first}");
    assert!(first.contains("(sharing: not decided); nothing was sent"), "{first}");
    let body: Value = serde_json::from_str(json).unwrap();
    assert_eq!(body["schema"], 2);
    assert_eq!(seqs(&body), [1, 2]);
    let mut a = body["loads"][0].clone();
    a["seq"] = Value::Null;
    let mut b = body["loads"][1].clone();
    b["seq"] = Value::Null;
    assert_eq!(a, b);
    assert!(e.sent_marker().is_none());
}

#[test]
fn send_posts_only_what_is_new() {
    let e = Env::new();
    let ok = r#"{"ok":true,"received":3,"new":3}"#;
    let (url, got) = receiver(vec![(200, ok), (200, r#"{"ok":true,"received":1,"new":1}"#)]);
    e.share_on(&url);
    e.log_lines(3);
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with(&format!("SENT: 3 records to {url} (3 new there)")), "{out}");
    let body = got.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(body["schema"], 2);
    assert_eq!(seqs(&body), [1, 2, 3]);
    assert_eq!(e.sent_marker().as_deref(), Some("3\n"));

    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!((code, out.trim()), (0, "NOTHING TO SEND: every usage record was sent already"));
    write(&e.usage_file(), &(read(&e.usage_file()) + "not json\n" + REC + "\n"));
    assert!(e.run(&["--usage"]).1.contains("sharing: on (once a day), 1 records waiting"));
    assert_eq!(e.run(&["--usage-send"]).0, 0);
    assert_eq!(seqs(&got.recv_timeout(Duration::from_secs(5)).unwrap()), [5]);
    assert_eq!(e.sent_marker().as_deref(), Some("5\n"));
}

#[test]
fn a_refused_record_is_skipped_not_stuck() {
    let e = Env::new();
    let (url, got) = receiver(vec![
        (400, r#"{"ok":false,"error":"record 1: bad day"}"#),
        (200, r#"{"ok":true,"received":2,"new":2}"#),
    ]);
    e.share_on(&url);
    e.log_lines(3);
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("SENT: 2 records") && out.contains("1 refused by the receiver and skipped"), "{out}");
    assert_eq!(seqs(&got.recv_timeout(Duration::from_secs(5)).unwrap()), [1, 2, 3]);
    assert_eq!(seqs(&got.recv_timeout(Duration::from_secs(5)).unwrap()), [1, 3]);
    assert_eq!(e.sent_marker().as_deref(), Some("3\n"));
}

#[test]
fn a_failed_batch_counts_its_refused_records_as_queued() {
    let e = Env::new();
    let (url, _got) = receiver(vec![(400, r#"{"ok":false,"error":"record 1: bad day"}"#), (500, "oops")]);
    e.share_on(&url);
    e.log_lines(3);
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 1, "{out}");
    // the batch never went through, so all three are sent again next time
    assert!(out.contains("0 records sent before that, 3 stay queued"), "{out}");
    assert!(e.sent_marker().is_none());
}

#[test]
fn a_failed_send_keeps_the_queue() {
    let e = Env::new();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    e.share_on(&format!("http://127.0.0.1:{port}/v1/usage")); // nothing listens there
    e.log_lines(2);
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("SEND FAILED: ") && out.contains("0 records sent before that, 2 stay queued"), "{out}");
    assert!(e.sent_marker().is_none());

    let (url, _got) = receiver(vec![(500, "oops")]);
    write(
        &e.cfg,
        &read(&e.cfg)
            .replace(&format!("127.0.0.1:{port}"), url.trim_start_matches("http://").trim_end_matches("/v1/usage")),
    );
    let (code, out) = e.run(&["--usage-send"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("HTTP 500: oops"), "{out}");
    assert!(e.sent_marker().is_none());
}

#[test]
fn a_cut_log_starts_counting_again() {
    let e = Env::new();
    e.log_lines(2);
    write(&e.data.join("researcher/usage-sent"), "10\n");
    let (_, out) = e.run(&["--usage-send", "--dry-run"]);
    assert!(out.starts_with("DRY RUN: 2 records"), "{out}");
}

#[test]
fn a_deleted_log_goes_on_after_the_last_record_sent() {
    let e = Env::new();
    // 3 records were sent, then usage.jsonl was deleted by hand
    write(&e.data.join("researcher/usage-sent"), "3\n");
    for _ in 0..3 {
        assert_eq!(e.run(&["--no-popup", "rust"]).0, 0);
    }
    assert_eq!(e.records().len(), 3);
    // all three new loads wait, numbered after the sent ones (were seq 1-3: taken for sent)
    let (_, out) = e.run(&["--usage-send", "--dry-run"]);
    assert!(out.starts_with("DRY RUN: 3 records"), "{out}");
    let body: Value = serde_json::from_str(&out[out.find('{').unwrap()..]).unwrap();
    assert_eq!(seqs(&body), [4, 5, 6]);
}

#[test]
fn a_big_log_is_rotated_and_seq_keeps_counting() {
    let e = Env::new();
    e.log_lines(12_500); // about 2.1 MB (169 bytes a line)
    e.run(&["--no-popup", "rust"]); // sharing is not decided: nothing is waiting to be sent
    assert_eq!(read(&e.data.join("researcher/usage.jsonl.1")).lines().count(), 12_500);
    assert_eq!(e.records().len(), 1);
    assert_eq!(read(&e.data.join("researcher/usage-base")).trim(), "12500");
    // the totals still cover both logs
    let (_, out) = e.run(&["--usage"]);
    assert!(out.contains("12501 loads"), "{out}");
}

#[test]
fn a_big_log_with_unsent_records_stays_when_sharing_is_on() {
    let e = Env::new();
    e.share_on("http://127.0.0.1:9/v1/usage"); // nothing listens there: the background send fails
    e.log_lines(12_500);
    write(&e.data.join("researcher/usage-sent"), "10\n");
    e.run(&["--no-popup", "rust"]);
    assert!(!e.data.join("researcher/usage.jsonl.1").exists());
    assert_eq!(e.records().len(), 12_501);
}

#[test]
fn a_big_log_that_was_sent_is_rotated_and_the_next_seq_follows() {
    let e = Env::new();
    e.share_on("http://127.0.0.1:9/v1/usage");
    e.log_lines(12_500);
    write(&e.data.join("researcher/usage-sent"), "12500\n");
    e.run(&["--no-popup", "rust"]);
    assert!(e.data.join("researcher/usage.jsonl.1").exists());
    let (_, out) = e.run(&["--usage-send", "--dry-run"]);
    assert!(out.contains("\"seq\": 12501") || out.contains("\"seq\":12501"), "{out}");
}

#[test]
fn a_load_sends_in_the_background_when_sharing_is_on() {
    let e = Env::new();
    let (url, got) = receiver(vec![(200, r#"{"ok":true,"received":1,"new":1}"#)]);
    e.share_on(&url);
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0);
    assert!(!out.contains("USAGE SHARING"), "{out}");
    let body = got.recv_timeout(Duration::from_secs(20)).expect("the background send arrives");
    assert_eq!(seqs(&body), [1]);
    assert_eq!(body["loads"][0]["docs"], 3);
}

#[test]
fn the_background_send_runs_once_a_day_by_default() {
    let e = Env::new();
    let (url, got) = receiver(vec![(200, r#"{"ok":true,"received":1,"new":1}"#); 2]);
    e.share_on(&url);
    e.run(&["--no-popup", "rust"]);
    got.recv_timeout(Duration::from_secs(20)).expect("the first load sends");
    let stamp = e.data.join("researcher/usage-last-send");
    for _ in 0..200 {
        if stamp.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(stamp.exists(), "a send that went through starts the clock");
    e.run(&["--no-popup", "rust"]);
    assert!(got.recv_timeout(Duration::from_secs(3)).is_err(), "a second load the same day sends nothing");
    assert!(e.run(&["--usage"]).1.contains("sharing: on (once a day), 1 records waiting"));
    // a day later the next load sends both
    write(&stamp, "1000\n");
    e.run(&["--no-popup", "rust"]);
    let body = got.recv_timeout(Duration::from_secs(20)).expect("the send a day later arrives");
    assert_eq!(seqs(&body), [2, 3]);
}

#[test]
fn every_change_sends_after_each_load() {
    let e = Env::new();
    let (url, got) = receiver(vec![(200, r#"{"ok":true,"received":1,"new":1}"#); 2]);
    e.share_on(&url);
    e.append_cfg("every = \"change\"\n");
    e.run(&["--no-popup", "rust"]);
    assert_eq!(seqs(&got.recv_timeout(Duration::from_secs(20)).expect("first send")), [1]);
    let stamp = e.data.join("researcher/usage-last-send");
    for _ in 0..200 {
        if stamp.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    e.run(&["--no-popup", "rust"]);
    assert_eq!(seqs(&got.recv_timeout(Duration::from_secs(20)).expect("second send, same day")), [2]);
    assert!(e.run(&["--usage"]).1.contains("sharing: on (after every load)"));
}

// ---------------------------------------------------------------- library, sets, main flow

#[test]
fn scan_ids_and_hidden_and_other_files() {
    let e = Env::new();
    let (code, out) = e.run(&["--sync"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("text copy: 5 of 5 docs"), "{out}");
    assert_eq!(
        e.out_txts(),
        ["app - roadmap.txt", "rust - linux.txt", "rust - memory-a.txt", "rust - memory-b.txt", "web - seo.txt"]
    );
}

#[test]
fn prune_removes_copies_whose_source_is_gone() {
    let e = Env::new();
    e.run(&["--sync"]);
    fs::remove_file(e.lib.join("web/seo.md")).unwrap();
    let (code, out) = e.run(&["--sync"]);
    assert_eq!(code, 0, "{out}");
    assert!(e.out.join("web - seo.txt").exists(), "a plain --sync keeps the copy");
    let (code, out) = e.run(&["--sync", "--prune"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("pruned 1 text copies"), "{out}");
    assert!(!e.out.join("web - seo.txt").exists());
    assert!(e.out.join("rust - memory-a.txt").exists());
    let index: Value = serde_json::from_str(&read(&e.out.join(".index.json"))).unwrap();
    assert!(index.get("web/seo").is_none() && index.get("rust/memory-a").is_some());
    let (code, out) = e.run(&["--sync", "--prune"]);
    assert!(code == 0 && out.contains("pruned 0 text copies"), "{out}");
    assert_eq!(e.run(&["--prune"]).0, 2, "--prune needs --sync");
}

#[test]
fn exclude_globs() {
    let e = Env::new();
    e.append_cfg(""); // keep the file, add exclude at the top
    write(&e.cfg, &format!("exclude = [\"web/*\", \"app/*\"]\n{}", read(&e.cfg)));
    let (_, out) = e.run(&["--sync"]);
    assert!(out.contains("text copy: 3 of 3 docs"), "{out}");
}

#[test]
fn load_counts_against_the_format_read_before() {
    let e = Env::new();
    write(&e.lib.join("rust/linux.pdf"), "%PDF"); // the HTML report also exists as PDF
    write(&e.lib.join("rust/memory-a.pdf"), "%PDF"); // and the markdown one
    let (code, out) = e.run(&["--usage-before", "pdf"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("USAGE BEFORE: pdf"), "{out}");
    assert!(read(&e.cfg).contains("[usage]\nbefore = \"pdf\"\n"), "{}", read(&e.cfg));
    e.run(&["--no-popup", "rust"]);
    let r = &e.records()[0];
    let (fc, vs) = (&r["fmt_chars"], &r["vs_chars"]);
    assert_eq!(vs["pdf"].as_u64().unwrap(), fc["html"].as_u64().unwrap() + fc["md"].as_u64().unwrap());
    assert_eq!(vs["html"], 0);
    assert_eq!(vs["md"], 0);
    assert_eq!(vs["txt"], fc["txt"]); // memory-b has no PDF: the one copy it has
    // set back: the loaded formats again; the line is replaced, not added
    e.run(&["--usage-before", "none"]);
    assert_eq!(read(&e.cfg).matches("before =").count(), 1);
    e.run(&["--no-popup", "rust"]);
    let r = &e.records()[1];
    assert_eq!(r["vs_chars"], r["fmt_chars"]);
    let (code, _) = e.run(&["--usage-before", "md"]);
    assert_ne!(code, 0);
}

#[test]
fn html_preferred_over_pdf() {
    let e = Env::new();
    write(&e.lib.join("web/seo.html"), "<p>h</p>");
    write(&e.lib.join("web/seo.pdf"), "%PDF");
    e.run(&["--sync"]);
    assert!(
        read(&e.out.join("web - seo.txt"))
            .starts_with(&format!("SOURCE: {}", e.lib.join("web").join("seo.html").display()))
    );
}

/// A small valid PDF with one line of text (Helvetica), xref offsets computed.
fn tiny_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes(),
    );
    out
}

#[test]
fn builtin_pdf_reader() {
    // the reader used when pdftotext is not installed (always on Windows)
    let e = Env::new();
    fs::write(e.lib.join("rust/paper.pdf"), tiny_pdf("Borrow checker notes")).unwrap();
    write(&e.lib.join("rust/broken.pdf"), "%PDF-1.4 not really");
    e.append_cfg("[sets.pdf]\ndocs = [\"rust/paper\", \"rust/broken\"]\n");
    let (code, out) = e.run_with(&["--no-popup", "pdf"], &[("RESEARCHER_PDF_READER", "builtin")]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 1 docs"), "{out}");
    assert!(read(&e.out.join("rust - paper.txt")).contains("Borrow checker notes"));
    let bad = out.lines().find(|l| l.starts_with("UNREADABLE")).unwrap_or_else(|| panic!("{out}"));
    assert!(bad.contains("broken.pdf") && bad.contains("built-in PDF reader failed"), "{bad}");
}

#[test]
fn pdf_text_flag_reports_errors() {
    let e = Env::new();
    let good = e.tmp.join("good.pdf");
    fs::write(&good, tiny_pdf("Hello PDF")).unwrap();
    let o = e.cmd().arg("--pdf-text").arg(&good).output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("Hello PDF"));
    let o = e.cmd().arg("--pdf-text").arg(e.tmp.join("missing.pdf")).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_ne!(o.stderr, [] as [u8; 0]);
}

#[test]
fn no_popup_first_use_loads_everything_in_set() {
    let e = Env::new();
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 3 docs"), "{out}");
    // only the set is converted: the usage log never converts the rest of the library to size it
    assert_eq!(e.out_txts(), ["rust - linux.txt", "rust - memory-a.txt", "rust - memory-b.txt"]);
    let body = read(&e.out.join("rust - linux.txt"));
    assert!(body.contains("Linux"));
    assert!(!body.contains("x()"));
}

#[test]
fn printed_paths_are_the_copies() {
    let e = Env::new();
    let (_, out) = e.run(&["--no-popup", "rust"]);
    let paths: Vec<&str> = out.lines().filter_map(|l| l.split_once(" chars  ").map(|(_, p)| p)).collect();
    assert_eq!(paths.len(), 3);
    for p in paths {
        assert!(Path::new(p).is_file(), "{p}");
    }
}

#[test]
fn alias_and_default_set() {
    let e = Env::new();
    assert_eq!(e.run(&["--no-popup", "rs"]).0, 0);
    assert_eq!(e.run(&["--no-popup"]).0, 0);
}

#[test]
fn missing_doc_reported() {
    let e = Env::new();
    let (code, out) = e.run(&["--no-popup", "app"]);
    assert_eq!(code, 0);
    assert!(out.contains("MISSING  app/ghost"), "{out}");
    assert!(out.contains("total: 4 docs"), "{out}");
}

#[test]
fn env_switch_blocks_popup() {
    let e = Env::new();
    let (code, out) = e.run(&["rust"]); // no --no-popup flag, env switch only
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("NO POPUP ("));
}

#[test]
fn custom_without_choice_loads_nothing() {
    let e = Env::new();
    let (code, out) = e.run(&["--no-popup", "newproj"]);
    assert_eq!(code, 5);
    assert!(out.contains("nothing loaded"));
}

#[test]
fn custom_set_with_saved_choice() {
    let e = Env::new();
    write(
        &e.conf_dir.join("choices.json"),
        r#"{"side": {"custom": true, "selected": ["web/seo"], "known": ["app/roadmap", "rust/linux", "rust/memory-a", "rust/memory-b"]}}"#,
    );
    let (code, out) = e.run(&["--no-popup", "side"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 1 docs"), "{out}"); // web/seo is NEW but was chosen before
    let (_, out) = e.run(&["--list"]);
    assert!(out.contains("(custom, saved default 1)"), "{out}");
}

#[test]
fn defined_set_new_docs_ticked() {
    let e = Env::new();
    write(
        &e.conf_dir.join("choices.json"),
        r#"{"rust": {"selected": ["rust/linux"], "known": ["rust/linux", "rust/memory-a"]}}"#,
    );
    let (_, out) = e.run(&["--no-popup", "rust"]);
    assert!(out.contains("total: 2 docs"), "{out}");
    assert!(out.contains("left out by choice (1): rust/memory-a"), "{out}");
}

#[test]
fn unknown_set_exit_10() {
    let e = Env::new();
    assert_eq!(e.run(&["--no-popup", "Not A Name!"]).0, 10);
}

#[test]
fn no_library() {
    let e = Env::new();
    write(&e.cfg, "");
    let (code, out) = e.run(&["--no-popup", "x"]);
    assert_eq!(code, 6);
    assert!(out.contains("NO LIBRARY"));
}

#[test]
fn bad_toml() {
    let e = Env::new();
    write(&e.cfg, "library = [");
    let (code, out) = e.run(&["--no-popup", "x"]);
    assert_eq!(code, 6);
    assert!(out.contains("CONFIG ERROR"));
}

#[test]
fn include_loop_is_a_config_error() {
    let e = Env::new();
    e.append_cfg("[sets.a]\ninclude = [\"b\"]\n[sets.b]\ninclude = [\"a\"]\n");
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 6);
    assert!(out.contains("loop"), "{out}");
}

#[test]
fn text_copies_persist_and_foreign_files_kept() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let keep = e.out.join("mine.txt");
    write(&keep, "mine");
    write(&e.cfg, &read(&e.cfg).replace(r#"docs = ["rust/linux", "rust/memory-*"]"#, r#"docs = ["rust/linux"]"#));
    let (_, out) = e.run(&["--no-popup", "rust"]);
    assert!(out.contains("total: 1 docs"), "{out}");
    let files = e.out_txts();
    assert!(files.contains(&"mine.txt".to_string()));
    assert!(files.contains(&"rust - memory-a.txt".to_string())); // not loaded this time, but kept
    assert_eq!(read(&keep), "mine");
}

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn snapshot(dir: &Path) -> Vec<(PathBuf, String, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), read(&p), fs::metadata(&p).unwrap().modified().unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn library_is_never_changed() {
    let e = Env::new();
    let before = snapshot(&e.lib);
    e.run(&["--no-popup", "rust"]);
    e.run(&["--sync"]);
    assert_eq!(before, snapshot(&e.lib));
}

#[test]
fn copy_reused_until_source_changes() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let copy = e.out.join("rust - memory-a.txt");
    let head = read(&copy).lines().next().unwrap().to_string(); // the SOURCE line must stay
    write(&copy, &format!("{head}\n\nEDITED COPY\n")); // an unchanged source must not be converted again
    e.run(&["--no-popup", "rust"]);
    assert!(read(&copy).contains("EDITED COPY"));
    std::thread::sleep(Duration::from_millis(20));
    write(&e.lib.join("rust/memory-a.md"), "# A changed");
    e.run(&["--no-popup", "rust"]);
    assert!(read(&copy).contains("A changed"));
    assert!(!read(&copy).contains("EDITED"));
}

#[test]
fn copy_remade_when_converter_version_changes() {
    let e = Env::new();
    e.run(&["--no-popup", "rust"]);
    let copy = e.out.join("rust - memory-a.txt");
    write(&copy, "SOURCE: x\n\nOLD FORMAT\n");
    let idx = e.out.join(".index.json");
    let mut index: Value = serde_json::from_str(&read(&idx)).unwrap();
    index["rust/memory-a"]["v"] = Value::from(1); // a copy made by an older converter
    write(&idx, &index.to_string());
    e.run(&["--no-popup", "rust"]);
    assert!(!read(&copy).contains("OLD FORMAT"));
}

#[test]
fn text_dir_in_config() {
    let e = Env::new();
    let elsewhere = e.tmp.join("mytext");
    write(&e.cfg, &format!("text_dir = {}\n{}", toml_path(&elsewhere), read(&e.cfg)));
    let o = e.cmd().arg("--config").arg(&e.cfg).args(["--no-popup", "rust"]).output().unwrap();
    assert!(o.status.success());
    assert!(elsewhere.join("rust - linux.txt").is_file());
}

#[test]
fn saved_default_respected() {
    let e = Env::new();
    write(
        &e.conf_dir.join("choices.json"),
        r#"{"rust": {"selected": ["rust/linux"], "known": ["rust/linux", "rust/memory-a", "rust/memory-b"]}}"#,
    );
    let (_, out) = e.run(&["--no-popup", "rust"]);
    assert!(out.contains("total: 1 docs"), "{out}");
    assert!(out.contains("left out by choice (2)"), "{out}");
}

#[test]
fn long_left_out_list_is_only_counted() {
    let e = Env::new();
    for i in 0..25 {
        write(&e.lib.join(format!("many/d{i:02}.md")), &format!("doc {i}"));
    }
    write(&e.conf_dir.join("choices.json"), r#"{"mine": {"selected": ["web/seo"], "known": [], "custom": true}}"#);
    let (code, out) = e.run(&["--no-popup", "mine"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("left out by choice (29): not named (more than 20)"), "{out}");
    assert!(!out.contains("many/d00"), "{out}");
}

#[test]
fn set_names_keep_their_case() {
    let e = Env::new();
    let cfg = read(&e.cfg);
    write(&e.cfg, &format!("{cfg}[sets.MyRust]\ndocs = [\"rust/linux\"]\n"));
    let (code, out) = e.run(&["--no-popup", "MyRust"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 1 docs"), "{out}");
}

#[test]
fn extra_doc_from_library_is_loaded_with_saved_preset() {
    let e = Env::new();
    write(
        &e.conf_dir.join("choices.json"),
        r#"{"rust": {"selected": ["rust/linux", "web/seo"], "known": ["rust/linux", "rust/memory-a", "rust/memory-b"]}}"#,
    );
    let (_, out) = e.run(&["--no-popup", "rust"]);
    assert!(out.contains("total: 2 docs"), "{out}");
    assert!(out.contains("web - seo.txt"), "{out}");
}

#[test]
fn setup_saves_defaults_and_loads_nothing() {
    let e = Env::new();
    let (code, out) = e.run(&["--no-popup", "--setup", "rust"]);
    assert_eq!(code, 0);
    assert!(out.contains("SAVED default for rust: 3 of 3 docs"), "{out}");
    assert!(out.contains("setup only: nothing loaded"));
    let saved: Value = serde_json::from_str(&read(&e.conf_dir.join("choices.json"))).unwrap();
    assert_eq!(saved["rust"]["selected"].as_array().unwrap().len(), 3);
    assert!(!e.usage_file().exists());
}

#[test]
fn text_folder_inside_the_library_is_refused() {
    let e = Env::new();
    let o = e.cmd().arg("--config").arg(&e.cfg).arg("--out").arg(&e.lib).arg("--sync").output().unwrap();
    assert_eq!(o.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&o.stdout).contains("is inside the library"));
    assert_eq!(read(&e.lib.join("rust/memory-b.txt")), "B"); // the user's own file is untouched
}

#[test]
fn unreadable_choices_are_kept_aside_not_wiped() {
    let e = Env::new();
    write(&e.conf_dir.join("choices.json"), "{bad");
    assert_eq!(e.run(&["--setup", "rust"]).0, 0);
    assert_eq!(read(&e.conf_dir.join("choices.json.bad")), "{bad");
    assert!(read(&e.conf_dir.join("choices.json")).contains("\"rust\""));
}

#[test]
fn a_file_of_the_user_in_the_text_folder_is_never_written_over() {
    let e = Env::new();
    write(&e.out.join("rust - memory-a.txt"), "PRECIOUS USER FILE");
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(read(&e.out.join("rust - memory-a.txt")), "PRECIOUS USER FILE");
    // the copy went under its other name and loads
    assert!(out.contains("rust - memory-a (") && !out.contains("UNREADABLE"), "{out}");
}

#[test]
fn a_copy_that_could_not_be_written_is_tried_again() {
    let e = Env::new();
    // folders where both names of the copy go: this run can not write it (the index it can)
    let blocks = [e.out.join("rust - memory-a.txt"), e.out.join("rust - memory-a (50dafb79).txt")];
    for b in &blocks {
        fs::create_dir_all(b).unwrap();
    }
    let (_, out) = e.run(&["--no-popup", "rust"]);
    assert!(out.contains("UNREADABLE"), "{out}");
    for b in &blocks {
        fs::remove_dir(b).unwrap();
    }
    // the document itself was fine: the next run makes the copy
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("UNREADABLE"), "{out}");
}

#[cfg(unix)]
#[test]
fn a_new_text_folder_inside_a_symlinked_library_is_refused() {
    let e = Env::new();
    let link = e.tmp.join("liblink");
    std::os::unix::fs::symlink(&e.lib, &link).unwrap();
    let out = link.join("copies");
    let o = e.cmd().arg("--config").arg(&e.cfg).arg("--out").arg(&out).arg("--sync").output().unwrap();
    assert_eq!(o.status.code(), Some(6));
    assert!(!e.lib.join("copies").exists());
}

#[cfg(unix)]
#[test]
fn choices_that_cannot_be_read_are_kept_aside() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let p = e.conf_dir.join("choices.json");
    write(&p, r#"{"mine": {"selected": []}}"#);
    fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&p).is_ok() {
        // lint-allow(test-cannot-fail): root reads a mode 000 file, so the premise cannot be set up there
        return;
    }
    assert_eq!(e.run(&["--no-popup", "--setup", "rust"]).0, 0);
    let bad = e.conf_dir.join("choices.json.bad");
    fs::set_permissions(&bad, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(read(&bad).contains("mine"));
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_stays_a_link() {
    let e = Env::new();
    let real = e.tmp.join("dotfiles/config.toml");
    write(&real, &read(&e.cfg));
    fs::remove_file(&e.cfg).unwrap();
    std::os::unix::fs::symlink(&real, &e.cfg).unwrap();
    assert_eq!(e.run(&["--usage-share", "off"]).0, 0);
    assert!(fs::symlink_metadata(&e.cfg).unwrap().file_type().is_symlink());
    assert!(read(&real).contains("share = false"));
}

#[test]
fn list() {
    let e = Env::new();
    let (code, out) = e.run(&["--list"]);
    assert_eq!(code, 0);
    assert!(out.contains("library:"));
    assert!(out.contains("rust"));
    assert!(out.contains("all"));
    assert!(out.contains("aliases: rs=rust"));
}

#[test]
fn init() {
    let e = Env::new();
    fs::remove_file(&e.cfg).unwrap();
    let lib = e.lib.display().to_string();
    let o = e.cmd().arg("--config").arg(&e.cfg).args(["--init", &lib]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let cfg: toml::Table = read(&e.cfg).parse().unwrap();
    assert_eq!(cfg["library"].as_str(), Some(lib.as_str()));
    let o = e.cmd().arg("--config").arg(&e.cfg).args(["--init", &lib]).output().unwrap();
    assert_eq!(o.status.code(), Some(6)); // no overwrite: a config problem
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("CONFIG ERROR: "));
}

#[test]
fn init_writes_a_config_that_reads_back_for_any_folder_name() {
    // full folders: a relative one is made full (on Unix `C:\...` is a relative name too)
    for lib in ["/tmp/a\nb", "/tmp/tab\there", "/tmp/C:\\Users\\me\\\"research\"", "/tmp/it's"] {
        let e = Env::new();
        fs::remove_file(&e.cfg).unwrap();
        let o = e.cmd().arg("--config").arg(&e.cfg).args(["--init", lib]).output().unwrap();
        assert_eq!(o.status.code(), Some(0), "{lib:?}: {}", String::from_utf8_lossy(&o.stdout));
        let cfg: toml::Table = read(&e.cfg).parse().unwrap();
        assert_eq!(cfg["library"].as_str(), Some(lib));
    }
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The manual says which version it describes; a release bumps Cargo.toml, and this fails until
/// the manual's "Version X.Y.Z." line follows.
#[test]
fn manual_version_matches_cargo_toml() {
    let want = format!("Version {}.", env!("CARGO_PKG_VERSION"));
    let manual = read(&repo().join("docs/MANUAL.md"));
    assert!(manual.lines().any(|l| l.starts_with(&want)), "docs/MANUAL.md needs a line starting {want:?}");
}

#[cfg(unix)]
#[test]
fn a_closed_output_pipe_ends_quietly() {
    let s = sessions_env();
    // a pipe whose reading end is already gone, like `| head` that has read enough
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    let out =
        s.e.cmd()
            .arg("--config")
            .arg(&s.e.cfg)
            .arg("--out")
            .arg(&s.e.out)
            .arg("--sessions")
            .stdout(w)
            .stderr(std::process::Stdio::piped())
            .output()
            .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "{err}");
    assert_eq!(out.status.code(), Some(141), "{err}");
}

#[test]
fn example_library_loads() {
    let e = Env::new();
    let lib = repo().join("examples/library");
    let (code, out) = e.run(&["--library", lib.to_str().unwrap(), "--no-popup", "all"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 8 docs"), "{out}");
}

#[test]
fn example_config_parses() {
    let cfg: toml::Table = read(&repo().join("examples/config.toml")).parse().unwrap();
    assert!(cfg["sets"].as_table().unwrap().contains_key("myapp"));
}

// ---------------------------------------------------------------- sessions

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn jl(path: &Path, entries: &[Value], age_secs: u64) {
    let body: Vec<String> = entries.iter().map(Value::to_string).collect();
    write(path, &(body.join("\n") + "\nnot json\n"));
    let t = SystemTime::now() - Duration::from_secs(age_secs);
    fs::File::options().write(true).open(path).unwrap().set_modified(t).unwrap();
}

fn user(text: &str) -> Value {
    serde_json::json!({"type": "user", "timestamp": "2026-11-16T10:00:00Z", "cwd": "/work/app",
                       "message": {"role": "user", "content": text}})
}

fn assistant(text: &str) -> Value {
    serde_json::json!({"type": "assistant", "timestamp": "2026-11-16T10:01:00Z",
        "message": {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "hmm"}, {"type": "text", "text": text},
            {"type": "tool_use", "name": "Bash", "input": {"command": "secret-tool-call"}}]}})
}

struct Sess {
    e: Env,
    proj: PathBuf,
    reg: PathBuf,
}

fn sessions_env() -> Sess {
    let e = Env::new();
    let proj = e.tmp.join("projects");
    e.append_cfg(&format!("\n[sessions]\nenabled = true\nprojects_dir = {}\n", toml_path(&proj)));
    let d = proj.join("-work-app");
    let mut meta = user("<system-reminder>ignore me</system-reminder>");
    meta["isMeta"] = Value::Bool(true);
    jl(
        &d.join(format!("{SID1}.jsonl")),
        &[
            serde_json::json!({"type": "file-history-snapshot"}),
            meta,
            user("<command-message>x</command-message>"),
            user("Fix the popup crash on   start-up"),
            assistant("Found it, the timeout was wrong."),
            serde_json::json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "TOOLOUT"}]}}),
        ],
        3600,
    );
    jl(
        &d.join(format!("{SID2}.jsonl")),
        &[user("Second one"), serde_json::json!({"type": "ai-title", "aiTitle": "Nice title"})],
        3600,
    );
    jl(&d.join(format!("{SID3}.jsonl")), &[user("Still open")], 5); // modified just now
    jl(&d.join("agent-abc.jsonl"), &[user("not a session id")], 3600);
    let reg = e.conf_dir.join("sessions.json");
    Sess { e, proj, reg }
}

#[test]
fn sessions_off_by_default() {
    let s = sessions_env();
    write(&s.e.cfg, &format!("library = {}\n", toml_path(&s.e.lib)));
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 7);
    assert!(out.contains("SESSIONS OFF"));
    assert!(!s.reg.exists());
}

#[test]
fn lists_closed_sessions_with_full_id() {
    let s = sessions_env();
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0);
    assert!(out.contains(&format!("{SID1}  2026-11-16 10:01  Fix the popup crash on start-up")), "{out}");
    assert!(out.contains(SID2));
    assert!(out.contains("Nice title")); // Claude Code's own title wins over the first prompt
    assert!(!out.contains(SID3)); // still open: not tracked yet
    assert!(!out.contains("agent-abc"));
    assert!(out.contains("2 closed sessions"));
}

#[test]
fn a_title_set_with_rename_in_claude_code_is_the_shown_name() {
    let s = sessions_env();
    jl(
        &s.proj.join(format!("-work-app/{SID4}.jsonl")),
        &[
            user("A long first prompt about something"),
            serde_json::json!({"type": "custom-title", "customTitle": "Release blocker"}),
        ],
        3600,
    );
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--mark", "--chat", SID4]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Release blocker"), "{out}");
    // a title Claude Code made up is not a name the user gave: the first prompt shows
    let (_, out) = s.e.run(&["--mark", "--chat", SID2]);
    assert!(out.contains("Second one"), "{out}");
}

#[test]
fn moved_chats_are_found_in_extra_dirs() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    s.e.run(&["--rename", SID1, "popup crash"]);
    // /clear moved SID1 to <cache>/<date>_<sid>/projects/<proj>/, SID4 sits in a plain project folder
    let cache = s.e.tmp.join("cache dir");
    let moved = cache.join(format!("2026-11-24_{SID1}")).join("projects").join("-work-app");
    fs::create_dir_all(&moved).unwrap();
    fs::rename(s.proj.join("-work-app").join(format!("{SID1}.jsonl")), moved.join(format!("{SID1}.jsonl"))).unwrap();
    jl(&cache.join("-work-old").join(format!("{SID4}.jsonl")), &[user("Old archived chat")], 3600);
    // a stale copy of SID2 in the cache: the live one in projects_dir wins
    jl(&cache.join("-work-app").join(format!("{SID2}.jsonl")), &[user("stale copy")], 3600);
    s.e.append_cfg(&format!("extra_dirs = [{}]\n", toml_path(&cache)));
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("popup crash"), "{out}"); // the name followed the chat
    assert!(out.contains("Old archived chat"), "{out}");
    assert!(out.contains("Nice title") && !out.contains("stale copy"), "{out}");
    let reg: Value = serde_json::from_str(&fs::read_to_string(&s.reg).unwrap()).unwrap();
    assert!(reg["sessions"][SID1]["file"].as_str().unwrap().contains("cache dir"));
}

#[test]
fn rename_sticks_and_keeps_the_id() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--rename", &SID1[..8], "popup crash"]);
    assert_eq!(code, 0);
    assert!(out.contains(&format!("\"popup crash\" ({SID1})")), "{out}");
    let (_, out) = s.e.run(&["--sessions"]); // a rescan must not undo a manual name
    assert!(out.contains(&format!("{SID1}  2026-11-16 10:01  popup crash")), "{out}");
    let reg: Value = serde_json::from_str(&read(&s.reg)).unwrap();
    assert_eq!(reg["sessions"][SID1]["name_source"], "manual");
}

#[test]
fn auto_name_follows_a_later_title() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let path = s.proj.join("-work-app").join(format!("{SID1}.jsonl"));
    jl(
        &path,
        &[user("Fix the popup crash"), serde_json::json!({"type": "custom-title", "customTitle": "Crash hunt"})],
        3000,
    );
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains("Crash hunt"), "{out}");
}

#[test]
fn ambiguous_and_unknown_ids() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--resume", "ffff"]);
    assert_eq!(code, 8);
    assert!(out.contains("no session matches"));
    assert_eq!(s.e.run(&["--rename", "", "x"]).0, 8);
}

#[test]
fn resume_prints_cd_and_full_id() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--resume", SID1]);
    assert_eq!(code, 0);
    let want = if cfg!(windows) { "cd '/work/app'; claude --resume" } else { "cd /work/app && claude --resume" };
    assert!(out.contains(&format!("{want} {SID1}")), "{out}");
}

#[test]
fn session_load_writes_conversation_without_tool_traffic() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--session-load", &SID1[..6]]);
    assert_eq!(code, 0, "{out}");
    let path =
        out.lines().find_map(|l| l.split_once("chars  ").filter(|_| !l.contains("total")).map(|(_, p)| p)).unwrap();
    let text = read(Path::new(path));
    assert!(text.contains(&format!("SESSION ID: {SID1}")));
    assert!(text.contains("USER: Fix the popup crash on   start-up"));
    assert!(text.contains("ASSISTANT: Found it"));
    for bad in ["ignore me", "TOOLOUT", "secret-tool-call", "hmm", "command-message"] {
        assert!(!text.contains(bad), "{bad}");
    }
}

#[test]
fn sessions_need_no_library() {
    let s = sessions_env();
    write(&s.e.cfg, &format!("[sessions]\nenabled = true\nprojects_dir = {}\n", toml_path(&s.proj)));
    assert_eq!(s.e.run(&["--sessions"]).0, 0);
}

// ---------------------------------------------------------------- --context: earlier chats

const SID4: &str = "44444444-4444-4444-8444-444444444444";

/// The sessions setup plus a newer chat in a second folder.
fn context_env() -> (Sess, PathBuf) {
    let s = sessions_env();
    let entry = serde_json::json!({"type": "user", "timestamp": "2026-11-17T09:00:00Z", "cwd": "/work/web",
                                   "message": {"role": "user", "content": "Newest chat, other folder"}});
    jl(&s.proj.join("-work-web").join(format!("{SID4}.jsonl")), &[entry], 3600);
    let presets = s.e.conf_dir.join("contexts.json");
    (s, presets)
}

fn save_preset(path: &Path, name: &str, selected: &[&str]) {
    write(path, &serde_json::json!({name: {"selected": selected, "known": []}}).to_string());
}

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn known(path: &Path, name: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(&read(path)).unwrap();
    v[name]["known"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

#[test]
fn context_needs_sessions_on() {
    let (s, _) = context_env();
    write(&s.e.cfg, &format!("library = {}\n", toml_path(&s.e.lib)));
    let (code, out) = s.e.run(&["--context"]);
    assert_eq!(code, 7);
    assert!(out.contains("SESSIONS OFF"));
}

#[test]
fn context_load_only_is_said_first_when_set() {
    let (s, _) = context_env();
    assert!(!s.e.run(&["--context", "noname"]).1.contains("LOAD ONLY"));
    s.e.append_cfg("load_only = true\n");
    let (code, out) = s.e.run(&["--context", "noname"]);
    assert_eq!(code, 5);
    assert!(out.starts_with("LOAD ONLY"), "{out}");
}

#[test]
fn context_new_preset_without_popup_loads_nothing() {
    let (s, _) = context_env();
    let (code, out) = s.e.run(&["--context", "noname"]);
    assert_eq!(code, 5);
    assert!(out.contains("context preset noname has no saved choice yet"), "{out}");
    assert!(!s.e.out.exists());
}

#[test]
fn context_setup_saves_all_chats_newest_folder_first() {
    let (s, presets) = context_env();
    assert_eq!(s.e.run(&["--context", "--setup", "work"]).0, 5);
    save_preset(&presets, "work", &[]);
    let (code, out) = s.e.run(&["--context", "--setup", "work"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("SAVED context preset work: 0 of 4 chats"), "{out}");
    // /work/web has the newest chat; then newest first (ties by id); the open SID3 is offered
    assert_eq!(known(&presets, "work"), [SID4, SID1, SID2, SID3]);
}

#[test]
fn context_never_offers_the_running_chat() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[]);
    s.e.run_with(&["--context", "--setup", "work"], &[("CLAUDE_CODE_SESSION_ID", SID3)]);
    assert!(!known(&presets, "work").contains(&SID3.to_string()));
}

#[test]
fn the_running_chat_in_its_own_preset_is_not_missing() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[]);
    s.e.run(&["--context", "--setup", "work"]); // registers SID3 while it is not running
    save_preset(&presets, "work", &[SID2, SID3]);
    let (code, out) = s.e.run_with(&["--context", "work"], &[("CLAUDE_CODE_SESSION_ID", SID3)]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("MISSING"), "{out}");
}

#[test]
fn context_preset_loads_chats_named_by_first_prompt() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[SID2, SID4, "99999999-9999-4999-8999-999999999999"]);
    let (code, out) = s.e.run(&["--context", "work"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("CHAT \"Second one\" ({SID2})")), "{out}"); // first prompt, not the AI title
    assert!(out.contains(&format!("CHAT \"Newest chat, other folder\" ({SID4})")));
    assert!(out.contains("MISSING  chat 99999999-9999-4999-8999-999999999999"));
    assert!(out.contains("total: 2 chats"));
    assert!(!out.contains(SID1));
    let paths: Vec<&str> =
        out.lines().filter(|l| !l.contains("total")).filter_map(|l| l.split_once("chars  ").map(|(_, p)| p)).collect();
    assert_eq!(paths.len(), 2);
    assert!(read(Path::new(paths[0])).contains("USER: Newest chat")); // in list order
    assert!(read(Path::new(paths[1])).contains("USER: Second one"));
}

#[test]
fn context_manual_name_wins_over_first_prompt() {
    let (s, presets) = context_env();
    s.e.run(&["--sessions"]);
    s.e.run(&["--rename", SID2, "my name"]);
    save_preset(&presets, "work", &[SID2]);
    let (_, out) = s.e.run(&["--context", "work"]);
    assert!(out.contains(&format!("CHAT \"my name\" ({SID2})")), "{out}");
}

#[test]
fn context_leaves_open_chats_out_of_the_sessions_list() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[]);
    s.e.run(&["--context", "--setup", "work"]);
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(!out.contains(SID3));
    assert!(out.contains("3 closed sessions"), "{out}");
}

#[test]
fn context_list_and_bad_names() {
    let (s, presets) = context_env();
    assert!(s.e.run(&["--context", "--list"]).1.contains("no context presets saved yet"));
    save_preset(&presets, "work", &[SID1]);
    let (_, out) = s.e.run(&["--context", "--list"]);
    assert!(out.contains("work") && out.contains("1 chats"), "{out}");
    assert_eq!(s.e.run(&["--context", "a/b"]).0, 10);
}

#[test]
fn an_empty_rename_gives_the_automatic_name_back() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    s.e.run(&["--rename", SID1, "popup crash"]);
    let (code, out) = s.e.run(&["--rename", SID1, "  "]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("\"Fix the popup crash on start-up\" ({SID1})")), "{out}");
    let reg: Value = serde_json::from_str(&read(&s.reg)).unwrap();
    assert_eq!(reg["sessions"][SID1]["name_source"], "auto");
    // and a later title is followed again, as for any automatic name
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains(&format!("{SID1}  2026-11-16 10:01  Fix the popup crash on start-up")), "{out}");
}

// ---------------------------------------------------------------- marked chats

#[test]
fn mark_lists_and_unmarks_a_named_chat() {
    let s = sessions_env();
    let (code, out) = s.e.run(&["--mark", "come back to this", "--chat", &SID1[..8]]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("MARKED"), "{out}");
    assert!(out.contains("come back to this") && out.contains(SID1), "{out}");
    // the transcript and the registry's names are untouched; the mark is its own file
    let marks: Value = serde_json::from_str(&read(&s.e.conf_dir.join("marks.json"))).unwrap();
    assert_eq!(marks[SID1]["note"], "come back to this");
    let (code, out) = s.e.run(&["--marked"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1 marked chats"), "{out}");
    assert!(
        out.contains(SID1) && out.contains("Fix the popup crash on start-up") && out.contains("[come back to this]"),
        "{out}"
    );
    // marking again without a note changes nothing, with a note replaces it
    let (_, out) = s.e.run(&["--mark", "--chat", SID1]);
    assert!(out.starts_with("ALREADY MARKED"), "{out}");
    let (_, out) = s.e.run(&["--mark", "second note", "--chat", SID1]);
    assert!(out.starts_with("MARK UPDATED"), "{out}");
    let (code, out) = s.e.run(&["--unmark", "--chat", SID1]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("UNMARKED"), "{out}");
    assert!(s.e.run(&["--unmark", "--chat", SID1]).1.starts_with("NOT MARKED"));
    assert!(s.e.run(&["--marked"]).1.contains("no marked chats yet"));
}

#[test]
fn mark_without_a_chat_uses_the_running_one() {
    let s = sessions_env();
    let (code, out) = s.e.run_with(&["--mark", "days of work"], &[("CLAUDE_CODE_SESSION_ID", "ABCD1234-0000")]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("this chat (abcd1234-0000)") && out.contains("days of work"), "{out}");
    // it is still open, so it is not in the chat list yet, but the mark is listed
    let (_, out) = s.e.run(&["--marked"]);
    assert!(out.contains("abcd1234-0000") && out.contains("[days of work]"), "{out}");
    let (code, out) = s.e.run_with(&["--unmark"], &[("CLAUDE_CODE_SESSION_ID", "abcd1234-0000")]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("UNMARKED"), "{out}");
}

#[test]
fn mark_needs_to_know_the_chat() {
    let s = sessions_env();
    let (code, out) = s.e.run(&["--mark"]);
    assert_eq!(code, 8, "{out}");
    assert!(out.contains("--chat ID"), "{out}");
    let (code, out) = s.e.run(&["--mark", "x", "--chat", "no-such-chat"]);
    assert_eq!(code, 8, "{out}");
    assert!(!s.e.conf_dir.join("marks.json").exists());
}

#[test]
fn mark_note_may_start_with_a_dash_and_flags_that_clash_are_refused() {
    let s = sessions_env();
    let (code, out) = s.e.run(&["--mark=-> finish the refactor", "--chat", SID1]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("-> finish the refactor"), "{out}");
    // these used to run one of the two and drop the other without a word
    for args in [
        &["--mark", "x", "--unmark", "--chat", SID1][..],
        &["--chat", SID1, "rust"],
        &["--profile", "p", "--setup"],
        &["--profile", "p", "--context"],
    ] {
        assert_eq!(s.e.run(args).0, 2, "{args:?}");
    }
}

#[test]
fn marks_are_off_with_sessions_off() {
    let e = Env::new();
    let (code, out) = e.run(&["--mark", "x", "--chat", "abcd"]);
    assert_eq!(code, 7, "{out}");
}

// ---------------------------------------------------------------- one window, two tabs

/// Saved research defaults for `rust` and a saved chat preset `default`.
fn both_env() -> (Sess, PathBuf) {
    let (s, presets) = context_env();
    write(
        &s.e.conf_dir.join("choices.json"),
        r#"{"rust": {"selected": ["rust/memory-a"], "known": ["rust/linux", "rust/memory-a", "rust/memory-b"]}}"#,
    );
    save_preset(&presets, "default", &[SID2]);
    (s, presets)
}

#[test]
fn without_a_window_only_the_own_side_loads_and_no_chat_is_scanned() {
    let (s, _) = both_env();
    // the Chats tab only loads when it is clicked: no window, no click, no scan
    let (code, out) = s.e.run(&["rust"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 1 docs") && !out.contains("CHAT ") && !out.contains("chats"), "{out}");
    assert!(!s.reg.exists(), "a research load scanned the chats");
    assert_eq!(s.e.records().len(), 1);
    // and the other way round: a chat load does not touch the research
    let (code, out) = s.e.run(&["--context", "default", "--start", "research"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("CHAT \"Second one\" ({SID2})")) && !out.contains("docs"), "{out}");
    assert_eq!(s.e.records().len(), 2);
    assert_eq!(s.e.run(&["rust", "--start", "nope"]).0, 2); // clap refuses it
    // a problem on the other side is not this command's problem
    write(&s.e.cfg, &(read(&s.e.cfg).replace("default_set = \"rust\"", "default_set = \"ghost\"")));
    assert_eq!(s.e.run(&["--context", "default"]).0, 0);
}

#[test]
fn a_display_name_shows_before_the_path() {
    let (s, _) = both_env();
    write(&s.e.conf_dir.join("names.json"), r#"{"docs": {"rust/memory-a": "Memory, part A"}}"#);
    let (code, out) = s.e.run(&["rust"]);
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    let i = lines.iter().position(|l| *l == "DOC \"Memory, part A\" (rust/memory-a)").expect("DOC line");
    assert!(lines[i + 1].contains("chars  ") && lines[i + 1].to_lowercase().ends_with(".txt"), "{out}");
    assert!(!s.e.lib.join("rust/memory-a.md").to_string_lossy().is_empty());
    assert_eq!(read(&s.e.lib.join("rust/memory-a.md")), "# A"); // the library is never touched
}

// ---------------------------------------------------------------- project profiles

/// A profile `app` over a small source tree, with a saved preset `gui`.
fn profile_env() -> (Sess, PathBuf) {
    let (s, presets) = context_env();
    let root = s.e.tmp.join("repo");
    write(&root.join("src/main.rs"), "fn main() {}");
    write(&root.join("src/gui/popup.rs"), "// popup");
    write(&root.join("docs/notes.md"), "notes");
    write(&root.join("target/x.rs"), "built");
    s.e.append_cfg(&format!("\n[profiles.app]\nroot = {}\ncode = [\"src/*\"]\n", toml_path(&root)));
    let gui = serde_json::json!({"app": {"presets": {"gui": {
        "code": ["src/gui/popup.rs"], "chats": [SID2], "research": ["rust/memory-a"]}}}});
    write(&s.e.conf_dir.join("profiles.json"), &gui.to_string());
    (s, presets)
}

#[test]
fn a_profile_root_that_is_not_text_is_a_config_error() {
    let e = Env::new();
    e.append_cfg("\n[profiles.p]\nroot = 5\n");
    let (code, out) = e.run(&["--profile", "p"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("CONFIG ERROR: [profiles.p] root must be a string"), "{out}");
}

#[cfg(unix)]
#[test]
fn a_named_pipe_in_the_code_root_is_skipped() {
    let (s, _) = profile_env();
    let pipe = s.e.tmp.join("repo/src/events.pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let (code, out) = s.e.run(&["--profile", "app", "gui"]); // hung on the read before
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("events.pipe"), "{out}");
}

#[test]
fn a_profile_preset_loads_code_chats_and_research_without_a_window() {
    let (s, _) = profile_env();
    let (code, out) = s.e.run(&["--profile", "app", "gui"]);
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    let c = lines.iter().position(|l| *l == "CODE src/gui/popup.rs").expect("CODE line");
    assert!(lines[c + 1].split("bytes  ").nth(1).is_some_and(|p| Path::new(p).ends_with("src/gui/popup.rs")), "{out}");
    assert!(!out.contains("src/main.rs"), "{out}"); // not in the preset
    let chat = lines.iter().position(|l| l.starts_with("CHAT \"Second one\"")).expect("CHAT line");
    let doc = lines.iter().position(|l| l.contains("chars  ") && l.contains("memory-a")).expect("research line");
    assert!(c < chat && chat < doc, "code, chats, research: {out}");
    // research and chats are counted as always; code has no usage record
    let recs = s.e.records();
    assert_eq!(recs.len(), 2, "{out}");
    assert_eq!(recs.iter().map(|r| r["fmt"]["chat"].as_u64().unwrap()).collect::<Vec<_>>(), [1, 0]); // chats print first
    // a profile load saves no set default or chat preset
    assert!(!s.e.conf_dir.join("choices.json").exists());
    assert!(!s.e.conf_dir.join("contexts.json").exists());
}

#[test]
fn a_code_only_preset_writes_no_usage_record() {
    let (s, _) = profile_env();
    write(
        &s.e.conf_dir.join("profiles.json"),
        r#"{"app": {"presets": {"src": {"code": ["src/main.rs"], "chats": [], "research": []}}}}"#,
    );
    let (code, out) = s.e.run(&["--profile", "app", "src", "--start", "code"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("CODE src/main.rs") && out.contains("total: 1 files"), "{out}");
    assert!(!s.e.usage_file().exists(), "{out}");
    assert!(!s.reg.exists(), "a code-only preset scanned the chats");
}

#[test]
fn profile_list_unknown_preset_and_no_window() {
    let (s, _) = profile_env();
    let (code, out) = s.e.run(&["--profile", "app", "--list"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("gui") && out.contains("1 files") && out.contains("1 chats") && out.contains("1 docs"),
        "{out}"
    );
    let (code, out) = s.e.run(&["--profile", "app", "nope"]);
    assert_eq!(code, 10);
    assert!(out.contains("unknown preset nope for profile app; known: gui"), "{out}");
    let (code, out) = s.e.run(&["--profile", "app"]);
    assert_eq!(code, 5);
    assert!(out.contains("name a preset"), "{out}");
    assert_eq!(s.e.run(&["--profile", "Bad/Name"]).0, 10);
    s.e.append_cfg("[profiles.gone]\nroot = \"/no/such/folder\"\n");
    assert_eq!(s.e.run(&["--profile", "gone", "--list"]).0, 6);
}

// ---------------------------------------------------------------- text copies of tricky input

/// Entities, table cells, comments (also unclosed ones) and rule lines: the copy is pinned, so a
/// change to the converter is a visible decision (and a `TEXT_VERSION` bump).
#[test]
fn text_copies_of_tricky_html_and_markdown() {
    let e = Env::new();
    write(
        &e.lib.join("extra/entities.html"),
        "<p>caf&eacute; &amp; &#8211; &nbsp;x</p><table><tr><td>a</td><td>b</td></tr></table><!-- hidden > tail --><p>y</p><!-->z<!-- never closed <p>w</p>",
    );
    write(
        &e.lib.join("extra/rules.md"),
        "Title\r\n=====\r\n\r\n\r\n- a\n    - b\n\u{200b}----------\n<!-- hidden > tail -->after\n<!--\nmulti\nline\n-->end\n",
    );
    assert_eq!(e.run(&["--sync"]).0, 0);
    let body = |f: &str| read(&e.out.join(f)).split_once("\n\n").unwrap().1.to_string();
    assert_eq!(body("extra - entities.txt"), "caf\u{e9} & \u{2013} x\n| a | b\n\ny\nz\n");
    assert_eq!(body("extra - rules.txt"), "Title\n\n- a\n    - b\n\n after\n end\n");
}

/// A file or folder whose name is not UTF-8 (an old Latin-1 archive) is still read.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn non_utf8_names_are_read() {
    use std::os::unix::ffi::OsStrExt;
    let e = Env::new();
    let dir = e.lib.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    write(&dir.join("notes.md"), "latin folder text");
    write(&e.lib.join("web").join(std::ffi::OsStr::from_bytes(b"r\xe9sum\xe9.md")), "latin file text");
    let (code, out) = e.run(&["--sync"]);
    assert_eq!(code, 0, "{out}");
    let texts: String = e.out_txts().iter().map(|f| read(&e.out.join(f))).collect();
    assert!(texts.contains("latin folder text") && texts.contains("latin file text"), "{out}");
}

// ---------------------------------------------------------------- first use

#[test]
fn no_library_without_window_asks_nothing() {
    // with RESEARCHER_NO_POPUP the first-use window must not open; the old message stays
    let e = Env::new();
    write(&e.cfg, "default_set = \"x\"\n");
    let (code, out) = e.run(&["x"]);
    assert_eq!(code, 6);
    assert!(out.contains("NO LIBRARY"), "{out}");
    assert_eq!(read(&e.cfg), "default_set = \"x\"\n"); // config untouched
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn no_display_falls_back_to_the_message() {
    let e = Env::new();
    write(&e.cfg, "");
    let o = e
        .cmd()
        .env_remove("RESEARCHER_NO_POPUP")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .arg("--config")
        .arg(&e.cfg)
        .arg("rust")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(6), "{out}");
    assert!(out.contains("NO LIBRARY") && out.contains("no window to ask"), "{out}");
}

#[test]
fn empty_library_says_so() {
    let e = Env::new();
    let empty = e.tmp.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let (code, out) = e.run(&["--library", empty.to_str().unwrap(), "--no-popup", "rust"]);
    assert_eq!(code, 6);
    assert!(out.contains("EMPTY LIBRARY"), "{out}");
    let (code, out) = e.run(&["--library", empty.to_str().unwrap(), "--list"]);
    assert_eq!(code, 0, "{out}");
}

// ---------------------------------------------------------------- chats count as uses too

#[test]
fn a_context_load_is_logged_and_counted() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[SID2, SID4]);
    let (code, out) = s.e.run(&["--context", "work"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.trim_end().ends_with("USAGE SHARING: not decided (researcher --usage-share on|off)"), "{out}");
    let recs = s.e.records();
    assert_eq!(recs.len(), 1);
    let r = &recs[0];
    assert_eq!(r["v"], 3);
    assert_eq!(r["docs"], 2);
    assert_eq!(r["vs_chars"], r["fmt_chars"]); // a chat is never counted against a file format
    assert_eq!(r["fmt"], serde_json::json!({"pdf": 0, "html": 0, "md": 0, "txt": 0, "chat": 2}));
    assert_eq!(r["fmt_chars"]["chat"], r["chars"]);
    assert_eq!(r["raw"], r["chars"]); // a chat is read as written: nothing squeezed
    assert!(r["src_bytes"].as_u64() > Some(0));
    // every chat that could have been loaded is the library of this load: 4 chats here
    assert_eq!(r["lib_docs"], 4);
    assert!(r["lib_chars"].as_u64() > r["chars"].as_u64());
    // no chat text, name or folder in the log
    let raw = read(&s.e.usage_file());
    for word in ["Second one", "Newest chat", "work", "web", "popup"] {
        assert!(!raw.contains(word), "{word} in the log");
    }
    assert!(e_usage_report(&s.e).contains("1 loads"));
}

#[test]
fn a_chat_load_is_compared_with_the_chats_up_to_the_newest_picked() {
    let (s, presets) = context_env();
    // SID1 is older than the chat in the other folder: that newer chat is not part of the saving
    save_preset(&presets, "work", &[SID1]);
    let (code, out) = s.e.run(&["--context", "work"]);
    assert_eq!(code, 0, "{out}");
    let r = &s.e.records()[0];
    assert_eq!(r["lib_docs"], 3, "{out}");
    // picking the newest chat brings every chat into the comparison again
    save_preset(&presets, "work2", &[SID1, SID4]);
    let (code, out) = s.e.run(&["--context", "work2"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(s.e.records()[1]["lib_docs"], 4, "{out}");
}

fn e_usage_report(e: &Env) -> String {
    e.run(&["--usage"]).1
}

#[test]
fn a_session_load_is_logged_and_counted() {
    let s = sessions_env();
    s.e.run(&["--sessions"]);
    let (code, out) = s.e.run(&["--session-load", &SID1[..6]]);
    assert_eq!(code, 0, "{out}");
    let recs = s.e.records();
    assert_eq!(recs.len(), 1, "{out}");
    assert_eq!(recs[0]["fmt"]["chat"], 1);
    assert_eq!(recs[0]["docs"], 1);
    assert!(recs[0]["lib_docs"].as_u64() >= Some(2));
}

#[test]
fn listing_and_cancelled_chats_load_nothing_so_log_nothing() {
    let (s, presets) = context_env();
    save_preset(&presets, "work", &[SID2]);
    s.e.run(&["--context", "--list"]);
    s.e.run(&["--sessions"]);
    s.e.run(&["--context", "--setup", "work"]);
    assert!(!s.e.usage_file().exists());
}

#[test]
fn chat_loads_are_sent_like_library_loads() {
    let (s, presets) = context_env();
    let (url, got) = receiver(vec![(200, r#"{"ok":true,"received":1,"new":1}"#)]);
    s.e.share_on(&url);
    save_preset(&presets, "work", &[SID2]);
    let (code, out) = s.e.run(&["--context", "work"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("USAGE SHARING"), "{out}");
    let body = got.recv_timeout(Duration::from_secs(20)).expect("the background send arrives");
    assert_eq!(body["schema"], 2);
    assert_eq!(body["loads"][0]["v"], 3);
    assert_eq!(body["loads"][0]["fmt"]["chat"], 1);
}

#[test]
fn old_version_1_lines_are_still_read_and_sent() {
    let e = Env::new();
    e.log_lines(1); // REC is a version 1 line
    let (_, out) = e.run(&["--usage"]);
    assert!(out.contains("1 loads"), "{out}");
    assert!(out.contains("0 of 1 loads say their formats"), "{out}");
    let (_, out) = e.run(&["--usage-send", "--dry-run"]);
    assert!(out.starts_with("DRY RUN: 1 records"), "{out}");
}

#[test]
fn the_conversion_saving_uses_the_measured_ratios() {
    let e = Env::new();
    // 2400 characters per 1000 tokens: 240000 html chars save 0.73 each, 120000 pdf chars 1.2 each
    let rec = r#"{"chars":420000,"day":"2026-11-16","docs":4,"fmt":{"chat":0,"html":2,"md":1,"pdf":1,"txt":0},"fmt_chars":{"chat":0,"html":240000,"md":60000,"pdf":120000,"txt":0},"id":"0123456789abcdef","lib_chars":420000,"lib_docs":4,"raw":420000,"src_bytes":9,"tk":2400,"v":2}"#;
    write(&e.usage_file(), &format!("{rec}\n"));
    let (_, out) = e.run(&["--usage"]);
    // (240000 * 0.73 + 120000 * 1.2) / 2400 = 133 thousand tokens; markdown has no saving
    assert!(out.contains("converted:     ~133k tokens"), "{out}");
    assert!(out.contains("1 of 1 loads say their formats"), "{out}");
}

// ---------------------------------------------------------------- opencode chats

#[cfg(unix)]
const OC1: &str = "ses_AbC123xyz";
#[cfg(unix)]
const OC2: &str = "ses_Def456uvw";

#[cfg(unix)]
#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64
}

/// The sessions setup (no Claude chats) with a fake `opencode` program that answers
/// `session list` and `export ID` from files and logs every call. `updated` = ages in seconds.
#[cfg(unix)]
#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn opencode_env(on: bool, ages: [u64; 2]) -> (Sess, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let s = sessions_env();
    let fake = s.e.tmp.join("fake-oc");
    fs::create_dir_all(&fake).unwrap();
    let t = now_ms();
    let list = serde_json::json!([
        {"id": OC1, "title": "Researching Rust", "updated": t - ages[0] * 1000, "created": t - 9_000_000, "directory": "/work/app"},
        {"id": OC2, "title": "New session - 2026-11-17T07:11:29.702Z", "updated": t - ages[1] * 1000, "created": t - 9_000_000, "directory": "/work/web"},
    ]);
    write(&fake.join("list.json"), &list.to_string());
    let msg = |role: &str, id: &str, parts: Value| serde_json::json!({"info": {"role": role, "id": id, "time": {"created": 1_794_899_706_762u64}}, "parts": parts});
    let ex1 = serde_json::json!({"info": {"id": OC1, "title": "Researching Rust"}, "messages": [
        msg("user", "m1", serde_json::json!([{"type": "text", "text": "Load the rust   research"}])),
        msg("assistant", "m2", serde_json::json!([
            {"type": "reasoning", "text": "hidden-thought"}, {"type": "text", "text": "Loaded four documents."},
            {"type": "tool", "tool": "bash", "state": {"output": "TOOLOUT"}},
            {"type": "text", "text": "synthetic-noise", "synthetic": true}])),
    ]});
    let ex2 = serde_json::json!({"info": {"id": OC2, "title": "New session - 2026-11-17T07:11:29.702Z"}, "messages": [
        msg("user", "m3", serde_json::json!([{"type": "text", "text": "Newest chat, other folder"}])),
    ]});
    write(&fake.join(format!("export-{OC1}.json")), &ex1.to_string());
    write(&fake.join(format!("export-{OC2}.json")), &ex2.to_string());
    let script = fake.join("opencode");
    write(
        &script,
        "#!/bin/sh\nd=\"$(dirname \"$0\")\"\necho \"$*\" >> \"$d/calls.log\"\ncase \"$1\" in\n  session) cat \"$d/list.json\" ;;\n  export) cat \"$d/export-$2.json\" ;;\nesac\n",
    );
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    if on {
        s.e.append_cfg(&format!("opencode = true\nopencode_cmd = \"{}\"\n", script.display()));
    }
    (s, fake)
}

#[cfg(unix)]
#[test]
fn an_empty_opencode_chat_is_exported_once() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    write(
        &fake.join(format!("export-{OC2}.json")),
        &serde_json::json!({"info": {"id": OC2}, "messages": []}).to_string(),
    );
    s.e.run(&["--sessions"]);
    s.e.run(&["--sessions"]);
    let calls = read(&fake.join("calls.log"));
    assert_eq!(calls.matches(&format!("export {OC2}")).count(), 1, "{calls}");
    assert_eq!(calls.matches(&format!("export {OC1}")).count(), 1, "{calls}");
}

#[cfg(unix)]
#[test]
fn opencode_chats_are_off_unless_asked() {
    let (s, fake) = opencode_env(false, [3600, 7200]);
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("ses_"), "{out}");
    assert!(!fake.join("calls.log").exists());
}

#[cfg(unix)]
#[test]
fn opencode_chats_go_out_of_sight_when_switched_off() {
    let (s, _fake) = opencode_env(true, [3600, 7200]);
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains(OC1), "{out}");
    let on = read(&s.e.cfg);
    fs::write(&s.e.cfg, on.replace("opencode = true", "opencode = false")).unwrap();
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("ses_"), "{out}");
    let (code, out) = s.e.run(&["--session-load", "ses_abc1"]);
    assert_ne!(code, 0, "{out}");
    // kept in the registry: switched on again, they are back
    fs::write(&s.e.cfg, on).unwrap();
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains(OC1), "{out}");
}

#[cfg(unix)]
#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn fake_opencode(fake: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let script = fake.join("opencode");
    write(&script, &format!("#!/bin/sh\nd=\"$(dirname \"$0\")\"\n{body}"));
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_helper_opencode_leaves_running_does_not_hold_the_load() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    // opencode answers, but a helper it started keeps the output pipe open for 30 s
    fake_opencode(
        &fake,
        "( sleep 30 ) &\ncase \"$1\" in\n  session) cat \"$d/list.json\" ;;\n  export) cat \"$d/export-$2.json\" ;;\nesac\n",
    );
    let t = Instant::now();
    let (_, out) = s.e.run_with(&["--sessions"], &[("RESEARCHER_OPENCODE_TIMEOUT", "2")]);
    assert!(t.elapsed() < Duration::from_secs(15), "took {:?}: {out}", t.elapsed());
}

#[cfg(unix)]
#[test]
fn an_opencode_that_answered_is_not_a_timeout_because_a_helper_holds_the_pipe() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    fake_opencode(
        &fake,
        "( sleep 30 ) &\ncase \"$1\" in\n  session) cat \"$d/list.json\" ;;\n  export) cat \"$d/export-$2.json\" ;;\nesac\n",
    );
    // a long limit: the answer is used after a moment, not after the whole limit
    let t = Instant::now();
    let (_, out) = s.e.run_with(&["--sessions"], &[("RESEARCHER_OPENCODE_TIMEOUT", "25")]);
    assert!(t.elapsed() < Duration::from_secs(12), "took {:?}: {out}", t.elapsed());
    assert!(out.contains(OC1) && !out.contains("PARTIAL"), "{out}");
}

#[cfg(unix)]
#[test]
fn hung_exports_stop_the_rest_and_say_so() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    let t = now_ms();
    let many: Vec<Value> = (0..12)
        .map(|i| serde_json::json!({"id": format!("ses_Hang{i:02}xyz"), "title": format!("Chat {i}"), "updated": t - 3_600_000, "created": t - 9_000_000, "directory": "/w"}))
        .collect();
    write(&fake.join("list.json"), &Value::Array(many).to_string());
    fake_opencode(&fake, "case \"$1\" in\n  session) cat \"$d/list.json\" ;;\n  export) exec sleep 30 ;;\nesac\n");
    let start = Instant::now();
    let (_, out) = s.e.run_with(&["--sessions"], &[("RESEARCHER_OPENCODE_TIMEOUT", "2")]);
    // four at a time, stopped after the first round: not 12 / 4 × 2 s
    assert!(start.elapsed() < Duration::from_secs(5), "took {:?}: {out}", start.elapsed());
    assert!(out.contains("OPENCODE PARTIAL") && out.contains("12 of 12"), "{out}");
}

#[cfg(unix)]
#[test]
fn opencode_chats_are_listed_loaded_and_cached() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("4 closed sessions") || out.contains("sessions tracked"), "{out}");
    assert!(out.contains(&format!("{OC1}  2026-11-")), "{out}");
    assert!(out.contains("Researching Rust"), "{out}");
    // the placeholder title is not a name: the first prompt is
    assert!(out.contains("Newest chat, other folder"), "{out}");
    // a lower-case prefix finds the mixed-case id and the full id is printed back
    let (code, out) = s.e.run(&["--session-load", "ses_abc1"]);
    assert_eq!(code, 0, "{out}");
    let path =
        out.lines().find_map(|l| l.split_once("chars  ").filter(|_| !l.contains("total")).map(|(_, p)| p)).unwrap();
    let text = read(Path::new(path));
    assert!(text.contains(&format!("SESSION ID: {OC1}")), "{text}");
    assert!(text.contains("USER: Load the rust   research"), "{text}");
    assert!(text.contains("ASSISTANT: Loaded four documents."), "{text}");
    for bad in ["hidden-thought", "TOOLOUT", "synthetic-noise"] {
        assert!(!text.contains(bad), "{bad}");
    }
    let (code, out) = s.e.run(&["--resume", "ses_abc1"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("cd /work/app && opencode -s {OC1}")), "{out}");
    // each chat was exported once, however often the list runs
    let calls = read(&fake.join("calls.log"));
    assert_eq!(calls.lines().filter(|l| l.starts_with("export")).count(), 2, "{calls}");
}

#[cfg(unix)]
#[test]
fn opencode_chats_join_the_context_picker() {
    let (s, _fake) = opencode_env(true, [3600, 7200]);
    let presets = s.e.conf_dir.join("contexts.json");
    save_preset(&presets, "work", &[OC1]);
    let (code, out) = s.e.run(&["--context", "work"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("CHAT \"Researching Rust\" ({OC1})")), "{out}");
    assert!(out.contains("total: 1 chats"), "{out}");
}

#[cfg(unix)]
#[test]
fn opencode_never_offers_the_chat_that_runs_this() {
    let (s, _fake) = opencode_env(true, [30, 7200]); // OC1 was written 30 s ago
    let presets = s.e.conf_dir.join("contexts.json");
    save_preset(&presets, "work", &[OC1, OC2]);
    let (_, out) = s.e.run_with(&["--context", "work"], &[("OPENCODE", "1")]);
    assert!(!out.contains(&format!("({OC1})")), "{out}");
    assert!(out.contains(&format!("({OC2})")), "{out}");
    assert!(out.contains(&format!("MISSING  chat {OC1}")), "{out}");
}

#[cfg(unix)]
#[test]
fn opencode_missing_program_is_said_not_fatal() {
    let (s, _fake) = opencode_env(false, [3600, 7200]);
    s.e.append_cfg("opencode = true\nopencode_cmd = \"/nonexistent/opencode\"\n");
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("OPENCODE SKIPPED"), "{out}");
}

#[cfg(unix)]
#[test]
fn opencode_lists_every_chat_and_drops_deleted_ones() {
    let (s, fake) = opencode_env(true, [3600, 7200]);
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains(OC2), "{out}");
    // opencode lists only the 100 newest chats unless asked for more
    let calls = read(&fake.join("calls.log"));
    assert!(calls.contains("session list --max-count"), "{calls}");
    // OC2 deleted in opencode: its copy goes, it is no longer listed
    let list: Value = serde_json::from_str(&read(&fake.join("list.json"))).unwrap();
    write(&fake.join("list.json"), &Value::Array(vec![list[0].clone()]).to_string());
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(OC1), "{out}");
    assert!(!out.contains(OC2), "{out}");
}

#[cfg(unix)]
#[test]
fn an_old_opencode_without_max_count_still_lists_and_prunes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let (s, fake) = opencode_env(true, [3600, 7200]);
    s.e.run(&["--sessions"]);
    let script = fake.join("opencode");
    write(
        &script,
        "#!/bin/sh\nd=\"$(dirname \"$0\")\"\necho \"$*\" >> \"$d/calls.log\"\ncase \"$*\" in *max-count*) exit 1 ;; esac\ncase \"$1\" in\n  session) cat \"$d/list.json\" ;;\n  export) cat \"$d/export-$2.json\" ;;\nesac\n",
    );
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    // the short list may be cut off at 100: a chat missing from it is not taken as deleted
    let list: Value = serde_json::from_str(&read(&fake.join("list.json"))).unwrap();
    write(&fake.join("list.json"), &Value::Array(vec![list[0].clone()]).to_string());
    let (code, out) = s.e.run(&["--sessions"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("OPENCODE SKIPPED"), "{out}");
    assert!(out.contains(OC2), "{out}");
}

#[cfg(unix)]
#[test]
fn a_hung_opencode_is_given_up_on() {
    use std::os::unix::fs::PermissionsExt;
    let (s, fake) = opencode_env(true, [3600, 7200]);
    let script = fake.join("opencode");
    write(&script, "#!/bin/sh\nexec sleep 30\n");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    let (code, out) = s.e.run_with(&["--sessions"], &[("RESEARCHER_OPENCODE_TIMEOUT", "1")]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("OPENCODE SKIPPED") && out.contains("no answer in 1 s"), "{out}");
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}

#[cfg(unix)]
#[test]
fn a_linked_file_counts_only_when_it_points_inside_the_library() {
    let e = Env::new();
    write(&e.tmp.join("secret.md"), "SECRET");
    std::os::unix::fs::symlink(e.tmp.join("secret.md"), e.lib.join("rust/memory-out.md")).unwrap();
    std::os::unix::fs::symlink(e.lib.join("web/seo.md"), e.lib.join("rust/memory-in.md")).unwrap();
    let (code, out) = e.run(&["--no-popup", "rust"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("memory-in"), "{out}");
    assert!(!out.contains("memory-out"), "{out}");
}

#[cfg(unix)]
#[test]
fn own_folders_are_for_this_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let data = e.data.join("researcher");
    fs::create_dir_all(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o775)).unwrap();
    let picked = e.tmp.join("picked");
    fs::create_dir_all(&picked).unwrap();
    fs::set_permissions(&picked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(e.run(&["--no-popup", "rust"]).0, 0);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&data), 0o700); // an existing own folder is closed
    assert_eq!(mode(&e.out), 0o700); // a new one is made closed
    let o =
        e.cmd().arg("--config").arg(&e.cfg).arg("--out").arg(&picked).args(["--no-popup", "rust"]).output().unwrap();
    assert!(o.status.success());
    assert_eq!(mode(&picked), 0o755); // a folder the user picked keeps its permissions
}

// ---------------------------------------------------------------- --retitle

#[allow(clippy::unwrap_used, reason = "test helper: a failed unwrap is a failed test")]
fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn retitle_is_off_without_its_section() {
    let e = Env::new();
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("RETITLE OFF"), "{out}");
    assert!(e.lib.join("rust/memory-a.md").exists());
}

#[test]
fn retitle_while_another_runs_is_busy() {
    let e = Env::new();
    write(&e.lib.join("notes/mem-leaks-2025-03-01.html"), "<h1>Memory Leaks in Rust</h1>");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    write(&e.data.join("researcher/retitle.lock"), ""); // a fresh lock: another run holds it
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 11, "{out}");
    assert!(out.contains("BUSY"), "{out}");
    assert!(e.lib.join("notes/mem-leaks-2025-03-01.html").exists(), "nothing is renamed");
}

#[test]
fn retitle_renames_and_the_ids_follow() {
    let e = Env::new();
    write(&e.lib.join("notes/mem-leaks-2025-03-01.html"), "<title>x</title><h1>Memory Leaks in Rust</h1><p>a</p>");
    write(&e.lib.join("notes/mem-leaks-2025-03-01.pdf"), "%PDF-1.4 not a real pdf");
    write(&e.lib.join("notes/Kept Already 2024.md"), "# Kept");
    e.append_cfg("[sets.notes]\ndocs = [\"notes/mem-leaks-2025-03-01\"]  # keep this comment\n");
    write(&e.conf_dir.join("choices.json"), r#"{"notes": {"selected": ["notes/mem-leaks-2025-03-01"], "known": []}}"#);
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");

    let (code, out) = e.run(&["--retitle", "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("RENAMED: notes/mem-leaks-2025-03-01 -> notes/Memory Leaks in Rust 2025"), "{out}");
    assert!(e.lib.join("notes/mem-leaks-2025-03-01.html").exists(), "a dry run changes nothing");

    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        names_in(&e.lib.join("notes")),
        ["Kept Already 2024.md", "Memory Leaks in Rust 2025.html", "Memory Leaks in Rust 2025.pdf"]
    );
    let cfg = read(&e.cfg);
    assert!(cfg.contains("docs = [\"notes/Memory Leaks in Rust 2025\"]  # keep this comment"), "{cfg}");
    assert!(read(&e.conf_dir.join("choices.json")).contains("notes/Memory Leaks in Rust 2025"));
    assert!(read(&e.data.join("researcher/retitle.jsonl")).contains("\"kind\":\"rename\""));
    let (code, out) = e.run(&["--no-popup", "notes"]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("MISSING"), "{out}");
    let (_, out) = e.run(&["--retitle"]);
    assert!(out.contains("nothing to rename"), "{out}");
}

#[test]
fn retitle_waits_for_files_still_changing() {
    let e = Env::new();
    write(&e.lib.join("notes/fresh_file.md"), "# Fresh Notes on Things");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 3600\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("WAITING: notes/fresh_file"), "{out}");
    assert!(e.lib.join("notes/fresh_file.md").exists());
}

#[cfg(unix)]
#[test]
fn retitle_brings_in_an_inbox_and_archives_it() {
    let e = Env::new();
    let run = e.tmp.join("inbox/2025-06-02-run");
    write(
        &run.join("report.html"),
        "<html><title>Deep research: wireguard setup</title><body><h1>Deep research: wireguard setup</h1>body</body>",
    );
    write(&run.join("status.json"), "{}");
    write(&e.tmp.join("box-pdfs/2025-06-02_deep-research_wireguard.pdf"), "%PDF");
    let tp = |p: &Path| toml_path(p);
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\nstrip = ['^Deep research:\\s*']\n\
         [[retitle.inbox]]\nfiles = {}\nto = \"Research\"\narchive = {}\narchive_folder = true\n\
         render = \"cp {{html}} {{pdf}}\"\n\
         [[retitle.inbox]]\nfiles = {}\nimport = false\narchive = {}\n",
        tp(&e.tmp.join("inbox/*/report.html")),
        tp(&e.tmp.join("arch/runs")),
        tp(&e.tmp.join("box-pdfs/*_deep-research_*.pdf")),
        tp(&e.tmp.join("arch/pdfs")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let research = names_in(&e.lib.join("Research"));
    assert_eq!(research.len(), 2, "{research:?}");
    let html = research.iter().find(|n| Path::new(n).extension().is_some_and(|x| x == "html")).unwrap();
    // the date comes from the run folder's name, not from today's file time
    assert!(html.starts_with("Wireguard Setup 2025"), "{html}");
    let body = read(&e.lib.join("Research").join(html));
    assert!(body.contains(&format!("<title>{}</title>", html.trim_end_matches(".html"))), "{body}");
    assert!(body.contains(&format!("<h1>{}</h1>", html.trim_end_matches(".html"))), "{body}");
    assert!(!run.exists(), "the run folder was moved");
    assert!(e.tmp.join("arch/runs/2025-06-02-run/status.json").exists());
    assert!(e.tmp.join("arch/pdfs/2025-06-02_deep-research_wireguard.pdf").exists());
    let (_, out) = e.run(&["--retitle"]);
    assert!(out.contains("nothing to rename"), "{out}");
}

#[test]
fn retitle_brings_in_a_new_file_at_an_archived_path() {
    let e = Env::new();
    let inbox = e.tmp.join("out");
    write(&inbox.join("report.html"), "<html><title>Wireguard setup notes</title><body>one</body>");
    write(&inbox.join("keep.txt"), "not a match");
    let tp = |p: &Path| toml_path(p);
    // archive_folder with files straight in the glob's folder: the file moves, not the folder
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\narchive = {}\narchive_folder = true\n",
        tp(&inbox.join("*.html")),
        tp(&e.tmp.join("arch")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(inbox.join("keep.txt").exists(), "the inbox folder stays: {out}");
    assert!(e.tmp.join("arch/report.html").exists(), "{out}");
    assert_eq!(names_in(&e.lib.join("Research")).len(), 1, "{out}");
    // the same tool writes the same name again: a new report, brought in as well
    write(&inbox.join("report.html"), "<html><title>Bluetooth pairing guide</title><body>two</body>");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("IMPORTED:"), "{out}");
    assert_eq!(names_in(&e.lib.join("Research")).len(), 2, "{out}");
}

#[test]
fn retitle_brings_in_html_that_is_not_utf8() {
    let e = Env::new();
    let inbox = e.tmp.join("in");
    fs::create_dir_all(&inbox).unwrap();
    // windows-1252: "Caf\xe9" is not UTF-8
    fs::write(inbox.join("x.html"), b"<html><title>Caf\xe9 culture in Paris today</title><body>caf\xe9</body>")
        .unwrap();
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\n",
        toml_path(&inbox.join("*.html")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let names = names_in(&e.lib.join("Research"));
    assert_eq!(names.len(), 1, "{out}");
    assert!(names[0].starts_with("Caf\u{e9}"), "{names:?}");
    // the bytes are kept as they were (no U+FFFD)
    let copy = fs::read(e.lib.join("Research").join(&names[0])).unwrap();
    assert!(copy.windows(4).any(|w| w == b"Caf\xe9"), "{out}");
    let (_, out) = e.run(&["--retitle"]);
    assert!(out.contains("nothing to rename"), "{out}");
}

#[test]
fn retitle_stops_when_its_ledger_cannot_be_read() {
    let e = Env::new();
    let inbox = e.tmp.join("in");
    write(&inbox.join("a.html"), "<html><title>Wireguard setup notes</title></html>");
    fs::create_dir_all(e.data.join("researcher/retitle.json")).unwrap();
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\n",
        toml_path(&inbox.join("*.html")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("ledger could not be read"), "{out}");
    assert!(!e.lib.join("Research").exists(), "{out}");
}

#[cfg(unix)]
#[test]
fn retitle_tries_a_failed_render_again() {
    let e = Env::new();
    let run = e.tmp.join("inbox/2025-06-02-run");
    write(&run.join("report.html"), "<html><title>Wireguard setup notes</title><body>body</body>");
    let flag = e.tmp.join("render-ok");
    let tp = |p: &Path| toml_path(p);
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\narchive = {}\narchive_folder = true\n\
         render = \"test -e {} && cp {{html}} {{pdf}}\"\n",
        tp(&e.tmp.join("inbox/*/report.html")),
        tp(&e.tmp.join("arch/runs")),
        flag.display(),
    ));
    let (_, out) = e.run(&["--retitle"]);
    assert!(out.contains("FAILED:"), "{out}");
    assert!(names_in(&e.lib.join("Research")).is_empty(), "nothing half brought in");
    assert!(run.join("report.html").exists(), "the run stays in the inbox");
    write(&flag, "");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(names_in(&e.lib.join("Research")).len(), 2, "{out}");
    assert!(!run.exists(), "{out}");
}

#[test]
fn retitle_does_not_swap_numbers_of_twin_titles() {
    let e = Env::new();
    write(&e.lib.join("notes/a_one.md"), "# snake_case Patterns In Rust Code Today 2025");
    write(&e.lib.join("notes/b_two.md"), "# snake_case Patterns In Rust Code Today 2025");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\npattern = \"{year} - {title}\"\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let first = names_in(&e.lib.join("notes"));
    assert!(first.iter().any(|n| n.ends_with(" (2).md")), "{first:?}");
    let (_, out) = e.run(&["--retitle"]);
    assert!(out.contains("nothing to rename"), "{out}");
    assert_eq!(names_in(&e.lib.join("notes")), first);
}

#[test]
fn retitle_leaves_the_parts_of_an_index_folder_alone() {
    let e = Env::new();
    write(&e.lib.join("notes/index.html"), "<title>Report</title><a href=part_two.html>2</a>");
    write(&e.lib.join("notes/part_two.html"), "<title>Part Two of the Report</title>");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(e.lib.join("notes/part_two.html").exists(), "{out}");
}

#[cfg(unix)]
#[test]
fn retitle_inbox_inside_a_linked_library_is_not_brought_in_again() {
    let e = Env::new();
    write(&e.lib.join("R/first_report_here.html"), "<title>Wireguard setup notes</title>body");
    let link = e.tmp.join("liblink");
    std::os::unix::fs::symlink(&e.lib, &link).unwrap();
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"R\"\n",
        toml_path(&link.join("R/*.html"))
    ));
    let lib = link.to_string_lossy().into_owned();
    for _ in 0..2 {
        let (code, out) = e.run(&["--library", &lib, "--retitle"]);
        assert_eq!(code, 0, "{out}");
    }
    assert!(names_in(&e.lib.join("R")).len() <= 2, "{:?}", names_in(&e.lib.join("R")));
}

#[test]
fn retitle_asks_the_endpoint_for_long_titles() {
    use std::io::{Read, Write};
    let e = Env::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = Vec::new();
        let mut buf = [0u8; 4096];
        // read headers + body (content-length)
        loop {
            let n = s.read(&mut buf).unwrap();
            req.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&req).to_string();
            if let Some(h) = text.find("\r\n\r\n") {
                let len = text[..h]
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if req.len() >= h + 4 + len {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        let body = r#"{"choices":[{"message":{"content":"\"Short Endpoint Title.\""}}]}"#;
        write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        String::from_utf8_lossy(&req).into_owned()
    });
    write(
        &e.lib.join("notes/q_2025-01-05.md"),
        "# What are the realistic prospects and risks of something rather long here\n\ntext",
    );
    e.append_cfg(&format!(
        "[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n[retitle.llm]\nurl = \"http://127.0.0.1:{port}/v1/chat/completions\"\nmodel = \"m1\"\n"
    ));
    let (code, out) = e.run_with(&["--retitle"], &[("RESEARCHER_LLM_KEY", "k-test")]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("notes/Short Endpoint Title 2025 (.md; title by endpoint, from \"What are the"), "{out}");
    let req = server.join().unwrap();
    assert!(req.to_lowercase().contains("authorization: bearer k-test"), "{req}");
    assert!(req.contains("\"model\":\"m1\""), "{req}");
}

#[test]
fn retitle_leaves_index_files_and_escaping_folders_alone() {
    let e = Env::new();
    write(&e.lib.join("notes/index.html"), "<h1>Whole Folder Document</h1><p>a</p>");
    write(&e.lib.join("notes/plain_note.md"), "# Plain Note About Things");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(e.lib.join("notes/index.html").exists(), "{out}");
    assert!(!out.contains("index"), "{out}");
    // the folder is one document (its index); the note is a part of it and keeps its name
    assert!(e.lib.join("notes/plain_note.md").exists(), "{out}");

    let e = Env::new();
    e.append_cfg("[retitle]\nfolders = [\"../outside\"]\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("must stay inside the library"), "{out}");
    let e = Env::new();
    e.append_cfg("[retitle]\n[[retitle.inbox]]\nfiles = \"/nowhere/*.md\"\nto = \"a/../../b\"\n");
    assert_eq!(e.run(&["--retitle"]).0, 6);
}

#[test]
fn retitle_state_files_keep_set_names() {
    let e = Env::new();
    write(&e.lib.join("wire_guard.md"), "# Wire Guard Notes For Home");
    e.append_cfg("[sets.wire_guard]\ndocs = [\"wire_guard\"]\n[retitle]\nfolders = [\"\"]\nmin_age = 0\n");
    write(
        &e.conf_dir.join("choices.json"),
        r#"{"wire_guard": {"selected": ["wire_guard"], "known": ["wire_guard"], "custom": true}}"#,
    );
    write(&e.conf_dir.join("names.json"), r#"{"docs": {"wire_guard": "my name"}, "sets": {"wire_guard": "set name"}}"#);
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let choices: Value = serde_json::from_str(&read(&e.conf_dir.join("choices.json"))).unwrap();
    assert!(choices.get("wire_guard").is_some(), "the set keeps its name: {choices}");
    assert_eq!(choices["wire_guard"]["selected"][0].as_str().unwrap().split(' ').next(), Some("Wire"));
    let names: Value = serde_json::from_str(&read(&e.conf_dir.join("names.json"))).unwrap();
    assert_eq!(names["sets"]["wire_guard"], "set name");
    assert_eq!(names["docs"].as_object().unwrap().len(), 1);
    assert!(names["docs"].get("wire_guard").is_none(), "{names}");
}

#[cfg(unix)]
#[test]
fn retitle_inbox_skips_links_and_non_documents() {
    let e = Env::new();
    let inbox = e.tmp.join("inbox");
    write(&e.tmp.join("secret/key.md"), "# Secret Key Material For Things");
    write(&inbox.join("data.json"), "{}");
    write(&inbox.join("real.md"), "# A Real Note About Something");
    std::os::unix::fs::symlink(e.tmp.join("secret/key.md"), inbox.join("linked.md")).unwrap();
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"in\"\n[[retitle.inbox]]\nfiles = {}\nto = \"in\"\n",
        toml_path(&inbox.join("*.md")),
        toml_path(&inbox.join("*.json"))
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("SKIPPED") && out.contains("is a link"), "{out}");
    assert!(out.contains("not a document type"), "{out}");
    let (_, again) = e.run(&["--retitle"]);
    assert!(!again.contains("not a document type") && !again.contains("is a link"), "said once: {again}");
    let got = names_in(&e.lib.join("in"));
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with("A Real Note About Something"), "{got:?}");
}

#[cfg(unix)]
#[test]
fn retitle_archives_a_folder_only_after_all_its_files_came_in() {
    let e = Env::new();
    let run = e.tmp.join("inbox/run1");
    write(&run.join("a.md"), "# First Report On Topic One");
    write(&run.join("b.md"), "# Second Report On Topic Two");
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"in\"\narchive = {}\narchive_folder = true\n",
        toml_path(&e.tmp.join("inbox/*/*.md")),
        toml_path(&e.tmp.join("arch"))
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let got = names_in(&e.lib.join("in"));
    assert_eq!(got.len(), 2, "both files came in: {got:?} {out}");
    assert!(!run.exists());
    assert!(e.tmp.join("arch/run1/a.md").exists() && e.tmp.join("arch/run1/b.md").exists());
}

#[cfg(unix)]
#[test]
fn retitle_keeps_a_folder_with_a_skipped_file() {
    let e = Env::new();
    let run = e.tmp.join("inbox/run2");
    write(&run.join("c.md"), "# Third Report On Topic Three");
    write(&run.join("d.json"), "{}");
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"in\"\narchive = {}\narchive_folder = true\n",
        toml_path(&e.tmp.join("inbox/*/*")),
        toml_path(&e.tmp.join("arch"))
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(names_in(&e.lib.join("in")).len(), 1, "the good file still came in: {out}");
    assert!(run.join("d.json").exists() && run.join("c.md").exists(), "the folder stays: {out}");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(names_in(&e.lib.join("in")).len(), 1, "not brought in twice: {out}");
}

// ---------------------------------------------------------------- review fixes (30 Nov 2026)

#[cfg(unix)]
#[test]
fn retitle_with_a_closed_stdout_still_runs_its_after_command_and_frees_the_lock() {
    let e = Env::new();
    write(&e.lib.join("notes/a_one.md"), "# Wireguard Setup Notes For The Home Network 2025");
    let flag = e.tmp.join("after-ran");
    e.append_cfg(&format!("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\nafter = \"touch {}\"\n", flag.display()));
    // the same command with a pipe whose reader is gone (`researcher --retitle | head -c0`);
    // a plain closed descriptor would not do: Rust ignores EBADF on stdout, not EPIPE
    let inner = e.cmd();
    let mut c = std::process::Command::new("sh");
    c.arg("-c").arg("\"$0\" \"$@\" | head -c0").arg(inner.get_program());
    for (k, v) in inner.get_envs() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    c.arg("--config").arg(&e.cfg).arg("--out").arg(&e.out).arg("--retitle");
    let o = c.output().unwrap();
    assert!(flag.exists(), "the after command ran: {:?}", o.status);
    assert!(!e.data.join("researcher/retitle.lock").exists(), "the lock is gone");
}

#[test]
fn retitle_does_not_hide_a_text_document_behind_a_new_html_one() {
    let e = Env::new();
    write(&e.lib.join("notes/Alpha Study 2026.txt"), "Alpha Study, kept as text");
    write(&e.lib.join("notes/alpha_study.html"), "<html><title>Alpha Study</title><body>b</body>");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    let names = names_in(&e.lib.join("notes"));
    assert!(names.contains(&"Alpha Study 2026.txt".to_string()), "{names:?}");
    assert!(!names.contains(&"Alpha Study 2026.html".to_string()), "{names:?}");
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn unquoted_words_after_mark_and_rename_are_refused_not_dropped() {
    let s = sessions_env();
    let (code, out) = s.e.run(&["--mark", "fix", "login", "bug", "--chat", SID1]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("quotes") && !s.e.conf_dir.join("marks.json").exists(), "{out}");
    let (code, out) = s.e.run(&["--rename", SID1, "My", "new", "name"]);
    assert_eq!(code, 2, "{out}");
}

#[test]
fn a_load_where_every_document_is_unreadable_is_not_a_success() {
    let e = Env::new();
    write(&e.lib.join("rust/broken.pdf"), "%PDF-1.4 not really");
    e.append_cfg("[sets.only-broken]\ndocs = [\"rust/broken\"]\n");
    let (code, out) = e.run_with(&["--no-popup", "only-broken"], &[("RESEARCHER_PDF_READER", "builtin")]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("UNREADABLE") && out.contains("NOT LOADED"), "{out}");
}

#[test]
fn an_empty_saved_choice_next_to_an_unreadable_document_is_not_a_failed_load() {
    let e = Env::new();
    write(&e.lib.join("rust/broken.pdf"), "%PDF-1.4 not really");
    e.append_cfg("[sets.only-broken]\ndocs = [\"rust/broken\"]\n");
    write(&e.conf_dir.join("choices.json"), r#"{"only-broken": {"selected": [], "known": ["rust/broken"]}}"#);
    let (code, out) = e.run_with(&["--no-popup", "only-broken"], &[("RESEARCHER_PDF_READER", "builtin")]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("NOT LOADED"), "{out}");
}

#[test]
fn retitle_leaves_a_file_whose_title_is_only_a_round_number() {
    let e = Env::new();
    write(&e.lib.join("notes/rtm_audio_teardown.html"), "<html><title>Round 2</title><body>b</body>");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("UNCLEAR"), "{out}");
    assert_eq!(names_in(&e.lib.join("notes")), vec!["rtm_audio_teardown.html".to_string()]);
}

#[test]
fn a_chat_whose_transcript_was_deleted_is_not_listed_or_resumed() {
    let s = sessions_env();
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(out.contains(SID1), "{out}");
    fs::remove_file(s.proj.join("-work-app").join(format!("{SID1}.jsonl"))).unwrap();
    let (_, out) = s.e.run(&["--sessions"]);
    assert!(!out.contains(SID1), "{out}");
    let (code, out) = s.e.run(&["--resume", SID1]);
    assert_eq!(code, 8, "{out}");
    assert!(out.contains("is gone"), "{out}");
}

// ---------------------------------------------------------------- text review fixes (30 Nov 2026)

#[test]
fn prune_keeps_every_copy_when_the_library_is_empty() {
    let e = Env::new();
    e.run(&["--sync"]);
    assert!(e.out.join("web - seo.txt").exists());
    // an unmounted drive's mount point: the folder is there, with nothing in it
    for entry in fs::read_dir(&e.lib).unwrap().flatten() {
        let p = entry.path();
        if p.is_dir() { fs::remove_dir_all(&p).unwrap() } else { fs::remove_file(&p).unwrap() }
    }
    let (_, out) = e.run(&["--sync", "--prune"]);
    assert!(!out.contains("pruned 2") && !out.contains("pruned 5"), "{out}");
    assert!(e.out.join("web - seo.txt").exists(), "{out}");
}

#[cfg(unix)]
#[test]
fn a_read_that_failed_once_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let f = e.lib.join("rust/locked.md");
    write(&f, "# Locked\n\nwords inside");
    e.append_cfg("[sets.locked]\ndocs = [\"rust/locked\"]\n");
    fs::set_permissions(&f, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&f).is_ok() {
        // lint-allow(test-cannot-fail): root reads a mode 000 file, so the premise cannot be set up there
        return; // running as root: the file can be read anyway
    }
    let (_, out) = e.run(&["--no-popup", "locked"]);
    assert!(out.contains("UNREADABLE"), "{out}");
    fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
    let (code, out) = e.run(&["--no-popup", "locked"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("total: 1 docs"), "{out}");
}

#[test]
fn a_page_with_no_text_is_unreadable_not_loaded_empty() {
    let e = Env::new();
    write(&e.lib.join("rust/pictures.html"), "<html><body><img src=\"a.png\"></body></html>");
    e.append_cfg("[sets.pics]\ndocs = [\"rust/pictures\"]\n");
    let (code, out) = e.run(&["--no-popup", "pics"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("UNREADABLE") && out.contains("no text found"), "{out}");
}

#[test]
fn usage_counts_the_rotated_log_when_the_current_one_is_gone() {
    let e = Env::new();
    write(&e.data.join("researcher/usage.jsonl.1"), "{\"v\": 1, \"docs\": 1, \"day\": \"2026-11-16\"}\n");
    assert!(e.run(&["--usage"]).1.contains("1 loads on 1 days"));
}

#[test]
fn an_index_file_in_capitals_still_stands_for_its_folder() {
    let e = Env::new();
    write(&e.lib.join("handbook/index.HTML"), "<h1>Handbook</h1><p>all of it</p>");
    write(&e.lib.join("handbook/chapter.md"), "# Chapter");
    let (code, out) = e.run(&["--sync"]);
    assert_eq!(code, 0, "{out}");
    let txts = e.out_txts();
    assert!(txts.contains(&"handbook.txt".to_string()), "{txts:?}");
    assert!(!txts.iter().any(|t| t.starts_with("handbook - ")), "{txts:?}");
}

#[test]
fn retitle_stops_on_a_bad_exclude() {
    let e = Env::new();
    write(&e.lib.join("drafts/some_draft_notes.md"), "# Private Draft Notes Here");
    e.append_cfg("[retitle]\nfolders = [\"drafts\"]\nmin_age = 0\n");
    let cfg = read(&e.cfg);
    // a top-level key must come before any table: put the bad exclude first
    fs::write(&e.cfg, format!("exclude = \"drafts/*\"\n{cfg}")).unwrap();
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("CONFIG ERROR"), "{out}");
    assert!(e.lib.join("drafts/some_draft_notes.md").exists(), "nothing renamed: {out}");
}

#[test]
fn retitle_leaves_a_folder_with_an_index_in_any_case() {
    let e = Env::new();
    write(&e.lib.join("notes/Index.HTML"), "<title>Big Report</title><a href=\"chapter_one.html\">1</a>");
    write(&e.lib.join("notes/chapter_one.html"), "<title>Chapter One of the Report</title><p>a</p>");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(names_in(&e.lib.join("notes")), ["Index.HTML", "chapter_one.html"], "{out}");
}

#[test]
fn retitle_does_not_bring_in_its_own_archive_again() {
    let e = Env::new();
    let out_dir = e.tmp.join("out");
    write(&out_dir.join("a/report.html"), "<html><title>Wireguard setup notes</title><body>one</body>");
    let tp = |p: &Path| toml_path(p);
    // the glob reaches the archive folder as well
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\narchive = {}\n",
        tp(&out_dir.join("*/*.html")),
        tp(&out_dir.join("done")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out_dir.join("done/report.html").exists(), "{out}");
    for _ in 0..2 {
        let (code, out) = e.run(&["--retitle"]);
        assert_eq!(code, 0, "{out}");
        assert!(!out.contains("IMPORTED"), "{out}");
    }
    assert_eq!(names_in(&e.lib.join("Research")).len(), 1);
    assert_eq!(names_in(&out_dir.join("done")), ["report.html"]);
}

#[test]
fn retitle_lock_that_can_not_be_made_is_no_busy() {
    let e = Env::new();
    write(&e.lib.join("notes/some_notes.md"), "# Notes on Some Things");
    e.append_cfg("[retitle]\nfolders = [\"notes\"]\nmin_age = 0\n");
    // the data folder is a file: no lock can be made there
    write(&e.data.join("researcher"), "not a folder");
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("FAILED: the retitle lock"), "{out}");
    assert!(!out.contains("BUSY"), "{out}");
}

#[cfg(unix)]
#[test]
fn a_library_variable_that_is_not_utf8_is_a_config_error() {
    use std::os::unix::ffi::OsStrExt;
    let e = Env::new();
    let o = e
        .cmd()
        .env("RESEARCHER_LIBRARY", std::ffi::OsStr::from_bytes(b"/tmp/other\xff"))
        .arg("--config")
        .arg(&e.cfg)
        .arg("--list")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(6), "{out}");
    assert!(out.contains("RESEARCHER_LIBRARY is not valid UTF-8"), "{out}");
}

#[cfg(unix)]
#[test]
fn out_folder_that_is_not_utf8_is_used_as_it_is() {
    use std::os::unix::ffi::OsStrExt;
    let e = Env::new();
    let out = e.tmp.join(std::ffi::OsStr::from_bytes(b"t\xff"));
    let o = e.cmd().arg("--config").arg(&e.cfg).arg("--out").arg(&out).args(["--no-popup", "rust"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(fs::read_dir(&out).unwrap().count() > 0, "the asked folder holds the copies");
    assert!(!e.tmp.join("t\u{FFFD}").exists());
}

#[test]
fn a_profile_preset_with_only_gone_files_is_not_loaded() {
    let (s, _) = profile_env();
    write(
        &s.e.conf_dir.join("profiles.json"),
        r#"{"app": {"presets": {"old": {"code": ["src/old.rs"], "chats": [], "research": ["gone-doc"]}}}}"#,
    );
    let (code, out) = s.e.run(&["--profile", "app", "old", "--start", "code"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("MISSING  code src/old.rs") && out.contains("NOT LOADED"), "{out}");
    let (code, out) = s.e.run(&["--profile", "app", "old", "--start", "research"]);
    assert_eq!(code, 6, "{out}");
    assert!(out.contains("MISSING  gone-doc"), "{out}");
}

#[cfg(unix)]
#[test]
fn setup_that_can_not_save_fails() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    fs::set_permissions(&e.conf_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let (code, out) = e.run_with(&["--setup", "rust"], &[("RESEARCHER_NO_POPUP", "1")]);
    fs::set_permissions(&e.conf_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(out.contains("could not save the defaults"), "{out}");
    assert_eq!(code, 6, "{out}");
}

#[test]
fn init_stores_a_relative_folder_as_a_full_path() {
    let e = Env::new();
    fs::remove_file(&e.cfg).unwrap();
    let o = e.cmd().current_dir(&e.tmp).arg("--config").arg(&e.cfg).args(["--init", "research"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
    let cfg: toml::Table = read(&e.cfg).parse().unwrap();
    let lib = PathBuf::from(cfg["library"].as_str().unwrap());
    assert!(lib.is_absolute() && lib.ends_with("research"), "{lib:?}");
}

#[cfg(unix)]
#[test]
fn retitle_brings_in_two_inbox_files_whose_names_are_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let e = Env::new();
    let inbox = e.tmp.join("in");
    fs::create_dir_all(&inbox).unwrap();
    // windows-1252 names that differ only in the bad byte
    fs::write(
        inbox.join(std::ffi::OsStr::from_bytes(b"caf\xe8.html")),
        "<html><title>Alpha study of the notes</title><body>one</body>",
    )
    .unwrap();
    fs::write(
        inbox.join(std::ffi::OsStr::from_bytes(b"caf\xe9.html")),
        "<html><title>Bravo study of the notes</title><body>two</body>",
    )
    .unwrap();
    e.append_cfg(&format!(
        "[retitle]\nmin_age = 0\n[[retitle.inbox]]\nfiles = {}\nto = \"Research\"\narchive = {}\n",
        toml_path(&inbox.join("*.html")),
        toml_path(&e.tmp.join("arch")),
    ));
    let (code, out) = e.run(&["--retitle"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(names_in(&e.lib.join("Research")).len(), 2, "{out}");
    let (_, out) = e.run(&["--retitle"]);
    assert!(!out.contains("IMPORTED"), "{out}");
}

#[cfg(unix)]
#[test]
fn a_named_pipe_called_index_does_not_hang_the_library_scan() {
    let e = Env::new();
    let pipe = e.lib.join("pipes/index.html");
    fs::create_dir_all(pipe.parent().unwrap()).unwrap();
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    write(&e.lib.join("pipes/notes.md"), "# real notes");
    let (code, out) = e.run(&["--list"]);
    assert_eq!(code, 0, "{out}");
}

// ---------------------------------------------------------------- catalog

#[test]
fn catalog_lists_every_document_and_loads_nothing() {
    let e = Env::new();
    let (code, out) = e.run(&["--catalog"]);
    assert_eq!(code, 0, "{out}");
    let file = e.out.join("catalog.md");
    assert!(out.contains(&format!("CATALOG {} (5 documents)", file.display())), "{out}");
    let text = read(&file);
    for line in
        ["- rust/linux.html", "- rust/memory-a.md", "- rust/memory-b.txt", "- web/seo.md", "- app/roadmap/index.html"]
    {
        assert!(text.lines().any(|l| l == line), "{line} missing in\n{text}");
    }
    assert!(!text.contains(".hidden") && !text.contains("notes.png"), "{text}");
    assert!(!e.usage_file().exists());
}
