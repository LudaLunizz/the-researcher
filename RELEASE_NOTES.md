Code structure: `popup.rs` and `sessions.rs` are split by concept. (#160)

- **No behaviour change for users.** Same binary, command line, files and exit codes as v0.7.15.
- **Smaller files:** the chooser window is now `popup/` (types, listing, tabs, app, window, first_use, host) and the chat code is `sessions/` (settings, transcript, registry, opencode, commands, context). `ARCHITECTURE.md` lists them.

Install (Linux): download `researcher-v0.7.16-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.16-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.16-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
