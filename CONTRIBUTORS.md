# Contributors

KomarOS is built by people and by tools that work under their direction. This
file records both, so the provenance of the code is explicit.

## Maintainer

- **[@natan-szatan](https://github.com/natan-szatan)** — project owner, product
  direction, release approval, hardware and acceptance testing.

## Implementation

- **[@natan-szatan](https://github.com/natan-szatan)** — core daemon, CLI, web
  panel, agents, tools, installer, packaging and documentation across the
  project history.
- **OpenCode agent (DeepSeek V4.1 Flash)** — AI pair engineer working under
  `@natan-szatan`, operated through OpenCode. Contributed the Debian 12
  distribution pipeline (live-build, Calamares, Plymouth, GRUB, systemd units),
  the first-boot flow, branding asset generation and validation, the QEMU test
  harness, the GitHub Releases updater with Ed25519 verification and rollback,
  the CI/release workflows and the accompanying documentation.

## Third-party components

KomarOS uses third-party crates, Debian packages and design references. Their
authors are credited in `docs/AUDIT.md`, `docs/LICENSES.md` and the dependency
manifests; they are not listed here as project contributors.

## How to be listed

Open a pull request that adds your name and the area you worked on. Contributions
of code, documentation, testing, translations, packaging or design are all
welcome. By contributing you agree to the MIT license and the
[Code of Conduct](CODE_OF_CONDUCT.md).

AI-assisted work is welcome and must be disclosed in the pull request so that a
human remains accountable for every change.
