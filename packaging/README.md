# Packaging

One core, four delivery shapes. The binaries are identical; only startup,
packaging and default configuration differ.

| Product | Script | Output | Runs where |
| --- | --- | --- | --- |
| KomarOS Server | `server/install.sh` | systemd service on an existing Linux | any systemd Linux |
| KomarOS USB | `usb/build-usb.sh` | hybrid BIOS/UEFI live ISO with optional persistence | Debian build host → any x86_64 PC |
| KomarOS Desktop | `desktop/build-desktop.sh` | live desktop ISO + installer entry | Debian build host → installs to disk |
| KomarOS Installer | `installer/build-installer.sh` | minimal console ISO with the installer | Debian build host → installs to disk |

## Common build

```bash
cargo build --release
./scripts/verify.sh
./scripts/package.sh            # dist/komaros-<version>-<target>.tar.gz + sha256
```

`package.sh` bundles `komarosd`, `komaros`, `komaros-installer`, the systemd unit,
the server scripts and the docs. The web panel is embedded in `komarosd`.

## ISO builds

Require a Debian/Ubuntu host, root, network and:

```bash
sudo apt-get install -y live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl
```

Each script:

1. verifies its dependencies and the presence of the binaries;
2. creates an isolated `build/` directory;
3. runs `lb config` + `lb build`;
4. injects the KomarOS binaries, a service unit and, for desktop/USB, autologin
   and a live user;
5. moves the ISO to `dist/` and writes a SHA-256 file.

The builds are reproducible only to the extent Debian's repositories are; build
dates and package versions appear in the image. **These scripts were not executed
in this repository's Windows environment.** They are the supported path on a
Linux build host, with the caveats in the guides.

## Signing

The scripts do not sign anything. For distribution:

- sign the ISO and the release archive with your own key (`gpg --detach-sign`);
- publish SHA-256 sums;
- if you need Secure Boot, sign the kernel/GRUB with your MOK key (out of scope).

## Defaults

- Server: `/var/lib/komaros`, service user `komaros`, panel on 127.0.0.1:8080.
- USB: live user `komaros`, ephemeral `/var/lib/komaros`, persistence optional.
- Desktop: installed user chosen at install time, `komarosd` enabled.
- Installer: root autologin on tty1 of the live session; no data is written until
  the exact device path and confirmation token are provided.
