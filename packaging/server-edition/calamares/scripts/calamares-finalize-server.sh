#!/bin/sh
# Calamares finalisation for KomarOS Server Edition (runs inside the target).
set -eu

log() { printf '[komaros-server-finalize] %s\n' "$*"; }

log "preparing KomarOS Server paths"
install -d -m 0750 /var/lib/komaros /var/log/komaros
install -d -m 0750 /var/lib/komaros/models /var/lib/komaros/backups /var/lib/komaros/workspace
install -d -m 0755 /etc/komaros
install -d -m 0775 /run/komaros 2>/dev/null || true
if [ ! -f /etc/komaros/server.toml ]; then
    if [ -f /usr/share/komaros/server/server.toml ]; then
        install -m 0664 /usr/share/komaros/server/server.toml /etc/komaros/server.toml
    else
        log "WARNING: /etc/komaros/server.toml is missing"
    fi
fi
for f in ai-cpu.toml ai-gpu.toml battery.toml network.toml tools.toml; do
    if [ ! -f "/etc/komaros/$f" ] && [ -f "/usr/share/komaros/server/$f" ]; then
        install -m 0664 "/usr/share/komaros/server/$f" "/etc/komaros/$f"
    fi
done
chown root:komaros /etc/komaros /etc/komaros/*.toml 2>/dev/null || true
chmod 0664 /etc/komaros/*.toml 2>/dev/null || true

log "removing live installer session"
rm -f /etc/systemd/system/multi-user.target.wants/komaros-installer-live.service 2>/dev/null || true
rm -f /etc/systemd/system/graphical.target.wants/komaros-installer-live.service 2>/dev/null || true
rm -f /etc/lightdm/lightdm.conf.d/50-komaros-live.conf 2>/dev/null || true
rm -f /root/.xinitrc /root/.xsession 2>/dev/null || true
rm -rf /opt/komaros/packages 2>/dev/null || true
for account in live KomarOS; do
    if id "$account" >/dev/null 2>&1; then
        userdel -r "$account" 2>/dev/null || userdel "$account" 2>/dev/null || true
    fi
    rm -rf "/home/$account" 2>/dev/null || true
done
rm -f /etc/sudoers.d/90-komaros-live 2>/dev/null || true
rm -f /var/lib/komaros/.server-firstboot-done /var/lib/komaros/.firstboot-done
rm -f /var/lib/komaros/bootstrap-credentials.txt 2>/dev/null || true
rm -rf /var/lib/komaros/* 2>/dev/null || true
install -d -o komaros -g komaros -m 0750 /var/lib/komaros
install -d -o komaros -g komaros -m 0750 /var/lib/komaros/models /var/lib/komaros/backups /var/lib/komaros/workspace

log "configuring SSH and firewall"
install -d -m 0755 /etc/ssh/sshd_config.d
cat > /etc/ssh/sshd_config.d/60-komaros-server.conf <<'EOF'
PermitRootLogin no
PasswordAuthentication yes
PubkeyAuthentication yes
KbdInteractiveAuthentication no
X11Forwarding no
AllowAgentForwarding no
MaxAuthTries 4
EOF
ssh-keygen -A >/dev/null 2>&1 || true
cat > /etc/nftables.conf <<'EOF'
#!/usr/sbin/nft -f
flush ruleset
table inet komaros {
    chain input {
        type filter hook input priority 0; policy drop;
        iif lo accept
        ct state established,related accept
        icmp type echo-request accept
        ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 } tcp dport { 22, 8080 } accept
        tcp dport 22 accept
    }
    chain forward {
        type filter hook forward priority 0; policy drop;
    }
    chain output {
        type filter hook output priority 0; policy accept;
    }
}
EOF
chmod 0644 /etc/nftables.conf

log "configuring GRUB for headless server"
if [ -f /etc/default/grub ]; then
    sed -i 's/^GRUB_TIMEOUT=.*/GRUB_TIMEOUT=5/' /etc/default/grub 2>/dev/null || true
    sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet loglevel=3"/' /etc/default/grub 2>/dev/null || true
fi

log "granting GPU render-node access to service and administrators"
if getent group render >/dev/null 2>&1; then
    usermod -aG render komaros >/dev/null 2>&1 || true
    for member in $(getent group sudo 2>/dev/null | cut -d: -f4 | tr ',' ' '); do
        usermod -aG render "$member" >/dev/null 2>&1 || true
    done
fi

log "enabling KomarOS Server services"
systemctl set-default multi-user.target >/dev/null 2>&1 || true
for unit in \
    komaros-api.service \
    komaros-battery-manager.service \
    komaros-ai-cpu.service \
    komaros-ai-gpu.service \
    komaros-agent-cpu.service \
    komaros-agent-gpu.service \
    komaros-hardware-monitor.service \
    komaros-display.service \
    komaros-code-runner.service \
    komaros-tools.service \
    komaros-firstboot-server.service \
    getty@tty2.service \
    NetworkManager.service \
    ssh.service; do
    systemctl unmask "$unit" >/dev/null 2>&1 || true
    systemctl enable "$unit" >/dev/null 2>&1 || log "warning: could not enable $unit"
done
for timer in komaros-updater.timer; do
    systemctl unmask "$timer" >/dev/null 2>&1 || true
    systemctl enable "$timer" >/dev/null 2>&1 || log "warning: could not enable $timer"
done
if command -v nft >/dev/null 2>&1; then
    systemctl enable nftables.service >/dev/null 2>&1 || true
fi
systemctl disable getty@tty1.service >/dev/null 2>&1 || true
systemctl mask komaros-installer-live.service >/dev/null 2>&1 || true
systemctl mask komaros-firstboot.service >/dev/null 2>&1 || true
systemctl mask komaros-test-serial.service >/dev/null 2>&1 || true
systemctl disable komaros.service komaros-firstboot.service komaros-update.timer komaros-llama.service lightdm.service >/dev/null 2>&1 || true
# These legacy desktop services are not part of Server Edition.
systemctl mask komaros.service komaros-llama.service komaros-update.timer >/dev/null 2>&1 || true

log "updating initramfs"
update-initramfs -u -k all >/dev/null 2>&1 || true
log "done"
