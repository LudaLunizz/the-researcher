A script to reproduce the token measurement behind the README.

- **New: `tools/measure-tokens.sh`.** It converts a library with the researcher and counts every original and every converted copy with Anthropic's `count_tokens` endpoint (HTML, Markdown and text as text, PDFs as document blocks). It prints a table, the totals, the ratio and the characters per token. Try it on the made-up `examples/library`; it needs `ANTHROPIC_API_KEY`, curl and jq, and it sends the counted documents to the Anthropic API. The README has a "Measure it yourself" section. (#135)
- **Checked live:** run against the real endpoint on 25 Nov 2026 (model `claude-sonnet-5-5`, 3 example documents: the text came to 99.1% of the original at 2.83 characters per token; these examples are already plain Markdown, so there is little to squeeze).
- **Nothing changes for the binary itself:** same command line, files, exit codes and text copies as v0.7.7.

Install (Linux): download `researcher-v0.7.8-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.8-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.8-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
