#!/usr/bin/env python3
"""Resource probes for a Vela process tree (Linux /proc only).

  procstat.py mem   <pid>              PSS/RSS per process of the tree
  procstat.py startup <pid> <seconds> CPU seconds and disk writes since launch
  procstat.py idle  <pid> <seconds>    CPU, wakeups (context switches), disk I/O over a window
  procstat.py quiet <pid> <ms> <max_s> wait until tree CPU stays below 2% for <ms>; prints elapsed s
  procstat.py burst <pid> <max_s>      delay until busy, busy time and CPU of the next burst of work
  procstat.py paint <display> <max_s>  seconds until the screen shows more than a flat background
"""
import os
import subprocess
import sys
import time

HZ = os.sysconf("SC_CLK_TCK")


def children_map():
    kids = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        try:
            with open(f"/proc/{entry}/stat") as f:
                data = f.read()
        except OSError:
            continue
        ppid = int(data[data.rfind(")") + 2:].split()[1])
        kids.setdefault(ppid, []).append(int(entry))
    return kids


def tree(root):
    kids = children_map()
    out, todo = [], [root]
    while todo:
        pid = todo.pop()
        out.append(pid)
        todo.extend(kids.get(pid, []))
    return out


def read(path):
    try:
        with open(path) as f:
            return f.read()
    except OSError:
        return ""


def comm(pid):
    return read(f"/proc/{pid}/comm").strip()


def cpu_ticks(path):
    data = read(path)
    if not data:
        return 0
    fields = data[data.rfind(")") + 2:].split()
    return int(fields[11]) + int(fields[12])


def process_identity(pid):
    data = read(f"/proc/{pid}/stat")
    if not data:
        return None
    fields = data[data.rfind(")") + 2:].split()
    return None if fields[0] in ("Z", "X", "x") else fields[19]


def require_identity(pid, expected=None):
    identity = process_identity(pid)
    if identity is None or (expected is not None and identity != expected):
        sys.exit(f"Process {pid} exited or changed identity during measurement")
    return identity


def ctxt(path):
    total = 0
    for line in read(path).splitlines():
        if line.startswith(("voluntary_ctxt_switches", "nonvoluntary_ctxt_switches")):
            total += int(line.split()[1])
    return total


def io(pid):
    values = {}
    for line in read(f"/proc/{pid}/io").splitlines():
        key, _, value = line.partition(":")
        values[key] = int(value)
    return values


def mem(pid):
    values = {}
    for line in read(f"/proc/{pid}/smaps_rollup").splitlines()[1:]:
        parts = line.split()
        if len(parts) >= 2 and parts[1].isdigit():
            values[parts[0].rstrip(":")] = int(parts[1])
    return values.get("Pss", 0), values.get("Rss", 0)


def snapshot(root):
    snap = {}
    for pid in tree(root):
        threads = {}
        try:
            tids = os.listdir(f"/proc/{pid}/task")
        except OSError:
            continue
        for tid in tids:
            base = f"/proc/{pid}/task/{tid}"
            threads[tid] = (read(f"{base}/comm").strip(), cpu_ticks(f"{base}/stat"), ctxt(f"{base}/status"))
        snap[pid] = {
            "comm": comm(pid),
            "cpu": cpu_ticks(f"/proc/{pid}/stat"),
            "io": io(pid),
            "threads": threads,
        }
    return snap


def checked_snapshot(root, identity):
    require_identity(root, identity)
    result = snapshot(root)
    require_identity(root, identity)
    return result


def cmd_mem(root):
    identity = require_identity(root)
    samples = [(pid, comm(pid), *mem(pid)) for pid in tree(root)]
    require_identity(root, identity)
    total_pss = total_rss = 0
    for pid, name, pss, rss in samples:
        total_pss += pss
        total_rss += rss
        print(f"  {pid:>8} {name:<22} PSS {pss / 1024:7.1f} MB  RSS {rss / 1024:7.1f} MB")
    print(f"TOTAL PSS {total_pss / 1024:.1f} MB  RSS {total_rss / 1024:.1f} MB")


def cmd_startup(root, seconds):
    identity = require_identity(root)
    time.sleep(seconds)
    snap = checked_snapshot(root, identity)
    cpu = sum(proc["cpu"] for proc in snap.values()) / HZ
    wrote = sum(proc["io"].get("write_bytes", 0) for proc in snap.values())
    print(f"STARTUP cpu {cpu:.2f}s  write {wrote / 1024:.1f} KiB over {seconds:g}s")


