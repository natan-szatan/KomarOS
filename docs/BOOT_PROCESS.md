# Boot process

## UEFI

1. Firmware reads the FAT32 EFI System Partition and starts
   `EFI/KomarOS/grubx64.efi` (or the fallback `EFI/BOOT/BOOTX64.EFI`).
2. GRUB loads the KomarOS theme, the kernel `/vmlinuz` and `/initrd.img`.
3. Kernel + initramfs bring up storage, GPU firmware and Plymouth.
4. Plymouth shows the KomarOS splash and the mint progress bar.
5. systemd starts `komaros.service` (and `komaros-firstboot.service` on the
   first boot).
6. LightDM starts the XFCE session; the panel is available at
   `http://127.0.0.1:8080`.

## BIOS legacy

1. MBR boot code (GRUB stage 1) loads stage 1.5 from the `bios_grub` partition.
2. GRUB reads `/boot/grub/grub.cfg`, loads the kernel and initramfs.
3. The rest is identical to UEFI.

## Live media

The live ISO is a hybrid image: El Torito entries for UEFI and ISOLINUX for BIOS.
`live-boot` mounts the squashfs read-only and layers a tmpfs; boot parameters
include `boot=live components quiet splash` and serial console output.

## Services

| Unit | Role | Runs as |
| --- | --- | --- |
| `komaros.service` | daemon, panel and API | `komaros` |
| `komaros-firstboot.service` | one-shot setup on tty1 | root |
| `komaros-update.timer` | daily local update check | triggers the service |
| `komaros-update.service` | `komaros update --check` | `komaros` |
| `komaros-test-serial.service` | test-only root serial console (live, `komaros.test=1`) | root |

`komaros-firstboot` is skipped when `/var/lib/komaros/.firstboot-done` exists.
The unit runs before `getty@tty1` and conflicts with it, so a failed setup does
not leave a login prompt on top of the wizard.

## Boot failure recovery

- GRUB menu: edit the entry with `e`, add `systemd.unit=multi-user.target` to
  disable the graphical target, or `init=/bin/bash` for a root shell.
- Live media: choose the serial console entry (or add `console=ttyS0,115200`).
- See `RECOVERY.md` for chroot repair.

## Secure Boot

KomarOS does not sign its kernel or modules. Secure Boot must be disabled, or you
must enrol your own MOK keys. This is stated in the installer, not hidden.
