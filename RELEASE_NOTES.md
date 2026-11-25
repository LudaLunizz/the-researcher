Usage counts are sent once a day. (#151)

- **Once a day by default.** With sharing on, a load now starts the background send at most once every 24 hours instead of after every load. The lines in between wait in your log and go together with the next send; a failed send is still tried again after the next load. `usage-last-send` next to the log holds when the last send went through.
- **Every load, if you want.** Put `every = "change"` under `[usage]` in `config.toml` to send after every load, as before.
- **Sending by hand is unchanged.** `researcher --usage-send` always sends at once.
- **The badges** can now trail a load by up to a day for installs on the daily send.
- **Nothing else changes:** same command line and files as v0.7.12.

Install (Linux): download `researcher-v0.7.13-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.13-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.13-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
