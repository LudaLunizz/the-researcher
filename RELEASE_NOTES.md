New `/topic` skill, and the skills now install in Codex, Gemini CLI and Cursor. (#249, #250)

- **`/topic`.** Give it a topic; it lists 5-10 things worth researching and marks each one covered, partly covered or new against your library, by title. Nothing is loaded into context.
- **`researcher --catalog`.** Writes `catalog.md` (one line per library document, its path inside the library, `/` on every OS) into the text folder and loads nothing. `/topic` reads it.
- **Codex, Gemini CLI and Cursor.** All three read skills from `~/.agents/skills/`; the README has the install steps per agent. Gemini CLI gets `/researcher` and `/load-context` commands in `gemini/commands/`. `/load-context` still lists Claude Code and opencode chats only, and `/mark` works only in Claude Code.
- **serde_json 1.0.157** (RUSTSEC-2026-0649, RUSTSEC-2026-0650).

Install (Linux): download `researcher-v0.7.35-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.35-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.35-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
