Four bug fixes left from the 27 Nov review. (#183)

- **Chats another session is reading stay.** A `/load-context` no longer deletes the chat files of an earlier load that are less than an hour old: a big chat is read in parts over minutes, maybe by another session. Older files are removed as before.
- **Profile presets keep what you could not see.** Saving a profile preset keeps the list of a tab that never loaded. It also keeps saved chats or papers the window could not show, for example ones on a drive that is away. Before, they were dropped for good.
- **Renames during a long scan are kept.** A chat name given in another run while this one scanned is no longer written over: the newer name wins.
- **The right count after a failed send.** `SEND FAILED` counts records refused in the failed batch as still queued. They are sent again on the next try.

Install (Linux): download `researcher-v0.7.23-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.23-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.23-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
