Code quality: bool flags are small enums. (#166)

- **No behaviour change for users.** Same binary, command line, files and exit codes as v0.7.17.
- **Clearer code:** the flags that said "setup or load", "chats or code tab", "primary or second tab", "group by time or folder" and "short or full name" are now enums (`Mode`, `TabKind`, `Role`, `Grouping`, `Naming`), so a call reads `prep(.., Role::Secondary)` instead of `prep(.., true)`.

Install (Linux): download `researcher-v0.7.18-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.18-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.18-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
