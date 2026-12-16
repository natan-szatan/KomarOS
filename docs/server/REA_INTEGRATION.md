# REA integration audit

Repository: <https://github.com/morluto/rea> (reviewed 2026-12-16)

## Findings

- License: MIT.
- Main language: TypeScript. Repository size is roughly 350 MB with native
  bridges for Hopper, Ghidra, IDA, jadx, mitmproxy, lldb and other tools.
- Distribution: npm package `rea-agents` (version 7.1.0 at review), CLI `rea`
  and an MCP server (`io.github.morluto/rea`).
- Runtime requirement: Node.js `^22.23.4 || ^24.22.1 || >=26.12.1`.
  Debian 13's stock `nodejs` is older than 22.23, so REA cannot be silently
  installed from Debian packages. It requires NodeSource/Node 22+.
- External native analyzers (Hopper, Ghidra, IDA, jadx, etc.) are optional and
  heavy; they do not fit the 8 GB default profile and are not bundled.
- Useful lightweight parts: `rea` CLI/MCP registration for JavaScript/web
  bundle inspection, evidence-oriented reverse-engineering prompts and skills.

## Integration decision

- **Not bundled in the ISO** (avoids a 350 MB repo, Node 22 runtime and heavy
  native decompilers on the 8 GB Lenovo).
- **Optional adapter:** `/usr/lib/komaros/rea-adapter.sh` checks Node version
  and whether `rea`/`rea-agents` is installed. It reports `available: false`
  with the exact reason otherwise. It can start the REA MCP/CLI when the admin
  installs Node 22+ and `npm install -g rea-agents@7.1.0` (or a later pinned
  version).
- **Tools API:** REA is exposed as an optional tool entry in
  `/etc/komaros/tools.toml` (`rea`), requiring admin authorization. It is not
  claimed as integrated until the adaptor probe succeeds on the target host.
- **MCP template:** `/etc/komaros/rea-mcp.json` documents the MCP command
  (`npx -y rea-agents@7.1.0 mcp` or the installed `rea` binary) for agents that
  support local MCP servers.
- **Skills:** `docs/server/rea-skill.md` contains the operating rules for an
  agent using REA (evidence, authorization, scope, limitations).

## Test

`tests` in the server-edition checks run `rea-adapter.sh --check` and require
it to exit 0 while reporting JSON `available: false` on a host without Node
22+. The adapter does not download or execute anything during the check.
