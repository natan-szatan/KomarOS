# KomarOS USB

A hybrid ISO (BIOS + UEFI) that boots into a live KomarOS environment from a USB
stick. The live session runs in RAM and does not touch the internal disks.

## Build

On a Debian/Ubuntu host (root, network):

```bash
sudo apt-get install -y live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl
cargo build --release
sudo packaging/usb/build-usb.sh --out dist
# optional: --model /data/LFM3-1.7B-Q4_K_M.gguf --minimal
```

Output: `dist/komaros-usb-amd64.iso` and `.sha256`. The script checks its
dependencies first (`--check`) and builds with live-build, including the KomarOS
binaries, a lightweight desktop (unless `--minimal`), firmware, and the daemon
enabled at boot.

## Write the stick

Everything on the stick is erased.

```bash
sudo dd if=dist/komaros-usb-amd64.iso of=/dev/sdX bs=4M conv=fsync status=progress
```

Windows: Rufus → select ISO → when asked, choose **DD image mode**.

## Boot

1. Disable Secure Boot (the live kernel and drivers are unsigned).
2. Open the firmware boot menu (F12/F11/F8/Esc) and pick the stick.
3. The live session auto-logs in as `komaros`; the panel is at
   `http://127.0.0.1:8080` and requires its own login (first start writes
   `bootstrap-credentials.txt` in the live data directory).

Live mode detects CPU, RAM, GPU, disks and network at boot. It does not install
anything on the internal disk.

## Persistence (optional)

Without extra work every change is lost at shutdown. To keep settings, sessions
and models:

1. After writing the ISO, add a third partition labelled `persistence`:

   ```bash
   sudo sgdisk -n3:0:+16G -t3:8300 -c3:persistence /dev/sdX
   sudo mkfs.ext4 -L persistence /dev/sdX3
   sudo mkdir -p /mnt/persistence && sudo mount /dev/sdX3 /mnt/persistence
   echo '/ union' | sudo tee /mnt/persistence/persistence.conf
   sudo umount /mnt/persistence
   ```

2. At the boot menu add the kernel option `persistence`
   (press `e`, append it to the `linux` line, boot).

Models can live in `/var/lib/komaros/models` on the persistence partition; a
16 GB partition holds the 1.1 GB LFM3 Q4_K_M with room for more. The live system
does not encrypt the stick; use a LUKS container yourself if the stick may be
lost.

## First steps in the live session

```bash
komaros doctor
komaros models import /media/.../model.gguf
komaros models activate <name> --backend local
```

Or use the panel's Models page. Ollama can be started with `ollama serve` if it
is included in your build; the USB image ships with the daemon, not with models.

## Limitations

- The ISO build was **not executed** in this repository's environment (Windows);
  the script and package lists are provided for a Debian build host.
- RAM must hold the live root filesystem plus (optionally) a model.
- No automatic persistence encryption, no Secure Boot signing.
- Pithos in bare-metal mode is a separate image from Pith_OS; this USB uses the
  normal Linux userspace and can still run Pithos as a process if you copy the
  engine and tokenizer.
