Small update, no change in how the loader works.

- **New tagline:** The Researcher is now described as "a research and context loader for AI agents" in the README and in the package description (it loads saved research and past chats, for Claude Code and opencode alike).
- **README:** the two usage badges now sit above the header picture.
- Linux x86_64 binary only for now; PDFs still need `pdftotext` (poppler-utils). The Windows and macOS builds are checked in CI.

Install: download `researcher-v0.7.2-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.2-x86_64-linux ~/.local/bin/researcher
```

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
