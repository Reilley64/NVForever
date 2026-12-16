#!/usr/bin/env python3
"""Read the private frame stream from session_profile.rs. No test mode or network service."""

import argparse
import json
import os
import re
import shutil
import statistics
import struct
import subprocess
import sys
import time
from collections import Counter, deque
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKET = struct.Struct("<IIIIIiiI")
MIB = 1 << 20
STAMP = r"\d{8}T\d{6}Z-\d+"
TRACE = re.compile(STAMP + r"-\d+\.tracy")
SUMMARY = re.compile(STAMP + r"\.json")


def prune(folder):
    """Never delete other profiles, manual captures, or a capture in progress."""
    used = count = reports = 0
    def order(path):
        if TRACE.fullmatch(path.name):
            stamp, frame = path.stem.rsplit("-", 1)
            return stamp, int(frame)
        return path.stem, 0

    for path in sorted(folder.iterdir(), key=order, reverse=True):
        if path.is_symlink() or not path.is_file():
            continue
        if TRACE.fullmatch(path.name):
            size = path.stat().st_size
            if count < 8 and used + size <= 256 * MIB:
                used += size
                count += 1
                continue
        elif SUMMARY.fullmatch(path.name):
            reports += 1
            if reports <= 24:
                continue
        else:
            continue
        path.unlink(missing_ok=True)


class Frames:
    def __init__(self):
        self.bins = Counter()
        self.count = self.total = self.peak = self.over20 = self.over33 = 0

    def add(self, us):
        self.count += 1
        self.total += us
        self.peak = max(self.peak, us)
        self.over20 += us > 20000
        self.over33 += us >= 33333
        self.bins[(us + 50) // 100] += 1

    def report(self):
        if not self.count:
            return {"frames": 0}
        remaining = [50, 95, 99]
        seen = 0
        out = {"frames": self.count, "sec": round(self.total / 1e6, 1)}
        for bucket, n in sorted(self.bins.items()):
            seen += n
            while remaining and seen * 100 >= self.count * remaining[0]:
                out[f"p{remaining.pop(0)}_ms"] = bucket / 10
        out.update(max_ms=round(self.peak / 1000, 2), gt20=self.over20, ge33=self.over33)
        return out


class Session:
    def __init__(self):
        self.play = Frames()
        self.recorded = Frames()
        self.recent = deque(maxlen=55)
        self.frame = self.elapsed = self.stable = self.crossings = self.gaps = self.hitches = 0
        self.last = None
        self.worst = []
        self.windows = []

    def sample(self, frame, us, phase, world, interior, x, y, connected):
        self.elapsed += us
        gap = self.frame and (frame - self.frame - 1) % (1 << 32)
        self.frame = frame
        self.gaps += gap
        if gap or phase != 1 or not 0 < us < 2_000_000:
            self.stable = 0
            self.last = None
            self.recent.clear()
            return False
        self.stable += us
        cell = f"i{interior:08x}" if interior else f"{world:08x}:{x},{y}"
        self.crossings += self.last is not None and cell != self.last
        self.last = cell
        if self.stable < 1_000_000:
            return False
        self.play.add(us)
        if connected:
            self.recorded.add(us)
        hitch = (us >= 24000 and len(self.recent) == 55
                 and us >= 1.45 * statistics.median(list(self.recent)[:50]))
        self.recent.append(us)
        if hitch:
            self.hitches += 1
            self.worst.append([round(us / 1000, 2), round(self.elapsed / 1e6, 2), frame, cell, connected])
            self.worst.sort(reverse=True)
            del self.worst[8:]
        return hitch

    def save(self, path, revision, closed):
        info = dict(build=revision, closed=closed, elapsed_s=round(self.elapsed / 1e6, 1),
                    gameplay=self.play.report(), during_tracy=self.recorded.report(),
                    crossings=self.crossings, missed=self.gaps, hitches=self.hitches,
                    worst_ms_s_frame_cell_traced=self.worst, captures=self.windows[-8:])
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(info, separators=(",", ":")) + "\n")
        tmp.replace(path)


def listener(pid):
    # Handoffs can briefly have two game processes. Never attach to someone
    # else's port. Tracy's local-only client binds the IPv4 loopback address.
    proc = Path("/proc") / str(pid)
    sockets = set()
    for fd in (proc / "fd").iterdir():
        try:
            sockets.add(os.readlink(fd))
        except OSError:
            pass
    for line in (proc / "net/tcp").read_text().splitlines()[1:]:
        fields = line.split()
        address, port = fields[1].split(":")
        port = int(port, 16)
        if (address == "0100007F" and fields[3] == "0A" and 8086 <= port < 8106
                and f"socket:[{fields[9]}]" in sockets):
            return port
    return None


