# P10 — Server installer ISO

- `packaging/server-edition/build-server-iso.sh` builds a Debian 13 (trixie)
  live-build ISO with Calamares; minimal Xorg/openbox live session only for
  the installer; no desktop environment in target.
- Calamares settings/modules: welcome, locale, keyboard, partition (no
  preselected erase, disk model/size shown, ext4/xfs, GPT/MBR, manual or
  automatic), users (no root/komaros/live account names), summary, unpackfs,
  fstab, locale, keyboard, users, networkcfg, hwclock, services-systemd,
  shellprocess finalize, initramfs, grubcfg, bootloader, umount, finished.
- Finalize: removes live installer session, sets multi-user target, enables
  Server services + firstboot + updater timer + SSH + NetworkManager, disables/
  masks desktop/legacy units, writes SSH hardening and LAN-only nftables rules,
  removes paths/state belonging to live/desktop, updates initramfs.
- Live ISO includes model + llama.cpp, server configs/scripts/units, firmware,
  Vulkan/OpenCL tools, bubblewrap, compilers/runtimes, OCR.
- Validation script checks boot entries, files, absence of desktop sessions
  and 2 GiB release limit.
- CI workflow `.github/workflows/server-release.yml` builds in Debian trixie
  container and creates draft pre-release on `server-v*`.
