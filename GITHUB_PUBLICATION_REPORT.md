# GitHub publication report

Date: 2026-12-08. Repository: <https://github.com/natan-szatan/KomarOS>.

## Repository

| Field | Value |
| --- | --- |
| Owner | `natan-szatan` (id 140046830) |
| Visibility | public |
| Default branch | `main` |
| First published commit | `98c3f4b` (style: cargo fmt) |
| Repository size | ~4 MB of git history, 304 tracked files |
| License | MIT (`LICENSE`, detected by GitHub) |

## Secret and privacy audit

| Check | Result |
| --- | --- |
| GitHub tokens (`ghp_`, `github_pat_`) | none |
| AWS keys (`AKIA…`) | none |
| Private keys (`BEGIN … PRIVATE KEY`) | none |
| `.env` / `.env.local` | none tracked, ignored |
| Password or API-key assignments | none |
| Emails in commits | only `komaros@localhost` (project identity), no personal address |
| Windows user paths (`C:\Users\…`) | none |
| Private IPs | only documentation examples (`192.168.1.10`, `10.0.0.5`) in tool examples |
| Binaries in history | none (no ISO, qcow2, deb or bundle) |
| Audit scope | 304 tracked files at HEAD, 532 blobs across all history |

The `email` hits are false positives: the pattern matched systemd unit names
such as `serial-getty@ttyS0.service`. No secret value was printed during the
audit and none is reproduced here.

`dist/`, `target/`, `build/`, `logs` and local database files are ignored by
`.gitignore`; `.gitattributes` forces LF for every file that runs on Linux.

## Published content

- full Rust workspace (10 crates),
- web panel (`web/`),
- branding assets (`assets/branding`, 63 validated files),
- Debian packaging, live-build, Calamares, Plymouth, GRUB, systemd units,
  desktop integration (`packaging/`),
