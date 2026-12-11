# Contributing

Issues and pull requests are welcome. This file is the setup and the exact
commands.

## Setup

| Directory | What |
|---|---|
| `src/` | the Rust program `researcher` (popup in egui) |
| `skills/researcher/` | the Claude Code skill |
| `skills/load-context/` | the `/load-context` skill |
| `skills/mark/` | the `/mark` skill |
| `skills/topic/` | the `/topic` skill |
| `tests/` | `cli.rs`, the command-line tests |
| `tools/` | `screenshots.sh` (README pictures), `sign-release.sh` (release signing), `measure-tokens.sh` (token counts with `count_tokens`) |
| `worker/` | the Cloudflare Worker that receives opt-in usage counts |
| `examples/` | a made-up library and config to try things on |

You need a stable Rust toolchain with `clippy` and `rustfmt`, and for `worker/` Node 22.13 or newer. PDFs use `pdftotext` (poppler) when installed, otherwise the built-in reader.

The Rust program is the only version (the Python twin was retired after v0.7.6). If
you change how text is made, bump `TEXT_VERSION` in `src/text.rs`: every stored
copy is made again.

## Before you open a pull request

These are what CI runs (`.github/workflows/ci.yml`):

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --document-private-items
cargo deny check                     # licenses, advisories, sources (deny.toml); install: cargo install cargo-deny --locked
(cd worker && npm test)              # only when worker/ changed
cargo install cargo-audit --locked && cargo audit   # only when Cargo.lock changed (the Audit workflow)
```

**Never open the popup from a test or script**: set `RESEARCHER_NO_POPUP=1`.
To try the first-use window safely, give it an empty config folder:
`XDG_CONFIG_HOME=$(mktemp -d) researcher rust`. CI only tests the window
headlessly, so say in the pull request on which desktop you tried it.

## Conventions

- **Formatting** is `rustfmt` with `rustfmt.toml`.
- **Lints** live in the `[lints]` tables of `Cargo.toml` (clippy pedantic at warn, `unsafe_code`
  forbidden, no `unwrap`/`expect` outside tests). A suppression is `#[expect(..., reason = "...")]`.
- **Errors** are enums made with `thiserror`, not `String` or an exit code; `main` turns them into
  the exit code once. A function that returns `Result` documents it under `# Errors`.
- **Rust version**: `rust-version` in `Cargo.toml` is checked by the `msrv` job; raise it only when
  a dependency needs it.
- **No personal data in the repository**: no real research titles, paths or
  e-mail addresses in code, tests, screenshots or examples. Use the made-up
  library in `examples/`.
- **The usage log stays anonymous**: counts only, never names or paths, and
  nothing is sent unless the user turned sharing on. A change that sends more
  needs an issue first.
- **GitHub Actions are pinned to a full commit SHA** with the version in a
  comment; Dependabot proposes updates.
- Say in `RELEASE_NOTES.md` what a user sees.

## Issues and pull requests

Open an issue first for anything beyond a typo, saying what you want and why.
Work on a branch named `<issue number>-short-name`, and start the pull request
description with `Closes #<number>`. Wait for CI to be green; the maintainer
merges with a rebase, so the history stays linear. Security problems go to
**Security → Report a vulnerability**, not to a public issue (see
[SECURITY.md](SECURITY.md)).

Developed with help from Claude Code; every change is reviewed, tested in CI and
released by the maintainer.

## Releases

Releases are made by the maintainer: a version bump in `Cargo.toml` and
`Cargo.lock` (and the `Version` line of `docs/MANUAL.md`; a test fails until they match), a new `RELEASE_NOTES.md`, a tag `v<version>` on main, and the
binary plus `SHA256SUMS.txt` built by `.github/workflows/release.yml` (it checks
that the tag matches `Cargo.toml`). When the workflow has finished, the maintainer
runs `tools/sign-release.sh v<version>` on their own machine: it checks every file
against `SHA256SUMS.txt`, signs that file with the minisign key (password-protected,
never in GitHub) and uploads `SHA256SUMS.txt.minisig` to the release.
