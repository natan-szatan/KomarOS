# Power Manager

The Power Manager runs inside `komarosd` and turns battery/thermal readings into
a profile and a list of actions. It never reboots the machine and never promises
firmware behaviour it cannot control.

## Reading

- **Linux:** `/sys/class/power_supply/BAT*` (`capacity`, `status`, `power_now`,
  `current_now`, `voltage_now`, `energy_*`, `temp`). Missing fields stay
  `null`.
- **Windows:** `Win32_Battery` through CIM (charge, AC state, estimated runtime).
- **macOS:** `pmset -g batt`.

No battery → `present=false` and the profile is Normal, as on a server.

## Bands (defaults, all editable)

| Battery | Profile | Behaviour |
| --- | --- | --- |
| 100–60 % | `normal` | all services, models may load |
| 60–40 % | `eco` | limited parallelism, lighter background work |
| 40–25 % | `saver` | one agent, heavy jobs paused |
| 25–15 % | `conserve` | heavy AI stopped, idle models unloaded |
| < 15 % | `critical` | heavy AI stopped, all models unloaded, optional services off |
| ≤ `shutdown_percent` | – | shutdown only if configured > 0 and discharging |

Upward transitions need 2 % above the band edge (hysteresis) to avoid flapping;
downward transitions apply immediately.

Thermal guard: if the hottest sensor is at/above `hardware.max_temperature_c`
(default 95 °C), the scheduler forces CPU and halves threads even in GPU modes.

## Actions

`ReduceAgents(n)`, `PauseHeavyJobs`, `UnloadIdleModels`, `UnloadAllModels`,
`StopOptionalServices`, `ResumeJobs`.

The manager returns the actions; the daemon and UI execute the ones they can
(agent limit, model unload, service stop). What is not implemented is stated in
the API response rather than simulated.

## Resume on AC

When the charger is connected the profile returns to `normal` and `ResumeJobs`
is emitted. Jobs keep their progress in SQLite and can be restarted; the
orchestrator marks a run cancelled only when the operator asked for it.

## Automatic power-on

Waking a powered-off machine when the charger is connected is a firmware feature
(wake on AC, BIOS/UEFI setting) or a hardware EC behaviour. KomarOS cannot do it
while the process is not running and does not claim otherwise. Check your
firmware documentation.

## API

```
GET /v1/system/power          → battery, profile, actions, thresholds, reasons
PUT /api/system/power         → {normal, saver, conserve, critical, shutdown}
```

Putting thresholds in a non-increasing order is rejected. Saving thresholds
rebuilds the manager and is audited.

## Tests

`komaros-sys::power` covers band classification, immediate downward escalation,
upward hysteresis, AC resume, missing battery, shutdown gating and a real reading
on the host (without asserting a battery exists). See `cargo test -p komaros-sys`.
