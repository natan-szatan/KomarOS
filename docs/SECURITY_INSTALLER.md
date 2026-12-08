# Installer security

The installer can destroy every partition on a disk. It is treated as the most
dangerous component in the project.

## Identity checks

- Disks are enumerated from real block devices (`/sys/block` on Linux, CIM on
  Windows for display only).
- Each entry shows model, device path, size, partitions and mount points.
- A disk that hosts the running `/` is marked and cannot be selected.
- The Rust installer checks this again immediately before writing.
- The live ISO medium is excluded by path and by the mount check.
- Device numbers alone are never used to choose a disk; the operator selects the
  full path and sees the model/size.

## Two modes

- **DRY RUN** (`--dry-run`): prints every command, performs no write, and is
  allowed on any OS.
- **INSTALL**: requires Linux, an existing live/installation environment, an
  exact confirmation token, and a second identity check.

Calamares uses its own summary/confirmation page and partition module. The Rust
installer uses `WIPE-<device>` exactly (for example `WIPE-sdb`), with additional
refusals for the running-system disk.

## High-risk operations

| Operation | Confirmation |
| --- | --- |
| Full-system install | `WIPE-<device>` + plan review |
| Restore backup | `RESTORE-KOMAROS` or explicit `confirm: true` after the UI confirmation |
| Edit/write project file | `APPLY-EDIT` |
| Revert file | `REVERT-EDIT` |
| Install GPU driver | `INSTALL-GPU-DRIVER`, dry-run by default |
| Install tool packages | `INSTALL-TOOLS` |
| Agent raw command | ROOT + `RUN-RAW-COMMAND` |

## Audit

Installer plans and executions are audited by the application that runs them
(the live panel/daemon or the CLI log). A physical installation copies no user
secrets into the target; the `secrets.enc` of the live session is not carried
over (`/var/lib/komaros` is excluded from unpackfs).

## Live media

- No disk is written unless the user starts the installer and confirms.
- The live account `KomarOS`/`KomarOS` has passwordless sudo (needed for
  Calamares and diagnostics) and exists only on live media;
  this is a live medium with physical access, not a hardened multi-user system.
- The test ISO can enable a root serial console with `komaros.test=1`. Release
  ISOs do not include that parameter in the default entry. Anyone with physical
  access to a live medium can already gain root; do not boot untrusted ISOs.
- SSH is not enabled in the live session by default.

## Secrets

- The panel uses Argon2id passwords, hashed API tokens, encrypted backend keys.
- The installer never logs passwords. Calamares writes the user/root password
  hash into the target's `/etc/shadow`.
- The Rust installer's plan file contains no password; a password supplied at
  execution time is not written to the plan.

## Network

- The installer does not open inbound ports.
- The installed daemon binds to `127.0.0.1` until the operator enables
  Tailscale/LAN exposure.
- Calamares may use the network during installation only when the chosen install
  source needs it (debootstrap); unpackfs installs are offline.

## Limits

- Secure Boot is not supported without user-provided keys.
- The installer does not encrypt disks (LUKS is not implemented in this
  version); do not claim otherwise.
- A malicious live ISO can do anything; verify SHA-256 sums before booting.
- Calamares' own safeguards are upstream; KomarOS configures them but does not
  reimplement them.
