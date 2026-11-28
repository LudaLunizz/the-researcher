Ten bug fixes found in review. (#186, #187)

- **Every opencode chat.** opencode lists only its 100 newest chats unless asked for more, so older ones never showed up. The researcher now asks for all of them.
- **A hung opencode no longer blocks a load.** Every opencode call gives up after 60 seconds, and the chats are left out with an `OPENCODE SKIPPED` line.
- **Chats deleted in opencode go.** They are dropped from the list along with their cached copy.
- **A broken usage id is replaced.** An id file the receiver would refuse (not lower-case hex) is made again. Before, every shared record of it was refused without a word.
- **A crash is never "loaded".** An exit code outside 0 to 255, such as a Windows crash of the chooser after the first-run window, now exits 1 instead of 0.
- **Your own files are safe in the text folder.** With `--out` or `text_dir` on a folder that holds your own files, a file the researcher did not make is never written over. The copy takes its other name.
- **A copy that could not be written is tried again.** A full disk or a missing permission no longer marks the document unreadable until the file changes.
- **The Code tab keeps its own view.** It opened with the Research tab's chip, so "Week" hid older source files.
- **Profile presets keep unreadable papers.** A paper that can not be read right now keeps its tick when you save the preset.
- **`--init` takes any folder name.** A newline or tab in the name gave a config that would not load.

Install (Linux): download `researcher-v0.7.24-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.24-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.24-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
