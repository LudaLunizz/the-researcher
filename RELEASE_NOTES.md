Ten bug fixes found in review. (#190, #191)

- **Code in Markdown stays.** A `<!--` shown in a code span or a fenced code block is text. Before, it hid everything up to a later `-->`, sometimes whole sections.
- **No fake table gaps.** A run of `&nbsp;` in a web page is spacing, not a ` | ` column break.
- **Files in other encodings read right.** UTF-16 files (as Windows PowerShell writes them), old Western files (windows-1252) and web pages that name their own charset no longer come out garbled.
- **Web pages keep their structure.** List items and paragraphs without an end tag start a new line; `</ul>`, `</pre>`, `<hr>` and friends break; code in `<pre>` keeps its indentation.
- **Numbers on PDF pages stay.** A lone number at the top or foot of a page is only dropped when it runs with the page numbers. A total like "1250" on one page is content.
- **Odd file names are read.** Files and folders whose name is not UTF-8 (old Latin-1 archives) were left out of the library without a word.
- **Rename chains work.** When `--retitle` renames one document to a name another one just gave up, the set lists in the config are rewritten instead of refused.
- **Mark notes may start with a dash.** `/mark -> finish the refactor` works; the skill passes the note as `--mark="..."`.
- **Clashing flags are refused.** `--mark` with `--unmark`, `--chat` without either, and `--profile` with `--setup` or `--context` give an error instead of one being silently dropped.
- **Chat names from another run are kept.** A chat registered and named by another run while a long scan ran is no longer wiped when the scan saves.

The text copies are made again once (the converter changed).

Install (Linux): download `researcher-v0.7.25-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.25-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.25-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
