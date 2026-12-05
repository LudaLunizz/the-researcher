Code cleanup, no change in behaviour. (#245, #246)

- **Lint.** `cargo deslopfy` reports 0 findings (was 96). A leftover file that is already gone is not an error and any other failure to remove one is said on stderr; the two popup windows share one close routine; the tests use unique temp folders.
- **Best-effort steps** (lock files, directory scans, usage counters) now say in the code why a failure there cannot matter.

Install (Linux): download `researcher-v0.7.34-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.34-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.34-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
