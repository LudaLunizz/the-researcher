Mark a chat so you find it again.

- **New: `/mark`.** In a chat you will come back to over several days, type `/mark` (or `/mark the long refactor`; the words are a note). In the `/load-context` window a new **Marked (N)** chip, next to Day | Week | Month | All, then shows only the marked chats, whatever their age, with the note beside the name. `/mark off` takes the mark away and `researcher --marked` lists them without a window. (#137)
- **Mark from the list.** Every chat row in the window has a **mark** / **marked** button, so a chat that was never marked can be set apart later; it is saved when you press Load.
- **Command line:** `researcher --mark [NOTE] [--chat ID]`, `--unmark`, `--marked`. Marks live in `marks.json` next to the config; your chat transcripts are never touched. In opencode the program cannot tell which chat it is in, so mark there with `--chat ID` or the window's button.
- **New skill:** `skills/mark` (`cp -r skills/mark ~/.claude/skills/`); `install.ps1` copies it too.
- **Nothing else changes:** same loading, files and exit codes as v0.7.8.

Install (Linux): download `researcher-v0.7.9-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.9-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.9-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
