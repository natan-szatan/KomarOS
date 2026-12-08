#!/bin/sh
# Calamares finalisation for KomarOS. Runs inside the target chroot.
set -eu

log() { printf '[komaros-finalize] %s\n' "$*"; }

log "preparing KomarOS paths"
install -d -m 0755 /etc/komaros /var/lib/komaros /var/log/komaros
install -d -m 0755 /var/lib/komaros/models /var/lib/komaros/skills /var/lib/komaros/plugins
install -d -m 0755 /var/lib/komaros/backups /var/lib/komaros/workspace

# The live image carries the default configuration under /usr/share.
if [ ! -f /etc/komaros/komaros.toml ]; then
    if [ -f /usr/share/komaros/komaros.toml.default ]; then
        install -m 0660 /usr/share/komaros/komaros.toml.default /etc/komaros/komaros.toml
    else
        /usr/bin/komaros config init-linux --path /etc/komaros/komaros.toml || true
    fi
fi
chown root:komaros /etc/komaros /etc/komaros/komaros.toml 2>/dev/null || true
chmod 0750 /etc/komaros 2>/dev/null || true
chmod 0660 /etc/komaros/komaros.toml 2>/dev/null || true

# Remove live-session identity; Calamares created the real user already.
if id live >/dev/null 2>&1; then
    userdel -r live 2>/dev/null || true
fi
rm -f /etc/machine-id /var/lib/dbus/machine-id 2>/dev/null || true

# A fresh first boot marker; firstboot.service runs on the installed system.
rm -f /var/lib/komaros/.firstboot-done
rm -f /etc/xdg/autostart/calamares.desktop 2>/dev/null || true
rm -f /etc/xdg/autostart/komaros-installer.desktop 2>/dev/null || true

# Keep serial console available for recovery and automated verification.
systemctl enable serial-getty@ttyS0.service 2>/dev/null || true
systemctl enable komaros.service 2>/dev/null || true
systemctl enable komaros-firstboot.service 2>/dev/null || true
systemctl enable komaros-update.timer 2>/dev/null || true
systemctl enable NetworkManager.service 2>/dev/null || true

# GRUB: dark KomarOS theme, 10 second menu, quiet boot.
install -d -m 0755 /boot/grub/themes/komaros 2>/dev/null || true
if [ -d /usr/share/komaros/grub-theme ]; then
    cp -a /usr/share/komaros/grub-theme/. /boot/grub/themes/komaros/ 2>/dev/null || true
fi
if [ -f /etc/default/grub ]; then
    sed -i 's/^GRUB_TIMEOUT=.*/GRUB_TIMEOUT=10/' /etc/default/grub 2>/dev/null || true
    sed -i 's#^GRUB_THEME=.*##' /etc/default/grub 2>/dev/null || true
    echo 'GRUB_THEME="/boot/grub/themes/komaros/theme.txt"' >> /etc/default/grub
    sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet splash"/' /etc/default/grub 2>/dev/null || true
fi

# Plymouth theme from the package.
if command -v plymouth-set-default-theme >/dev/null 2>&1; then
    plymouth-set-default-theme komaros 2>/dev/null || true
fi

log "updating initramfs"
update-initramfs -u -k all 2>/dev/null || true

log "done"
