**Windows is supported.** This release has a Windows `.exe` and an install script next to the Linux binary.

- **Windows `.exe`:** `researcher-v0.8.0-x86_64-windows.exe` runs on Windows 10/11 x86_64 with nothing else installed (no Visual C++ Redistributable, no poppler, no Python). The whole test suite now runs on Windows in CI.
- **`install.ps1`:** checks the `.exe` against `SHA256SUMS.txt`, installs it to `%LOCALAPPDATA%\Programs\researcher`, adds that folder to your user PATH (no admin rights needed) and copies the `researcher` and `load-context` skills of this version into `%USERPROFILE%\.claude\skills`.
- **PDFs without poppler:** when `pdftotext` is not installed, a built-in reader extracts the text (on every system). `pdftotext` is still used first when it is there, because it keeps the page layout. Both now run as their own process with a 120 s and 64 MB limit, so a broken PDF can't crash or hang the loader. `RESEARCHER_PDF_READER=builtin` always uses the built-in one.
- **opencode on Windows:** an npm install (`opencode.cmd`) is found on the PATH.
- **`--resume` on Windows** prints `cd 'FOLDER'; claude --resume ID`, which works in PowerShell and Git Bash.

The `.exe` is not code-signed yet: Windows SmartScreen may warn the first time ("More info", "Run anyway"). The checksum is how you know it is the released file.

Install on Windows: download `researcher-v0.8.0-x86_64-windows.exe` and `install.ps1` into one folder, then in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Install on Linux: download `researcher-v0.8.0-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.8.0-x86_64-linux ~/.local/bin/researcher
```

Or build it yourself with `cargo install --locked --path .`. Then install the skills as described in the README.
