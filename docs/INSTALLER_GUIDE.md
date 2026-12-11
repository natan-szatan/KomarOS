# KomarOS Installer

The installer is a separate bootable ISO plus a Rust program (`komaros-installer`)
that writes a disk from a Linux live environment.

## Build the ISO

```bash
sudo apt-get install -y live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin mtools dosfstools
cargo build --release
sudo packaging/installer/build-installer.sh
```

Output: `dist/komaros-installer-amd64.iso` (console-only, root autologin on tty1
of the throwaway live system, wizard started automatically). It boots into a
minimal Debian live environment with `debootstrap`, partitioning tools and the
installer.

Write it with `dd` or Rufus (DD mode).

## Wizard

1. Disk list — model, size, transport, partitions; the disk hosting the running
   system is marked and cannot be selected.
2. Mode: `desktop`, `server` or `usb-persistent`.
3. Firmware: UEFI is detected; BIOS requires an extra confirmation.
4. Hostname, first user, timezone, filesystem (ext4/btrfs/xfs), optional
   Tailscale, swap.
5. The full plan is printed with destructive steps marked.
6. Type the exact device path; the wizard saves `komaros-install-plan.json` and
   asks for a final confirmation.
7. Execution runs the steps with per-step output and stops at the first failure.

## Non-interactive

```bash
komaros-installer plan --disk /dev/sdb --mode server --firmware uefi \
  --user operator --hostname komaros --out plan.json
komaros-installer install --plan plan.json --confirm WIPE-sdb --dry-run
komaros-installer install --plan plan.json --confirm WIPE-sdb
```

`--dry-run` is allowed on any OS and prints every command without executing it.
The real run is refused outside Linux.

## What the plan does

1. Unmounts target partitions, refuses the running-system disk.
2. GPT + 512 MB EFI (UEFI) or MBR + 1 MiB `bios_grub` (BIOS); optional
   persistence partition for `usb-persistent`.
3. Formats root (ext4/btrfs/xfs) and EFI, mounts under `/mnt/komaros`.
4. `debootstrap` Debian (default `bookworm`) from the network.
5. Installs kernel, firmware, systemd, network stack; desktop packages for the
   desktop mode.
6. Copies the KomarOS binaries and service definitions, enables `komarosd`.
7. Sets hostname, timezone/locale, creates the user, writes fstab from UUIDs,
   creates swap.
8. Installs GRUB for the chosen firmware and updates it.
9. Syncs and unmounts.

## Calamares Live ISO

The `KomarOS-Installer-x86_64.iso` boots into Calamares. The desktop launcher
runs Calamares through `/usr/bin/komaros-install`, which tees the debug output
to `~/.local/state/komaros/logs/installer-<timestamp>.log`, copies the
Calamares session log and, after a failure, the journal and `dmesg`. A dialog
points at the file, and **KomarOS Installer Logs** in the menu opens the newest
log. If the X session itself dies, switch to a TTY (`Ctrl+Alt+F2`) and read the
same path; the log survives until the live machine is rebooted.

## Safety

- Exact `WIPE-<device>` token required; no wildcard or "all disks" mode.
- Running-system disk refused even if the token is correct.
- Device must still exist and must not have become the root disk since planning.
- No silent fallback to another disk.
- A failed step stops execution and reports that the target is partially written;
  re-running is the documented recovery path.

## Known limits

- Encryption is not implemented (`--encrypt` warns and continues unencrypted).
- Dual-boot is manual.
- Kali profiles are not added to a Debian base automatically.
- The target needs Internet access for debootstrap.
- The ISO build requires a Debian host and was not executed in this environment.
