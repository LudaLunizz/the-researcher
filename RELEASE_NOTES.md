Fixes for errors that were hidden instead of reported. (#241, #242)

- **Private files.** A failed permission copy when a file is rewritten is now an error, so a private file is never left open. File systems that can not chmod (exFAT) keep working.
- **`[retitle] after`.** The command is skipped, and the run counts as failed, when the list of changes it reads can not be written (before, it could read the list of an earlier run).
- **Answers that could not be read.** An unreadable reply from the LLM or the usage server is an error now, not an empty answer.
- **Usage log, send body and chat manifest** are written without an empty-string fallback.
- **`--profile` without a window.** Says `NO POPUP: chats of the preset not loaded (exit N)` when the chats could not be prepared, instead of dropping them silently.

Install (Linux): download `researcher-v0.7.33-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.33-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.33-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
