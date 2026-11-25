Bug fixes from a full code review: 21 problems fixed in chats, research, profiles and the usage counts. (#145)

- **Chats (`/load-context`).** A ticked chat on a drive that is not mounted (moved chats in `extra_dirs`) keeps its tick when you save a preset. Your own prompts that start with `<` (pasted HTML, a log line) are now loaded; only Claude Code's own wrapped text is left out. `--sessions`, `--marked` and the loaded chat's LAST ACTIVE line show local time, like the rest. A load window no longer overwrites the time chip the setup window remembers. Marks and new names placed in a profile's Chats tab are saved even when no chat is ticked.
- **Research.** On macOS and Windows, `Report.md` and `report.pdf` no longer share one text copy. Two-page PDFs keep lone numbers (years, totals) at the top and bottom of a page. A PDF that pdftotext cannot read is reported in one short line, and a reader that prints many warnings is no longer cut off. Saved files are synced to disk before they replace the old ones.
- **Profiles.** `[profiles.MyApp]` is found by `--profile MyApp`. A profile load whose chats or library could not be read now says `NOT LOADED` and exits 6 instead of 0.
- **Time groups** are right where daylight saving starts at midnight (Chile, Paraguay).
- **Usage counts.** The receiver now names every refused record at once, so a queue with bad records is sent in one retry and can no longer stall for good; a record sent twice no longer uses up the daily room. The log rotates even after a cut-off last line, two loads at the same moment on first use make one install id, and `install.ps1` keeps a skill that an older release does not have.
- **Nothing else changes:** same command line and files as v0.7.10; the only new exit code is the profile case above.

Install (Linux): download `researcher-v0.7.11-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.11-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.11-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
