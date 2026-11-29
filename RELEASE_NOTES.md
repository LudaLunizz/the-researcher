Ten bug fixes found in review. (#194, #195)

- **A new file at an old inbox path comes in.** A tool that always writes the same name (`report.html`) had its next report archived but never copied into the library.
- **A stopped run makes no doubles.** `--retitle` saves what it did after every file and puts renamed ids into your sets straight away, so a run killed halfway brings nothing in twice and leaves nothing `MISSING`.
- **Inbox files in other encodings come in.** HTML or Markdown that is not UTF-8 failed on every run; it is now copied as it is, with its title read right.
- **An unreadable ledger stops the run.** `retitle.json` that can not be read is no longer replaced by an empty one (which brought every inbox file in again); the run exits 1.
- **One run at a time, really.** Two runs that both found an old lock could both go; a run that is busy keeps its lock fresh.
- **A hanging render is stopped.** A `render` command gets 10 minutes per file.
- **`archive_folder` keeps your inbox folder.** A file straight in the glob's folder (`~/out/*.html`) is archived alone, not with the whole folder.
- **An honest count.** The summary counts only changes that were made, not a failed import or move.
- **No lost marks.** Two marks at once (or a mark while the window saves) no longer lose one.
- **opencode off means off.** With `opencode` switched off, its chats from before are no longer listed or loaded; switched on again, they are back.

Install (Linux): download `researcher-v0.7.26-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.26-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.26-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
