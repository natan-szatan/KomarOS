# Building and testing KomarOS on Debian 12

This is the authoritative procedure for building the real artifacts on a Debian
12 (bookworm) amd64 machine and proving that they boot and install. Everything
below was reviewed against live-build 20230131, Calamares 3.2.61 and the Debian
bookworm package set.

Nothing in this repository claims that the ISOs exist until you complete
sections 7–11 and send back the results.

## 0. Host requirements

- Debian 12 amd64, fresh install or VM, root via `sudo`.
- 4 CPU cores, 8 GB RAM recommended (4 GB works, slower).
- 30 GB free disk in the project directory (chroot + squashfs + two ISOs).
- Working network (deb.debian.org and crates.io).
- `/dev/kvm` strongly recommended for QEMU tests. Without it, TCG works but the
  graphical installer and the installed-system test become very slow.

Check:

```bash
uname -m                     # x86_64
lsb_release -a               # Debian 12
ls -l /dev/kvm               # optional but recommended
df -h .
free -h
```

Do not run the build as a user without `sudo`; live-build needs root, chroot,
mount and loop devices.

## 1. Get the sources onto Debian

Use the git bundle that accompanies this document (`komaros-linux-distro.bundle`).
It preserves LF line endings and the full history. A Windows folder zip does
not, so avoid copying `E:\teps` directly.

```bash
mkdir -p ~/src && cd ~/src
git clone komaros-linux-distro.bundle komaros
cd komaros
git log --oneline -3
```

The branch must be `feature/linux-distro` (the clone checks it out because the
bundle head is that branch).

Git on Windows does not always record the executable bit, so make the scripts
runnable after cloning:

```bash
chmod +x scripts/iso/*.sh scripts/debian/*.sh packaging/iso/*.sh \
         packaging/debian/*.sh packaging/linux/*.sh packaging/server/*.sh \
         packaging/live/common/hooks/live/*.hook.chroot \
         packaging/calamares/scripts/*.sh
```

If you must copy a Windows working tree (zip/tarball), normalise line endings
first — a `#!/bin/sh\r` hook makes the whole live build fail:

```bash
scripts/debian/normalize-line-endings.sh
```

## 2. Install the build dependencies

```bash
sudo apt-get update
sudo apt-get install -y \
  live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin grub2-common \
  mtools dosfstools rsync curl ca-certificates \
  dpkg-dev fakeroot file \
  build-essential pkg-config libssl-dev cmake git \
  qemu-system-x86 qemu-utils ovmf \
  netcat-openbsd expect python3
```

Verify the critical tools:

```bash
lb --version            # 1:20230131 or newer
debootstrap --version
xorriso --version | head -n1
mksquashfs -version | head -n1
qemu-system-x86_64 --version | head -n1
```

## 3. Install Rust

Debian's `rustc` is too old for the workspace. Use rustup:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
source "$HOME/.cargo/env"
rustc --version && cargo --version
```

## 4. Build and test the workspace

```bash
cd ~/src/komaros
cargo test --workspace 2>&1 | tee /tmp/komaros-tests.log
cargo build --release --workspace 2>&1 | tee /tmp/komaros-release.log
```

Expected: all suites pass (216 tests) and three ELF binaries exist:

```bash
file target/release/komarosd target/release/komaros target/release/komaros-installer
```

If the build fails on Linux only, stop here and send
`/tmp/komaros-release.log`; do not continue with the ISO.

## 5. Build the Debian packages

```bash
packaging/debian/build-deb.sh 2>&1 | tee /tmp/komaros-deb.log
ls -lh dist/linux/
```

Expected:

- `dist/linux/komaros_0.1.0_amd64.deb`
- `dist/linux/komaros-installer_0.1.0_amd64.deb`
- `dist/linux/SHA256SUMS`, `dist/linux/manifest.json`

Inspect the package contents and the maintainer scripts:

```bash
dpkg-deb -I dist/linux/komaros_0.1.0_amd64.deb
dpkg-deb -c dist/linux/komaros_0.1.0_amd64.deb | grep -E 'komarosd|komaros\.service|wallpaper|plymouth|grub'
dpkg-deb -e dist/linux/komaros_0.1.0_amd64.deb /tmp/komaros-control
cat /tmp/komaros-control/postinst
```

Optional, on a throwaway Debian VM or container: `sudo apt-get install -y
./dist/linux/komaros_0.1.0_amd64.deb` and check
`curl -fsS http://127.0.0.1:8080/healthz`. Do not do this on the build host if
you do not want the service installed.

The `.deb` build also creates an AppImage only if `appimagetool` is in `PATH`:

```bash
# optional
sudo apt-get install -y libfuse2
# download appimagetool to ~/.local/bin, then re-run build-deb.sh
```

## 6. Build the ISOs

The script validates the environment, runs `lb config`, overlays
`packaging/live/common` + the variant, injects both `.deb` packages, Calamares
settings/branding, shows the disk sizes and aborts on the first error.

