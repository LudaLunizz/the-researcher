Six fixes left from the last review. (#198, #199)

- **A helper opencode no longer holds the load.** When opencode left a helper running, the load waited for that helper too, past the time limit. opencode is now stopped together with its helpers.
- **Hung exports stop early.** The first opencode export that hangs stops the rest (before, every hung chat waited its own minute). Chats left out are named in an `OPENCODE PARTIAL` line and tried again next time.
- **No crash into `head`.** `researcher ... | head` stops quietly (exit 141) instead of panicking on the closed pipe.
- **Save marks and names alone.** With marks placed or chats renamed in the window and nothing ticked, the button reads **Save marks and names** and saves them. Before, it was grey and the changes were lost.
- **Your `/rename` names show.** A title you set with Claude Code's `/rename` is the chat's name in the window, in `--mark` and `--marked`.
- **The filter finds renamed chats by their first words.** It now searches the first prompt and the saved name too.

Install (Linux): download `researcher-v0.7.27-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.27-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.27-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
