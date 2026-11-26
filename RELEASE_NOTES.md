Code quality: paths are `Path`/`PathBuf` instead of strings. (#163)

- **No behaviour change for users.** Same binary, command line, files and exit codes as v0.7.16.
- **Paths in the code are real paths now:** a folder or file name that is not valid UTF-8 can be represented. Only the config file still needs UTF-8 (a library folder with such a name is refused with a clear message when it is saved).

Install (Linux): download `researcher-v0.7.17-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.17-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.17-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
