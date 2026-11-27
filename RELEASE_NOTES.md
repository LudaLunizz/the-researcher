Eleven bug fixes found in review, nine of them in `--retitle`. (#179, #180)

- **`render` on Windows.** Paths are quoted for cmd.exe and the line goes in unchanged. Before, POSIX single quotes broke every render there.
- **A failed render is tried again.** The copy is taken back out and the file stays new in the inbox. Before, it counted as brought in and the PDF never came.
- **The right year.** `{year}` and `{month}` come from a date in the file name, else the folder it sits in (`2026-11-18-topic/report.html`), else the title, and only then the file time.
- **Linked libraries.** An inbox inside a library reached through a link no longer brings in its own copies again on every run.
- **Twin titles stay put.** Two documents with the same title no longer swap " (2)" and " (3)" on every run.
- **Long names fit.** Names are kept to 200 bytes as well as 120 characters, so CJK titles no longer fail with "file name too long". A long title is cut before the year goes in, so the year stays.
- **Index folders.** The other files of a folder with an `index.*` are parts of one document and keep their names, so the index links still work.
- **Archive on another drive.** It is copied, then removed. Before, it failed on every run, and a retry wiped the id of the import.
- **"[Draft] ..." titles** are cut and kept to `max_words` like any other.
- **`--context --setup`** saves an emptied preset even when a chat was marked or renamed in the same window.
- **`--usage-share on`** says when the counts really go: at most once a day, or after every load with `every = "change"`.

Install (Linux): download `researcher-v0.7.22-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.22-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.22-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
