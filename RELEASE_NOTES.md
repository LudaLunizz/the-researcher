A marked chat's button in `/load-context` now says **unmark**.

- **Unmark is easy to find** (#265). The button on a marked chat used to read "marked", which looked like a status label and hid that a click takes the mark off. It now reads **unmark**: click it and press Load (or **Save marks and names**) to take a chat back out of the Marked chip. `/mark off` and `researcher --unmark --chat ID` work as before.

Install (Linux): download `researcher-v0.7.39-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.39-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.39-x86_64-windows.exe` and `install.ps1`, then run `powershell -ExecutionPolicy Bypass -File .\install.ps1`.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README; the `mark` and `load-context` skills now name the **unmark** button.