class Capture:
    def __init__(self, pid, report):
        self.pid, self.report = pid, report
        self.process = None
        self.next_play = 3_000_000
        self.cooldown = 0

    def update(self, session, hitch):
        now = time.monotonic()
        if self.process is not None:
            if self.process.poll() is not None or now > self.deadline:
                self.finish()
            return
        played = session.play.total
        if session.stable < 2_000_000 or played < self.cooldown:
            return
        if played < self.next_play and not hitch:
            return
        self.cooldown = played + 90_000_000
        self.next_play = played + 300_000_000
        name = self.report.stem + f"-{session.frame}.tracy"
        self.output = self.report.with_name(name)
        self.entry = {"file": name, "s": round(session.elapsed / 1e6, 2),
                      "cell": session.last, "reason": "followup" if hitch else "sample"}
        session.windows.append(self.entry)
        del session.windows[:-8]
        try:
            available = int(Path("/proc/meminfo").read_text().split("MemAvailable:")[1].split()[0])
            if available < 3 * 1024**2 or shutil.disk_usage(self.report.parent).free < 2 * 1024**3:
                self.entry["status"] = "low resources"
                return
            port = listener(self.pid)
            if not port:
                self.entry["status"] = "no local listener"
                return
            self.deadline = now + 20
            self.process = subprocess.Popen(
                [HERE / "tracy-capture", "-a", "127.0.0.1", "-p", str(port),
                 "-m", "3", "-s", "6", "-o", self.output],
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            self.entry["status"] = "recording"
        except OSError as exc:
            self.entry["status"] = f"capture error {exc.errno}"

    def finish(self):
        if self.process is None:
            return
        try:
            rc = self.process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.process.kill()
            rc = self.process.wait()
        self.process = None
        if rc or not self.output.is_file() or not 0 < self.output.stat().st_size <= 256 * MIB:
            self.output.unlink(missing_ok=True)
            self.entry["status"] = f"failed {rc}"
        else:
            self.entry["status"] = "saved"
            self.entry["bytes"] = self.output.stat().st_size
            prune(self.report.parent)


def profiles():
    return Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "nvforever/profiles"


def collect(pid):
    os.umask(0o077)
    folder = profiles()
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    name = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{pid}.json"
    report = folder / name
    revision = (HERE / "revision").read_text().strip()[:40]
    session = Session()
    capture = Capture(pid, report)
    session.save(report, revision, False)
    prune(folder)
    update = time.monotonic() + 15
    try:
        while len(packet := sys.stdin.buffer.read(PACKET.size)) == PACKET.size:
            hitch = session.sample(*PACKET.unpack(packet))
            capture.update(session, hitch)
            if time.monotonic() >= update:
                session.save(report, revision, False)
                update = time.monotonic() + 15
    finally:
        capture.finish()
        session.save(report, revision, True)


def zones(trace, gpu):
    """Stream Tracy's CSV only when requested, never while playing."""
    costs = {}
    cmd = [HERE / "tracy-csvexport", "-s", "|", "-g" if gpu else "-e", trace]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True, errors="replace") as proc:
        for line in proc.stdout:
            row = line.rstrip().split("|")
            try:
                ns = int(row[3])
                count, peak = (1, ns) if gpu else (int(row[5]), int(row[8]))
            except (ValueError, IndexError):
                continue
            name = row[0]
            total, n, longest = costs.get(name, (0, 0, 0))
            costs[name] = total + ns, n + count, max(longest, peak)
    if proc.returncode:
        raise SystemExit(f"Tracy export failed ({proc.returncode})")
    top = sorted(costs.items(), key=lambda item: item[1][0], reverse=True)[:8]
    return [[name if len(name) <= 100 else name[:36] + "..." + name[-61:],
             round(ns / 1e6, 1), n, round(peak / 1e6, 2)] for name, (ns, n, peak) in top]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", nargs="?", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--zones", type=Path, help="Summarize one saved .tracy file offline")
    args = parser.parse_args()
    if args.pid:
        collect(args.pid)
    elif args.zones:
        print(json.dumps({"fields": ["zone", "total_ms", "calls", "max_ms"],
                          "cpu_self": zones(args.zones, False), "gpu": zones(args.zones, True)},
                         separators=(",", ":")))
    else:
        reports = [f for f in profiles().glob("*.json") if SUMMARY.fullmatch(f.name)]
        if not reports:
            raise SystemExit("No recorded sessions")
        print(max(reports).read_text().strip())


if __name__ == "__main__":
    main()
