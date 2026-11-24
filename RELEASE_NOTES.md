Fixes and clearer documentation from the November review of v0.7.4.

- **Exit code 10 for a name that is not valid or not known** (set, preset or profile). Exit 2 stays the command-line parser's own error for a mistyped flag, so an agent can tell the two apart. (#128)
- **Safer writes:** the chat manifest (now written first), the chat text copies, `usage-id` and the starter config are written through a temporary file and a rename. (#128)
- **`--sync --prune`** removes the text copies of documents whose source file is gone. Without `--prune` copies still stay, as before. (#128)
- **The usage log is rotated** above 2 MB (`usage.jsonl.1` keeps the one before it); `--usage` adds both up and sending keeps its line numbers. With sharing on, nothing is rotated away before it was sent. (#128)
- **Usage receiver limits:** it takes only the app's own 2.4 characters per token, library sizes up to 200 million characters and at most 500 loads per install per day; the badges are labelled "est." because the totals are estimates. (#128)
- **Documentation:** a "Why it is built this way" section, what the conversion leaves out, the state files, output lines and environment variables in the manual, and the stale version, platform and CI statements fixed. A test now keeps the manual's version equal to `Cargo.toml`. (#129)

Install (Linux): download `researcher-v0.7.6-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.6-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.6-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
