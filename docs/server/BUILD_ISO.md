# Building the Server Edition ISO

## Requirements

- Linux host with root (for live-build loop mounts), network access.
- Debian 13 `live-build` (`live-build_20250505+deb13u1_all.deb`), debootstrap,
  squashfs-tools, xorriso, mtools, dosfstools, grub-pc-bin, grub-efi-amd64-bin,
  rsync, curl, dpkg-dev, fakeroot.
- Rust stable, `packaging/debian/build-deb.sh`, `packaging/model/fetch-gguf.sh`
  and `packaging/model/build-llama.sh`.
- `debian:trixie` container is used in CI for the Rust binaries so they match
  the Debian 13 glibc.

## Local build

```bash
cargo build --release --workspace --locked
packaging/debian/build-deb.sh --no-appimage
packaging/model/fetch-gguf.sh
packaging/model/build-llama.sh
sudo env MODEL_DIR="$PWD/dist/model" DEB_DIR="$PWD/dist/linux" \
  packaging/server-edition/build-server-iso.sh --test
scripts/iso/validate-server-iso.sh dist/iso-server/KomarOS-Server-x86_64.iso
```

Output: `dist/iso-server/KomarOS-Server-x86_64.iso` plus `SHA256SUMS` and
`manifest.json`. `--test` adds `komaros.test=1` to the GRUB live entry for a
QEMU serial test console (root autologin on ttyS0 via
`komaros-test-serial.service`). The unit is present in every ISO but inactive
unless the kernel command line contains `komaros.test=1`; Calamares finalize
masks it on the installed target.

## What the ISO contains

- Debian 13 minimal base; no GNOME/KDE/XFCE, no display manager.
- Calamares + minimal Xorg/openbox live session (installer only).
- KomarOS `.deb` packages, server config (`/etc/komaros/*.toml`), systemd
  units, Server Edition scripts and the TTY display.
- Qwen3-0.6B-Instruct Q4_K_M (bundled offline fallback) and the CPU/Vulkan
  llama.cpp servers (plus libraries). The primary Qwen3-1.7B Q4_K_M model is
  downloaded by the engine on first start (it exceeds the 2 GiB ISO limit).
- Firmware for Intel Wi-Fi/Bluetooth/sound, Realtek/Atheros/Broadcom Wi-Fi,
  AMD graphics, Mesa Vulkan and OpenCL tools.
- Tool core, compilers/runtimes for the sandbox (Python, Node, Rust `rustc`,
  C/C++ with build-essential, Bash), bubblewrap, NetworkManager, OpenSSH,
  fail2ban, nftables, tesseract. (`cargo` is not in the ISO to stay under the
  2 GiB release limit; install it with `apt` if you need Cargo project tests.)

## CI

`.github/workflows/server-release.yml` builds binaries in `debian:trixie`,
builds the deb, fetches the model and llama.cpp, builds and validates the ISO,
checks the 2 GiB release asset limit and on a `server-v*` tag creates a draft
pre-release. `workflow_dispatch` builds the ISO without creating a release.

## QEMU test

```bash
qemu-system-x86_64 -m 4096 -smp 4 -cpu max \
  -drive file=server.qcow2,if=virtio -cdrom KomarOS-Server-x86_64.iso \
  -boot d -serial tcp:127.0.0.1:4556,server=on,wait=off -display none
```

For firstboot testing use `--test` and `komaros.test=1`; log in on ttyS0 and
inspect `systemctl status komaros-*` and `/var/lib/komaros/server-firstboot-report.txt`.
Do not write physical disks from the build machine; use QCOW2 only.
