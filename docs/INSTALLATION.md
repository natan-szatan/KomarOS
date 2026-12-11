# Installation overview

KomarOS is one core delivered in four shapes. This document explains what each
one installs and how to verify it.

| Shape | Artifact | What it does |
| --- | --- | --- |
| Live | `KomarOS-Live-x86_64.iso` | runs from USB/RAM, full desktop + panel, does not write disks |
| Installer | `KomarOS-Installer-x86_64.iso` | boots into Calamares to install a full system |
| Server/app | `komaros_<version>_amd64.deb` | daemon, CLI, panel and services on an existing Debian/Ubuntu system |
| Full-system tool | `komaros-installer_<version>_amd64.deb` + AppImage | installs a complete system on a disk from an existing Linux |

## Linux filesystem layout

| Path | Content |
| --- | --- |
| `/usr/bin/komarosd` | daemon (panel + API) |
| `/usr/bin/komaros` | CLI |
| `/usr/bin/komaros-installer` | disk installer |
| `/usr/bin/komaros-open-panel`, `komaros-control-center` | desktop helpers |
| `/usr/lib/komaros/` | finalisation and helper scripts |
| `/usr/lib/systemd/system/komaros*.service` | units |
| `/etc/komaros/komaros.toml` | configuration (group-writable by `komaros`) |
| `/var/lib/komaros/` | database, secrets, models, skills, plugins, backups |
| `/var/log/komaros/` | daemon log and audit JSONL |
| `/usr/share/komaros/` | Calamares finaliser assets and config template |
| `/usr/share/backgrounds/komaros/` | wallpapers |
| `/usr/share/icons/hicolor/` | application and module icons |
| `/usr/share/plymouth/themes/komaros/` | boot splash |
| `/usr/share/grub/themes/komaros/` | GRUB theme |
| `/etc/calamares/` | installer configuration (live/installer media) |
| `/opt/komaros/` | optional Pithos engine and offline packages |

Windows paths exist only for development; production Linux configuration never
uses `%APPDATA%` or drive letters.

## Application install on an existing system

```bash
sudo apt-get install ./komaros_0.1.0_amd64.deb
sudo systemctl status komaros
komaros doctor
```

The package:

1. creates the unprivileged `komaros` user and the data/log/config directories;
2. installs the default configuration only if none exists (conffile);
3. enables `komaros.service`, `komaros-firstboot.service` and
   `komaros-update.timer`;
4. starts the daemon outside chroot installs;
5. leaves model downloads to the user.

The daemon binds to `127.0.0.1:8080` and requires authentication. On first start
the panel offers first-run administrator registration; `KOMAROS_ADMIN_PASSWORD`
can pre-create `admin` for unattended installs.

## Full-system install

Use the Installer ISO (Calamares) or the `komaros-installer` tool from a live
environment. It writes a disk, installs Debian plus KomarOS, configures GRUB and
enables the services. See `PARTITIONING.md` and `SECURITY_INSTALLER.md`.

Do **not** run the full-system installer on a production machine without a
backup. The running-system disk is refused, but other disks are writable.

## Verification

```bash
komaros doctor
curl -fsS http://127.0.0.1:8080/healthz
systemctl --no-pager status komaros
journalctl -u komaros -n 50
```

A package install is complete only when `/healthz` answers and the login page
loads. `komaros doctor` reports real backend and hardware state; it does not
claim a model is loaded when none is configured.
