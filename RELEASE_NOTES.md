A bug fix in the chooser window.

- **Ticked rows stay in view:** a tab reopens on the time chip you used last (for example Day). A preset item older than that chip was ticked, so it loaded, but the chip hid it, and the only way to untick it was to switch the chip to All. Now a ticked row always shows, whatever the chip, and stays in view once unticked so a misclick can be undone. Same in the Python GTK window. (#118, PR #119)

Install (Linux): download `researcher-v0.7.4-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.4-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.4-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
