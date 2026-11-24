Windows support, by cute-johnny (issue #106, PR #107). Linux and macOS behave exactly as before.

- **Windows folders:** on Windows the config and data live in `%APPDATA%\researcher` and the cache in `%LOCALAPPDATA%\researcher`, in both the Rust and the Python version. `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` override them there (handy for test runs); on Linux and macOS nothing changes.
- **Existing Python users on Windows:** `researcher.py` keeps using an old `~/.config`, `~/.local/share` or `~/.cache` folder until the native one exists, so no config or usage log is lost.
- **Silent background sender:** on Windows the usage sender starts detached without a console window.
- **Same text copies on Windows:** the Python version writes the text copies with plain line feeds, byte for byte like the Rust version.
- **Tests run on Windows:** paths in test configs are escaped, the popup test is skipped where there is no display check, the parity tests find `python` as well as `python3`, and the opencode test uses a `.cmd` script.
- Linux x86_64 binary only for now; PDFs still need `pdftotext` (poppler-utils). The Windows and macOS builds are checked in CI.

Install: download `researcher-v0.7.1-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c SHA256SUMS.txt
install -m 755 researcher-v0.7.1-x86_64-linux ~/.local/bin/researcher
```

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
