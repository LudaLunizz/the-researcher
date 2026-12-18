The skills now install in GitHub Copilot CLI and Windsurf too. (#254)

- **GitHub Copilot CLI and Windsurf** (now Devin Desktop, Devin Local agent). Both read skills from `~/.agents/skills/`, the same folder as Codex, Gemini CLI and Cursor, and run them as `/researcher`, `/load-context`, `/mark` and `/topic`; the README has a note per agent. The legacy Cascade agent in Windsurf does not read that folder. `/load-context` still lists Claude Code and opencode chats only, and `/mark` works only in Claude Code.
- No change in the program itself since v0.7.35.

Install (Linux): download `researcher-v0.7.36-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.36-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.36-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
