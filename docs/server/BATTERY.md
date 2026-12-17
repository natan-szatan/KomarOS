# Battery Manager

`komaros-battery-manager.service` is a separate root service
(`komarosd --role battery-manager`) with authority over the AI/agent services.
It reads the real battery from `/sys/class/power_supply` and writes state and
events to `/run/komaros/`:

- `battery-state.json` — reading, level, policy, services, shutdown state.
- `battery-events.jsonl` — append-only event log (rotated at 2 MB).
- `battery-policy.toml` — runtime override written through the API.
- `battery-action.json` — queued operator actions.

Missing values (voltage, current, temperature, design capacity, cycle count,
time-to-full/empty) are `null` and listed in `unavailable`.

## Levels (defaults, all configurable in `/etc/komaros/battery.toml`)

| Battery | Key | Action |
| --- | --- | --- |
| 100–61% | `normal` | all services allowed |
| 60–41% | `save` | reduce background parallelism |
| 40–31% | `conserve` | GPU tasks limited |
| 30–21% | `low` | no new heavy GPU jobs |
| 20–16% | `critical` | non-priority work stopped |
| 15–11% | `gpu_stop` | stop GPU Chat after current task |
| 10–6% | `emergency` | emergency event, shutdown scheduled in 120 s |
| 5–0% | `shutdown` | immediate shutdown in at most 30 s |

Escalation is immediate. On battery, recovery requires hysteresis
(`hysteresis = 2.0`) to prevent service flapping at a threshold.

**On AC power there are no battery restrictions:** plugging in the charger
immediately switches the effective profile to `normal`, starts the CPU/GPU
engines and background services (`background_services`), cancels any scheduled
shutdown and allows full CPU/GPU work regardless of the current percentage
(even below the old `restore_percent` value). The eight battery bands apply
only while running on battery. `restore_percent` is kept in the policy schema
for backward compatibility.

## Events

Each event contains UTC timestamp, percentage, AC state, reason, affected
services, planned action, delay and status. Event types include
`battery.level.warning`, `battery.level.critical`, `battery.level.emergency`,
`battery.ac.connected`, `battery.ac.disconnected`, `battery.level.gpu_stop`,
`battery.shutdown.scheduled`, `battery.shutdown.cancelled`,
`battery.system.shutdown`.

## API

- `GET /api/v1/battery`
- `GET /api/v1/battery/policy`, `PUT /api/v1/battery/policy` (admin)
- `POST /api/v1/battery/actions` — `stop_gpu`, `start_gpu`, `restart_services`,
  `apply_policy`, `cancel_shutdown`, `shutdown_now` (admin)
- `GET /api/v1/battery/events?limit=100`
- `WS /api/v1/battery/stream` — snapshot every second (bearer auth required)

PLUGGING in AC cancels a scheduled shutdown (`cancel_shutdown_on_ac = true`)
and immediately lifts every battery restriction and restarts the services that
were stopped by battery policy.
First boot and service restart apply the current policy again. The battery
manager is protected by `OOMScoreAdjust=-900` and is started before the API.

## Simulation tests

`cargo test -p komaros-sys server_power` covers 100/60/40/30/20/15/10/5%
bands, immediate escalation, hysteresis, AC connect/disconnect, shutdown
scheduling and cancellation and immediate full unlock on AC (including 5%).
`KOMAROS_BATTERY_DRY_RUN=1`
allows the service loop to run without executing `systemctl`/`poweroff`.
