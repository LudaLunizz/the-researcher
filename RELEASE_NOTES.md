New: `researcher --retitle` gives research from other tools a name in your own style. (#172)

- **Off until you ask.** It only runs when the config has a `[retitle]` section; it is the one command that renames files in your library. `--dry-run` shows what it would do and changes nothing.
- **Inbox folders.** Files from another tool's output folder (for example opencode deep-research runs) are copied in under a name like `Albert Einstein 2026`, with that name set as the page title; an optional command makes the PDF and the original can be moved to an archive folder.
- **Odd names in the library** are renamed too, with the HTML and PDF of a paper kept together. Your sets, saved choices and display names follow the new names, so nothing turns MISSING.
- **Short titles.** A long question-title is shortened by any OpenAI-compatible endpoint you set (only the title and the first lines are sent), or by simple rules when there is none.
- **Safe by design.** Nothing is written over, files still being written are left for the next run, one run at a time, and every change is logged in `retitle.jsonl`. Exit code 11 = another run is busy. See "Renaming documents" in the manual.

Install (Linux): download `researcher-v0.7.20-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.20-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.20-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
