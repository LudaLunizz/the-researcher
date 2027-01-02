Security and upkeep. Nothing changes in what you see or type.

- **Two D-Bus advisories fixed.** zbus 5.19.3 and zvariant 5.15.3 fix RUSTSEC-2026-0740 and RUSTSEC-2026-0741, and also RUSTSEC-2026-0724, which v0.7.42 still had to accept. All three only reached the popup's screen-reader support on Linux. No advisory is accepted anymore, only four "unmaintained" notices.
- **egui 0.38.** The window runs on eframe/egui 0.38.1, with seven other dependency updates.

Install (Linux): download `researcher-v0.7.43-x86_64-linux`, check it against `SHA256SUMS.txt`, and put it on your PATH as `researcher`:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 researcher-v0.7.43-x86_64-linux ~/.local/bin/researcher
```

Install (Windows): download `researcher-v0.7.43-x86_64-windows.exe` and `install.ps1`, then run `powershell -ExecutionPolicy Bypass -File .\install.ps1`.

Or build it yourself with `cargo install --locked --path .`. The skills did not change.
