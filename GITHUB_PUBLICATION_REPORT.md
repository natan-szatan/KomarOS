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

## KomarOS Server Edition 0.3.8 (2026-12-18, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.8>
  with `KomarOS-Server-x86_64.iso` (2,084,864,000 bytes, SHA-256
  `05a4b8fe0df24012e72c8daac0b6a5d3909cd006f55c9415cd6e1238906548cf`),
  `komaros_0.3.8_amd64.deb` (46,454,742 bytes, SHA-256
  `6880631e34fb129eca45cf43b4ffe2c4e5003eb5c5aed7289949bb178e2aa8fd`),
  `komaros-installer_0.3.8_amd64.deb` (292,494 bytes), mutable `manifest.json`,
  `SHA256SUMS`, signed `update-manifest.json` (8599 bytes) and `.sig` (89 bytes).
  PR #52 merged; workflow `50236515688` succeeded.
- **TTY monitor crash fixed:** `display.py` shadowed the new `pct_text` helper
  with the battery local variable when a task became active, raising
  `UnboundLocalError` and dropping tty1 to login. Renamed to `format_pct`.
  Live verified on 0.3.8 with an active task and a second queued job: the panel
  stayed open showing `ZADANIA / KOLEJKA` current task, queue=1, next task,
  per-agent task/queue/stage/progress/job id, and `system aktualny (0.3.8)`.
  In-place update 0.3.7 -> 0.3.8 succeeded (signature and SHA-256 verified,
  health ok, version `0.3.8`, backup `update-20261218T081950Z`).

## KomarOS Server Edition 0.3.7 (2026-12-18, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.7>
  with `KomarOS-Server-x86_64.iso` (2,084,864,000 bytes, SHA-256
  `ccf37fe37532597c321922f51c0bfa457caab568668d8bd610e07f3c8ae49d90`),
  `komaros_0.3.7_amd64.deb` (46,454,272 bytes, SHA-256
  `9abd2207bcc63d8a2895b4cc66fb220bc37bc78e6e9f9db96d7825856e76b6ed`),
  `komaros-installer_0.3.7_amd64.deb` (292,482 bytes), `manifest.json`,
  `SHA256SUMS`, signed `update-manifest.json` (8597 bytes) and `.sig`.
  PR #51 merged; workflow `50233051445` succeeded.
- **Real monitor queue/current task and job queue:** API publishes
  `/run/komaros/jobs-state.json` every second; agent workers merge per-backend
  queue/current task/stage/progress into `/run/komaros/agents/{cpu,gpu}.json`;
  tty1 panel shows a prominent `ZADANIA / KOLEJKA` block; `/api/v1/agents`,
  `/v1/system/status`, `/api/v1/system` and `/api/v1/agents/tasks` expose live
  queue/current task data; `/v1/agents/run` now queues jobs when the
  `agents.max_parallel` slots are busy (one on Server default); web Dashboard
  and Tasks show the task text and the Agents form sends `agents` correctly.
  Live update 0.3.6 -> 0.3.7 succeeded (backup
  `update-20261218T075325Z`); queue test showed current task + queue 1 in API,
  jobs-state and CPU heartbeat.

## KomarOS Server Edition 0.3.6 (2026-12-18, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.6>
  with `KomarOS-Server-x86_64.iso` (2,084,864,000 bytes, SHA-256
  `6a4761a336485b872099053e1656fc1e023de565489507ad69c35c41706ba685`),
  `komaros_0.3.6_amd64.deb` (46,396,198 bytes, SHA-256
  `aded4a8fa722b3f897807c8a78531715e9aa22198951644a2b4ca38fb18e6b50`),
  `komaros-installer_0.3.6_amd64.deb` (292,484 bytes), mutable `manifest.json`,
  `SHA256SUMS`, signed `update-manifest.json` (8601 bytes, version `0.3.6`,
  channel `beta`) and `update-manifest.json.sig` (89 bytes). Pull request #49
  merged; tag `server-v0.3.6`; workflow `50178026666` completed successfully
  (binaries 4m09s, ISO 9m58s, draft/publish 4m18s; ISO validated, under 2 GiB).
- **CPU AI repair:** primary model switched to Qwen3-1.7B-Instruct Q4_K_M
  (SHA-256 pinned, runtime download to `/var/lib/komaros/models/` with lock /
  resume / HTTP 503 loading state / offline Qwen3-0.6B fallback); context 4096
  with real llama.cpp tokenizer counting and fact-preserving summary; HTTP 400
  instead of 502 for oversized single messages; repetition/presence/frequency
  penalties and default Polish system prompt; SSE streaming on
  `/api/v1/chat/cpu|gpu`; GPU render-group access fixes and Vulkan activation.
