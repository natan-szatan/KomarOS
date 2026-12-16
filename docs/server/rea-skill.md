# REA agent skill (optional)

Use REA only for authorized analysis of applications, binaries or websites.

1. Confirm the operator has permission to inspect the target.
2. Prefer static analysis; do not run unknown binaries on the host. Use the
   KomarOS code sandbox for untrusted samples.
3. Ask REA for evidence: addresses, instructions, call sites and limitations.
4. Never present a guess as a confirmed finding. If REA or a native analyzer
   is unavailable, report that and continue with available tools (`file`,
   `binutils`, `strings`, `objdump`, `strace`, `gdb`, `radare2`, etc.).
5. Native bridges (Hopper, Ghidra, IDA) are optional and not bundled on the
   8 GB Lenovo G50-80.
