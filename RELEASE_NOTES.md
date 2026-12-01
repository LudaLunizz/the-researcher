Five fixes from a review round. (#226, #227)

- **Usage counts.** A usage log you deleted by hand no longer makes the sender skip the loads that follow: the new log goes on numbering after the last record sent. A source renamed or deleted while a load runs (`--retitle` on a timer can do that) no longer drops that load's usage record. The receiver refuses a record whose characters no document gave (PDF characters in a load with no PDF, characters with no documents).
- **Code tab.** A build or hidden folder (`src/build`, `.github/workflows`) is read when a `code` glob spells out its path before the first wildcard. `*` and `**/*.rs` still leave it out.
- **Windows.** The `--resume` line quotes curly quotes in a folder name too, because PowerShell ends a `'...'` string at them.

Install (Linux): download `researcher-v0.7.30-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.30-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.30-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
