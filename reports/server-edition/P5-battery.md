# P5 — Battery Manager

- `crates/komaros-sys/src/server_power.rs`:
  - real `/sys/class/power_supply` reader (`BatteryReading`) with AC, percent,
    status, voltage/current/power, temperature, capacities, health, ETA/ETF,
    cycles; missing values `null` + `unavailable` list.
  - `BatteryPolicy` (8 bands: 61/41/31/21/16/11/6/0, hysteresis 2, restore 40,
    warning delay 120 s, emergency 120 s, immediate 30 s, service names,
    background service list).
  - `BatteryController`: immediate escalation, hysteresis recovery, AC
    connect/disconnect, shutdown schedule/cancel, 20% warning and 10% emergency
    events.
- `komaros-battery-manager.service` runs `komarosd --role battery-manager`:
  polls every 2 s, reloads `/etc/komaros/battery.toml` or runtime override,
  calls systemctl for GPU/background services, schedules/cancels poweroff,
  writes `battery-state.json`, `battery-events.jsonl`, records unavailable
  hardware fields.
- API: `/api/v1/battery`, policy GET/PUT, actions, events, WebSocket stream.
- Tests: 7 policy/controller unit tests cover all bands, hysteresis, AC
  restore at 40%, shutdown at 10%/5%, cancellation; API roundtrip test.
  QEMU real-hardware battery values depend on the Lenovo EC; fields not
  exposed appear as unavailable.
