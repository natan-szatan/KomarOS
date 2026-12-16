# Tools and Kali Linux integration

KomarOS Server does not install Kali Linux Everything. Tools are split into
three levels (see `/etc/komaros/tools.toml`):

- **Core**: lightweight daily tools installed by the ISO — `nmap`, `arp-scan`,
  `tcpdump`, `tshark`, `curl`, `wget`, `jq`, `git`, `ripgrep`, `fd-find`,
  `file`, `binutils`, `strace`, `ltrace`, `gdb`, `openssl`, `age`, `lynis`.
- **Optional**: Kali metapackages installed on demand after an admin request:
  `kali-tools-information-gathering`, `kali-tools-vulnerability`,
  `kali-tools-web`, `kali-tools-reverse-engineering`, `kali-tools-forensics`,
  `kali-tools-crypto-stego`, `kali-tools-fuzzing`, `kali-tools-reporting`.
- **Heavy**: `kali-tools-wireless`, `kali-tools-bluetooth`,
  `kali-tools-hardware`, `hashcat` — never installed by default on 8 GB RAM.
  Hashcat is only sensible if the detected GPU/driver actually supports it.

## Kali repository

The Server ISO is Debian 13 stable; Kali metapackages are not in Debian.
To install optional groups, the administrator can add the Kali repository
(`deb https://http.kali.org/kali kali-rolling main contrib non-free`) with a
pinned apt preference, then use the tools API. KomarOS does not silently mix
repositories; it warns and requires an admin action.

## API

- `GET /api/v1/tools` — catalog, installation probe, categories, levels.
- `GET /api/v1/tools/{name}` — details for one tool.
- `POST /api/v1/tools/install` — admin-only confirmed install (apt). Never
  anonymous.
- `POST /api/v1/tools/run` — authenticated execution through the permissioned
  tool manager (audit log, output limits, timeout). Network scanning and
  exploitation are only allowed against systems the operator is authorized to
  test.
- `GET /api/v1/tools/jobs/{id}` — result of a tool/code job.

The existing tool catalog (`crates/komaros-tools`) provides categories,
confirmation tokens and capability checks. Command execution is restricted to
the `komaros` service account; agents never run as root.
