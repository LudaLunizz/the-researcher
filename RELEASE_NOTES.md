Twenty fixes from a review round. (#223, #224)

- **`--retitle`.** A badly written `exclude` setting stops the run with a config error instead of meaning "exclude nothing". The Markdown title is found behind a byte order mark and is never taken from a `# comment` in a code block. A folder with `Index.HTML` in any letter case stays one document. Files already in an inbox's own archive are not brought in again on every run. A lock file that cannot be made is `FAILED` (exit 1), not `BUSY`. A date after a year range in a file name (`2020-2021_review_2026-03`) is found.
- **Command line.** A `RESEARCHER_LIBRARY` or `--out` path that is not UTF-8 is used as given or reported, not swapped for another folder. `--setup` exits 6 when it cannot save. A profile preset whose research documents or code files are all gone prints `NOT LOADED` and exits 6. `--init` stores a relative folder as a full path.
- **Earlier chats.** Prompts typed while Claude was busy are in the loaded chat. Chats that start with a slash command and its arguments (`/goal ...`) are listed, and the arguments are kept. `[Request interrupted by user]` is no longer a chat's name.
- **HTML text.** `</script >` closes a script, `<svg-icon>` is not an `<svg>`, `<template>` is hidden, a list bullet stays with its text, and repeated lines (code in `<pre>`, equal list items) are kept; only PDFs drop them. The text copies are made again once (version 8).

Install (Linux): download `researcher-v0.7.29-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.29-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.29-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