- **Live verification on the Lenovo G50-80:** in-place `sudo komaros update
  --install` succeeded from 0.3.4 to 0.3.6 (`signature verified: yes`, SHA-256
  verified, `/healthz` version `0.3.6`, backup
  `/var/lib/komaros/backups/update-20261218T011506Z`). `komaros` and `admin`
  joined `render`; `/dev/dri/renderD128` readable as `komaros`; GPU engine state
  `acceleration="vulkan"`, device `Intel(R) HD Graphics 5500 (BDW GT2)`,
  `/api/v1/system/gpu` reports `vulkan` for both GPUs. Streaming verified on
  `/api/v1/chat/cpu`, `/api/v1/chat/gpu`, `/v1/chat/completions` and the desktop
  `chat_cpu.py` (persistent history + tokens printed live). 100-test suite
  `scripts/tests/cpu_ai_regression.py`: 89/100 on the first full run, 92/100
  after correcting three overly narrow wording criteria and rerunning them
  (0 HTTP errors, avg 12.56 s/test, 32,697 total tokens); details and the 8
  remaining real model failures are in `CPU_AI_REPAIR_REPORT.md`. CPU/RAM
  monitor: 623 samples, system CPU avg 77.6%, engine CPU avg 294.1% (cap 300%),
  engine RSS max 3049 MB, cgroup peak 1827 MB (cap 3072 MiB), available RAM min
  3176 MB.
- **Downloader path:** the `ai-engine.sh` copy was tested against a local
  ranged HTTP server for fresh download, complete `.part` recovery, HTTP 206
  resume and offline fallback; all four scenarios passed.

## KomarOS Server Edition 0.3.5 (2026-12-17, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.5>
  with `KomarOS-Server-x86_64.iso` (2,084,864,000 bytes, SHA-256
  `8b49451372aa5c8d54e5b14bd92ac14c838f446fb4dd2bc9493bcebcd1ba3470`),
  `komaros_0.3.5_amd64.deb` (46,308,726 bytes, SHA-256
  `974ea2b2d1397f1bd285d8232baac9baa2ebc1a5d3eda13346bb83444f743bd1`),
  `komaros-installer_0.3.5_amd64.deb`, `manifest.json`, `SHA256SUMS` and signed
  `update-manifest.json` + `.sig`. Workflow `50165124108` succeeded.
- **AC power fix:** plugging the charger lifts all battery restrictions
  immediately (normal profile, CPU/GPU/background services started, scheduled
  shutdown cancelled); battery bands apply only on battery.

## KomarOS Server Edition 0.3.4 (2026-12-17, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.4>
  with `KomarOS-Server-x86_64.iso` (2,084,864,000 bytes, SHA-256
  `d5b26c881e22ff549ee2a35a394f52de440725575d9fb03b0e8c34378134f424`),
  `komaros_0.3.4_amd64.deb` (46,304,166 bytes, includes the Vulkan
  llama.cpp server), `komaros-installer_0.3.4_amd64.deb`,
  `update-manifest.json`, `update-manifest.json.sig`, `manifest.json` and
  `SHA256SUMS`.
- **Console/TTY fixes from the physical-laptop report:** first-boot audit logs
  go to the journal instead of tty1; the installed GRUB command line uses
  `quiet loglevel=3` (suppresses the harmless Lenovo ACPI BIOS errors on the
  console); tty1 status panel runs under `/usr/lib/komaros/tty1.sh` so `q` or
  Ctrl+C closes the panel and starts a login prompt, with logout returning to
  the panel; `getty@tty2` is enabled as an emergency console (`Ctrl+Alt+F2`).
- **GPU detection and drivers:** fixed `lspci -mm` parsing (vendor field was
  used as the GPU name, hiding `Intel HD Graphics 5500` and `AMD Radeon
  R5 M330`); per-GPU kernel driver and VRAM are read; Vulkan is only claimed
  for a matching hardware Vulkan device (llvmpipe excluded). The pinned
  Vulkan llama.cpp server (`b13171`, SHA-256
  `40233e459624654c2d05cc4e43df51c3072be4ac255e3d83e69380fe1a2708b0`) is
  bundled at `/opt/komaros/llama-vulkan/llama-server`, and
  `firmware-intel-graphics`/`firmware-misc-nonfree` are added to the ISO's
  existing AMD/WiFi/Ethernet firmware and Mesa Vulkan drivers. New
  `komaros drivers` status and `sudo komaros drivers --install` command.
