Fixes from a code review of v0.7.40 (#279, #280). Nothing new to learn: the same commands, tidier underneath.

- **Window title.** The `/load-context` window names only the tabs it has, so a profile without chats no longer says "chats".
- **One rule for what is shown.** Select shown and Unselect shown use the same rule that draws the rows, and the date chips and their counts share one check.
- **Usage counter.** A test now keeps the program's size unit equal to the Worker's, so records can't be refused for a mismatch.
- **Docs.** The manual gives every exit code (WAITING and UNCLEAR exit 0, NO SET exits 10, 1 after a crashed chooser, 101 for a bug), says `--rename ""` gives the automatic name back, and says `--sync` only retries documents that failed.
- Internal clean-up: shared helpers instead of copies, fewer public items, and new tests. Your stored text copies stay as they are.

Install (Linux): download `researcher-v0.7.41-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.41-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.41-x86_64-windows.exe` and `install.ps1`, then run `powershell -ExecutionPolicy Bypass -File .\install.ps1`.

Or build it yourself with `cargo install --locked --path .`. The skills changed only in wording; reinstall them as described in the README if you want the new text.
