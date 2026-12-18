# P6 — TTY status panel

- `/usr/lib/komaros/display.py`: full-screen curses panel on `/dev/tty1`
  (`komaros-display.service`), no X11/Wayland. Shows KomarOS logo/version,
  clock, uptime, LAN IP/online state, large battery percentage/bar/charging/AC/
  profile/next threshold/ETA/shutdown warning, GPU and CPU agent status/model/
  acceleration/device/task/queue, RAM/swap/CPU load/temperature and storage.
  Since 0.3.7 a prominent `ZADANIA / KOLEJKA` block shows the real current task
  (backend, stage, progress), queue size, running count and next queued task;
  each agent block shows task, queue, stage/progress and job id. Data comes
  from `/run/komaros/jobs-state.json` (API, 1 s) merged into
  `/run/komaros/agents/{cpu,gpu}.json` heartbeats. Refreshes every second
  (data files updated by hardware monitor/battery manager); input `q` exits;
  the panel reloads itself when `display.py` changes after an update.
- `komaros-hardware-monitor.service` (`komarosd --role hardware-monitor`)
  writes `/run/komaros/hardware-state.json` from real sysinfo/sys probes every
  2 s; memory capped at 256 MB.
- Service conflicts with getty@tty1; finalize disables getty@tty1.
- Verified by Python syntax check; actual TTY rendering requires booting the
  ISO/QEMU (see P11).
