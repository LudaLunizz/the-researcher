`/load-context` can now just load: set `load_only = true` and it replies in one line. The README has a table of the supported agents. (#258, #259)

- **Load only (opt-in).** Put `load_only = true` under `[sessions]` in your config. `researcher --context` then prints `LOAD ONLY` first, and the `/load-context` skill only reads the chats and replies in one line ("Loaded: N chats." or "Not loaded." with the reason), with no summary and no question. Off by default; the manual has the details. (#259)
- **Supported agents table.** The README now shows, per agent (Claude Code, opencode, Codex, Gemini CLI, Cursor, GitHub Copilot CLI, Windsurf), the skills folder, how to start it, and whether `/load-context` lists its chats and `/mark` works there. (#258)

Install (Linux): download `researcher-v0.7.37-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.37-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.37-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README. If you use `load_only`, update the skills too (the `/load-context` skill changed).
