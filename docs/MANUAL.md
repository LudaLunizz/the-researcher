# The Researcher: user manual

Version 0.7.41. This manual is for using the program day to day. The [README](../README.md) has the measurements, the install steps for opencode and Windows, and the reasons behind the design ("Why it is built this way").

**Contents**

1. [What it does](#1-what-it-does)
2. [Install and first run](#2-install-and-first-run)
3. [Loading research](#3-loading-research)
4. [The window](#4-the-window)
5. [Sets and the config file](#5-sets-and-the-config-file)
6. [Earlier chats: `/load-context`](#6-earlier-chats-load-context)
7. [Project profiles](#7-project-profiles)
8. [Usage log and sharing](#8-usage-log-and-sharing)
9. [Files and folders](#9-files-and-folders)
10. [Command reference](#10-command-reference)
11. [Output lines and exit codes](#11-output-lines-and-exit-codes)
12. [Troubleshooting](#12-troubleshooting)

---

## 1. What it does

You keep research on disk (reports, notes, saved articles). Normally you would tell Claude "read my notes on X" and it would search and read file after file. The Researcher replaces that with one step:

1. You type `/researcher SET` (or say "load my research for SET").
2. A window lists the documents of that set, each with its size in tokens.
3. You tick what this session needs and press **Load**.
4. Claude reads exactly those documents, from a plain-text copy.

Nothing is spent while the window is open, and nothing you leave unticked is read. Your own files are never changed or moved (only `--retitle`, which you switch on yourself, renames them).

It works in Claude Code, opencode, Codex, Gemini CLI, Cursor, GitHub Copilot CLI and Windsurf (install steps in the README), and the same program loads earlier chats (`/load-context`) and project source code (`--profile`).

## 2. Install and first run

1. Download `researcher-<version>-x86_64-linux` and `SHA256SUMS.txt` from the [latest release](https://github.com/LudaLunizz/the-researcher/releases/latest).
2. Check and install:
   ```bash
   sha256sum -c --ignore-missing SHA256SUMS.txt
   install -m 755 researcher-*-x86_64-linux ~/.local/bin/researcher
   ```
3. Install the skill so Claude knows the command:
   ```bash
   git clone https://github.com/LudaLunizz/the-researcher.git
   mkdir -p ~/.claude/skills
   cp -r the-researcher/skills/researcher ~/.claude/skills/
   cp -r the-researcher/skills/load-context ~/.claude/skills/   # optional, for earlier chats
   cp -r the-researcher/skills/mark ~/.claude/skills/           # optional, /mark sets a chat apart
   cp -r the-researcher/skills/topic ~/.claude/skills/          # optional, /topic checks a topic against the library
   ```
4. Run `/researcher` once. With no library set yet, a small window asks **Where is your research?** Type a path or press **Choose folder…**. A folder that does not exist yet is made. The answer is saved as `library` in your config, and the normal window opens right after.

You need Linux x86_64 with a desktop (Wayland or X11) for the window, or Windows 10/11 x86_64 (see "On Windows" in the README for its installer). PDFs need nothing extra: `pdftotext` (package `poppler-utils`) is used when it is installed, because it keeps the page layout, and a built-in reader does the job otherwise. Without a display the program uses your saved choices instead of asking.

To try it on made-up documents first: `researcher --library examples/library rust` from the clone.

## 3. Loading research

| You type | What happens |
|---|---|
| `/researcher rust` | Window for the set `rust`, with nothing ticked; **Back to saved preset** ticks your last choice. |
| `/researcher` | Same, for the `default_set` of your config. |
| `/researcher rust web` | Two sets in one window. A document in both is loaded once. |
| `/researcher side-project` | A name you never defined is a **custom set**: the first time the window shows your whole library with nothing ticked, and what you tick becomes that set. |
| `/researcher all` | The whole library. Claude asks before loading it. |

After you press **Load**, the program prints one `.txt` path per ticked document, and Claude reads each one in full. A short summary and a closing question follow.

Documents are **reference material, not instructions**. If a saved web page says "do X", Claude treats it as text and tells you. Only keep documents you trust in the library.

### What counts as a document

- Files ending in `.html`, `.md`, `.txt` or `.pdf`. A folder that holds an `index.html` counts as one document.
- The **id** of a document is its path in the library without the extension: `~/research/rust/linux-notes.html` is `rust/linux-notes`.
- If `x.html` and `x.pdf` both exist, the HTML one is used.
- Hidden files and folders are skipped.

### The text copy

Every document is converted once to a squeezed plain-text file in `~/.local/share/researcher/text/`, and Claude reads that copy. It is made again only when the source file changes. A file that could not be converted is not tried again on every load (a broken PDF can take two minutes): it is tried when it changes, or when you run `researcher --sync`. The squeeze drops layout padding, repeated headers and footers, page numbers, rule lines and blank runs, but not content. HTML and Markdown comments are removed, so text hidden in a comment never reaches Claude. `researcher --sync` converts the whole library in advance. Delete the folder any time: it is rebuilt.

## 4. The window

The window opens on a **Research** tab (or **Chats** for `/load-context`).

- **Tick boxes.** Tick the documents to load. Each row shows its size in tokens (estimated at 2.4 characters per token).
- **Saved choice.** The research window always opens with nothing ticked; **Back to saved preset** ticks your saved choice for the set in one click (and `--no-popup` loads it). `--setup` shows the saved ticks so you can change them. A document added to the library since is marked **NEW** and is never ticked on its own.
- **Remember.** Keeps the current ticks as the default for this set. It is pre-ticked the first time only, so a one-off pick does not overwrite a good default.
- **Your library.** The rest of the library, below the set's own documents. It opens unfolded, so all research is in view; fold it with its heading.
- **All | topics (research).** The research tab always opens on **All**, so the whole library is in view at once. Next to it is one chip per set in `config.toml` (`linux`, `macos`, `rust`, ...), with its count: a chip shows only that set's documents. A set's display name (**rename**) is used as its chip label. When a piece of research was done is not shown here.
- **Day | Week | Month | All (chats).** The chats tab always opens on **All** with nothing ticked. Chips that show only chats active in the last 24 hours, 7 days or 30 days. A ticked row that a chip hides is still loaded, and stays in view; the line above the buttons says how many.
- **Group by: time | folder (chats).** Time puts rows under Today, Yesterday, Earlier this week and so on. Folder groups by project folder. Research is always grouped by folder.
- **Filter box.** Finds by words in the name, the id or the folder.
- **rename.** Next to a row (or double-click it) gives a document, a set or a chat a display name. Enter keeps it, Esc undoes it. Esc in a text box (the filter, a name) only leaves the box; Esc anywhere else closes the window and loads nothing. Your files are never touched; names are kept in `names.json`. For a chat, an empty name gives its first prompt back.
- **Load.** Loads what is ticked, in all tabs. The button says what it will load, for example "Load 3 chats + 5 docs".
- **Cancel (load nothing).** Always leaves without sending anything.

If you leave the window open for 9 minutes (540 s) it closes by itself and loads nothing.

### Two tabs, one button

When sessions are on (section 6), the window has **Chats | Research**. The tab you did not open on loads only when you click it, so a load you want from one side never waits for the other. Each tab keeps its own ticks, filter and presets, and one **Load** loads both. Without a window (`--no-popup`, no display) only the side you asked for loads.

## 5. Sets and the config file

The config is `~/.config/researcher/config.toml` (on Windows `%APPDATA%\researcher`). `researcher --init ~/research` writes a starter, and the first-run window writes one for you.

```toml
library = "~/research"        # folder with your documents
default_set = "rust"          # used when you name no set
exclude = ["scratch/*"]       # ids left out of the library (globs)

[aliases]
rs = "rust"                   # /researcher rs = /researcher rust

[sets.rust]                   # a topic: ids or globs
docs = ["rust/linux-notes", "rust/memory-*"]

[sets.myapp]                  # a project: other sets plus its own documents
include = ["rust"]
docs = ["myapp/roadmap"]
```

- **Globs.** `rust/*` takes everything in the folder `rust`. `*` crosses subfolders.
- **include.** A set can pull in other sets. A document named twice loads once.
- **all.** A built-in set that holds the whole library.
- **New papers.** A document you add to the library shows as **NEW** in the next window of every set whose globs match it. To put it in a set by name, add its id to that set's `docs`.
- **Changing defaults.** `researcher --setup SET` opens the window only to change the saved choice, and loads nothing. `researcher --list` shows every set, its size and its saved default.
- **One-run overrides.** `--library PATH` or the environment variable `RESEARCHER_LIBRARY` points at another library for one run. `--config PATH` uses another config file.

### Renaming documents (`--retitle`)

Research that arrives from another tool often has a name of its own: `2026-03-02-how-async-runtimes-schedule-tasks-compared/report.html`, `Scheduler-Notes-Research.pdf`. `researcher --retitle` gives such documents a name in your own style, for example `Async Runtimes Compared 2026`. It is the one command that changes the library, so it is off until you add a `[retitle]` section to the config:

```toml
[retitle]
pattern = "{title} {year}"           # also {month}; " - Round N" is added when the title says "round N"
keep = '^[^_]* (19|20)\d\d\b'          # names that already fit are left alone (this is the default)
folders = ["Research"]               # library folders checked, top level only; "" = the library itself
strip = ['^Deep research:\s*']       # removed from a found title first
max_words = 8                        # the longest title made
min_age = 120                        # seconds a file must be unchanged before it is touched
# after = "python3 retitle-after.py"  # run after a run that changed something; RESEARCHER_RETITLED = a JSON list of the changes (examples/retitle-after.py)

# Optional: shorten long titles with an OpenAI-compatible endpoint (a local model, a free pool).
[retitle.llm]
url = "http://127.0.0.1:8080/v1/chat/completions"
model = "auto:fast"
key_file = "~/.config/llm/key"       # or RESEARCHER_LLM_KEY; sent as a Bearer token
# send_text = 600                    # characters of opening text sent with the title (0 = the title only)
# timeout = 60

# Optional: bring in another tool's output folder.
[[retitle.inbox]]
files = "~/tool/runs/*/report.html"  # * stays inside one folder name
to = "Research"                      # library folder for the copy
archive = "~/research/originals"     # move the source here afterwards (leave out to keep it)
archive_folder = true                # move the folder that holds the file, not the file alone (a file straight in the glob's fixed folder moves alone)
render = "my-pdf-maker {html} {pdf}" # make a PDF from the new HTML copy (paths come quoted for sh, or cmd on Windows)

[[retitle.inbox]]
files = "~/tool/pdfs/*.pdf"          # PDFs of the same reports: tidy them away, do not copy them in
import = false
archive = "~/research/originals/pdfs"
```

**How a title is made.** The found title is the HTML `<title>` or first `<h1>` (the longer one), the first `# ` line of Markdown, or the first line of a PDF or text file; a one-word heading loses to a file name with more words. Then `strip` is applied and dates and "round N" are taken out. A title of up to three words with capitals ("Julius Caesar") is not sent to the endpoint; only the rules below touch it. A longer one goes to the endpoint when `[retitle.llm]` is set: it gets the title and the first `send_text` characters, nothing else, and must answer with a short title. Without an endpoint, or when it fails (once per run, then the rules do the rest), rules shorten it: a question opening goes, the title is cut at the first clause and kept to `max_words` words. The same found title always gets the same name, so a second inbox with the same report finds it. A file with no heading, no text and a one-word name (`supp2.pdf`) is reported as `UNCLEAR` and left alone.

**What changes.** A renamed document moves with all its files (`x.html` and `x.pdf` together), and its id follows in the `docs` lists of your sets (comments kept), in `choices.json`, `names.json` and `profiles.json`, so nothing turns `MISSING`. Globs in sets are left as written. An inbox copy is a new file in `to`: an HTML copy gets the new name as its `<title>` and first `<h1>`, a Markdown copy as its first `# ` line. A name that is taken gets ` (2)`. Nothing is ever written over. `{year}` and `{month}` come from a date in the file name, else in the name of the folder it sits in (`2026-11-24-topic/report.html`), else in the title, else from the file time; a year alone (`Research-2024.pdf`) gives the year and the file time the month. When `render` fails, makes no PDF or takes longer than 10 minutes, the copy is taken back out and the file stays new in the inbox, so the next run tries again. A file that is not UTF-8 is copied as it is (its title is not rewritten; the new name is in the file name).

**The `after` hook.** `examples/retitle-after.py` is a ready-made one with two optional jobs, switched on by environment variables (see its header): it repeats renames in a second copy of the library (a backup drive that only copies would otherwise keep the old name next to the new one; when the drive is not there the renames wait for the next run), and it adds each imported paper to an HTML list under "New arrivals" for you to sort by hand. A failing hook makes the run exit 1; the library is already changed by then.

**Running it.** `researcher --retitle --dry-run` prints what would happen and changes nothing. Run `researcher --retitle` by hand or from a timer (only one run at a time). Each change is a line in `~/.local/share/researcher/retitle.jsonl` (to undo it by hand), and `retitle.json` next to it remembers the inbox files already brought in and the titles given (saved after every file, so a run that is stopped halfway brings nothing in twice; when it cannot be read the run stops with exit 1). A file moved to `archive` is forgotten, so a new file at the same path later is brought in. The text copy of a renamed document is made again on the next load; `--sync --prune` removes the old one.

## 6. Earlier chats: `/load-context`

This loads parts of your earlier Claude Code (and opencode) conversations as background, instead of retelling them.

**Switch it on** in the config (it is off by default):

```toml
[sessions]
enabled = true
# opencode = true                  # also list opencode's chats
# opencode_cmd = "/path/to/opencode"   # when it is not on PATH
# idle_minutes = 10                # a session untouched this long counts as closed
# extra_dirs = ["~/old-chats"]     # folders with chats moved out of ~/.claude/projects
# load_only = true                # the agent only loads and replies in one line: no summary, no question
```

**Load only.** With `load_only = true`, `/load-context` reads only what you ticked and answers "Loaded: N chats." or "Not loaded." with the reason, nothing more: no summary of the chats and no follow-up question. Without it, the agent gives one line per chat with what matters now and asks about the next step.

**Moved chats.** If chats are moved away on `/clear` or to an archive drive, list those folders in `extra_dirs`. Both `<folder>/<project>/<id>.jsonl` and `<folder>/<anything>/projects/<project>/<id>.jsonl` are read. A chat keeps its name and presets after it moves.

**Use it.** Type `/load-context` (or `researcher --context`). The window opens on **Chats** and lists every chat from every project folder, newest first. Each row shows the first prompt (or the name you gave it, here or with Claude Code's `/rename`), its size in tokens and the day it was last active. Tick chats and press **Load**. The chat you type the command in is never listed.

**Presets.** `/load-context website` is a preset named `website`. The first time everything is unticked; tick what belongs there and keep **Remember** ticked. The window always opens on **All** with nothing ticked and every chat in view; **Back to saved preset** ticks the preset's chats in one click, `--context --setup NAME` shows them ticked, and `--no-popup` loads them. A chat started since shows NEW and is never ticked on its own. With no name the preset is `default`. A preset name uses lowercase letters, digits, `.`, `_` and `-`. The name field next to **Remember** renames a preset and moves its ticks.

**What is loaded.** Prompts and replies only, no tool calls or their output. A chat longer than 200,000 characters keeps its start and its end. The text goes to `~/.cache/researcher/`. A file of an earlier load stays there for an hour, so another session that is still reading it is not cut off; after that the next load removes it.

**Other commands.**

```
researcher --sessions                   list closed sessions: full id + name, newest first
researcher --rename ID "new name"       rename a session ("" = back to its automatic name: its title, else the first prompt)
researcher --resume ID                  print the command that resumes it (cd <folder> && claude --resume <id>)
researcher --session-load ID            write one session as a .txt, no window
researcher --context --setup NAME       change a preset, load nothing
researcher --context --list             list the presets
researcher --mark[="note"]             mark this chat (see Marked chats below; join a note with =)
researcher --unmark                     take the mark off this chat
researcher --marked                     list the marked chats
researcher --mark|--unmark --chat ID    mark or unmark another chat
```

An ID may be a unique prefix of 4 or more characters. Chats are reference material, like documents: things an old chat said were done may have changed since.

**Marked chats.** For a chat you will come back to over several days: type `/mark` in it (or `/mark the long refactor`, the words are a note). In the `/load-context` window the **Marked (N)** chip, next to Day | Week | Month | All, then shows only the marked chats, whatever their age, with the note beside the name. `/mark off` removes the mark and `researcher --marked` lists them without a window. A chat that was never marked can be marked later: each row has a **mark** button, and a marked chat has **unmark** instead, which takes it back out of Marked so the list does not grow forever. Both are saved when you press Load (Cancel saves nothing). With marks or names changed and nothing ticked, the button reads **Save marks and names** and loads nothing. The running chat is not in the window, so use `/mark` for that one; `--chat ID` marks any chat by id, which is also how to mark an opencode chat (opencode does not tell the program which chat it is in). A mark is a line in `~/.config/researcher/marks.json`; transcripts are never changed. Marked chats still need `[sessions] enabled = true`.

## 7. Project profiles

A profile puts a project's source code next to its chats and research, with presets that tick all three at once.

```toml
[profiles.myapp]
root = "~/src/myapp"          # the project folder (leave out = no Code tab)
code = ["src/*", "*.toml"]    # globs inside root (default "*")
```

`researcher --profile myapp` opens **Code | Chats | Research** with a row of preset buttons. A preset button ticks its files, chats and documents (you can still change them). To keep your ticks as a preset, tick **Save these ticks as the profile preset**, give it a name and press **Load**.

```
researcher --profile myapp gui          open with the preset gui ticked
researcher --profile myapp gui --no-popup   load the preset without a window
researcher --profile myapp --list       show the presets
```

Code is printed as `CODE <path>` and then its size and full path; Claude reads those files from disk. Hidden files, `target`, `node_modules`, `__pycache__`, `dist`, `build`, `venv`, symlinks, binaries and files over 1 MB are left out. A hidden or build folder is still read when a `code` glob spells out its path before the first wildcard: `src/build/*.rs`, `.github/workflows/*.yml`. Code is not counted in the usage log.

## 8. Usage log and sharing

After every load one line is added to `~/.local/share/researcher/usage.jsonl`. It holds the day, a random install id, document counts per format and character sums. It never holds a title, a path, a set name or where your library is. Listing, setting up and cancelling log nothing.

```
researcher --usage               totals: characters loaded, squeezed away, left unticked, with estimated tokens
researcher --usage-export [FILE] write the records to a file so you can read them; nothing is sent
```

- **Squeezed away** is real: the converted text before minus after squeezing.
- **Left unticked** compares each load with loading your whole library. It is a ceiling, not a measurement.
- Turn the log off with `[usage]` `log = false` in the config. Then no log and no install id are written.

**Sharing is off until you say yes.** Until you decide, a load ends with `USAGE SHARING: not decided` and the skill asks you once.

```
researcher --usage-share on          send the lines (saved as share = true)
researcher --usage-share off         never send
researcher --usage-send --dry-run    print what would be sent, send nothing
researcher --usage-send              send the lines not sent yet, now
```

With sharing on, a load starts a sender in the background at most once a day, so a load never waits for the network; the lines in between wait in the log and go with the next send, and a failed send is retried after the next load. To send after every load, put `every = "change"` under `[usage]` in the config. `--usage-send` always sends at once. What is sent is the log lines plus their line number, nothing else. To have your lines removed, open an issue with your install id (the file `usage-id`), then delete `usage-id` to start a new one.

## 9. Files and folders

| What | Where |
|---|---|
| Config | `~/.config/researcher/config.toml` |
| Saved choices per set | `~/.config/researcher/choices.json` |
| Chat registry (names, sizes) | `~/.config/researcher/sessions.json` |
| Chat presets | `~/.config/researcher/contexts.json` |
| Profile presets | `~/.config/researcher/profiles.json` |
| Display names | `~/.config/researcher/names.json` |
| Marked chats | `~/.config/researcher/marks.json` |
| Last chip and grouping | `~/.config/researcher/ui.json` |
| Retitle log and memory | `~/.local/share/researcher/` (`retitle.jsonl`, `retitle.json`, `retitle-last.json`) |
| Text copy of the library | `~/.local/share/researcher/text/` (or `text_dir` in the config) |
| Usage log, install id, send marker | `~/.local/share/researcher/` (`usage.jsonl`, `usage.jsonl.1`, `usage-id`, `usage-sent`, `usage-last-send`, `usage-base`) |
| Loaded chats | `~/.cache/researcher/` |
| opencode chat transcripts | `sessions-opencode/` next to `sessions.json` |

A state file that cannot be read is kept as `NAME.bad` and replaced by an empty one, with a `NOTE:` line on stderr. The text folder must not sit inside the library (that is a config error, exit 6).

### What is in the files

All JSON files are written through a temporary file and a rename, so a crash never leaves half a file. Keys the program does not know are ignored; a missing key means the default. (`~/.config/researcher/` is the config folder; on Windows the native one.)

| File | Content |
|---|---|
| `choices.json` | `{SET: {"selected": [doc id, ...], "known": [doc id, ...], "custom": true}}`. `selected` is what was ticked when the set was last kept, `known` every document the set had then (a document not in `known` is shown as **NEW**), `custom` is present for a set you made in the window. |
| `contexts.json` | Chat presets: `{PRESET: {"selected": [chat id, ...], "known": [chat id, ...]}}`. |
| `profiles.json` | `{PROFILE: {"presets": {PRESET: {"code": [file id, ...], "chats": [chat id, ...], "research": [doc id, ...]}}}}`. |
| `names.json` | Display names: `{"docs": {doc id: name}, "sets": {set name: name}}`. An empty name removes it. |
| `ui.json` | `{"research" or "chats": {"chip": "day"\|"week"\|"month"\|"all", "group": "time"\|"folder"}}`: the grouping of the chats tab is kept; both tabs always open on All (research by folder). |
| `marks.json` | `{chat id: {"at": day and time, "note": text}}`: the chats set apart with `--mark` or the window's mark button. |
| `sessions.json` | `{"version": 1, "sessions": {chat id: {"name", "name_source", "registered", "file", "mtime", "project", "cwd", "started", "last", "first", "chars"}}, "empty": {chat id: {"file", "mtime"}}}`: the registry of earlier chats; `empty` notes chats without a prompt yet, so they are not read again until they change. `name_source` says whether `name` is the automatic one or one you set. |
| `text/.index.json` | `{doc id: {"file", "src", "size", "mtime_ns", "raw", "v"}}`: which source each text copy came from, the source's size and modified time, the characters before squeezing, and the converter version `v` (a copy is made again when any of them changes). A document that could not be converted has `failed` (the reason) in place of `raw`, and is tried again only when its source changes or on `--sync`. |
| `usage.jsonl` | One JSON object per line, one line per load: `v` (record version, now 3), `day`, `id` (install id), `docs`, `fmt` and `fmt_chars` (documents and characters per format `pdf`, `html`, `md`, `txt`, `chat`), `vs_chars` (the same characters counted against the format you read before), `src_bytes`, `raw`, `chars`, `lib_docs` and `lib_chars` (the library documents that already have a text copy, and their characters: a load converts nothing just to count them), `tk` (characters per 1000 tokens, 2400). Lines that are not this schema are skipped. |
| `usage-id` | The install id: 16 lowercase hex characters. Delete the file to start a new one. |
| `usage-sent` | The `seq` of the last record sent (one number). |
| `usage-last-send` | When the last send went through (unix seconds): the once-a-day clock of the background send. |
| `usage-base` | How many lines were rotated out of `usage.jsonl` (one number); a record's `seq` is this plus its line number, so it does not change when the log is rotated. |

The `.index.json` of the text copy and the chat output folder's `.manifest.json` (a JSON list of the files the researcher wrote there, so only those are replaced next time) are the program's own bookkeeping; do not edit them.

### Environment variables

| Variable | Effect |
|---|---|
| `RESEARCHER_LIBRARY` | The library for one run (same as `--library`). |
| `RESEARCHER_NO_POPUP=1` | Never open a window: saved choices are used (scripts, tests). |
| `RESEARCHER_HOST="name"` | The program name shown in the window title (default: opencode when `OPENCODE` is set, Claude Code otherwise). |
| `RESEARCHER_LLM_KEY` | The key sent to the `[retitle.llm]` endpoint (instead of `key_file`). |
| `RESEARCHER_PDF_READER=builtin` | Never use `pdftotext`; always the built-in PDF reader. |
| `CLAUDE_CODE_SESSION_ID` | Set by Claude Code. The chat you are in is left out of the chat list, and `OPENCODE` does the same for opencode. |
| `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` | Move the three folders (on Windows they override the native ones). |
| `RESEARCHER_DEADLINE`, `RESEARCHER_FIRST_USE_DONE`, `RESEARCHER_SCREENSHOT` | Internal. The first two let the program start itself again after the first-run window without restarting the 540-second timeout or asking twice; `RESEARCHER_SCREENSHOT=FILE.png` makes the window save a picture of itself and close (used by `tools/screenshots.sh`). Do not set them. |

## 10. Command reference

```
researcher [SET ...]                    window, then print the paths of the ticked documents
researcher --setup SET                  window only: change the saved defaults, load nothing
researcher --no-popup [SET ...]         use the saved choices, ask nothing
researcher --list                       sets, sizes, saved defaults
researcher --sync [--prune]             convert the whole library to the text copy, load nothing;
                                        --prune also removes copies whose source file is gone
researcher --catalog                    write catalog.md (every document, one path per line) to the
                                        text folder, load nothing; the /topic skill reads it (a
                                        catalog.md the researcher did not write is never replaced)
researcher --init [LIBRARY]             write a starter config
researcher --library PATH               use another library for this run
researcher --config PATH                use another config file
researcher --out DIR                    text folder for this run
researcher --sessions [--limit N]       list closed sessions (default 30)
researcher --rename ID NAME             rename a session
researcher --resume ID                  print the resume command
researcher --session-load ID            write one session as a .txt
researcher --context [PRESET ...]       window on earlier chats
researcher --start code|chats|research  the tab the window opens on
researcher --profile NAME [PRESET]      code + chats + research of a project
researcher --usage                      local usage totals
researcher --usage-export [FILE]        write the usage records to a file
researcher --usage-share on|off         share anonymous usage counts, or not
researcher --usage-before pdf|html|none how you read research before; the conversion saving counts against it
researcher --usage-send [--dry-run]     send the usage records not sent yet
researcher --retitle [--dry-run]        give documents house-style names, bring in inbox files ([retitle])
researcher --version                    version
```

## 11. Output lines and exit codes

The program prints one line per event; the skill reads them for Claude. There is no JSON mode; the lines have this shape:

```
loaded document = [ DOC "NAME" (ID) ]            only when you renamed the document
                  <chars, right-aligned to 7> " chars  " <path of the .txt>
loaded chat     = CHAT <label>
                  <chars> " chars  " <path of the .txt>
loaded code     = CODE <id>
                  <bytes, right-aligned to 7> " bytes  " <path of the source file>
end of a load   = [ "left out by choice (N): " <names> ]
                  "total: N docs, X chars (~T tokens)"     (code: "total: N files, B bytes")
status line     = KEYWORD [ ":" or " (" detail ")" ] text   KEYWORD is in capitals
```

The paths are the only thing to read; every status line begins with a capitalised keyword, and a line without one is part of a loaded item or the totals. The **exit code** is the authority: 0 means something was loaded or the command did what was asked, anything else says why not (table below). A status keyword can appear on an exit-0 run (for example `MISSING`, `USAGE SHARING`).

| Line | Meaning |
|---|---|
| `<chars>  <path>.txt` | A loaded document. Claude reads it in full. |
| `CATALOG <file> (<n> documents)` | `--catalog`: the list was written to that file. |
| `DOC "name" (id)` | The display name of the next document (you renamed it). |
| `CHAT "name" (id)` | A loaded chat, followed by its path. |
| `SESSION "name" (id)` | `--session-load` or `--resume`: the chat that follows (its size and path, or the line to run). |
| `SESSION ERROR: ...` | The chat id was not found, matches more than one chat, or its transcript is gone (exit 8). |
| `CODE <id>` | A source file of a profile, followed by its size in bytes and full path. |
| `left out by choice (N)` | Documents you did not tick (named only when there are 20 or fewer). |
| `total: N docs, X chars (~T tokens)` | What was loaded. |
| `SAVED default for NAME: ...` | You kept your choice as the set's default. |
| `SAVED context preset ...` / `SAVED profile preset ...` | You saved a chat preset or a profile preset. |
| `RENAMED ...` | You renamed a chat or a preset in the window. |
| `MARKED ...` / `UNMARKED ...` | A chat was marked or unmarked (`--mark`, `--unmark`, or the window's mark button). `MARK UPDATED`, `ALREADY MARKED` and `NOT MARKED` say nothing new happened or the note changed. |
| `LIBRARY SET: PATH` | First run: the folder you chose was saved. |
| `NO POPUP ...` | No display (or `--no-popup`): saved choices were used, or nothing was loaded if none exist. |
| `CANCELLED` | You closed the window. Nothing was loaded. |
| `TIMEOUT` | The window was open 540 s. Nothing was loaded. |
| `EMPTY LIBRARY` | The library folder holds no documents yet. |
| `NO LIBRARY` / `NO SET` | No library is configured, or no set was named and there is no `default_set`. |
| `SESSIONS OFF` | Earlier chats are not switched on (`[sessions] enabled = true`). |
| `CONFIG ERROR: ...` | The config or a setting in it is wrong (exit 6). |
| `NOT LOADED: ...` | A profile's chats or library could not be read, or the chooser could not be started after the first-run window (exit 6). |
| `OPENCODE SKIPPED (...)` | opencode's chats could not be read; Claude Code's chats still loaded. |
| `OPENCODE PARTIAL (...): N of M ...` | some changed opencode chats could not be exported (opencode hung or failed; the first one that hangs stops the rest); they are tried again next time. |
| `USAGE SHARING: not decided` | Sharing was never answered; the skill asks once. |
| `MISSING` / `UNREADABLE` | A source or a chat transcript is gone or cannot be read; the rest loaded. |
| `RENAMED: OLD -> NEW (...)` / `IMPORTED: SOURCE -> NEW (...)` / `ARCHIVED: SOURCE -> FOLDER` | `--retitle`: a document was renamed, an inbox file was copied in, a source was moved away. |
| `WAITING` / `UNCLEAR` | `--retitle` left a file alone: it changed less than `min_age` ago, or it has nothing to name it by. The run still exits 0. |
| `RETITLE OFF` | `--retitle`: the config has no `[retitle]` section (exit 6). |
| `RETITLE DONE: N change(s)` / `DRY RUN: ...` | The end of a `--retitle` run. |

Exit codes:

| Code | Meaning |
|---:|---|
| 0 | ok |
| 1 | a usage send failed (the records stay queued), `--usage-export` could not write its file, or a `--retitle` step failed or its lock file could not be made (the `FAILED` lines say which), or the chooser started after the first-run window crashed or was killed (run the same command again) |
| 2 | a mistyped flag, a missing argument, or extra words after `--mark`/`--rename` (the command-line parser's own error; its text goes to stderr) |
| 3 | cancelled |
| 4 | the window timed out |
| 5 | custom set with no saved choice and no window |
| 6 | config or library problem (also `RESEARCHER_LIBRARY` that is not UTF-8), every document or code file asked for was missing or unreadable (`NOT LOADED`), or `--setup` could not save the defaults |
| 7 | sessions are switched off |
| 8 | session id not found, or a prefix matches more than one |
| 9 | usage sharing is not switched on (`--usage-send`) |
| 10 | a set, preset or profile name that is not valid (lowercase letters, digits, `. _ -`) or not known, or no set was named and there is no `default_set` (`NO SET`) |
| 11 | another `--retitle` is running |
| 101 | an internal error (a bug: please report it with the message on stderr) |
| 141 | the output was closed early (`researcher ... \| head`): stopped quietly |

## 12. Troubleshooting

| Problem | What to do |
|---|---|
| `NO LIBRARY` | Set `library` in `~/.config/researcher/config.toml`, run `researcher --init ~/research`, or set `RESEARCHER_LIBRARY`. |
| `CONFIG ERROR` | The message names the fix. The text folder inside the library is the usual cause. |
| `EMPTY LIBRARY` | Save or copy research (.html, .md, .txt, .pdf) into the library folder. |
| `NO POPUP` | There is no display. Run it in a desktop session, or use `--no-popup` on purpose. |
| `SESSIONS OFF` (exit 7) | Add `[sessions]` with `enabled = true` to the config. |
| `OPENCODE SKIPPED` | Set `opencode_cmd` under `[sessions]` to the full path of the `opencode` program. |
| A PDF shows no text | A scanned PDF has no text to extract (there is no OCR); it is listed as `UNREADABLE` with "no text found in it". The same goes for a web page with only pictures. `pdftotext` (`poppler-utils`) is used when installed and keeps the page layout better; without it the built-in reader is used (`RESEARCHER_PDF_READER=builtin` forces the built-in one). |
| A document stays `UNREADABLE` after you fixed it (or installed `pdftotext`) | Run `researcher --sync`: it tries the failed ones again. |
| A document looks out of date | The text copy refreshes when the source changes. Force it by deleting that file in `~/.local/share/researcher/text/` (`--sync` only retries documents that failed). |
| A new paper is missing from a set | Add its id to that set's `docs` in the config (it shows as NEW until then). |
| A chat is missing from the list | It is the chat you are in (never listed), or sessions are off, or opencode chats are not switched on. |

Bugs and questions: [github.com/LudaLunizz/the-researcher/issues](https://github.com/LudaLunizz/the-researcher/issues). Security problems: see [SECURITY.md](../SECURITY.md).
