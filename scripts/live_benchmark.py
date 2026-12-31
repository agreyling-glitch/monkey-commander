"""Windows and Linux integration benchmark. Build with cargo build --release --features live-benchmark.
Run with python scripts/live_benchmark.py [number of viewers]. Default uses loopback.
Add --baseline for in-process viewers. Add --hardware IP IP only when both machines
are idle or available for this test. This starts and stops both live streams.
"""
import argparse
import ctypes as c
import csv
import http.server
import ipaddress
import json
import os
from pathlib import Path
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

LINUX = sys.platform.startswith("linux")


class Ultimate(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        if url.path.startswith("/v1/streams/"):
            kind, action = url.path.split("/")[-1].split(":")
            if kind in ("audio", "video"):
                if action == "start":
                    ip, port = urllib.parse.parse_qs(url.query)["ip"][0].split(":")
                    assert ip == "127.0.0.1"
                    self.server.dest[kind] = (ip, int(port))
                else:
                    self.server.dest.pop(kind, None)
                self.server.events.append((kind, action))
        reply = json.dumps({"errors": [], "version": "test", "product": "Mock",
                            "drives": [], "Data Streams": {"Debug Stream Mode": "6510 Only"},
                            "C64 and Cartridge Settings": {"Cartridge": {"current": "None"}}}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    do_PUT = do_POST = do_GET

    def log_message(self, *args):
        pass


def generate(server, seed):
    # One PAL picture per 20 ms, five silent 192-sample stereo blocks per frame.
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
        seq = frame = 0
        tick = time.perf_counter()
        while True:
            dest = server.dest.get("video")
            if dest:
                for y in range(0, 272, 4):
                    line = y | (32768 if y == 268 else 0)
                    header = struct.pack("<HHHHI", (frame*68+y//4) & 65535, frame, line, 384, 0x404)
                    colour = (y + frame + seed) % 256
                    udp.sendto(header + bytes([colour])*768, dest)
                frame = (frame + 1) & 65535
            for _ in range(5):
                dest = server.dest.get("audio")
                if dest:
                    udp.sendto(struct.pack("<H", seq) + bytes(768), dest)
                    seq = (seq + 1) & 65535
                tick += .004
                time.sleep(max(0, tick - time.perf_counter()))


class MemoryCounters(c.Structure):
    # PROCESS_MEMORY_COUNTERS_EX works with both 32-bit and 64-bit Python.
    _fields_ = [("cb", c.c_uint32), ("faults", c.c_uint32)] + [
        (name, c.c_size_t) for name in (
            "peak", "working", "peak_paged", "paged", "peak_nonpaged",
            "nonpaged", "pagefile", "peak_pagefile", "private")]


def sample(pids):
    if LINUX:
        ticks = rss = private = 0
        for pid in set(pids):
            proc = Path("/proc") / str(pid)
            # The first field following the process name is field 3 (state).
            fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
            ticks += int(fields[11]) + int(fields[12])
            for line in (proc / "smaps_rollup").read_text().splitlines():
                if line.startswith("Rss:"):
                    rss += int(line.split()[1])
                if line.startswith(("Private_Clean:", "Private_Dirty:")):
                    private += int(line.split()[1])
        return time.perf_counter(), ticks / os.sysconf("SC_CLK_TCK"), rss / 1024, private / 1024
    api = c.windll.kernel32
    api.OpenProcess.restype = c.c_void_p
    cpu = rss = private = 0
    for pid in set(pids):
        h = c.c_void_p(api.OpenProcess(0x410, False, pid))
        assert h.value
        times = [c.c_uint64() for _ in range(4)]
        assert api.GetProcessTimes(h, *(c.byref(t) for t in times))
        cpu += (times[2].value + times[3].value) / 1e7
        counters = MemoryCounters()
        assert c.windll.psapi.GetProcessMemoryInfo(h, c.byref(counters), c.sizeof(counters))
        rss += counters.working
        private += counters.private
        api.CloseHandle(h)
    return time.perf_counter(), cpu, rss / 1048576, private / 1048576


def verify_shutdown(out):
    if LINUX:
        for path in out.glob("renderer-*"):
            pid = int(path.name.split("-")[1])
            wait_for(lambda: not Path(f"/proc/{pid}").exists())
        return
    api = c.windll.kernel32
    api.OpenProcess.restype = c.c_void_p
    for pid in {int(p.name.split("-")[0]) for p in out.glob("*.csv")}:
        h = c.c_void_p(api.OpenProcess(0x100000, False, pid))  # SYNCHRONIZE
        if h.value:
            try:
                assert api.WaitForSingleObject(h, 5000) == 0, f"Viewer {pid} did not exit"
            finally:
                api.CloseHandle(h)


def wait_for(predicate, timeout=10):
    until = time.monotonic() + timeout
    while not predicate():
        assert time.monotonic() < until, "Timed out waiting for viewer"
        time.sleep(.1)


def playback_clocks():
    """ALSA playback counters only. No PCM data is read."""
    clocks = {}
    for path in Path("/proc/asound").glob("card*/pcm*p/sub*/status"):
        try:
            fields = {k.strip(): v.strip() for line in path.read_text().splitlines()
                      if ":" in line for k, v in [line.split(":", 1)]}
            if fields.get("state", "").strip() != "RUNNING":
                continue
            rate, = [int(line.split()[1]) for line in path.with_name("hw_params").read_text().splitlines()
                     if line.startswith("rate:")]
            clocks[path] = (rate, fields.get("trigger_time"), int(fields["hw_ptr"]))
        except (OSError, ValueError, KeyError):
            continue
    return clocks


def surface(out, pid):
    path = out / f"surface-{pid}"
    fields = path.read_text().split() if path.exists() else []
    return fields if len(fields) == 4 else [None] * 4


def fullscreen(out, pid, stream):
    # The viewer must be able to enter and leave fullscreen even if Mutter
    # suspends redraws of the now fully covered file manager.
    marker = out / f"fullscreen-{pid}"
    marker.touch()
    try:
        wait_for(lambda: surface(out, pid)[1] == "true")
        geometry = surface(out, pid)[2:]
        before = len(stream.read_text().splitlines())
        time.sleep(6)
        rows = stream.read_text().splitlines()[before:]
        assert len(rows) >= 4, "Fullscreen stopped presenting"
        fps = statistics.mean(float(row.split(",")[2]) for row in rows)
        print("Fullscreen", "x".join(geometry), "preview FPS %.2f" % fps, flush=True)
    finally:
        marker.unlink(missing_ok=True)
    wait_for(lambda: surface(out, pid)[1] == "false")
    before = stream.stat().st_size
    wait_for(lambda: stream.stat().st_size > before)
    print("Returned to windowed Live View.", flush=True)


def linux_isolation(out, proc, streams, pids, servers, crash):
    if servers:
        wait_for(lambda: all(surface(out, pid)[0] for pid in pids))
        first, = [pid for pid in pids if surface(out, pid)[0] == str(servers[0].server_port)]
        resize = out / f"resize-{first}"
        resize.touch()
        wait_for(lambda: surface(out, first)[2] == "720")
        resize.unlink()
        wait_for(lambda: '"width":720' in (out / "Monkey Commander/settings.txt").read_text())
    else:
        first = pids[0]
    other, = [path for path in streams if not path.name.startswith(f"{first}-")]
    (out / f"{'crash' if crash else 'close'}-{first}").touch()
    wait_for(lambda: not Path(f"/proc/{first}").exists())
    if servers and not crash:
        wait_for(lambda: not servers[0].dest)
    before = other.stat().st_size
    wait_for(lambda: other.stat().st_size > before)
    assert proc.poll() is None and (not servers or len(servers[1].dest) == 2)
    print("Viewer reaped. Second is still presenting.", flush=True)
    # Both physical devices use port 80. Request both and check that only
    # the closed one starts a new process.
    markers = [out / "open0", out / "open1"]
    for path in markers:
        path.touch()
    wait_for(lambda: len(list(out.glob("*.csv"))) == 3)
    for path in markers:
        path.unlink()
    new_file, = set(out.glob("*.csv")) - set(streams)
    new_pid = int(new_file.name.split("-")[0])
    assert new_pid not in pids + [proc.pid]
    wait_for(lambda: len(new_file.read_text().splitlines()) >= 3)
    if servers:
        wait_for(lambda: surface(out, new_pid)[2] == "720")
        for kind in ("audio", "video"):
            assert servers[0].events.count((kind, "start")) == 2
            assert servers[1].events.count((kind, "start")) == 1
        print("First viewer's size restored independently.", flush=True)
    print("Reopened first viewer in a new process.", flush=True)


def isolation(out, proc, streams, pids, servers, hosts, crash):
    if LINUX:
        return linux_isolation(out, proc, streams, pids, servers, crash)
    # Match a live test endpoint in the title and one of the PIDs that
    # produced our statistics. Never close the user's existing instance.
    from ctypes import wintypes as w
    user = c.windll.user32
    windows = {}

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def visit(hwnd, _):
        pid = w.DWORD()
        handle = w.HWND(hwnd)
        user.GetWindowThreadProcessId(handle, c.byref(pid))
        if pid.value in pids and user.IsWindowVisible(handle):
            title = c.create_unicode_buffer(512)
            user.GetWindowTextW(handle, title, len(title))
            for i, endpoint in enumerate(hosts):
                if endpoint in title.value:
                    windows[i] = (handle, pid.value)
        return True

    user.EnumWindows(visit, 0)
    assert len(windows) == 2, windows
    if servers:
        # Resize only the first simulated viewer after timing has finished.
        # Its settled size must reach the parent before even an abrupt exit.
        def bounds(hwnd):
            rect = w.RECT()
            assert user.GetWindowRect(hwnd, c.byref(rect))
            return rect.right - rect.left, rect.bottom - rect.top

        def saved():
            settings = out / "Monkey Commander" / "settings.txt"
            records = [json.loads(line.split("\t", 1)[1])
                       for line in settings.read_text(encoding="utf-8").splitlines()
                       if line.startswith("live_device\t")]
            sizes = {r["endpoint"]: r["window"]["width"] for r in records if r["window"]}
            return (sizes.get("endpoint:" + hosts[0], 800) < 780
                    and sizes.get("endpoint:" + hosts[1]) == 800)

        width, height = bounds(windows[0][0])
        assert user.SetWindowPos(windows[0][0], None, 0, 0, width - 80, height, 0x16)
        wait_for(saved)
        resized = bounds(windows[0][0])
    if crash:
        (out / f"crash-{windows[0][1]}").touch()
    else:
        assert user.PostMessageW(windows[0][0], 0x10, 0, 0)  # WM_CLOSE
    wait_for(lambda: not user.IsWindow(windows[0][0]))
    if servers and not crash:
        wait_for(lambda: not servers[0].dest)
    other = streams[pids.index(windows[1][1])]
    before = other.stat().st_size
    wait_for(lambda: other.stat().st_size > before)
    assert proc.poll() is None and (not servers or len(servers[1].dest) == 2)
    print("First viewer closed independently. Second is still presenting.", flush=True)
    (out / "open0").touch()
    wait_for(lambda: len(list(out.glob("*.csv"))) == 3)
    (out / "open0").unlink()
    assert len({p.name.split("-")[0] for p in out.glob("*.csv")}) == 3
    new_file, = set(out.glob("*.csv")) - set(streams)
    wait_for(lambda: len(new_file.read_text().splitlines()) >= 3)
    assert float(new_file.read_text().splitlines()[-1].split(",")[2]) > 40
    if servers:
        windows.clear()
        user.EnumWindows(visit, 0)  # Only the second original PID remains.
        assert set(windows) == {1}
        pids.append(int(new_file.name.split("-")[0]))
        user.EnumWindows(visit, 0)
        assert abs(bounds(windows[0][0])[0] - resized[0]) <= 2
        print("First viewer's size restored independently.", flush=True)
        for kind in ("audio", "video"):
            assert servers[0].events.count((kind, "start")) == 2
            assert servers[1].events.count((kind, "start")) == 1
    print("Reopened first viewer in a new process.", flush=True)


def run(args):
    count = args.count
    if args.hardware and (count != len(args.hardware) or len(set(args.hardware)) != count or
                          not all(ip.is_private and not ip.is_loopback for ip in args.hardware)):
        raise ValueError("Supply a different private IPv4 address per physical viewer")
    if args.crash and (args.hardware or args.baseline or count != 2):
        raise ValueError("Crash simulation is only for two loopback viewers")
    if args.fullscreen and (not LINUX or args.baseline or count != 1):
        raise ValueError("Fullscreen requires one separate Linux viewer")
    root = Path(__file__).resolve().parents[1]
    out = Path(tempfile.mkdtemp(prefix="live-bench-", dir=root / "target"))
    settings = out / "Monkey Commander" / "settings.txt"
    settings.parent.mkdir()
    settings.write_text("multi_instance\t1\ntray_icon\t0\nrestore_session\t0\n")
    servers = []
    for i in range(0 if args.hardware else count):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Ultimate)
        server.dest, server.events = {}, []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        threading.Thread(target=generate, args=(server, i * 55), daemon=True).start()
        servers.append(server)
    env = dict(os.environ, APPDATA=str(out), LOCALAPPDATA=str(out), USERPROFILE=str(out),
               MC_BENCH_PORTS=",".join(str(s.server_port) for s in servers))
    env.pop("MC_BENCH_BASELINE", None)
    env.pop("MC_BENCH_HARDWARE", None)
    if args.baseline:
        env["MC_BENCH_BASELINE"] = "1"
    if args.hardware:
        env["MC_BENCH_HARDWARE"] = "1"
        env["MC_BENCH_PORTS"] = ",".join(["80"] * count)
        hosts = [f"{ip}:80" for ip in args.hardware]
        with settings.open("a") as config:
            for ip in args.hardware:
                config.write(f"connection\tBenchmark\tftp://anonymous@{ip}\t\t0\t80\n")
    else:
        hosts = [f"127.0.0.1:{s.server_port}" for s in servers]
    print(out, flush=True)
    folder = root / ("release" if args.release_dir else "target/release")
    binary = folder / ("monkey-commander" if LINUX else "monkey-commander.exe")
    proc = subprocess.Popen([binary], env=env, cwd=out)
    try:
        limit = time.monotonic() + 20
        while len(list(out.glob("*.csv"))) < count:
            assert proc.poll() is None and time.monotonic() < limit, [s.events for s in servers]
            time.sleep(.2)
        time.sleep(3)
        streams = list(out.glob("*.csv"))
        pids = [int(path.name.split("-")[0]) for path in streams]
        print("main", proc.pid, "viewers", pids, flush=True)
        if LINUX:
            main_renderer = (out / f"renderer-{proc.pid}").read_text()
            for pid in dict.fromkeys([proc.pid] + pids):
                renderer = (out / f"renderer-{pid}").read_text()
                print(pid, renderer, flush=True)
                # Build 12 passed short FPS checks before both SVGA3D
                # windows went black. Check the viewer's GL context too.
                if main_renderer.startswith("wayland / llvmpipe"):
                    assert renderer == main_renderer, "Viewer lost the Wayland software fallback"
        assert len(pids) == count
        if not args.baseline:
            assert len(set(pids + [proc.pid])) == count + 1
        else:
            assert set(pids) == {proc.pid}
        (out / "open0").touch()
        time.sleep(.5)
        (out / "open0").unlink()
        start = time.time()*1000
        clocks = playback_clocks() if LINUX else {}
        t, cpu, _, _ = sample([proc.pid] + pids)
        time.sleep(12)
        end, used, rss, private = sample([proc.pid] + pids)
        if clocks:
            for path, (rate, trigger, frames) in playback_clocks().items():
                if path in clocks and (rate, trigger) == clocks[path][:2] and frames > clocks[path][2]:
                    speed = (frames - clocks[path][2]) / (end - t)
                    print("ALSA", path.parent, "frames/s %.0f, target %d" % (speed, rate))
        label = "private resident" if LINUX else "private commit"
        print("cores %.3f, summed working set %.1f MiB, %s %.1f MiB" %
              ((used-cpu)/(end-t), rss, label, private))
        for path in streams:
            with path.open() as f:
                rows = [list(map(float, row)) for row in csv.reader(f) if float(row[0]) >= start]
            assert len(rows) >= 9, rows
            print(path.name, "source fps %.2f, preview fps %.2f, submit ms %.2f, buffer ms %.2f" %
                  tuple(statistics.mean(col) for col in list(zip(*rows))[1:5]),
                  "complete/skips/missing/incomplete", [int(y-x) for x,y in zip(rows[0][5:],rows[-1][5:])])
            assert statistics.mean(row[2] for row in rows) > (0 if LINUX else 40)
        for server in servers:
            for kind in ("audio", "video"):
                assert server.events.count((kind,"start")) == 1, server.events
        if args.fullscreen:
            fullscreen(out, pids[0], streams[0])
        if count == 2 and not args.baseline:
            isolation(out, proc, streams, pids, servers, hosts, args.crash)
    finally:
        for path in out.glob("fullscreen-*"):
            path.unlink(missing_ok=True)
        (out / "quit").touch()
        assert proc.wait(timeout=20) == 0
        verify_shutdown(out)
        print([s.events for s in servers])
    assert all(not s.dest for s in servers)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("count", nargs="?", type=int, choices=(1,2), default=2)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--hardware", nargs="+", type=ipaddress.IPv4Address)
    parser.add_argument("--release-dir", action="store_true", help="Use the build in the project's release directory")
    parser.add_argument("--crash", action="store_true")
    parser.add_argument("--fullscreen", action="store_true")
    run(parser.parse_args())