- build and QEMU test scripts (`scripts/`),
- documentation (`docs/`, 35 files),
- CI and release workflows (`.github/workflows/`),
- project meta files: `README.md`, `LICENSE`, `CHANGELOG.md`, `SECURITY.md`,
  `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `CONTRIBUTORS.md`.

## CI

`ci.yml` runs on push and pull request to `main`:

- `cargo fmt --check`, `cargo clippy`, `cargo test --workspace --locked` on
  Ubuntu and Windows,
- release build and binary verification on Ubuntu,
- gitleaks secret scan (full history),
- repository structure check.

Runs observed:

| Branch | Commit | Status |
| --- | --- | --- |
| `main` | `98c3f4b` | success |
| `docs/contributors` | `7a0046f` | success |
| `main` | `662f06c` | success |
| `docs/changelog-contributors` | `c152026` | success |

`release.yml` runs on `v*` tags: builds both `.deb` packages, the AppImage, both
ISOs, validates them, signs `update-manifest.json` with `UPDATE_SIGNING_KEY` and
publishes a GitHub Release. It has not been triggered because no release tag has
been pushed yet: the ISO images are still being validated in the build VM.

## Branch protection

Rule for `main`:

- require a pull request before merging,
- require status checks to pass (checks list will be populated after the first
  completed PR run),
- require the branch to be up to date,
- administrators cannot bypass.

Pull requests #1 and #2 were used to introduce documentation under this rule.

## Updater

Implemented in `crates/komaros-sys/src/updates.rs`:

- `check_github` (GitHub Releases API, `Accept`/API version headers, ETag and
  304 handling, rate-limit and HTTP error reporting),
- signed `update-manifest.json` with Ed25519 verification (`ring`), unsigned
  releases refused,
- `download_verified` (SHA-256), `apply_deb` (backup, `apt-get`, service
  restart, `/healthz` check, automatic restore), `rollback`,
- CLI `komaros update --check/--download/--apply/--rollback`,
- server `/system/updates` reports `signature_verified`.

Tests: 6 integration tests against a local mock HTTP server (channels,
signature roundtrip and tampering, manifest validation, 429, unsigned release),
plus the existing suite (219 tests passed in the Linux VM).

**Not yet enabled:** no signing key has been generated and no
`UPDATE_SIGNING_KEY` secret exists. Until the maintainer adds it and sets
`updates.public_key`, the `github` source correctly refuses to install
anything, by design.

## Required actions by the maintainer

1. Generate the release key locally:
   `python scripts/release/update-sign.py keygen --out keys/`
   and add the private PEM as the `UPDATE_SIGNING_KEY` GitHub secret. Put the
   printed public key into `[updates] public_key`.
2. Merge PR #2 with "Squash and merge" so the contributor list reflects the
   account (GitHub ignores merge commits there).
3. Push a `v*` tag only after the ISO and installation tests pass; the release
   workflow then publishes the artifacts and the signed manifest.
4. Optional: create a machine account for the AI agent and add it as a
   collaborator if it should appear in GitHub's contributor list; the agent
   cannot create or authenticate an account itself.

## Not done / blocked

| Item | Status | Reason |
| --- | --- | --- |
| GitHub Release with artifacts | BLOCKED | ISO validation and installation test still running |
| `UPDATE_SIGNING_KEY` secret | BLOCKED | requires the maintainer (private key must not leave their machine) |
| Contributor list entry for the agent | NOT POSSIBLE | GitHub lists accounts only; the agent has none |
| Branch protection status checks | PARTIAL | rule exists, check list populates after the first PR run |
| Discussions | disabled | not enabled to avoid unused features |

## Verification of the published repository

- README renders with the horizontal logo (2400×640, served from
  `assets/branding/logo/komaros-horizontal.png`).
- License, Code of Conduct, Contributing and Security policy are detected and
  linked in the repository sidebar.
- Workflows are listed under Actions and completed successfully.
- No private data was found in the published tree or history.

## Final status (2026-12-09)

- **Release:** `v0.1.0` is published as a **pre-release** at
  <https://github.com/natan-szatan/KomarOS/releases/tag/v0.1.0> with both ISOs,
  both `.deb` packages, the AppImage, `SHA256SUMS`, `update-manifest.json` and
  its Ed25519 signature.
- **Contributors:** GitHub lists `natan-szatan` (18 contributions). The AI agent
  cannot appear there: GitHub only lists accounts and the agent has none; it is
  credited in `CONTRIBUTORS.md`.
- **Update signing:** `UPDATE_SIGNING_KEY` is configured in GitHub Secrets; the
  matching public key is embedded in `packaging/etc/komaros.toml`. The private
  key exists only outside the repository (`C:\komaros-build\keys`, not tracked).
- **Branch protection:** `main` requires a pull request, the five CI checks,
  an up-to-date branch, and forbids bypassing.
- **Live ISO:** verified booting under UEFI in QEMU: branded GRUB with a
  10-second timeout, hostname `komaros`, KomarOS login screen, Live account
  `KomarOS`/`KomarOS`.
- **Installer ISO:** Calamares starts with KomarOS branding, shows only
  `/dev/vda`, preselects no partitioning mode and copies the system; the
  graphical session ends during unpackfs in the TCG test environment, so the
  post-copy modules and the installed boot are **not verified** for this build.
- **Known cosmetic issue:** the live XFCE wallpaper falls back to the Debian
  default; the login screen, installer and packaged assets use KomarOS artwork.

## Release 0.2.1 (2026-12-12, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/v0.2.1>.
- **Assets:** both ISOs, both `.deb` files, AppImage, `SHA256SUMS`,
  `update-manifest.json` and its Ed25519 signature.
- **Live model verified in QEMU:** `komaros-llama.service` is enabled and
  starts; `/v1/models` returns `qwen3-0.6b-instruct`; a chat completion runs on
  the bundled CPU model. The automatic mock backend was removed, so a missing
  model now returns a clear error instead of the same fake answer.
- **Live update:** the post-login watcher waits for networking and checks the
  signed `beta` feed every six hours; the manual **KomarOS Live Update** entry
  is on the desktop. The QEMU test network could not complete GitHub TLS
  (OpenSSL ASN.1 error, same as the build VM), so the live download path was
  verified structurally rather than over that network.
- **Build baseline:** Rust binaries are now built in a Debian 12 container.
  `objdump`/binary inspection of `komaros` and `komarosd` shows a maximum
  requirement of `GLIBC_2.34`, compatible with bookworm.

## KomarOS Server Edition 0.3.2 (2026-12-17, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.2>
  with `KomarOS-Server-x86_64.iso` (Debian 13 trixie, 2,099,478,528 bytes,
  SHA-256 `d4b5caaa1c9cd4748f9afba45c214c6c1d98dbc6b1204bc81a332b72dd453c71`),
  `komaros_0.3.2_amd64.deb`, `komaros-installer_0.3.2_amd64.deb`,
  `SHA256SUMS` and `manifest.json`.
- **Installer fixes from user reports:** the ISO target now contains
  `grub2-common`, `grub-efi-amd64-bin`, `grub-pc-bin`, `os-prober`,
  `efibootmgr`, `mtools` and `util-linux-extra` (`hwclock`), fixing the
  Calamares bootloader error (`grub-install` exit 127) and the missing
  `hwclock` command on Debian 13. The ISO validator requires
  `grub-install`, `grub-mkconfig`, `hwclock`, and both EFI/BIOS GRUB module
  trees. Optional packages were trimmed so the image stays strictly below the
  2 GiB GitHub release asset limit.
- **Build:** Rust binaries built inside a Debian 13 debootstrap chroot with
  current stable Rust; no Docker registry dependency.
- **QEMU verification (Server 0.3.0 ISO, same code paths):**
  `komaros-api`, `komaros-battery-manager`, `komaros-hardware-monitor`,
  `komaros-ai-cpu`, `komaros-ai-gpu` and `komaros-display` all active in a live
  QEMU TCG VM. CPU chat returned a real Qwen3-0.6B Polish completion; GPU
  engine honestly reported `cpu_fallback` without Vulkan; bubblewrap code jobs
  for Python (`42`) and C (`hi`) completed with exit 0; battery manager wrote
  state with `present:false` and null fields because QEMU has no battery;
  OpenAPI exposed 37 paths.
- **Calamares:** installer UI verified with KomarOS branding in VNC; the
  welcome page refuses to proceed without a target disk (none was attached).
- **Not verified yet:** full Calamares installation to a QCOW2 disk and booting
  the installed system, real Lenovo G50-80 battery/Vulkan readings, and the
  live GitHub update check on a normal network (QEMU test network fails TLS).
  The release remains a pre-release until those are checked on the physical
  laptop or a KVM host.

## Remaining work before marking the release stable

1. Complete a Calamares installation on hardware or a KVM-enabled host and boot
   the installed disk; verify `komaros doctor`, the panel and first boot.
2. Run the Server first-boot audit on the actual Lenovo G50-80; verify battery
   percentages/health, GPU PCI ID, amdgpu/radeon driver and Vulkan/OpenCL
   availability.
3. Confirm the live GitHub update check and signed update flow on a normal
   network.
4. Then edit the release and clear the pre-release flag.
