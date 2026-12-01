Eight leftover fixes from the last review rounds. (#235)

- **Text copies.** A table header row that repeats on every PDF page is kept on the first page. A `<!--` inside a Markdown paragraph with no `-->` before the next blank line ends with its paragraph, instead of hiding later paragraphs and code blocks. Spaces and tabs written as `&#160;` or `&#9;` inside `<pre>` keep their indentation. A `-----` line inside fenced Markdown code is kept, and a `~~~~~` fence line is no longer taken for a rule. The text copies are made again once (version 9).
- **`--retitle`.** Two inbox files whose names differ only in a non-UTF-8 byte are both brought in (the second one never was), and such a name no longer crashes the run while it writes its log line.
- **Library.** A named pipe called `index.html` is skipped instead of hanging the scan.
- **opencode chats.** An export that finished is used as its output, not reported as a timeout, when a helper opencode started keeps the output pipe open.

Install (Linux): download `researcher-v0.7.31-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.31-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.31-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