def cmd_idle(root, seconds):
    identity = require_identity(root)
    a = checked_snapshot(root, identity)
    time.sleep(seconds)
    b = checked_snapshot(root, identity)
    total_cpu = total_sw = total_w = total_r = 0
    by_thread = {}
    for pid, after in b.items():
        before = a.get(pid)
        if not before:
            continue
        cpu = after["cpu"] - before["cpu"]
        switches = 0
        for tid, (name, tcpu, tsw) in after["threads"].items():
            if tid in before["threads"]:
                _, bcpu, bsw = before["threads"][tid]
                key = f"{after['comm']}/{name}"
                agg = by_thread.setdefault(key, [0, 0, 0])
                agg[0] += tcpu - bcpu
                agg[1] += tsw - bsw
                agg[2] += 1
                switches += tsw - bsw
        wrote = after["io"].get("write_bytes", 0) - before["io"].get("write_bytes", 0)
        readb = after["io"].get("read_bytes", 0) - before["io"].get("read_bytes", 0)
        total_cpu += cpu
        total_sw += switches
        total_w += wrote
        total_r += readb
        print(f"  {pid:>8} {after['comm']:<22} cpu {100 * cpu / HZ / seconds:5.2f}%  "
              f"wakeups {switches / seconds:7.1f}/s  write {wrote / 1024:8.1f} KB  read {readb / 1024:8.1f} KB")
    print(f"TOTAL cpu {100 * total_cpu / HZ / seconds:.2f}%  wakeups {total_sw / seconds:.1f}/s  "
          f"write {total_w / 1024:.1f} KB  read {total_r / 1024:.1f} KB over {seconds}s")
    print("Top threads by wakeups:")
    for key, (cpu, sw, n) in sorted(by_thread.items(), key=lambda kv: -kv[1][1])[:12]:
        print(f"  {key:<40} x{n:<3} wakeups {sw / seconds:7.1f}/s  cpu {100 * cpu / HZ / seconds:5.2f}%")


def tree_cpu(root, identity):
    require_identity(root, identity)
    ticks = sum(cpu_ticks(f"/proc/{pid}/stat") for pid in tree(root))
    require_identity(root, identity)
    return ticks


def cmd_quiet(root, quiet_ms, max_s):
    identity = require_identity(root)
    start = time.monotonic()
    last_busy = start
    previous = tree_cpu(root, identity)
    step = 0.1
    while time.monotonic() - start < max_s:
        time.sleep(step)
        current = tree_cpu(root, identity)
        if (current - previous) / HZ / step > 0.02:
            last_busy = time.monotonic()
        previous = current
        if time.monotonic() - last_busy >= quiet_ms / 1000:
            break
    print(f"{last_busy - start:.2f}")


def cmd_burst(root, max_s):
    """Wait for the tree to get busy (>20% of a core), then until it is quiet for 1.5 s.
    Prints: delay-until-busy, busy duration, CPU seconds used in the burst."""
    identity = require_identity(root)
    start = time.monotonic()
    step = 0.05
    previous = tree_cpu(root, identity)
    busy_start = last_busy = None
    cpu_start = previous
    while time.monotonic() - start < max_s:
        time.sleep(step)
        current = tree_cpu(root, identity)
        now = time.monotonic()
        busy = (current - previous) / HZ / step > 0.2
        if busy and busy_start is None:
            busy_start, cpu_start = now - step, previous
        if busy:
            last_busy = now
        previous = current
        if busy_start is not None and now - last_busy >= 1.5:
            break
    if busy_start is None:
        print("never busy")
        return
    print(f"delay {busy_start - start:.2f}s busy {last_busy - busy_start:.2f}s cpu {(previous - cpu_start) / HZ:.2f}s")


def screen_is_painted(display):
    raw = subprocess.run(["xwd", "-root", "-silent", "-display", display], capture_output=True).stdout
    if len(raw) < 100:
        return False
    header_size = int.from_bytes(raw[0:4], "big")
    ncolors = int.from_bytes(raw[76:80], "big")
    pixels = raw[header_size + ncolors * 12:]
    sample = {pixels[i:i + 4] for i in range(0, len(pixels) - 4, 4 * 97)}
    return len(sample) > 40


def cmd_paint(display, max_s):
    start = time.monotonic()
    while time.monotonic() - start < max_s:
        if screen_is_painted(display):
            print(f"{time.monotonic() - start:.2f}")
            return
        time.sleep(0.05)
    print("timeout")


if __name__ == "__main__":
    command = sys.argv[1]
    if command == "mem":
        cmd_mem(int(sys.argv[2]))
    elif command == "startup":
        cmd_startup(int(sys.argv[2]), float(sys.argv[3]))
    elif command == "idle":
        cmd_idle(int(sys.argv[2]), float(sys.argv[3]))
    elif command == "quiet":
        cmd_quiet(int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4]))
    elif command == "burst":
        cmd_burst(int(sys.argv[2]), float(sys.argv[3]))
    elif command == "paint":
        cmd_paint(sys.argv[2], float(sys.argv[3]))
