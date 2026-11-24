The front page got a rewrite, and Windows is now fully supported.

- **README rewrite:** the intro leads with the pain point and the token-cost table, challenges you to add your usage numbers to the live counters, and lists features concisely — including earlier chats as context and project profiles.
- **Windows port:** built-in PDF reader (no `pdftotext` needed), `opencode.cmd` support, PowerShell resume line, and tests on Windows. Every release now ships a Windows `.exe` and an `install.ps1` script.
- **Help text:** `researcher --help` and the module headers now show the new tagline.

Install (Linux): download `researcher-v0.7.3-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.3-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.3-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
