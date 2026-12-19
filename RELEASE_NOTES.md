The README now ends with a copyright line.

- **README copyright.** The README now says "Copyright © 2026 LudaLunizz." No change in the program itself since v0.7.37.

Install (Linux): download `researcher-v0.7.38-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.38-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.38-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README. If you use `load_only`, update the skills too (the `/load-context` skill changed).
