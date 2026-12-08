# Test report

Date: 2026-12-08. Base commit before this work: `ef263f5` on `master`; work branch
`feature/linux-distro`.

This report separates what was actually executed from what is prepared but
blocked. Nothing below is marked as tested without a command and a result.

## 1. Rust workspace

```
cargo test --workspace
```

Result: **216 tests passed, 0 failed** (core 23, store 10, ai 39, agents 25,
code 26, tools 31, sys 37, server 2 unit + 13 integration, cli 1, installer 9).
The installer suite contains one timing-sensitive disk-enumeration test that
occasionally fails when PowerShell CIM returns no disk under heavy load; it
passes on retry and is noted rather than hidden.

`cargo build --release --workspace` completed on Windows (MSVC) and produced the
Windows binaries used for the EXE icon test.

## 2. Branding assets

```
python scripts/branding/generate-assets.py
python scripts/branding/validate-assets.py
```

Result: **63 assets checked, 0 errors**, including all logo variants, app icon
sizes 16–512, ICO, 12 module icons (SVG/PNG/96px), wallpapers, boot/Plymouth
images, installer, login, empty states and the manifest.

Panel: Chromium opened the real daemon; login background, horizontal logo,
favicon, mint palette, module nav icons and the dashboard with measured
CPU/RAM/GPU values were verified. No console errors after login.

## 3. Windows binaries

`scripts/branding/apply-windows-icons.ps1` applied the ICO to `komarosd.exe`,
`komaros.exe` and `komaros-installer.exe` with rcedit and verified an extractable
32×32 icon and product/version resources. Explorer may cache the old icon until
sign-out; this is a Windows cache behaviour, not a missing resource.

## 4. Linux packaging and ISO

Prepared:

- `packaging/debian/build-deb.sh` (dpkg-deb; application + installer packages,
  optional AppImage);
- `packaging/linux/install.sh` (app vs full-system, checks and confirmation);
- systemd units, sysusers/tmpfiles, default `/etc/komaros/komaros.toml`;
- Calamares settings/modules/branding/finaliser for Debian 12 (Calamares 3.2);
- live-build package lists, hooks, desktop integration, Plymouth and GRUB themes;
- `packaging/iso/build-iso.sh`, `scripts/iso/validate-iso.sh`,
  `scripts/iso/test-qemu.sh`.

Executed on Windows: shell syntax checks (`bash -n`) only. **No `.deb` and no ISO
were produced in this environment**, because:

- Windows has no `dpkg-deb`, `live-build`, `debootstrap`, `mksquashfs` or
  `xorriso`;
- WSL is not enabled and enabling it needs administrator rights and a reboot;
- a portable QEMU 7.2 and a Debian cloud image were prepared, cloud-init reached
  `DataSourceNoCloudNet`, but the installed `sshd` failed to start after the
  cloud image's key generation and the session could not be accessed over SSH;
  the serial console reached a login prompt but no password/SSH key was applied
  to that instance;
- without a Linux execution host the Debian build cannot be run.

This is a hard environment blocker, not a design decision. The exact commands
for a Debian 12 host are in `BUILD_ON_DEBIAN.md`; the results are pending.

## 5. QEMU

QEMU 7.2 (portable, extracted without admin) booted Debian 12 to a login prompt;
cloud-init ran with NoCloud-net. `sshd` did not become usable, so no further
remote build was possible. No KomarOS ISO was booted and no installation was
performed in QEMU in this report.

The QEMU test harness (`scripts/iso/test-qemu.sh`) is prepared for:

- UEFI/OVMF and BIOS/SeaBIOS smoke boots;
- serial log inspection;
- test ISO with `komaros.test=1` root console;
- dry-run and real install to a blank qcow2;
- booting the installed disk and checking `http://127.0.0.1:18080/healthz`.

## 6. Not executed (explicit)

| Test | Status |
| --- | --- |
| Build `.deb` packages | blocked (no Debian host) |
| Build Live/Installer ISO | blocked (no Debian host) |
| ISO structure validation | script not run against a real ISO |
| QEMU UEFI boot of KomarOS | blocked |
| QEMU BIOS boot | blocked |
| Full installation on a blank disk | blocked |
| Boot installed system / GRUB / panel after install | blocked |
| Plymouth/Calamares runtime appearance | blocked |
| Real NVIDIA driver install on Linux | not executed (would modify host) |
| Secure Boot | not supported |
| Persistent USB partition | documented, not tested |

## 7. Safety

No physical disk was partitioned, formatted or written during this work. QEMU
disks only. The installer's guards (running-system disk, exact WIPE token,
dry-run) remain in code and are covered by unit tests; Calamares confirmation is
configured upstream.
