# Windows Live View benchmark

Tested on 29 December 2026 with a Windows release build. Each viewer used an 800 × 680 window, the vintage 1084S monitor and the CRT shader. Both physical C64 Ultimates ran firmware 1.2.1. No media was recorded.

## Two physical C64 Ultimates

The two modes used the same executable and hardware in each pair. The shared mode kept both native Live View windows in the file manager. The separate mode used three Windows processes in total, one file manager and one Live View per machine.

| Run | CPU cores | Summed working set (MiB) | Private commit (MiB) | Preview FPS | Mean submission delay (ms) | Audio buffer (ms) | Skipped previews |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared, first run | 1.055 | 176.1 | — | 50.05 / 50.13 | 5.94 / 5.94 | 25.49 / 25.92 | 0 / 0 |
| Separate, first run | 0.251 | 485.2 | — | 49.84 / 49.84 | 5.84 / 5.87 | 25.21 / 25.06 | 3 / 3 |
| Shared, repeat | 1.117 | 176.7 | 192.9 | 49.91 / 49.94 | 6.03 / 5.92 | 24.49 / 24.70 | 2 / 2 |
| Separate, repeat | 0.246 | 486.2 | 468.6 | 49.92 / 49.72 | 5.88 / 5.71 | 24.63 / 24.90 | 3 / 4 |

Both modes held close to 50 FPS. Across the two pairs the separate processes used 76–78% less CPU time on this PC. The trade-off was memory. In the repeat run, private commit increased by 275.7 MiB. All four runs had zero missing or incomplete video frames in the measured intervals. A skipped preview means Live View moved on to a newer frame before displaying the previous one.

## Process isolation checks

- In the final hardware comparison, the shared build displayed both streams in process 25648. With separate viewers, process 45500 ran the file manager and processes 31232 and 45492 ran the two viewers.
- Closing the first hardware viewer left the second presenting new frames. Reopening the first created a new process. The file manager then exited cleanly and both viewers shut down.
- The loopback tests verified that repeatedly opening the same device did not start a second audio or video stream. They also checked that closing a viewer stopped its own streams.
- A forced viewer exit was tested only on loopback. The other viewer and file manager stayed running. The reopened viewer restored its resized width of 720 while the second stayed at 800. A crashed process cannot send a normal stream-stop request. Reopening the affected viewer restarted its streams.

## Loopback comparison

These runs used the actual Windows GUI with simulated C64s, a moving 50 FPS PAL pattern and silent audio packets. The baseline measurements preceded the implementation. The sender runs outside the measured processes.

| Viewers | Mode | CPU cores | Summed working set (MiB) | Preview FPS |
| ---: | --- | ---: | ---: | ---: |
| 1 | Shared | 1.003 | 174.4 | 49.68 |
| 1 | Separate | 0.182 | 322.1 | 49.77 |
| 2 | Shared | 1.087 | 176.1 | 49.96 / 49.93 |
| 2 | Separate | 0.240 | 498.0 | 49.99 / 49.99 |

## What the measurements mean

- The script lets the windows settle for three seconds, requests the first viewer again and times a 12-second interval. It samples CPU time across the parent and all viewers, divided by elapsed time. A value of 1.0 means one fully occupied logical CPU.
- Memory is sampled at the end of the interval. Summing Windows working sets can count shared pages multiple times. Private commit measures committed private virtual memory and can include pages that are not resident in RAM.
- The columns with two values give one result per viewer. FPS, submission delay and audio buffer depth are means of approximately one-second samples. Delay runs from a frame becoming available to submitting it for display. Audio buffer depth does not establish audible quality. Skips are counter changes between the first and last samples in the timed interval.
- The short tests show behavior on this PC. They do not measure GPU load, end-to-end input latency or sustained performance in fullscreen.

## Repeating the test

Build the opt-in test driver on Windows. Run each command from the repository root with a desktop session and Python 3. The script starts visible windows with isolated settings, reports counters in the console and stores per-viewer statistics under `target/live-bench-*`.

```powershell
cargo build --locked --release --features live-benchmark
python scripts/live_benchmark.py 1 --baseline
python scripts/live_benchmark.py 1
python scripts/live_benchmark.py 2 --baseline
python scripts/live_benchmark.py 2
python scripts/live_benchmark.py 2 --crash
```

For two available physical C64 Ultimates, append `--hardware <first-ip> <second-ip>` to the two-viewer commands without `--crash`. This starts and stops both devices’ streams. It requires private IPv4 addresses, HTTP port 80, devices accessible without a password and an executable allowed to receive UDP from them. The optional `--release-dir` switch selects the executable in the project’s `release` folder when that path already has the required Windows firewall permissions. Preserve any existing executable there before testing.

The normal Windows build uses `cargo build --locked --release --bin monkey-commander` with the benchmark feature off. The installed application and Linux renderer settings are independent of these tests.
