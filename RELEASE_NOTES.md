Seventeen fixes from a review round. (#202 to #211, #213 to #219)

- **`--retitle` and a closed pipe.** `researcher --retitle | head` no longer leaves a stale lock or skips the `after` command.
- **Retitle never hides a document.** A new name is not given to a document when another document type already holds it (`Alpha Study 2026.txt` is not hidden by a new `Alpha Study 2026.html`). A title that is only a round number or punctuation is reported as `UNCLEAR` instead of naming the file by its date. A cross-drive archive move keeps symlinks.
- **`--mark` and `--rename` say so.** Extra words without quotes (`--mark fix login bug`) are refused with exit 2 instead of being dropped.
- **A load that read nothing is not a success.** If every document asked for is missing or unreadable it prints `NOT LOADED` and exits 6. A PDF or web page with no text in it (a scan, only pictures) is `UNREADABLE ... no text found`, not loaded as 0 characters.
- **Deleted chats.** Chats whose transcript Claude Code deleted are no longer listed, and `--resume` says the transcript is gone (exit 8).
- **The filter finds words in any order.** "redirects login" finds "Why does the login page flash before it redirects?".
- **Markdown.** A `<!--` shown in a code span no longer hides the next code block, and a very long file is read in one pass (a 5 MB file took 32 s).
- **HTML.** A `>` inside an attribute no longer leaks text, `</div >` and `<br />` inside `<pre>` keep their line breaks. The text copies are made again once (version 7).
- **`--sync --prune` on an empty library** (an unmounted drive) no longer deletes every text copy.
- **A read error is tried again.** A file that could not be read once (no permission at that moment) is no longer remembered as broken.
- **`--usage`** counts the rotated log when the current one is gone, and an `index.HTML` in capitals stands for its folder like `index.html`.
- **Docs and tools.** `measure-tokens.sh` works on big PDFs, the manual's `sha256sum` step works with the Windows files in the list, and the file and output tables are complete.

Install (Linux): download `researcher-v0.7.28-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.28-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.28-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