Two passes are intentional:

1. a **test** build with `komaros.test=1` on the kernel command line, which opens
   a root serial console (only that build has it);
2. the **release** build without that parameter.

```bash
cd ~/src/komaros

# 6a. test images (root serial console)
sudo KOMAROS_TEST_ISO=1 packaging/iso/build-iso.sh --out dist/iso-test \
  2>&1 | tee /tmp/komaros-iso-test.log

# 6b. release images
sudo packaging/iso/build-iso.sh --out dist/iso \
  2>&1 | tee /tmp/komaros-iso-release.log
```

Each pass builds both variants and takes roughly 20–45 minutes with a warm apt
cache. Logs are also written to `build/iso/logs/`.

Expected:

```text
dist/iso/KomarOS-Live-x86_64.iso
dist/iso/KomarOS-Installer-x86_64.iso
dist/iso/SHA256SUMS
dist/iso/manifest.json
```

`build/iso/live/` and `build/iso/installer/` contain the live-build trees; keep
them if you need to debug.

## 7. Verify the checksums and structure

```bash
cd ~/src/komaros
( cd dist/iso && sha256sum -c SHA256SUMS )
( cd dist/linux && sha256sum -c SHA256SUMS )
ls -lh dist/iso/*.iso
```

Structural validation (ISO 9660, El Torito BIOS+UEFI, kernel, initramfs,
squashfs content, Calamares, Plymouth, GRUB, wallpapers, offline packages):

```bash
scripts/iso/validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso      | tee /tmp/validate-live.txt
scripts/iso/validate-iso.sh dist/iso/KomarOS-Installer-x86_64.iso | tee /tmp/validate-installer.txt
```

Both must end with `ISO structure and required KomarOS content are valid`.

## 8. Boot tests in QEMU (no installation)

```bash
# UEFI
scripts/iso/test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso --firmware uefi --timeout 1800

# BIOS/legacy
scripts/iso/test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso --firmware bios --timeout 1800
```

Pass criteria: `PASS: ... boot reached the graphical target` and no kernel panic
in the serial log. Logs: `/tmp/komaros-qemu/*-serial.log`.

Repeat for the Installer ISO. The graphical Calamares window is only opened in
the next section; these runs prove that the image boots.

If `/dev/kvm` exists the script uses KVM automatically. Without it, allow up to
30 minutes per boot.

## 9. Interactive serial check of the live system

Use the **test** ISO (it carries `komaros.test=1`, which starts a root serial
console; the release ISO does not).

```bash
cp /usr/share/OVMF/OVMF_VARS_4M.fd /tmp/OVMF_VARS.fd
qemu-system-x86_64 -m 4096 -smp 4 -accel kvm -machine q35 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=/tmp/OVMF_VARS.fd \
  -cdrom dist/iso-test/KomarOS-Live-x86_64.iso \
  -serial tcp:127.0.0.1:4555,server=on,wait=off -display none &
nc 127.0.0.1 4555
```

(No KVM: replace `-accel kvm` with `-accel tcg`.)

At the root prompt run and save the output:

```bash
komaros doctor
systemctl --no-pager status komaros | head -n 20
curl -fsS http://127.0.0.1:8080/healthz
plymouth-set-default-theme -l
ls /usr/share/backgrounds/komaros /usr/share/icons/hicolor/256x256/apps
ls /etc/calamares/branding/komaros
systemctl is-enabled komaros-firstboot.service || true
df -h /
```

Expected: the daemon is active, `/healthz` answers JSON, `komaros` is the
Plymouth theme, the wallpaper and icons exist. `komaros-firstboot` is masked on
live media (this is correct).

## 10. Installation on an empty virtual disk (the real product path)

Calamares is the graphical installer and is the supported installation path.
Run it with a window (or VNC) and a blank 25 GiB disk:

```bash
# UEFI installation
scripts/iso/test-qemu.sh dist/iso/KomarOS-Installer-x86_64.iso \
  --gui --disk /tmp/komaros-install.qcow2 --firmware uefi
```

If the host is headless the script prints a VNC address; connect with any VNC
client. If a desktop is available it opens a GTK window.

Checklist inside Calamares:

1. Language/region: pick yours; keyboard layout too.
2. Partitioning: the disk is `/dev/vda` (25 GiB, QEMU HARDDISK). Choose
   **Erase disk**, ext4, no swap; confirm that no other disk is offered.
3. Users: create a user with a password; hostname is prefilled with `komaros`.
4. Summary: read it; the target must be `/dev/vda` only.
5. Install and wait for "All done".
6. Reboot; press Ctrl+C in the terminal to stop QEMU after the reboot starts.

Negative test worth doing once: on the partitioning page confirm that the live
medium (`/dev/sr0`) and the running-system disk are not offered as targets.

## 11. Verify the installed system

```bash
scripts/iso/test-qemu.sh --verify-installed /tmp/komaros-install.qcow2 \
  --firmware uefi --http-port 18080 --timeout 1800
```

