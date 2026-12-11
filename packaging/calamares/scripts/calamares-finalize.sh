#!/bin/sh
# Calamares finalisation for KomarOS. Runs inside the target chroot.
#
# The target root filesystem is the live squashfs, so this script turns a live
# image into an installed system:
#   - deletes the live account, its sudoers rule and the autologin config;
#   - removes installer/live autostart entries;
#   - re-enables the first-boot wizard (masked on live media);
#   - installs the KomarOS configuration, GRUB and Plymouth branding.
set -eu

log() { printf '[komaros-finalize] %s\n' "$*"; }

log "preparing KomarOS paths"
install -d -m 0755 /etc/komaros /var/lib/komaros /var/log/komaros
install -d -m 0750 /var/lib/komaros/models /var/lib/komaros/skills /var/lib/komaros/plugins
install -d -m 0750 /var/lib/komaros/backups /var/lib/komaros/workspace

if [ ! -f /etc/komaros/komaros.toml ]; then
    if [ -f /usr/share/komaros/komaros.toml.default ]; then
        install -m 0664 /usr/share/komaros/komaros.toml.default /etc/komaros/komaros.toml
    else
        /usr/bin/komaros config init-linux --path /etc/komaros/komaros.toml || true
    fi
fi
chown root:komaros /etc/komaros /etc/komaros/komaros.toml 2>/dev/null || true
chmod 0755 /etc/komaros 2>/dev/null || true
chmod 0664 /etc/komaros/komaros.toml 2>/dev/null || true
# Live media tracks pre-releases; an installed system follows stable releases.
if [ -f /etc/komaros/komaros.toml ]; then
    sed -i 's#^channel = .*#channel = "stable"#' /etc/komaros/komaros.toml 2>/dev/null || true
fi
chown -R komaros:komaros /var/lib/komaros /var/log/komaros 2>/dev/null || true

log "removing live-session identity"
# The live account has a known password and passwordless sudo. It must not
# survive into an installed system (older images used "live", current ones use
# "KomarOS").
for account in live KomarOS; do
    if id "$account" >/dev/null 2>&1; then
        userdel -r "$account" 2>/dev/null || userdel "$account" 2>/dev/null || true
    fi
    rm -rf "/home/$account"
done
rm -f /etc/sudoers.d/90-komaros-live
rm -f /etc/lightdm/lightdm.conf.d/50-komaros-live.conf
rm -f /etc/xdg/autostart/calamares-installer.desktop
rm -f /etc/xdg/autostart/calamares.desktop
rm -f /etc/xdg/autostart/komaros-panel.desktop
rm -f /etc/xdg/autostart/komaros-firstrun.desktop
rm -f /etc/xdg/autostart/komaros-live-update.desktop
rm -rf /opt/komaros/packages
rm -f /etc/machine-id /var/lib/dbus/machine-id 2>/dev/null || true

# The first-boot wizard is masked on live media; unmask it in the target.
log "enabling first boot"
rm -f /etc/systemd/system/komaros-firstboot.service
rm -f /var/lib/komaros/.firstboot-done
systemctl unmask komaros-firstboot.service >/dev/null 2>&1 || true
systemctl enable komaros-firstboot.service >/dev/null 2>&1 || true
systemctl enable komaros.service >/dev/null 2>&1 || true
systemctl enable komaros-update.timer >/dev/null 2>&1 || true
if [ -x /opt/komaros/llama/llama-server ] && \
   [ -f /opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf ]; then
    systemctl enable komaros-llama.service >/dev/null 2>&1 || true
fi
systemctl enable NetworkManager.service >/dev/null 2>&1 || true
systemctl enable lightdm.service >/dev/null 2>&1 || true
systemctl enable serial-getty@ttyS0.service >/dev/null 2>&1 || true
systemctl set-default graphical.target >/dev/null 2>&1 || true

# GRUB: dark KomarOS theme, 10 second menu, quiet boot. This runs before the
# grubcfg module regenerates grub.cfg, so the theme ends up in the menu.
log "configuring GRUB"
install -d -m 0755 /boot/grub/themes/komaros
if [ -d /usr/share/komaros/grub-theme ]; then
    cp -a /usr/share/komaros/grub-theme/. /boot/grub/themes/komaros/
elif [ -d /usr/share/grub/themes/komaros ]; then
    cp -a /usr/share/grub/themes/komaros/. /boot/grub/themes/komaros/
fi
if [ -f /etc/default/grub ]; then
    sed -i 's/^GRUB_TIMEOUT=.*/GRUB_TIMEOUT=10/' /etc/default/grub 2>/dev/null || true
    sed -i 's#^GRUB_THEME=.*##' /etc/default/grub 2>/dev/null || true
    echo 'GRUB_THEME="/boot/grub/themes/komaros/theme.txt"' >> /etc/default/grub
    sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet splash"/' /etc/default/grub 2>/dev/null || true
fi

# Plymouth theme from the package.
log "configuring Plymouth"
if command -v plymouth-set-default-theme >/dev/null 2>&1; then
    plymouth-set-default-theme komaros >/dev/null 2>&1 || true
fi

log "updating initramfs"
update-initramfs -u -k all 2>/dev/null || true

log "done"
