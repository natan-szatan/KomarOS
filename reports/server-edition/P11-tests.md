# P11 — Tests (QCOW2, BIOS/UEFI, functional)

## Automated tests run

- `cargo test --workspace --locked` on Windows and Ubuntu CI: all pass.
- `crates/komaros-sys/src/server_power.rs`: 7 tests covering all eight battery
  bands, immediate escalation, 2% hysteresis, AC connect/disconnect, 40%
  restore, 10% emergency shutdown, 5% immediate shutdown, cancellation, policy
  validation and TOML roundtrip.
- `crates/komaros-server/tests/server_edition.rs`: 5 integration tests covering
  anonymous rejection, `/api/v1/system*`, `/api/v1/agents`, separate GPU/CPU
  chat routes, honest image-generation unsupported error, battery policy
  roundtrip + action validation + events, file upload/metadata, code API auth
  and validation, OpenAPI paths.
- Role smoke tests on the build host:
  - `komarosd --role battery-manager` with `KOMAROS_BATTERY_DRY_RUN=1` wrote
    `battery-state.json` with real `unavailable` fields, no duplicates and no
    errors.
  - `komarosd --role hardware-monitor` wrote `hardware-state.json` with real
    CPU/RAM/host data.
- `ai-engine.sh`, `firstboot-server.sh`, `rea-adapter.sh`, hook and finalize
  scripts pass `bash -n`; `display.py` passes `py_compile`; workflows parse as
  YAML.
- Server ISO build (Debian 13 live-build) succeeds in CI from a Debian 13
  debootstrap chroot; structural validation passes ISO 9660, UEFI + BIOS
  entries, required services/configs/scripts/model/llama.cpp and "no desktop
  environment"; size 2,139,095,040 bytes (2040 MiB, under the 2 GiB GitHub
  asset limit).

## QEMU runtime verification (Server ISO 0.3.0 + test console)

Booted as a QEMU TCG VM with 4 GB RAM and the ISO as CD-ROM, kernel cmdline
`boot=live components ... komaros.test=1 systemd.unit=multi-user.target` (and
legacy unit masks for this build; 0.3.1 masks them in the image). Serial root
shell results:

- `komaros-api`, `komaros-battery-manager`, `komaros-hardware-monitor`,
  `komaros-ai-cpu`, `komaros-ai-gpu`, `komaros-display`: **all active**.
- `/api/v1/system`, `/api/v1/agents`, `/api/v1/battery`,
  `/api/v1/openapi.json` (37 paths) returned real responses.
- CPU engine `/v1/models` listed `qwen3-0.6b-instruct`; `POST /api/v1/chat/cpu`
  returned a real Polish completion from the bundled Qwen3-0.6B model (~44 s
  under TCG).
- GPU engine wrote `acceleration: "cpu_fallback"` with reason "no usable
  Vulkan device (vulkaninfo missing or software-only)" — no false GPU claim.
- Code sandbox (bubblewrap inside the API unit):
  - Python `print(6*7)` → status completed, exit 0, stdout `42`, 285 ms.
  - C program → status completed, exit 0, stdout `hi`, 3662 ms.
- Battery manager wrote `manager_running: true` with `present: false` and all
  unavailable fields as `null` (QEMU has no battery; nothing fabricated).
- Display service became active on tty1.
- Calamares installer window was verified in VNC on an earlier Server ISO
  build with KomarOS branding; welcome page refused to proceed without a disk,
  as designed (no disk was attached or touched).

## Not yet verified

- Full Calamares installation to a QCOW2 disk and booting the installed
  system: QEMU here is TCG-only and installation takes longer than the test
  window. The next step is running the installer on a KVM host or the physical
  Lenovo G50-80. No installed-system boot is claimed until that passes.
- Real Lenovo G50-80 battery/Vulkan/VRAM/temperature readings: first boot
  records what the hardware actually exposes; no reading is fabricated.
- Live GitHub update check over a normal network: the QEMU test network fails
  TLS to api.github.com (OpenSSL ASN.1 error); signed manifest logic is covered
  by unit tests and earlier host checks.
