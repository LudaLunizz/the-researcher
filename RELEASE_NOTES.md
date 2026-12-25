Fixes from a full code review of v0.7.39 (#272, #273, #275). Nothing new to learn: the same commands, safer underneath.

- **Retitling is safer.** An import is put in place only when it is whole, a rename never replaces an existing file, and a batch of renames rolls back together if one fails. A cut-off or thinking-only answer from the title endpoint is refused instead of used, and a broken ledger stops the run. Links, pipes and names that are not UTF-8 are handled, and a bare year in a document dates it.
- **Loading reads documents more exactly.** `</pre >` and inline code at the start of a line are read right, and code spans are put back in one pass. Your stored text copies are made again once (text version 10). Logging usage never converts documents just to size the library, and `--catalog` never overwrites a file of yours.
- **Chats load leaner.** Transcripts are streamed and counted in one pass, a read error is reported instead of hidden, and sub-agent turns are left out. In the `/load-context` window, Esc in a text box only leaves the box, the watchdog stays quiet after Load, and a bad `[sessions]` value falls back to the default with a note.
- **State files are changed under a lock**, so two runs at once no longer overwrite each other's changes.
- **Usage counter.** One request can add only what a real load can produce, and posts are limited to 10 a minute; a refused post stays queued for the next send. The totals are cached for 5 minutes.
- **Docs.** The manual says the window opens with nothing ticked, the examples are neutral, and the Windows install line is complete.

Install (Linux): download `researcher-v0.7.40-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.40-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.40-x86_64-windows.exe` and `install.ps1`, then run `powershell -ExecutionPolicy Bypass -File .\install.ps1`.

Or build it yourself with `cargo install --locked --path .`. The skills changed only in wording; reinstall them as described in the README if you want the new text.
