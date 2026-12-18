#!/usr/bin/env python3
"""KomarOS Server Status panel on a physical TTY (no X11/Wayland).

Reads the JSON snapshots written by komaros-hardware-monitor and
komaros-battery-manager and redraws once per second. It uses curses on tty1;
DRM/KMS text console mode (KD_TEXT) is the default on Linux, so this works on
the Lenovo G50-80 without any desktop environment.
"""
import curses
import datetime
import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

RUN = Path(os.environ.get("KOMAROS_RUN_DIR", "/run/komaros"))


def load_json(name):
    try:
        return json.loads((RUN / name).read_text(encoding="utf-8"))
    except Exception:
        return None


def load_json_fresh(name, max_age=15):
    try:
        path = RUN / name
        if time.time() - path.stat().st_mtime > max_age:
            return None
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return None


def format_pct(value):
    try:
        v = float(value)
    except Exception:
        return "?"
    if v <= 1.0:
        v *= 100.0
    return f"{v:.0f}%"


def load_abs(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except Exception:
        return None


def update_summary():
    data = load_abs("/var/lib/komaros/update-status.json")
    if not isinstance(data, dict):
        return None
    if data.get("available"):
        return (
            f"AKTUALIZACJA: {data.get('latest') or '?'} dostępna "
            f"(sudo komaros update --install)",
            True,
        )
    latest = data.get("latest")
    if latest:
        return (f"Aktualizacje: system aktualny ({data.get('current') or latest})", False)
    return None


def version():
    for path in ("/usr/share/komaros/VERSION", "/etc/komaros/VERSION"):
        try:
            return Path(path).read_text(encoding="utf-8").strip()
        except Exception:
            pass
    return "0.2.1"


def fmt_uptime(secs):
    try:
        secs = int(secs)
    except Exception:
        return "?"
    days, secs = divmod(secs, 86400)
    hours, secs = divmod(secs, 3600)
    mins, secs = divmod(secs, 60)
    if days:
        return f"{days}d {hours:02d}:{mins:02d}:{secs:02d}"
    return f"{hours:02d}:{mins:02d}:{secs:02d}"


def lan_ip(snap):
    if not snap:
        return "brak danych", False
    interfaces = snap.get("network", {}).get("interfaces", [])
    for iface in interfaces:
        name = iface.get("name", "")
        if name.startswith(("lo", "docker", "veth", "virbr", "tun", "tailscale")):
            continue
        for addr in iface.get("addresses", []):
            ip = addr.split("/")[0]
            if "." in ip and not ip.startswith("127."):
                return f"{ip} ({name})", True
    return "brak LAN", False


def storage_summary(snap):
    if not snap:
        return "brak danych"
    disks = snap.get("disks", [])
    best = None
    for d in disks:
        mount = d.get("mount", "")
        if mount == "/" or (best is None and mount):
            best = d
            if mount == "/":
                break
    if not best:
        return "brak danych"
    total = best.get("total_mb", 0)
    avail = best.get("available_mb", 0)
    used = max(total - avail, 0)
    return f"/ {used / 1024:.1f} GB użyte / {total / 1024:.1f} GB, wolne {avail / 1024:.1f} GB"


def bar(percent, width=30):
    try:
        p = max(0.0, min(100.0, float(percent)))
    except Exception:
        p = 0.0
    filled = int(round(p / 100.0 * width))
    return "[" + "#" * filled + "." * (width - filled) + f"] {p:4.0f}%"


def draw(stdscr):
    curses.curs_set(0)
    stdscr.nodelay(True)
    stdscr.timeout(1000)
    curses.start_color()
    curses.use_default_colors()
    curses.init_pair(1, curses.COLOR_GREEN, -1)
    curses.init_pair(2, curses.COLOR_RED, -1)
    curses.init_pair(3, curses.COLOR_YELLOW, -1)
    curses.init_pair(4, curses.COLOR_CYAN, -1)
    curses.init_pair(5, curses.COLOR_WHITE, -1)
    hostname = socket.gethostname()
    start = time.time()
    try:
        source_mtime = Path(__file__).stat().st_mtime
    except OSError:
        source_mtime = 0.0
    while True:
        ch = stdscr.getch()
        if ch in (ord("q"), ord("Q")):
            break
        # Reload the panel after an in-place package update without killing a
        # tty1 login shell (the updater intentionally leaves this unit alone).
        try:
            current_mtime = Path(__file__).stat().st_mtime
        except OSError:
            current_mtime = source_mtime
        if source_mtime and current_mtime > source_mtime + 0.5:
            try:
                curses.endwin()
            except Exception:
                pass
            os.execv(sys.executable, [sys.executable, str(Path(__file__).resolve())])
        snap_raw = load_json("hardware-state.json")
        snap = snap_raw.get("snapshot") if snap_raw else None
        battery = load_json("battery-state.json")
        gpu_engine = load_json("ai-gpu-state.json") or {}
        cpu_engine = load_json("ai-cpu-state.json") or {}
        gpu_agent = load_json("agents/gpu.json") or {}
        cpu_agent = load_json("agents/cpu.json") or {}
        jobs_state = load_json_fresh("jobs-state.json") or {}
        jobs_current = jobs_state.get("current")
        if not isinstance(jobs_current, dict):
            jobs_current = None
            for backend_name, agent_state in (("gpu", gpu_agent), ("cpu", cpu_agent)):
                if agent_state.get("current_task"):
                    jobs_current = {
                        "task": agent_state.get("current_task"),
                        "backend": backend_name,
                        "stage": agent_state.get("current_stage") or "?",
                        "progress": agent_state.get("current_progress", 0),
                    }
                    break
        jobs_queue = jobs_state.get("queue")
        if jobs_queue is None:
            jobs_queue = int(gpu_agent.get("queue", 0) or 0) + int(cpu_agent.get("queue", 0) or 0)
        jobs_running = jobs_state.get("running")
        if jobs_running is None:
            jobs_running = int(bool(gpu_agent.get("current_task"))) + int(bool(cpu_agent.get("current_task")))

        stdscr.erase()
        max_y, max_x = stdscr.getmaxyx()
        w = max_x
        y = 0

        def line(text="", attr=0):
            nonlocal y
            if y >= max_y - 1:
                return
            try:
                stdscr.addnstr(y, 0, text.ljust(max(w - 1, 0))[: max(w - 1, 0)], max(w - 1, 0), attr)
            except curses.error:
                pass
            y += 1

        title = f"  KOMAROS SERVER  v{version()}  |  {datetime.datetime.now().strftime('%Y-%m-%d %H:%M:%S')}"
        line("=" * max(w - 1, 1), curses.color_pair(4))
        line(title, curses.color_pair(1) | curses.A_BOLD)
        line("  LOCAL AI  -  OFFLINE FIRST  -  komaros.local", curses.color_pair(4))
        line("=" * max(w - 1, 1), curses.color_pair(4))
        uptime = fmt_uptime(snap.get("uptime_secs", 0) if snap else int(time.time() - start))
        ip, online = lan_ip(snap)
        line(f" Host: {hostname}   Uptime: {uptime}   Czas lokalny: {datetime.datetime.now().strftime('%H:%M:%S')}")
        line(f" Sieć LAN: {ip}   {'ONLINE' if online else 'OFFLINE'}", curses.color_pair(1 if online else 2))
        line()

        # Current task and queue are always shown near the top, independent of
        # the per-engine blocks, so they remain visible at a glance.
        line(" ZADANIA / KOLEJKA", curses.color_pair(4) | curses.A_BOLD)
        if jobs_current:
            task = str(jobs_current.get("task") or "?")
            backend_label = str(jobs_current.get("backend") or "?").upper()
            stage = str(jobs_current.get("stage") or "?")
            line(
                f"  aktualne: {task}  [{backend_label} | {stage} | {format_pct(jobs_current.get('progress'))}]",
                curses.color_pair(3) | curses.A_BOLD,
            )
        else:
            line("  aktualne: brak")
        line(f"  kolejka: {jobs_queue} oczekujących | w toku: {jobs_running}")
        queued_jobs = jobs_state.get("queued_jobs") or []
        if queued_jobs:
            first = queued_jobs[0] if isinstance(queued_jobs[0], dict) else {}
            next_task = first.get("task") or first.get("id") or "?"
            extra = f" (+{len(queued_jobs) - 1})" if len(queued_jobs) > 1 else ""
            line(f"  następne: {next_task}{extra}")
        line()

        # Battery block
        if battery:
            b = battery.get("battery", {})
            pct = b.get("percent")
            pct_text = f"{pct:.0f}%" if isinstance(pct, (int, float)) else "n/a"
            ac = b.get("ac_online")
            ac_text = "AC podłączony" if ac else ("na baterii" if ac is False else "AC n/a")
            charging = "ŁADOWANIE" if b.get("charging") else ""
            level = battery.get("level_label", battery.get("level", "?"))
            nxt = battery.get("next_threshold", "?")
            eta = ""
            if b.get("time_to_empty_min") and not b.get("charging"):
                eta = f"  pozostało ~{b['time_to_empty_min']} min"
            elif b.get("time_to_full_min") and b.get("charging"):
                eta = f"  do pełna ~{b['time_to_full_min']} min"
            line(" BATERIA", curses.color_pair(4) | curses.A_BOLD)
            line(f"  {pct_text:>4}  {bar(pct if isinstance(pct, (int, float)) else 0, max(10, min(34, w - 34)))}  {charging}")
            if ac is True:
                line(f"  {ac_text} | profil: {level} | pełna moc, bez ograniczeń")
            else:
                line(f"  {ac_text} | profil: {level} | następny próg: {nxt}%{eta}")
            if battery.get("shutdown_scheduled"):
                line(f"  ! PLANOWANE WYŁĄCZENIE: {battery.get('shutdown_deadline') or 'wkrótce'}", curses.color_pair(2) | curses.A_BOLD)
            line()
        else:
            line(" BATERIA: menedżer baterii nie zapisał jeszcze stanu", curses.color_pair(3))
            line()

        def engine_block(title_text, engine, agent, is_gpu):
            accel = engine.get("acceleration", "unavailable")
            state = "RUNNING" if agent.get("status") == "running" else (agent.get("status") or "STOPPED")
            if accel in ("cpu_fallback", "error", "unavailable"):
                state = "FALLBACK CPU" if accel == "cpu_fallback" else state
            color = curses.color_pair(1) if state == "RUNNING" else (curses.color_pair(3) if "FALLBACK" in state else curses.color_pair(2))
            line(f" {title_text}: {state}", color | curses.A_BOLD)
            model = engine.get("model") or agent.get("model") or "?"
            line(f"  model: {model} | akceleracja: {accel} | urządzenie: {engine.get('device') or '-'}")
            if is_gpu:
                if accel == "cpu_fallback" and engine.get("reason"):
                    line(f"  powód fallbacku: {engine.get('reason')}", curses.color_pair(3))
                gpus = snap.get("gpus", []) if snap else []
                parts = []
                for g in gpus:
                    vram = g.get("vram_total_mb", 0) or 0
                    if vram:
                        parts.append(f"{g.get('name')} ({vram} MB)")
                    elif g.get("vendor") == "intel":
                        parts.append(f"{g.get('name')} (pamięć współdzielona)")
                    else:
                        parts.append(f"{g.get('name')} (VRAM nieznana)")
                gpu_txt = ", ".join(parts) or "nie wykryto"
                line(f"  GPU: {gpu_txt}")
            else:
                cpu = snap.get("cpu", {}) if snap else {}
                line(f"  CPU: {cpu.get('usage_percent', 0):.0f}% | wątki: {cpu.get('logical_cores', '?')} | temperatura: {cpu.get('temperature_c') or 'n/a'} C")
            per_backend = (jobs_state.get("by_backend") or {}).get("gpu" if is_gpu else "cpu") or {}
            task = agent.get("current_task") or per_backend.get("current_task") or "brak"
            queue = agent.get("queue")
            if queue is None:
                queue = per_backend.get("queue", 0)
            current_job = agent.get("current_job") or per_backend.get("current_job") or ""
            stage = agent.get("current_stage") or per_backend.get("current_stage") or ""
            progress = agent.get("current_progress")
            if progress is None:
                progress = per_backend.get("current_progress", 0)
            line(f"  zadanie: {task} | kolejka: {queue}", curses.color_pair(1 if current_job else 0))
            if current_job:
                line(
                    f"  etap: {stage or '?'} | postęp: {format_pct(progress)} | job: {current_job}",
                    curses.color_pair(3),
                )
            line()

        engine_block("AGENT GPU", gpu_engine, gpu_agent, True)
        engine_block("AGENT CPU", cpu_engine, cpu_agent, False)

        if snap:
            mem = snap.get("memory", {})
            cpu = snap.get("cpu", {})
            line(" PAMIĘĆ I CPU", curses.color_pair(4) | curses.A_BOLD)
            line(f"  RAM: użyte {mem.get('used_mb', 0)} MB / {mem.get('total_mb', 0)} MB | wolne {mem.get('available_mb', 0)} MB | swap {mem.get('swap_used_mb', 0)}/{mem.get('swap_total_mb', 0)} MB")
            line(f"  CPU: {cpu.get('usage_percent', 0):.1f}% | load: {snap.get('load_average', [0, 0, 0])} | temp: {cpu.get('temperature_c') or 'n/a'} C")
            line(" STORAGE", curses.color_pair(4) | curses.A_BOLD)
            line(f"  {storage_summary(snap)}")
        line()
        upd = update_summary()
        if upd:
            text, available = upd
            line(
                f" {text}",
                curses.color_pair(3 if available else 4) | (curses.A_BOLD if available else 0),
            )
        line(" q = zamknij panel (logowanie) | Ctrl+Alt+F2 = konsola | dane co 1 s", curses.color_pair(5))
        stdscr.refresh()


def main():
    try:
        curses.wrapper(draw)
    except KeyboardInterrupt:
        pass
    except Exception as exc:
        # Do not trap the console forever on a dumb terminal: tty1.sh hands
        # the tty to agetty as soon as we return.
        print(f"KomarOS Server Status: {exc}")


if __name__ == "__main__":
    main()
