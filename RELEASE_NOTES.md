The five smaller bugs left from the code review in v0.7.11. (#148)

- **Unreadable files are not retried on every load.** A document that could not be converted (a broken PDF can take two minutes) is now remembered as unreadable until the file changes, so it no longer eats the window's time on each load. `researcher --sync` tries those files again, for example after you fixed one or installed `pdftotext`.
- **No leftover copies.** When a document's text copy gets a new name, the old file is removed from the text folder.
- **Flags given together all work.** `--usage-share` and `--usage-before` in one command save both; `--usage-share on --usage-send` saves and then sends. `--sync` together with `--context` or `--profile` is refused (exit 2) instead of quietly ignored.
- **Exit codes match the manual.** `--init` over an existing config exits 6 with `CONFIG ERROR` (was 1). If the chooser cannot be started after the first-run window, it exits 6 with `NOT LOADED` (was 0). The manual now also lists the `NOT LOADED` line.
- **Releases appear complete.** A new release stays a draft until the Windows files are attached, so a download never finds a half-made release.
- **Nothing else changes:** same command line and files as v0.7.11.

Install (Linux): download `researcher-v0.7.12-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.12-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.12-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
