# Linux installer (existing system)

Two independent operations, intentionally not merged:

| Operation | Command | Effect |
| --- | --- | --- |
| Application install | `sudo ./install.sh --app` | adds daemon, panel, CLI and services to the current system |
| Full-system install | `sudo ./install.sh --system` | writes a complete KomarOS system to a disk |

The second one is destructive. The first one never partitions or touches the
bootloader.

## Artifacts

- `komaros_<version>_amd64.deb` — application package (daemon, CLI, panel,
  services, desktop entries, branding).
- `komaros-installer_<version>_amd64.deb` — full-system installer tool.
- `komaros-installer-x86_64.AppImage` — portable installer bundle (built when
  `appimagetool` is available).
- `install.sh` — wrapper that checks the system and chooses the path.

## Checks performed by `install.sh`

- root privileges;
- x86_64 architecture;
- Debian-based distribution (warning otherwise);
- systemd and dpkg present;
- free space (2 GiB for the app, 12 GiB recommended for a system);
- presence and architecture of the `.deb`;
- service state after installation and `/healthz` reachability.

The application path uses `apt-get install ./komaros_*.deb`, which resolves
dependencies. The system path installs `komaros-installer` if needed and then
starts it; it does not silently repartition anything.

## AppImage

`packaging/debian/build-deb.sh` creates an AppDir with the installer binary,
desktop entry and icon, and calls `appimagetool` if available. The AppRun script
requires root (it explains `sudo ./KomarOS-Installer...AppImage` when not root).
The AppImage is a terminal application; it does not contain Calamares or the live
squashfs, so a full install still needs network access for `debootstrap`.

## Uninstall

```bash
sudo ./packaging/server/uninstall.sh          # keep data
sudo ./packaging/server/uninstall.sh --purge  # delete data after typed confirmation
```

The application package can also be removed with `apt-get remove komaros`; its
data and configuration are preserved by Debian policy.

## GRUB

The application install does not modify GRUB. A full-system install configures
GRUB in the target system; on a machine with an existing bootloader this adds a
KomarOS entry. The Rust installer refuses to install onto the running-system
disk, and Calamares requires explicit confirmation before writing.
