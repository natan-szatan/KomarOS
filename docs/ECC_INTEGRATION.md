# ECC integration (skills, hooks, rules)

Upstream: https://github.com/affaan-m/ECC (MIT). KomarOS imports **skills** and
adopts the **hook concept**; it does not run ECC hooks, commands or agents.

## Format mapping

ECC skill layout:

```
skills/<name>/SKILL.md
---
name: architecture-decision-records
description: Capture architectural decisions as ADRs…
metadata:
  origin: ECC
---
# body…
```

KomarOS parses the YAML frontmatter (`name`, `description`, `tags`) and keeps the
body verbatim. The directory name is the fallback name. A content hash is stored
so re-imports are visible.

## Import

```bash
komaros skills import /path/to/ECC
komaros skills import /path/to/ECC --only repomap,rust-testing   # API: {"only":[…]}
```

`POST /api/skills/import {"path":"/path/to/ECC"}` imports every
`skills/*/SKILL.md` directory. Each destination gets `KOMAROS_ORIGIN.json`:

```json
{"source":"https://github.com/affaan-m/ECC","license":"MIT",
 "upstream_skill":"repomap","imported_at":"…",
 "note":"Imported by KomarOS. ECC hooks are not executed; its SKILL.md format is mapped to KomarOS skills."}
```

A single skill directory containing `SKILL.md` can also be imported.

## Selection

`skills::select` scores a task against skill names, descriptions, bodies and tags
(lexical, inspectable). The orchestrator injects at most three skills per step
with a ~6000-character budget and lists the names in the report
(`skills_used`). Selection can be disabled per run (`use_skills:false`).

## Management

```
GET    /api/skills              list with source, enabled, origin, size
GET    /api/skills/{name}       full skill
POST   /api/skills/create       {name, description, body}
PATCH  /api/skills/{name}       {enabled}
DELETE /api/skills/{name}       removes the directory (containment-checked)
```

Disabling a skill keeps it on disk but excludes it from orchestrator injection.

## Hooks

ECC's `hooks.json` targets Claude tool names and Node bootstrap scripts. KomarOS
defines its own contract:

```json
{"hooks":[{"name":"format","event":"post_edit","program":"/usr/local/bin/fmt",
           "args":[],"timeout_secs":15,"blocking":false,"enabled":true}]}
```

Events: `pre_task`, `post_task`, `pre_tool`, `post_tool`, `pre_edit`,
`post_edit`. The payload is JSON on stdin (`event`, `payload`,
`komaros_version`). A blocking hook that exits non-zero refuses the operation.
Hooks are disabled unless `agents.enable_hooks = true` and each hook is enabled.
Programs must exist; there is no shell, no interpolation and a 120 s maximum.

## What is not imported

- ECC commands, agents and rules: their prompts assume a different harness and
  would create a false sense of compatibility.
- ECC hook scripts: they resolve plugin roots and tool names that do not exist
  here. Running downloaded Node code with the daemon's rights would be unsafe.
- No ECC repository content is vendored; the import happens at runtime and is
  attributed.

## Removing

`DELETE /api/skills/{name}` deletes the imported copy only. The ECC checkout is
untouched. Remove `KOMAROS_ORIGIN.json` only if you also want to drop attribution;
the licence requires keeping it.
