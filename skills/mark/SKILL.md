---
name: mark
description: Mark this chat so it is found again later under the "Marked" chip of /load-context, for work that will take several days and should not be lost among hundreds of chats. Use when the user types /mark or says "mark this chat", "mark this one", "I will come back to this", "set this chat apart", "unmark this chat", "which chats did I mark".
argument-hint: "[note] | off | list"
---

Mark the chat you are in with The Researcher's `--mark`. The program is `researcher` (the Rust version, on PATH). If `command -v researcher` finds nothing, the program is not installed: tell the user to install it from the latest release (see the README) and stop.

Pick the command from the user's words, then run it in the foreground (no window opens; it takes a second):

- `/mark` or `/mark some words` or "mark this chat" → `researcher --mark="some words"` (the note is optional; give it only when the user gave words, in their own words, one short line). Always join the note with `=`: a note starting with `-` is otherwise read as an option.
- `/mark off`, "unmark this chat" → `researcher --unmark`.
- `/mark list`, "which chats did I mark" → `researcher --marked`.

The program knows which chat this is from Claude Code itself (`CLAUDE_CODE_SESSION_ID`). Marks are saved in `~/.config/researcher/marks.json`; the chat itself is never changed.

Read the output and answer in one line:

- `MARKED ...` / `MARK UPDATED ...` / `ALREADY MARKED ...` → say it is marked (with the note if there is one) and that it is found under the **Marked** chip of `/load-context` (and with `researcher --marked`).
- `UNMARKED ...` / `NOT MARKED ...` → say which.
- `SESSIONS OFF` (exit 7) → earlier chats are opt-in: tell the user to add `[sessions]` with `enabled = true` to `~/.config/researcher/config.toml`, and stop.
- `SESSION ERROR: this chat's id is not known here` → only Claude Code passes its chat id; opencode, Codex, Gemini CLI, Cursor, Copilot CLI and Windsurf do not. Tell the user to mark the chat in the `/load-context` window with its **mark** button once the chat is closed, or by id: `researcher --mark="note" --chat ID`.
- Any other `SESSION ERROR` → show it in one line.

The chats in the `/load-context` window have a **mark** / **unmark** button too, so a chat that was never marked can be set apart there later. Marking changes nothing about what is loaded; it only adds the Marked chip.
