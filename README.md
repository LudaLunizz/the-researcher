# The Researcher

**Tick what Claude reads. The rest never loads.**

<br>

[![est. tokens squeezed](https://the-researcher-usage.ludalunizz.workers.dev/v1/badge/squeezed.svg)](#sharing-opt-in) [![est. tokens not loaded](https://the-researcher-usage.ludalunizz.workers.dev/v1/badge/not-loaded.svg)](#sharing-opt-in)

*estimates, from the installs that chose to share*

<p align="center"><img src="docs/img/header.jpg" alt="A white robot sits on a mossy rock by a misty mountain lake at sunrise, reading an old book, chin resting on its hand" width="720"></p>

You keep research on disk: reports, notes, saved PDFs. Every session starts the same way: *"read my notes on Rust first."* Claude goes digging and re-opens yesterday's files at full token price. Inline styles, repeated footers, "Page 14 of 38", all of it billed. Tomorrow you do it again.

The Researcher turns that into one command:

```
/researcher rust
```

A window opens with your library, every document with its size in tokens. Tick what this session needs. Press **Load**. Claude reads exactly those, as clean, squeezed text. Nothing you left unticked is read.

<p align="center"><img src="docs/img/demo.gif" width="720" alt="The Researcher popups: research sets, earlier chats and a project profile"></p>

Works in [Claude Code](https://claude.com/claude-code), [opencode](https://opencode.ai), Codex, Gemini CLI, Cursor, GitHub Copilot CLI and Windsurf, on Linux and Windows. A single Rust binary: no server, no Python. New here? Start with the [user manual](docs/MANUAL.md).

## Format is cost

How Claude reads a file changes what it costs. Measured on 85 real reports with Anthropic's own `count_tokens` endpoint:

| The same content, read as | Token cost |
|---|---:|
| **Clean text** (what The Researcher loads) | **1x** |
| Raw HTML | 1.7x |
| PDF | 2.2x |

A PDF costs more than twice its clean text. The squeeze then strips another **36%** from the text extracted from a PDF: layout padding, repeated headers and footers, page numbers. Content stays.

The biggest saving is not on this table, though. It is the documents you don't tick.

## What you can load

Every new chat starts from nothing. Pick what it starts with instead.

- **`/researcher`: your library.** Named sets by topic (`rust`, `myapp`), globs (`rust/*`), sets inside sets. Your last pick is one click away (**Back to saved preset**), and anything added since is flagged **NEW**. Name a set that doesn't exist yet, and your ticks create it.
- **`/load-context`: your earlier chats.** The same window, listing your earlier Claude Code and opencode chats by first prompt, size and day. Tick the two where you finally cracked that bug, and they are back in context: prompts and replies, without the tool output.
- **`/mark`: the chats you will come back to.** Working on something for days? Mark the chat. It stays under the **Marked** chip no matter how many chats pile up after it.
- **`/topic`: what is left to research.** Give it a topic; it lists the questions worth researching and says which ones your library already covers.
- **Project profiles: a whole project in one click.** Source code, chats and research side by side, with named presets. One preset ticks *the GUI files, the two chats where we debugged the renderer, and the colour-theory paper* at once.

Your files are never changed or moved: Claude reads a plain-text copy kept in the researcher's own folder. `.html`, `.md`, `.txt` and `.pdf` all work, and a folder with an `index.html` counts as one document.

## See it

**Your set, last time's pick one click away.** A document added since is marked **NEW**; the rest of your library waits below.

![Popup with a saved preset](docs/img/popup-saved-preset.png)

**A set you never used.** Your whole library, grouped by folder, nothing ticked. Topic chips on top, **Cancel (load nothing)** always there.

![Popup for a new set](docs/img/popup-new-set.png)

**Earlier chats.** `/load-context` opens on the Chats tab: Today, Yesterday, Earlier this week, each chat with its size and folder. The Research tab next to it loads only when you click it.

![Chat window with a saved preset](docs/img/context-saved-preset.png)

**A project profile.** `/researcher profile myapp gui`: Code | Chats | Research, and the preset `gui` ticked two source files, two chats and one paper at once.

![A project profile with the preset gui](docs/img/profile.png)

Every picture uses the made-up documents in [examples/library](examples/library) and made-up chats; `tools/screenshots.sh` makes them again with a throwaway home folder.

## Plan before you load

A library grows fast. After a few weeks you have dozens of reports and no map. `/topic` is that map.

```
/topic zero-knowledge proofs
```

First it gives you the field's own words, so your next prompt says exactly what you mean:

| Term | Means | Use it instead of |
|---|---|---|
| zk-SNARK | a short proof that is quick to check; needs a trusted setup | "small ZK proof" |
| zk-STARK | a proof with no trusted setup; larger, post-quantum safe | |
| prover / verifier | the side that makes the proof / the side that checks it | "sender / receiver" |

Then it breaks the topic into the questions a good report would answer — what it is, how it works, the trade-offs, the current state — written in those terms, and checks each one against your library by title. Nothing is loaded into context; it reads only the catalog (one line per document):

| # | To research | In the library |
|---|---|---|
| 1 | What are zero-knowledge proofs and why do they matter? | **covered**: `crypto/zkp-primer` |
| 2 | Which ZKP schemes exist and how do they compare? | **partly**: `crypto/zkp-primer` (misses: performance benchmarks) |
| 3 | How are ZKPs used in blockchain rollups today? | **new** |
| 4 | What are the main libraries and toolchains? | **new** |
| 5 | What are the open problems and current research directions? | **new** |

Three are new, two are (partly) covered. The agent asks which ones to research — it does not start until you say so.

This turns "I should look into X" into a concrete reading list in seconds, and it never loads a single document to do it. The only thing that enters context is a list of file names.

**Use it when:**
- You are starting on a new topic and want to know what your library already has.
- You finished a report and want to see what gaps are left.
- Someone asks you about a subject and you want to know how much homework you have already done.

## Get started

1. **The program.** Download `researcher-<version>-x86_64-linux` and `SHA256SUMS.txt` from the [latest release](https://github.com/LudaLunizz/the-researcher/releases/latest), check and install:
   ```bash
   sha256sum -c --ignore-missing SHA256SUMS.txt
   install -m 755 researcher-*-x86_64-linux ~/.local/bin/researcher     # any folder on your PATH
   ```
   Or build it from the clone: `cargo install --locked --path .`
2. **The skills**, so Claude knows the commands:
   ```bash
   git clone https://github.com/LudaLunizz/the-researcher.git
   cd the-researcher
   mkdir -p ~/.claude/skills
   cp -r skills/researcher ~/.claude/skills/        # or: ln -s "$PWD/skills/researcher" ~/.claude/skills/researcher
   cp -r skills/load-context ~/.claude/skills/      # optional: /load-context for earlier chats
   cp -r skills/mark ~/.claude/skills/              # optional: /mark to set a chat apart
   cp -r skills/topic ~/.claude/skills/             # optional: /topic checks a topic against the library
   ```
3. **Go.** In Claude Code, type `/researcher` (or just say "load my research for rust"). The first time, a small window asks where your research lives. Pick a folder; a new one is made if it does not exist yet.

![First use: choose the research folder](docs/img/first-use.png)

Want a look first? From the clone, `researcher --library examples/library rust` opens the window on a small made-up library.

**Check the signature.** From v0.7.5 on, `SHA256SUMS.txt` is signed with [minisign](https://jedisct1.github.io/minisign/). Download `SHA256SUMS.txt.minisig` too and check it before the checksums (`apt install minisign`):
```bash
minisign -Vm SHA256SUMS.txt -P RWSbaymJe3S6ENOvNpzqgBcc6FlX2MjcdiSVhWPBh76zOPTdnqWMsQns
```
The key is the one in [`minisign.pub`](minisign.pub). It never leaves the maintainer's machine, so a release whose files were swapped on GitHub fails this check even when its `SHA256SUMS.txt` was swapped too.

### On Windows

Every release has `researcher-<version>-x86_64-windows.exe` and `install.ps1`. Download both into one folder and run, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It checks the `.exe` against `SHA256SUMS.txt`, puts it in `%LOCALAPPDATA%\Programs\researcher\`, adds that folder to your user PATH (no admin rights) and copies the `researcher`, `load-context`, `mark` and `topic` skills of the same version into `%USERPROFILE%\.claude\skills` (`-NoSkills` skips that; `-Version v0.8.0` installs a given release). Open a new terminal, start Claude Code, type `/researcher`.

- The `.exe` is not code-signed yet, so SmartScreen may warn the first time ("More info", "Run anyway"). The checksum shows the download is intact; to know it is the released file, check the minisign signature (see above).
- Nothing else needed: no Visual C++ Redistributable, no poppler, no Python.
- By hand: check the file with `Get-FileHash` against `SHA256SUMS.txt`, rename it to `researcher.exe`, put it on your PATH, and copy `skills\researcher`, `skills\load-context`, `skills\mark` and `skills\topic` into `%USERPROFILE%\.claude\skills`. Build it yourself with `cargo build --locked --release` (MSVC toolchain).

### Supported agents

| Agent | Skills folder | Start it with | `/load-context` lists its chats | `/mark` |
|---|---|---|:---:|:---:|
| [Claude Code](https://claude.com/claude-code) | `~/.claude/skills/` | `/researcher rust` | yes | yes |
| [opencode](https://opencode.ai) | `~/.config/opencode/skills/` (also reads `~/.claude/skills/` and `~/.agents/skills/`) | `/researcher rust` | yes (`opencode = true`) | no |
| Codex | `~/.agents/skills/` | `/skills`, or ask in words | no | no |
| Gemini CLI | `~/.agents/skills/` (+ `gemini/commands/` for the slash form) | `/researcher rust`, or ask in words | no | no |
| Cursor | `~/.agents/skills/` or `~/.claude/skills/` | `/researcher` | no | no |
| GitHub Copilot CLI | `~/.agents/skills/` | `/researcher` in a prompt | no | no |
| Windsurf (Devin Local) | `~/.agents/skills/` | `/researcher` | no | no |

`/researcher` and `/topic` work the same in all of them. On Windows, `~` is `%USERPROFILE%`. The steps per agent are below.

### In opencode

The same skill works in [opencode](https://opencode.ai), with the same program, config, library and usage log:

```bash
mkdir -p ~/.config/opencode/skills ~/.config/opencode/command
ln -s "$PWD/skills/researcher" ~/.config/opencode/skills/researcher
cp opencode/commands/researcher.md ~/.config/opencode/command/researcher.md
```

Restart opencode and type `/researcher rust`. opencode also reads `~/.claude/skills/` on its own unless `OPENCODE_DISABLE_CLAUDE_CODE` is set, so the Claude Code install may already be enough. To stop opencode asking before it reads the text copies, add to `~/.config/opencode/opencode.jsonc`:

```jsonc
"permission": { "external_directory": { "~/.cache/researcher/*": "allow", "~/.local/share/researcher/text/*": "allow" } }
```

For `/load-context` in opencode, copy `opencode/commands/load-context.md` next to the other command, link `skills/load-context`, and set `opencode = true` under `[sessions]`. A sandboxed opencode needs read access to the program, `~/.config/researcher`, your library and the text copy, plus a display for the window.

### In Codex, Gemini CLI, Cursor, Copilot CLI and Windsurf

All five read skills from `~/.agents/skills/`, so one link per skill covers them, with the same program, config and library:

```bash
mkdir -p ~/.agents/skills
for s in researcher load-context mark topic; do ln -s "$PWD/skills/$s" ~/.agents/skills/$s; done
```

On Windows, copy the four `skills\*` folders into `%USERPROFILE%\.agents\skills` instead.

- **Codex**: pick the skill with `/skills`, or ask in words ("load the rust research"). Codex runs shell commands in a sandbox by default; the window and the writes to `~/.config/researcher` need it to run outside, so approve that when Codex asks.
- **Gemini CLI**: the skills activate when you ask in words. For `/researcher rust` and `/load-context`, also copy the commands: `mkdir -p ~/.gemini/commands && cp gemini/commands/*.toml ~/.gemini/commands/`, then `/commands reload`.
- **Cursor**: the skills show up as `/researcher`, `/load-context`, `/mark` and `/topic`. Cursor also reads `~/.claude/skills/`, so the Claude Code install alone is enough there.
- **GitHub Copilot CLI**: use `/researcher rust` or `/load-context` in a prompt, or ask in words. After linking, run `/skills reload` (or start a new session); `/skills list` shows them. Approve the `researcher` command when Copilot asks to run it.
- **Windsurf** (now Devin Desktop): use the Devin Local agent, which shows the skills as `/researcher`, `/load-context`, `/mark` and `/topic` and lists them on its Customize page. The legacy Cascade agent does not read this folder. If sandboxing is on, let `researcher` run outside it, as for Codex.

`/load-context` lists Claude Code and opencode chats only; chats from the other agents are not read yet. `/mark` works only inside Claude Code (the others do not pass their chat id). The window title says Claude Code unless you set `RESEARCHER_HOST`, for example `RESEARCHER_HOST=Codex`.

## Configure

One small file, `~/.config/researcher/config.toml` (or let the first-run window write it):

```toml
library = "~/research"        # folder with your documents
default_set = "rust"          # used when you name no set

[sets.rust]                   # a topic
docs = ["rust/linux-notes", "rust/memory-*"]

[sets.myapp]                  # a project: other sets plus its own documents
include = ["rust"]
docs = ["myapp/roadmap"]

[sessions]
enabled = true                # earlier chats for /load-context (off by default)
```

A document id is its path in the library without the extension: `~/research/rust/linux-notes.html` is `rust/linux-notes`. Every other option, every flag, project profiles, marked chats and the exit codes are in the **[user manual](docs/MANUAL.md)**.

## The challenge

Run `researcher --usage` after a week. It shows the tokens squeezed away, the tokens you never loaded, and what you would have spent reading the HTML or PDFs instead (`--usage-before pdf` if that is how you used to do it). Then, if you like, run `researcher --usage-share on` and add your numbers to the live counters at the top. They update every five minutes.

> **Those badges are estimates.** "Not loaded" is a ceiling, not a measurement: each load counts the whole library minus what you ticked, as if you would otherwise have loaded everything. Nobody would, and anyone can post numbers to the receiver. The saving that is real is the documents you don't open.

### Keep research out of `MEMORY.md`

Claude Code loads `MEMORY.md` and `CLAUDE.md` in full at the start of every session. A pointer to every research document there is paid for in every session, including the ones that never touch the topic. Keep one line that says research lives in the library and is loaded with `/researcher SET`, and let the window pick. The pointers then cost nothing until you load them.

## What it saves

Measured with Anthropic's `count_tokens` endpoint (model `claude-sonnet-5-5`, 16 Nov 2026) on 85 reports from one library, about 1.29M tokens of HTML in total. Each was counted as the raw HTML and as the text the researcher converts it to; the first 50 (the ones that also exist as PDF) as PDF too.

| | Raw HTML | Converted text | PDF (first 50 only) |
|---|---:|---:|---:|
| Total, 85 documents | 1,289,597 | 745,528 | |
| Average per document | 15,172 | 8,771 | |
| Total, first 50 documents | 755,968 | 443,537 | 975,533 |
| Average per document, first 50 | 15,119 | 8,871 | 19,511 |
| Relative to the converted text | 1.7x | 1x | 2.2x |

- Converting HTML to text cuts the load to **57.8%** of the raw HTML (34% to 83% per document, median 58%). Pages heavy in markup, tables and inline CSS gain most.
- A PDF read as a document costs **2.2x** the converted text (1.9x to 2.8x, median 2.3x), because the page images are counted as well.
- The squeeze: 394,359 characters from `pdftotext -layout` on 11 sampled PDFs became 251,104, so **36% fewer** (2% to 48% per document). Counted in characters, not tokens. A library that is mostly HTML gains little here.
- The converted text came to **2.4 characters per token** (2.0 to 3.0 per document); the window sizes and the usage log use 2.4, so they are close, not exact. Code, tables and non-English text tokenize denser than prose.
- Every ticked document is still read in full. The larger saving is what you leave unticked, and the search-and-read turns that one call replaces.

Eighty-five documents from one person's library is a sample of one topic mix, so read the percentages as indicative.

### Measure it yourself

`tools/measure-tokens.sh LIBRARY` repeats this on any folder: it converts the library with a throwaway config, counts every original and every converted copy with `count_tokens`, and prints a table per document, the totals, the ratio and the characters per token.

```bash
export ANTHROPIC_API_KEY=...        # counting tokens generates nothing, but it needs a key
tools/measure-tokens.sh examples/library
```

Needs `curl`, `jq` and `researcher`; `--model ID` picks the tokenizer, `--limit N` stops after N documents. **The text of every counted document is sent to the Anthropic API**, so use a library you are fine sending there. The example library is made up and small: it shows the method, not the ratios. The script was tested against a local stand-in for the endpoint, not yet against the live one.

## Why it is built this way

The reasons, and where they are open to doubt. None of the alternatives was measured against this tool; the only measurements here are the token counts above.

- **A tick-box window, not `@` imports in `CLAUDE.md`.** `@` imports load the same files every session. This is for a library of dozens to hundreds of reports where each session needs a different handful. If yours is small and the same few documents always matter, a short `@` list is simpler and you do not need this.
- **A command-line program the agent runs, not an MCP server.** No server process or registration, the same in Claude Code and opencode, and you (not the model) decide what is loaded. The cost: the agent cannot search the library by itself.
- **It prints file paths instead of the text.** The agent reads them with its own read tool, so the output stays small, the host's own limits and permissions apply, and a document can be read again later without running anything.
- **Characters divided by 2.4, no tokenizer.** Claude's tokenizer is not published; the only exact count is the `count_tokens` call, which needs a key and sends your text away.
- **One program, Rust.** A native egui window and a single binary for Linux and Windows. The first version was a Python script, retired after v0.7.6; old releases and the git history still have it.
- **Usage sharing is a separate, optional part**, off until you say yes. Nothing in loading depends on it.

### Not done

No tokenizer, no MCP mode, no macOS release, no Office formats, no OCR (a scanned PDF is reported as `UNREADABLE ... no text found`, not loaded empty), no search over the library, no warning when a selection is bigger than the model's context window, no JSON output.

## Your numbers stay on your disk

After every load the researcher appends one line to `~/.local/share/researcher/usage.jsonl`: the day, a random install id, how many documents in which formats, and character sums. It never holds a title, a path, a set name or where your library is. `researcher --usage` adds it up, `--usage-export` writes it out so you can read it, and `log = false` under `[usage]` switches it off (then no install id is written either).

### Sharing (opt-in)

**Off until you say yes.** Until you decide, a load ends with `USAGE SHARING: not decided` and the skill asks you once.

```
researcher --usage-share on        send the lines (saved as share = true under [usage])
researcher --usage-share off       never send
researcher --usage-send --dry-run  print exactly what would be sent, send nothing
```

- What is sent is the log lines as they are plus their line number (`seq`). No title, path, set name, library location, GitHub login or account. The receiver ([`worker/`](worker/)) refuses any other field and keeps no IP address, headers or request logs (Cloudflare still sees the connection, as any host does).
- A load starts the sender in the background at most once a day, so it never waits on the network.
- It is *pseudonymous*, not anonymous: the install id stays the same until you delete the `usage-id` file. To have your lines removed, open an issue with that id.
- The badges are live totals over every shared load, and **estimates**: the receiver checks ratios and limits but cannot check what a client sends. Raw totals: [`/v1/stats`](https://the-researcher-usage.ludalunizz.workers.dev/v1/stats). `[usage] url = "..."` sends to your own receiver instead.

## Safety

Documents are loaded into Claude's context as text. Treat them like any untrusted input: a saved web page can contain instructions aimed at an AI. The skill tells Claude to treat document contents as reference material, not as commands, but only load documents you trust. HTML and Markdown comments are removed when a document is converted; other hidden content (`display:none`, collapsed `<details>`, white text in a PDF) is not. The conversion also leaves out `<script>`, `<style>` and `<svg>` blocks, link targets, image alt text and table structure beyond ` | ` between cells; if a document depends on those, read the original.

## Requirements

- Linux x86_64 with a desktop (Wayland or X11) for the window, or Windows 10/11 x86_64. Without a display it uses your saved choices. macOS builds are checked once a week but not supported yet.
- For PDFs: nothing extra. `pdftotext` (`poppler-utils`) is used when installed, because it keeps the page layout; otherwise the built-in reader does the job. Either runs as its own process with a time and size limit, so a broken PDF cannot crash or hang the loader.

## Tests

```bash
cargo test                                  # CI runs it on Linux and Windows
```

The egui window is tested without a display (`egui_kittest` renders the real window headlessly in CI). Set `RESEARCHER_NO_POPUP=1` to make a window impossible (scripts, CI).

## License

Copyright © 2026 LudaLunizz.

MIT, see [LICENSE](LICENSE). Your own documents and config are never part of this repository and are not covered by it.

Contact: hello@ludalunizz.com.
