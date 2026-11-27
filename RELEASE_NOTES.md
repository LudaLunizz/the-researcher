Fixes for `--retitle`, and an example hook for it. (#175, #176)

- **Safer renames in your state files.** Only document ids are renamed in `choices.json`, `names.json` and `profiles.json`. Before, a set, chat or display name that equalled an old document id could be renamed too.
- **`index.html` stays.** A folder's `index.*` file stands for the whole folder, so it is no longer renamed.
- **Inbox:** links are not followed and files the library cannot read (a stray `.json`) are skipped; both are reported once instead of on every run.
- **Paths stay inside the library.** `to` and `folders` may not use `..` or a drive.
- **`archive_folder`** moves a folder only after every matching file in it has been brought in. A folder with a file that waits, was skipped or failed stays where it is.
- **New example:** `examples/retitle-after.py`, an `after` hook that repeats renames in a second copy of the library (queued while that copy is away) and lists new papers under "New arrivals" in an HTML list. Both jobs are off until you set their environment variables.

Install (Linux): download `researcher-v0.7.21-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.21-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.21-x86_64-windows.exe` and `install.ps1`, then run `.\install.ps1` in PowerShell.

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
