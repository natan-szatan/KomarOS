# Recovery

## The system does not boot

1. Boot the KomarOS live ISO (or any Debian live media).
2. Identify the installed root and EFI partitions:

   ```bash
   lsblk -f
   sudo blkid
   ```

3. Mount and chroot:

   ```bash
   sudo mount /dev/nvme0n1p2 /mnt
   sudo mount /dev/nvme0n1p1 /mnt/boot/efi   # UEFI only
   for d in dev dev/pts proc sys run; do sudo mount --bind /$d /mnt/$d; done
   sudo chroot /mnt
   ```

4. Reinstall GRUB (UEFI):

   ```bash
   grub-install --target=x86_64-efi --efi-directory=/boot/efi --bootloader-id=KomarOS --recheck
   update-grub
   update-initramfs -u -k all
   ```

   BIOS:

   ```bash
   grub-install --target=i386-pc --recheck /dev/sdX
   update-grub
   update-initramfs -u -k all
   ```

5. Exit, unmount, reboot.

## The daemon does not start

```bash
systemctl status komaros --no-pager -l
journalctl -u komaros -n 200 --no-pager
sudo -u komaros KOMAROS_HOME=/var/lib/komaros KOMAROS_CONFIG=/etc/komaros/komaros.toml /usr/bin/komarosd
```

Common causes:

- `/etc/komaros/komaros.toml` is not readable by `komaros` (mode/group);
- `/var/lib/komaros` ownership is wrong;
- port 8080 is already used;
- the SQLite database is locked by a second daemon (the lock file should prevent
  this, but a crash can leave a stale PID).

## The panel does not answer

```bash
curl -v http://127.0.0.1:8080/healthz
ss -ltnp | grep 8080
```

If `healthz` answers but the UI is broken, check `/var/log/komaros/komaros.log`
and the browser console. The panel is embedded in the daemon; no separate web
service is required.

## First boot loops

Delete the marker only if you intend to rerun setup:

```bash
sudo rm -f /var/lib/komaros/.firstboot-done
sudo systemctl start komaros-firstboot
```

If the unit conflicts with getty, reboot and let it run on tty1.

## Forgotten admin password (application install)

Stop the daemon, remove the user or reset it with SQLite (no plaintext passwords
are stored):

```bash
sudo systemctl stop komaros
sudo -u komaros sqlite3 /var/lib/komaros/komaros.db \
  "DELETE FROM users WHERE username='admin';"
sudo systemctl start komaros
# a new bootstrap password is written on first start only if no users exist
```

If other users exist, create a new admin through the installer/first boot or
reset the password hash from a backup.

## Restore a backup

```bash
sudo systemctl stop komaros
komaros restore /var/lib/komaros/backups/pre-upgrade-XXXX.zip --yes
sudo systemctl start komaros
```

The restore keeps a pre-restore copy. Never restore over a running daemon.

## Reinstall

The full-system installer can be rerun on the same disk; it refuses the running
system disk only. Back up `/home` and `/var/lib/komaros` first. A failed
installation leaves the target partially written; rerunning the plan is the
documented recovery.

## Serial console

Installed systems enable `serial-getty@ttyS0`. On live media, add
`console=ttyS0,115200` to the kernel command line, or use the serial entry in the
GRUB menu. The test-only root shell requires `komaros.test=1`; see
`SECURITY_INSTALLER.md`.
