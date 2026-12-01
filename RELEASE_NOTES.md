Dependency updates only, no change in behaviour. (#231, #232)

- **Crates.** `clap` 4.6.7 to 4.6.10, `jiff` 1.0.2 to 1.0.3, `regex` 1.13.1 to 1.13.2, `toml` 1.2.1 to 1.2.3.
- **CI.** `EmbarkStudios/cargo-deny-action` 2.1.4 to 2.1.5.

Install (Linux): download `researcher-v0.7.32-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.32-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.32-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
