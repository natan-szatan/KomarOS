# Kali tool integration

The catalog contains 37 tools across ten categories. Availability is checked on
the host; nothing is installed by default.

| Category | Tools |
| --- | --- |
| Information gathering | nmap, whois, dig, amass, theHarvester |
| Web | nikto, gobuster, ffuf, sqlmap, OWASP ZAP |
| Network | tcpdump, tshark, netcat, bettercap |
| Wireless | aircrack-ng, kismet, wifite |
| Reverse engineering | Ghidra, radare2, GDB |
| Forensics | binwalk, strings, Sleuth Kit (`fls`), Volatility 3, TestDisk, Foremost |
| Password auditing | John, Hashcat, Hydra |
| Fuzzing | AFL++, Boofuzz |
| Vulnerability | Nuclei, Lynis, Greenbone/OpenVAS |
| System | lsof, strace, systemctl |

Each entry declares: id, name, category, description, binary, required access
level, packages for apt/dnf/pacman, argument hints, examples and output format
(text/json/xml/html/gui).

## Profiles

`minimal`, `network`, `web`, `forensics`, `reverse`, `wireless`, `full`.
`GET /api/tools/profiles` returns them. Installing a profile requires ADMIN:

1. `POST /api/tools/install {"profile":"network","dry_run":true}` → plan with the
   exact package commands, what is already installed, whether it is automated.
2. The operator reviews the plan.
3. `POST /api/tools/install {"profile":"network","dry_run":false,"confirmation":"INSTALL-TOOLS"}`
   executes it and audits each package.

On Kali, metapackages such as `kali-tools-web` are used. On other distributions
the individual packages are planned instead; KomarOS does not add third-party
repositories automatically. There is no supported package manager on Windows, so
the plan is explanatory only.

## Execution

```
POST /v1/tools/execute
{"tool":"nmap","args":["-sV","192.168.1.10"],"level":"USER"}
```

or from the CLI:

```bash
komaros tools run nmap -sV 192.168.1.10
komaros tools run tcpdump --confirm -i eth0 -c 20
```

Flow: resolve binary → check level → require the per-tool token for ADMIN+
(`RUN-TCPDUMP`, or `confirm:true` after the panel's confirmation) → optional
bwrap/docker sandbox → execute with a timeout and output cap → audit → result.

- `READ_ONLY` can only use read-only tools and cannot execute catalog tools.
- `USER` can run information-gathering tools such as nmap, whois, dig.
- `ADMIN`/`ROOT` are required for packet capture, password auditing, wireless and
  raw commands. Raw commands additionally require ROOT and `RUN-RAW-COMMAND`;
  they are executed without a shell.
- An agent cannot execute these tools through the orchestrator; the chat tool
  loop is limited to read-only built-ins.

## Sandboxing

`"sandbox":"bwrap"` isolates `/usr`, `/lib`, `/bin` read-only, binds only the
workspace, drops the network namespace and kills the process with the parent.
`"sandbox":"docker"` requires an image. If the sandbox binary is missing, the
request fails instead of silently running unsandboxed.

## Audit

Every attempt is recorded: actor, tool, argv, level, allowed/denied, exit code,
duration, environment and outcome. `GET /api/tools/history` shows the in-memory
recent runs; `GET /v1/system/audit` shows the persistent trail.

## Scope

The catalog is for systems the operator owns or is authorised to test. The
software does not check authorisation itself; the permission levels and audit are
the controls, and the agent prompts state the boundary. Nothing here generates
malware or targets third parties.
