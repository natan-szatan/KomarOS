# Upstream audit

Performed before implementation by cloning each repository at the recorded
commit and reading code, manifests and documentation. This file records what was
actually used and what was deliberately not used.

| Repository | Commit | Licence | Use |
| --- | --- | --- | --- |
| https://github.com/benmaster82/Pith_OS | `221b743e2ad8fcba4088912f82d66dab7d48e900` (2026-12-01) | MIT | inference backend via its own OpenAI-compatible server; optional supervised process |
| https://github.com/affaan-m/ECC | `4adeee6732a12d1540f49a4d50a38ce8c97f9a53` (2026-11-19) | MIT | skills format import, role/agent catalogue inspiration, hooks model |
| https://github.com/samkitk/repomap | `0601e3d619acc5b383a46aa65b421723bd64567b` (2026-07-20) | MIT | four-lane ontology and provenance model (re-implemented) |
| https://github.com/FarzadAziziZade/local-AI | `c43890406dffbbf426f053367787a21448c8d791` (2026-08-09) | **AGPL-3.0** | inspiration only; no code, assets or text copied |

## Pith_OS

**What it is.** Inference for LiquidAI LFM3-1.7B (Q4_K_M GGUF) and LFM2.5-350M
(BF16) written in x86-64 NASM; runs on Linux and as a BIOS/UEFI-bootable kernel.
Uses AVX2/FMA/F16C, up to 16 CPU workers, its own BPE tokenizer compiled to
`tokenizer.bin`, and an OpenAI-compatible HTTP server (`--server [[HOST:]PORT]`)
for LFM3.

**Constraints found in the README and code layout.**

- The HTTP server exists for LFM3 only; the LFM2.5 image exposes the local chat.
- `tokenizer.bin` (about 4.2 MB) must stay next to the executable; the runtime
  locates it via `/proc/self/exe` and checks size/checksum.
- The engine needs AVX2, FMA and F16C; bare metal requires Secure Boot off.
- Requests are serialised (one at a time); no TLS.
- The GGUF must not be rewritten: the runtime quantises activations and reads the
  Q4_K/Q6_K rows directly.
- Verification is against a FP32 reference; greedy answers differ only at ties.

**Integration.** `komaros-ai::pithos` performs a preflight (binary,
`tokenizer.bin`, model, CPU features), rejects LFM2 for the server path, spawns
the process with `LFM_THREADS`/`LFM_CONTEXT`/`LFM_API_KEY`, polls `/v1/models`
for up to 90 s, forwards OpenAI requests, and kills the child on unload. The
engine sources are not vendored and not patched.

**Not verified here.** No AVX2 build of Pithos existed in this environment;
the adapter's unit tests cover preflight and parsing, not a live LFM3 generation.

## ECC (Everything Claude Code)

**What it is.** A large collection of agent assets for Claude Code and similar
harnesses: 660 skill directories, 72 agent definitions, 122 rule directories,
99 commands, hooks and manifests. Skills use `skills/<name>/SKILL.md` with YAML
frontmatter (`name`, `description`, `metadata`). Agents use markdown with
frontmatter (`name`, `description`, `tools`, `model`). Hooks are wired to
Claude-specific tool names (`PreToolUse: Bash`, `Write`, ...) and Node scripts
that resolve the ECC plugin root.

**What KomarOS uses.**

- The `SKILL.md` format: imported verbatim into the KomarOS skills directory,
  with `KOMAROS_ORIGIN.json` recording the source and MIT licence.
- Automatic skill selection by lexical relevance (name/description/body/tags),
  with a hard character budget.
- The idea of pre/post hooks; KomarOS defines its own event set and runs
  executables directly (no shell, no Node bootstrap), disabled by default.

**What was not used.** ECC hooks are not executed as-is: they assume Claude's
tool vocabulary and resolve plugin paths specific to that ecosystem. Commands,
agents and rules are not copied. No ECC code is vendored.

## RepoMap

**What it is.** A single-file HTML skill that produces a four-lane architecture
map (Triggers, Services, Stores, External) with provenance-tagged edges
(`extracted`, `inferred`, `ambiguous`), optional measured weights, drill-down
children and guided tours. The viewer is self-contained.

**What KomarOS uses.** The ontology and the honesty rules, re-implemented in
Rust (`komaros-code::map`): nodes are grouped modules, edges come from resolved
imports and `Cargo.toml` dependencies with `file:line` evidence, external nodes
come from URLs found in source, cycles are labelled. `project.source` is
`komaros-indexer` rather than claiming Graphify grounding. A smaller viewer is
generated at `.komaros/repomap.html` (pan/zoom, lane filters, search, details).

**What was not used.** The upstream HTML/JS viewer, the Graphify integration and
the skill prompt. No RepoMap code is vendored.

## local-AI

**Licence issue.** The repository is AGPL-3.0. KomarOS is MIT; incorporating its
code would relicense the combined work. Therefore only general architectural
ideas were considered (local model management, a Tauri desktop shell, an
agent-oriented UI). No file, string, asset or algorithm was copied.

## Other references

- Kali documentation and tool list (`kali.org/docs`, `kali.org/tools`) were used
  to shape the tool catalog and metapackage profiles. Packages are installed via
  the distribution's package manager only; no Kali repository is added
  automatically to non-Kali systems.
- Tailscale's official download/install documentation shaped the detection and
  plan output.

## Licence compatibility summary

| Component | Licence | Compatible with MIT distribution |
| --- | --- | --- |
| Pith_OS runtime | MIT | yes (not vendored) |
| ECC skills | MIT | yes (imported with attribution at runtime) |
| RepoMap | MIT | yes (concepts re-implemented) |
| local-AI | AGPL-3.0 | **no** — not used |
| Model weights | per model (e.g. LiquidAI licence) | separate download by the user |
