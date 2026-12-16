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

Escalation is immediate. Recovery requires hysteresis (`hysteresis = 2.0`) and
on AC power requires reaching `restore_percent = 40%`; this prevents service
flapping at a threshold.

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

PLUGGING in AC cancels a scheduled shutdown (`cancel_shutdown_on_ac = true`).
First boot and service restart apply the current policy again. The battery
manager is protected by `OOMScoreAdjust=-900` and is started before the API.

## Simulation tests

`cargo test -p komaros-sys server_power` covers 100/60/40/30/20/15/10/5%
bands, immediate escalation, hysteresis, AC connect/disconnect, shutdown
scheduling and cancellation and 40% restore. `KOMAROS_BATTERY_DRY_RUN=1`
allows the service loop to run without executing `systemctl`/`poweroff`.
