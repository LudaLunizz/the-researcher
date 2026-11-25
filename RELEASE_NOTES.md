All your research in view when the window opens, and topics instead of dates.

- **Research opens on All.** The research tab always opens on **All**, grouped by folder, with the whole library unfolded, so you never have to look for the list. (#141)
- **Topic chips.** In the research tab, one chip per set in your `config.toml` (with its count) replaces Day | Week | Month: a chip shows only that topic. A set's display name is used as its label. When a piece of research was written is not this window's job.
- **Nothing pre-ticked.** Both the research and the chats window open with nothing ticked. **Back to saved preset** ticks your saved choice in one click, `--setup` still shows the saved ticks, and `--no-popup` still loads them. Remember starts off unless the set has no preset yet, so a one-off pick never replaces a saved one.
- **Chats (`/load-context`).** Also opens on **All** with every chat in view; Day | Week | Month and Marked stay as chips, and the time/folder grouping is still remembered.
- **Badges** in the README always show two decimals (1.06M, 72.34M). (#142)
- **Nothing else changes:** same command line, files and exit codes as v0.7.9.

Install (Linux): download `researcher-v0.7.10-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.10-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.10-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
