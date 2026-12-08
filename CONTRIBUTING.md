# Contributing to KomarOS

Thanks for taking the time to contribute.

## Before you start

- Read `README.md`, `SECURITY.md` and `docs/ARCHITECTURE.md`.
- For anything security-related, follow `SECURITY.md` instead of opening a
  public issue.
- Do not include personal data, credentials, private keys or local machine paths
  in commits, issues or pull requests.

## Development setup

```bash
git clone https://github.com/<owner>/KomarOS.git
cd KomarOS
cargo test --workspace
cargo build --release --workspace
```

Windows, Linux and macOS are supported for development. Building the Linux
packages and ISOs requires Debian 12; see `docs/BUILD_ON_DEBIAN.md`.

## Making changes

1. Create a branch: `git switch -c feature/short-description`.
2. Keep changes focused; do not reformat unrelated code.
3. Add or update tests for behaviour changes.
4. Run `cargo fmt --all`, `cargo clippy --workspace --all-targets` and
   `cargo test --workspace` before committing.
5. Describe what changed and why in the commit message.

## Code style

- Rust 2021, `cargo fmt` defaults.
- Errors use `KomarError`; do not panic in library code.
- Every external command gets a timeout.
- New tools must declare a permission level and be audited.
- Never log secrets, tokens or password material.

## Pull requests

- One logical change per pull request.
- CI must pass (`ci` workflow) before review.
- Sign off that you have the right to contribute the code under the MIT license.

## Commit messages

Short imperative subject line, then a body explaining the reason. Example:

```
updates: verify the Ed25519 signature before download

The manifest was trusted only by its own SHA-256, which does not protect
against a compromised release. Verify the signature first and refuse
unsigned releases.
```

## License

By contributing you agree that your contribution is licensed under the MIT
license that covers the project.
