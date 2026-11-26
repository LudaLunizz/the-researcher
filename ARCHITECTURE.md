# Architecture

One crate, two targets: the library `the_researcher` (`src/lib.rs`) holds everything, and the
binary `researcher` (`src/main.rs`) only calls `the_researcher::run()`. The library exposes that
one function; the modules are private, so `cargo doc --document-private-items` is the map.

| Module | What it does |
|---|---|
| `cli` | Argument parsing (clap) and the flow of one load: config, sets, popup or saved choices, text copies, output lines, exit codes |
| `library` | The research library on disk, `config.toml`, sets and aliases, the popup sections, saved choices |
| `text` | Document to plain text (HTML, Markdown, text, PDF), the token squeeze, the persistent text copy |
| `sessions` | Earlier chats (Claude Code and opencode): registry, names, loading a chat, presets |
| `marks` | Chats the user marked (`marks.json`) |
| `code` | Source files of a project profile (the Code tab) |
| `popup` | The chooser window (egui/eframe), first-use folder window, screenshots for the README |
| `bands` | Day/Week/Month chips and the Today/Yesterday headings (jiff dates) |
| `state` | Small state files: display names, window look |
| `usage` | The local anonymous usage log and the opt-in daily send to the receiver |
| `config_edit` | Writing `config.toml` (starter config, one-line edits that keep comments) |
| `util` | Small helpers (paths as strings, atomic writes, JSON output, Python-like string functions) |

`worker/` is the separate Cloudflare Worker that receives the usage records; it shares no code
with the crate.

Rules that hold everywhere: nothing in the user's library is changed; the researcher's own
folders are mode 700; errors are enums (`thiserror`) and `cli` turns them into exit codes; the
window is never opened from a test (`RESEARCHER_NO_POPUP=1`).