Pass criteria: `PASS: installed system booted and the KomarOS panel answers
/healthz`. This proves GRUB, initramfs, systemd, the daemon and the panel all
work on the installed disk.

Then, in the serial log (`/tmp/komaros-qemu/installed-serial.log`), check:

```bash
grep -E "Reached target (Graphical|Multi-User)|komaros|LightDM" /tmp/komaros-qemu/installed-serial.log | tail -n 30
```

For the branding/first-boot screenshots, boot the installed disk with a display:

```bash
qemu-system-x86_64 -m 4096 -smp 4 -accel kvm -machine q35 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=/tmp/OVMF_VARS.fd \
  -drive file=/tmp/komaros-install.qcow2,if=virtio,format=qcow2 \
  -display gtk
```

Capture screenshots of:

- GRUB menu (KomarOS theme, 10 s timeout),
- Plymouth splash during boot,
- LightDM/XFCE desktop with the KomarOS wallpaper,
- the first-boot wizard on tty1 (Ctrl+Alt+F1). It runs on the first boot until
  completed; finish it or run `sudo komaros firstboot --yes` from a terminal and
  confirm `/var/lib/komaros/.firstboot-done` is created.

Verify the installed configuration from a terminal on the installed system (or
via the serial console, `serial-getty@ttyS0` is enabled):

```bash
systemctl is-enabled komaros komaros-firstboot komaros-update.timer lightdm
grep GRUB_THEME /etc/default/grub
ls /boot/grub/themes/komaros
plymouth-set-default-theme -l
id live                 # must fail: the live account must not exist
ls /etc/sudoers.d/      # no 90-komaros-live
ls /etc/lightdm/lightdm.conf.d/   # no 50-komaros-live.conf
komaros doctor
```

## 12. What to send back

One archive plus screenshots is enough:

```bash
sudo scripts/debian/collect-report.sh
sudo chown -R "$USER" dist/reports
ls -lh dist/reports/
```

Send:

1. `dist/reports/komaros-build-report-<stamp>.tar.gz` — contains SHA256SUMS,
   manifests, build/deb logs, QEMU serial logs, host facts, tool versions and
   the full `validate-iso.sh` output.
2. `/tmp/komaros-tests.log`, `/tmp/komaros-release.log`,
   `/tmp/komaros-iso-test.log`, `/tmp/komaros-iso-release.log` (also inside the
   archive if they were in place when it ran).
3. Screenshots (PNG) listed in section 11 plus: Calamares welcome page,
   partitioning page, summary page, and the live desktop.
4. `komaros doctor` output from the live session and from the installed system.
5. `journalctl -u komaros -b --no-pager` from the installed system.
6. `lsblk -f` and `df -h` from the installed system.
7. If a step fails: the complete terminal output of that step and
   `build/iso/logs/` (the latter is in the report archive).

Do not send the ISOs unless they are needed; the checksums and validation output
are the evidence. If you do want them shipped, `collect-report.sh --with-iso`
includes them.

## 13. Troubleshooting

| Symptom | Cause / fix |
| --- | --- |
| `bad interpreter: /bin/sh^M` | CRLF line endings — run `scripts/debian/normalize-line-endings.sh` |
| `lb config: unrecognized option` | wrong live-build version; use Debian 12 packages (`lb --version` ≥ 20230131) |
| `E: Unable to locate package firmware-…` | `--archive-areas` must include `non-free-firmware` (the script sets it) |
| `lb build` fails in `chroot_hooks` | check `build/iso/logs/*-build.log`; usually a missing dependency of the two injected `.deb`s |
| `dpkg-deb: not a Linux ELF` | the binaries were built on Windows; rebuild on Debian |
| Calamares: `unpackfs` cannot find the squashfs | boot the ISO, do not copy files; check `find /run/live -name filesystem.squashfs` and align `packaging/calamares/modules/unpackfs.conf` |
| Calamares: `The installer failed to install the bootloader` | for BIOS installs use `--firmware bios` (machine `pc`); UEFI installs need the OVMF pflash pair |
| QEMU: `Could not open ... OVMF_VARS` | install `ovmf`; the script copies VARS to a writable file |
| Very slow boot/install | no `/dev/kvm`; enable virtualisation in BIOS or accept TCG |
| Installed system has no panel | check `systemctl status komaros` and `journalctl -u komaros`; send the log |
| `healthz` answers only after ~60 s | first start creates the database and bootstrap credentials; this is expected once |

## 14. Known limits (state honestly in any release notes)

- Secure Boot is not supported: the kernel/modules are unsigned. Disable Secure
  Boot in firmware.
- The live ISO boot menu is generated by live-build; the KomarOS GRUB theme is
  applied to the **installed** system.
- Btrfs is not offered by the installer until subvolume/rollback handling is
  tested.
- The Rust `komaros-installer` CLI is a planner/dry-run and a debootstrap-based
  fallback; the tested installation path for this release is Calamares.
- No AI models are shipped; the panel starts with an empty model list.
