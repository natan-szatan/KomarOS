# Partitioning

The full-system installer (Calamares and the Rust installer planner) works on
real block devices. The rules below are enforced in code, not only in the UI.

## Supported layouts

| Firmware | Table | Boot partition | Root |
| --- | --- | --- | --- |
| UEFI | GPT | EFI System Partition, 512 MiB, FAT32, `/boot/efi` | ext4 or XFS |
| BIOS legacy | MBR | 1 MiB `bios_grub` (no filesystem) | ext4 or XFS |

Options:

- whole disk (automatic partitioning) or manual partitioning;
- separate `/home` (manual or Calamares advanced);
- swap: none, small, suspend-sized partition, or swap file;
- root size: all remaining space or a user-chosen size;
- filesystem: ext4 (default), XFS. Btrfs is deliberately **not** offered until
  subvolume and rollback handling is fully tested; do not select it.

An EFI layout on a machine booted in BIOS mode is allowed by Calamares but shows
a warning; the installed system may not boot. Conversely, a BIOS/MBR install is
only available when the firmware is in legacy mode.

## Safety rules

1. Disks are identified by device path, model, size and current partitions.
2. A disk that contains `/` (the running system) is refused.
3. The live medium itself is never a target.
4. The full operation plan is shown before writing.
5. The Rust installer requires `WIPE-<device>` exactly; Calamares requires the
   normal confirmation on the summary page.
6. Before writing, the device identity and size are checked again.
7. Mounted partitions on the target must be unmounted first.
8. Free space and minimum size (12 GiB recommended) are checked.
9. A failed step stops the installation and reports that the disk is partially
   written; re-running is the documented recovery.
10. No physical disk is written during tests; QEMU disks only.

## Default sizes

- ESP: 512 MiB (FAT32).
- `bios_grub`: 1 MiB.
- Root: remaining space.
- Swap: none by default in Calamares; small/suspend/file available. The Rust
  planner creates a 2 GiB swap file unless `--no-swap`.

## Manual partitioning notes

- Keep the EFI partition at `/boot/efi` for UEFI.
- Root must be at least 12 GiB for the desktop packages.
- If `/home` is separate, it can be any size after root and swap.
- XFS cannot be shrunk; choose sizes carefully.
- Do not reuse a Windows EFI partition unless you understand the consequences;
  Calamares can install alongside, but this is not automated by KomarOS.

## Verification after partitioning

```bash
lsblk -f
sudo blkid
sudo parted -l
```

The installed `/etc/fstab` is generated with UUIDs; labels are not used.
