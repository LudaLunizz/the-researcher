Security fixes from the November security review.

- **Links stay inside your library:** a linked file in the research folder is read only when it points to a file inside that folder, so a link can't pull a file from elsewhere into Claude's context. Links to folders were already skipped. (#122)
- **Private folders:** the researcher's own folders (cache, data with the text copy, config with the chat list) are made for your user only (mode 700), and existing ones are closed to 700 on the next run. Folders you pick yourself (`--out`, `text_dir`) keep their permissions. (#122)
- **PDF limit in the Python version:** `pdftotext` is stopped after 120 s or 64 MB of text, as the Rust version already did. (#122)
- **Usage Worker rate limit:** the usage receiver now takes at most about 30 posts a minute per client; the IP is only the limiter's key and is never stored. A refused send keeps its queue for later. (#123, PR #124)

Install (Linux): download `researcher-v0.7.5-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.5-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.5-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
