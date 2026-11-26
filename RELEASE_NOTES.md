Code quality: the config file is edited with `toml_edit`. (#169)

- **Same behaviour for normal configs.** `--init`, the first-use research folder, `--usage-share` and `--usage-before` keep your comments and other settings, and a new setting still goes on top of its table.
- **Fixes:** an inline `usage = { ... }` table no longer produces an invalid file, comments at the end of a file stay above a newly added `[usage]` table, and a config with Windows line endings stays that way.

Install (Linux): download `researcher-v0.7.19-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.19-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.19-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
