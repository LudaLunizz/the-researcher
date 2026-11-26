Code quality: the findings of the Rust rulebook review are fixed. (#154)

- **No behaviour change for users.** Same command line, files and exit codes as v0.7.13.
- **Stricter code rules:** lints live in `Cargo.toml`, the one `unsafe` block is gone (the popup deadline is handed to the restarted run directly), errors are proper types instead of strings and exit codes, and every function that can fail documents why.
- **Dates use `jiff`** instead of `chrono`, which is flagged unmaintained.
- **CI:** license/advisory check (`cargo deny`), a check that the declared minimum Rust version (1.95) still builds, a docs build, and one `required` job for the branch rule.

Install (Linux): download `researcher-v0.7.14-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.14-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.14-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
