Code structure: the crate is split into a library and a thin `main.rs`. (#157)

- **No behaviour change for users.** Same binary, command line, files and exit codes as v0.7.14.
- **Library + binary:** the work lives in the library (`src/lib.rs`, `src/cli.rs`); `main.rs` only calls it. `missing_docs` is on and `ARCHITECTURE.md` maps the modules.

Install (Linux): download `researcher-v0.7.15-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.15-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.15-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
