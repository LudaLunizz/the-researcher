The Python version (`researcher.py`) is retired.

- **One program:** the Rust binary is the only version now. The Python script was the first version and was kept as a fallback; it doubled every change and its GTK window was never tested. The skills, README and manual describe the Rust program only; if `researcher` is not on your PATH, install it from this page. Releases up to v0.7.6 and the git history still have the script. (#132)
- **Nothing changes for the binary itself:** same command line, files, exit codes and text copies as v0.7.6.

Install (Linux): download `researcher-v0.7.7-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.7-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.7-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
