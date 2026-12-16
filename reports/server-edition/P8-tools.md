# P8 — Kali tools

- Three levels documented in `/etc/komaros/tools.toml`: Core installed in ISO
  (nmap, arp-scan, tcpdump, tshark, curl, wget, jq, git, ripgrep, fd-find, file,
  binutils, strace, ltrace, gdb, openssl, age, lynis, compilers/runtimes);
  Optional Kali metapackages; Heavy groups explicitly excluded by default.
- Tools API: list/detail/install/run/jobs with admin confirmation and audit
  (existing `komaros-tools` catalog/manager).
- Kali metapackages are not in Debian 13; documented that the admin must add
  the Kali repository and confirm installs. No full Kali ISO/Everything.
- Package names validated against Debian trixie package index (82/82 exist).