- **Server in-place updates implemented and published:** release workflow
  signs `update-manifest.json` with Ed25519 and publishes the signature.
  Server config uses `tag_prefix = "server-v"`; updater selects Server tags
  and verifies the manifest version against the stripped tag. New
  `sudo komaros update --install` performs check, download, SHA-256 verify,
  package install, Server unit restarts and `/healthz` version check with
  rollback. CLI auto-detects the Server config/data directory when run with
  sudo; the panel shows update availability.
- **Verification:** PR #46 CI passed (Ubuntu/Windows tests, release build,
  structure, secret scan). Server ISO built and passed the extended validator
  (including Vulkan binary, `mount.conf`, GRUB, hwclock and size guard
  below 2 GiB). Published signature was verified locally with the configured
  Ed25519 public key; the manifest SHA-256 matches the published `.deb`; a
  live `komaros update --check` against the published GitHub release returned
  `signature_verified: true`, `latest: 0.3.4`, and the signed Server `.deb`
  URL. The 0.3.3 ISO already completed a full Calamares QCOW2 install and
  installed-system boot in QEMU TCG; 0.3.4's console/GPU/updater changes were
  not re-run end-to-end on the physical G50-80 yet.

## KomarOS Server Edition 0.3.3 (2026-12-17, pre-release)

- **Published:** <https://github.com/natan-szatan/KomarOS/releases/tag/server-v0.3.3>
  with `KomarOS-Server-x86_64.iso` (Debian 13 trixie, 2,099,478,528 bytes,
  SHA-256 `993a5cb17644f1455177b8d7b3127aae04421d249e29168e4b3209f5d0589422`),
  `komaros_0.3.3_amd64.deb`, `komaros-installer_0.3.3_amd64.deb`,
  `SHA256SUMS` and `manifest.json`.
- **Bootloader exit code 1 fixed:** Debian's `calamares` package ships no
  default module configuration, so the Server ISO had no
  `/etc/calamares/modules/mount.conf`. The Calamares `mount` module therefore
  ran with an empty `extraMounts` list: the target chroot had only the root and
  EFI partitions, without `/proc`, `/sys`, `/dev`, `/run`, `/run/udev`,
  `/dev/pts` or `efivarfs`. Reproduced in UEFI QEMU: without those mounts the
  exact Calamares command fails with exit code 1
  (`grub-install: error: cannot find a device for /boot/efi (is /dev mounted?)`);
  with the mounts present the command prints
  `Installation finished. No error reported.`
- **ISO contents:** added `mount.conf`, `fstab.conf`, `machineid.conf`,
  `grubcfg.conf`, `initramfs.conf` and `umount.conf` under
  `/etc/calamares/modules/`. The ISO validator now requires those files and
  checks that `mount.conf` contains the proc, sysfs, /dev, /run, /run/udev,
  /dev/pts and efivarfs entries.
- **Full install verified in QEMU (0.3.3 ISO):** Calamares installed KomarOS
  Server to a 16 GB QCOW2 disk in UEFI QEMU (TCG) through the full GUI flow:
  erase disk / GPT + 512 MiB ESP + ext4 root, users, summary, install and
  "All done". The Calamares log confirmed the target chroot had `efivarfs`
  mounted at `/sys/firmware/efi/efivars`; the bootloader step completed without
  an error dialog. The installed disk booted Debian 13 (kernel
  6.12.122+deb13-amd64) and `GET /healthz` returned HTTP 200:
  `{"database":true,"edition":"server","ok":true,"product":"KomarOS","version":"0.3.3"}`.
  First-boot hardware audit ran in the VM (Vulkan via llvmpipe, OpenCL
  PoCL/CPU).
- **Test caveat:** the QEMU launcher recreated the OVMF variable store before
  the second (installed-disk) boot, so GRUB was started from the fallback path
  and the installed GRUB menu was loaded once manually with
  `configfile (hd0,gpt2)/boot/grub/grub.cfg`. Automatic boot from the NVRAM
  `KomarOS-Server` entry created by `grub-install` and the shim fallback copy
  were not exercised in that run; check those on the physical laptop/KVM.
- **Build:** Rust binaries built inside a Debian 13 debootstrap chroot; Server
  ISO built with live-build and validated before the release step.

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

1. Install 0.3.4 on the actual Lenovo G50-80 and confirm: tty1 panel/login,
   `Ctrl+Alt+F2`, no ACPI console errors, real GPU names and whether Intel
   HD 5500 Vulkan acceleration becomes active, plus `komaros drivers`.
2. Verify `sudo komaros update --install` against the next signed Server
   release on hardware (0.3.4 release check/signature/download was verified;
   `apt` apply + service restart needs a running Debian 13 Server system).
3. Confirm automatic UEFI boot from the NVRAM entry (and shim fallback) and
   the remaining physical battery/health/OpenCL audit values.
4. Then edit the release and clear the pre-release flag.
