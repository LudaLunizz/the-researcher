The answers to the open questions of the v0.7.40 code review (#284, #285). Nothing changes in what you see or type: the same commands, tidier underneath.

- **Picks name their tab.** Each pick from the `/load-context` window says which tab it came from (Code, Research or Chats), so the program no longer works that out from the order of the tabs. A future change to the tab order can't send a pick to the wrong place.
- **One place for the data folder.** The data folder is looked up in one shared helper, so every part of the program uses the same one.
- **Chat file names checked.** Every chat id is checked to have no `/` or " - " in it, so two chats can never get the same saved file name. The code now says why.

Install (Linux): download `researcher-v0.7.42-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.42-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.42-x86_64-windows.exe` and `install.ps1`, then run `powershell -ExecutionPolicy Bypass -File .\install.ps1`.

Or build it yourself with `cargo install --locked --path .`. The skills did not change.
