# Linux Live View performance

These results cover Monkey Commander 0.17.0 on Ubuntu 24.04 LTS, native Wayland in VirtualBox, with four virtual CPUs, 8 GiB of RAM and VMSVGA 3D enabled. Two physical C64 Ultimates supplied PAL streams over Ethernet. The benchmarks used an optimized build with the opt-in test driver. Distributed test builds omit the driver.

## Build 14 audio in VirtualBox

Live View requests 1,024 frames on Linux guests that identify themselves as VirtualBox. If the device rejects the request, the app retries with its default. Windows and native Linux keep their normal audio settings. PipeWire confirmed a 1,024-frame Live View stream at 44.1 kHz on the test VM, with no Windows helper.

We replayed the same SID on the same C64 using the procedure below. The listener reported much clearer sound. In the opening 18 seconds, the number of quiet intervals fell by 86% and their total length fell by 44%. These counts include musical pauses. The virtual card advanced at different rates between runs, so the results are specific to these samples.

| Opening sample | Quiet intervals ≥ 2 ms | Total quiet time | Longest interval | Virtual card frames/s |
| --- | ---: | ---: | ---: | ---: |
| Build 13, default 512 frames | 444 | 4,780 ms | 152 ms | 47,461 |
| Build 14, 1,024 frames | 61 | 2,700 ms | 171 ms | 45,052 |

Two later 15-second checks in build 14 counted 11 and 9 quiet intervals totalling 302 and 207 ms respectively. Neither reproduced the recurring 6–7 ms gaps from build 13. The user was testing latency settings during the session, so these later checks do not isolate the effect of buffer size. Some longer gaps remain.

In a separate silent test, the median time from the audio callback to predicted playback reported by the guest driver was 235 ms in two four-second runs at 512 frames and 239–240 ms in two runs at 1,024. The 512-frame runs reported 85 and 63 errors, compared with zero in both 1,024-frame runs. These are driver estimates. They exclude the time already spent in Live View's software queue and do not measure end-to-end game latency. **Stream → Performance diagnostics → Audio buffer** shows only the queued software audio.

## Build 13 and the VirtualBox workaround

Build 12 passed the short SVGA3D speed test below. After about 11 minutes of normal use, both viewer windows turned black, including their menus and status bars. Both processes were alive and held their stream sockets. The file manager remained visible with llvmpipe. The guest logged vmwgfx errors later, which does not establish the precise cause of the blackout.

Build 13 keeps a separate viewer process per C64 and lets each one inherit the file manager's software renderer on Wayland in VirtualBox with VMSVGA. Other Linux installations retain their usual renderer. An explicit Mesa selection still takes precedence. The benchmark now verifies the viewer contexts when the file manager reports Wayland and llvmpipe. This detects the build 12 mismatch even if its preview counters look healthy.

Before packaging, we tested the fallback with the build 12 driver and `LIBGL_ALWAYS_SOFTWARE=1`. Both viewers used the 1084S Vintage Monitor and CRT shader at 800 × 680. Over 12 seconds, the two sources delivered 50.08 and 50.17 FPS. The previews averaged 30.82 and 30.53 FPS, with 217 and 215 skipped previews and zero missing or incomplete frames. The three processes together used 2.707 CPU cores and 172.4 MiB private resident memory. Limiting the software renderer to one or two workers did not improve the result. The virtual sound card advanced at 31,458 frames/s against a 44,100 target in the default software run.

The packaged build opened two separate viewers on native Wayland. All three processes had llvmpipe workers and no open DRM render device. The file manager showed the active location in its title bar, and both viewers showed the device name and address. Both viewers were still running after seven minutes. The windows were visible at spot checks, including after a resize and opening the Audio & SID dialog. In a separate single-viewer run, the same viewer still displayed the C64 and its controls after 13 minutes. The two-viewer session ended before the earlier blackout time, so a longer two-viewer test is still needed.

## Build 13 audio checks

With one viewer open, we compared local SID playback in sidplayfp 2.6.2 with Live View through the same Ubuntu stereo output. The measurements count runs of at least two consecutive 1 ms intervals with a peak of at most 32 in signed 16-bit PCM, measured at each application's PipeWire output. These include intentional pauses. The ALSA playback pointer measures the virtual sound card's progress against guest time. Neither measure captures what reaches the host speakers. We kept statistics only.

The local 330 Hz test signal had no such quiet runs in two 20-second samples, although the listener heard breaks. In two uninterrupted 10-second samples of a C64 demo, Live View had 237 and 239 quiet runs. Reducing the PipeWire processing block from 1,024 to 512 frames for a third sample reduced the count to 34, but the virtual card restarted four times and quiet intervals still totalled 1.04 seconds. The processing block returned to 1,024 frames when the probe exited. We excluded longer demo samples where the application playback stream changed during measurement.

### Same SID file through both players

We played the same single-track SID from a C64's USB library locally in sidplayfp and then on that C64 through Live View. The other viewer was closed. Each measurement started about two seconds after playback began and ran for 18 seconds of guest time. Both players used the same stereo device, with PipeWire processing 1,024 frames at 48 kHz and the virtual card configured for 44.1 kHz. The player buffers differed. The samples cover the opening of the track without exact synchronization.

| Player | Quiet intervals ≥ 2 ms | Total quiet time | Longest interval | Virtual card frames/s |
| --- | ---: | ---: | ---: | ---: |
| sidplayfp | 1 | 35 ms | 35 ms | 49,238 |
| C64 via Live View | 444 | 4,780 ms | 152 ms | 47,461 |

The listener reported much worse sound through Live View. The SID specified NTSC and an 8580, while the C64 reported PAL and a 6581. A silent emulation of seconds 2–20 with the C64's reported settings yielded zero quiet intervals. With the file defaults it yielded one 34 ms interval.

Later 15-second Live View samples found 370 and 334 quiet intervals with the measurement buffer set to 2,048 and 512 frames respectively. Most short gaps lasted 6–7 ms and recurred every 42–43 ms of output, close to two PipeWire processing blocks. Ubuntu's UDP receive error counters did not rise in either check. This does not rule out packet loss before delivery to the VM. The repeated gaps were already present at the application output, and interruptions heard during the continuous local tone suggest a further problem downstream.

### Isolating the Linux output buffer

A separate CPAL 0.17.3 client supplied digital silence to the same device, bypassing the C64, network and Live View decoder. Goldie remained open to keep the VM under load. The client counted output callbacks and reported errors for six seconds per setting after a 550 ms warm-up. PipeWire continued processing 1,024 frames. The client changed its own callback size only.

| Client request at 44.1 kHz | Actual callback size | Errors per six-second run | Frames supplied as a percentage of virtual card progress |
| --- | ---: | --- | --- |
| Default | 512 | 127, 140, 117 | 86.16%, 85.47%, 87.94% |
| 512 frames | 512 | 94 | 90.62% |
| 1,024 frames | 1,024 | 0, 0, 0 | 100.00%, 100.35%, 100.00% |

In a repeat run with the order reversed, CPAL reported a buffer underrun as the first error in each 512-frame trial. A one-block difference at the measurement boundaries can explain percentages slightly above 100%. This isolates a buffer problem on the test VM even with a constant source. A live stream must also cope with the virtual sound card advancing unevenly relative to the C64.

## Build 12 two-C64 comparison

Both windows requested 800 × 680 with the 1084S Vintage Monitor and CRT shader enabled. The shared run used the previous in-process viewer path with Mesa llvmpipe. In the separate run the file manager kept llvmpipe and both viewers reported SVGA3D. The comparison measures both changes together. SVGA3D identifies the guest driver. These counters cannot establish how much work ran on the host GPU.

| Mode | Source FPS | Preview FPS | Submission delay (ms) | Preview skips | Missing / incomplete frames |
| --- | --- | --- | --- | --- | --- |
| Shared | 50.12 / 50.14 | 27.08 / 19.61 | 9.84 / 9.49 | 260 / 346 | 0 missing, 0 incomplete |
| Separate | 50.11 / 50.09 | 49.94 / 50.01 | 1.49 / 1.69 | 2 / 1 | 0 missing, 0 incomplete |

| Mode | CPU cores | Summed resident memory (MiB) | Private resident memory (MiB) | Audio buffers (ms) |
| --- | ---: | ---: | ---: | --- |
| Shared | 2.191 | 184.4 | 160.1 | 152.25 / 150.80 |
| Separate | 1.074 | 405.4 | 140.4 | 105.14 / 99.64 |

The two viewers together used about 51% less guest CPU time. Summed resident memory increased by 221 MiB and counts shared pages once per process. Private resident memory fell by about 20 MiB. The measurements exclude the compositor, VirtualBox host and other processes.

The driver waited three seconds, requested the first viewer again, then waited half a second and measured for 12 seconds. Paired figures refer to the two windows in sampling order within each run. FPS, delay and buffer depth are means of approximately one-second samples. Delay runs from frame availability to submission for display. A preview skip means a newer frame superseded an older one. Counters are differences between the first and last samples. One CPU core means one second of CPU time per elapsed second.

## Build 12 fullscreen, isolation and sound

- With one physical C64 the viewer averaged 49.72 FPS windowed and 50.10 FPS during six seconds at 1722 × 1261 fullscreen. It returned to windowed playback with the same stream.
- The two-device run used one file manager and two viewer processes. Closing one viewer removed its process while the other kept presenting. Requesting both again created just one new viewer. Exiting the file manager closed the viewers.
- A forced exit was tested only with simulated C64s. The other viewer continued presenting, and reopening the affected one restored its resized width of 720 independently. The simulation checked stream start counts to catch duplicate starts.
- Audio played through the guest's default sound device without a host helper. The ALSA hardware pointer advanced at about 35,737 frames/s in the shared run and 49,908 frames/s in the single-viewer windowed run against a target of 44,100. The two-viewer separate run yielded no comparable clock sample. The guest audio clock was inconsistent. Buffer depth and video FPS alone cannot confirm clean audio. No stream audio or video was saved.

After benchmarking, the ordinary executable opened both saved connections from the file manager. Both viewers showed the BASIC prompt, used the guest graphics device and opened independent pairs of UDP sockets. PipeWire showed two 512-frame playback streams at 44.1 kHz. The ALSA playback counters restarted four times in a 30-second check while the test suite was also running. After the suite finished, a second 30-second check averaged 44,465 frames/s with no restarts. Half-second samples still varied from 32,748 to 55,277 frames/s. Both C64s were idle, so these checks could not establish music quality.

These results describe one virtual machine. Physical Linux GPU performance and end-to-end input latency remain unmeasured.

## Reproduce on a Linux desktop

Run from the repository root with Python 3 and an active desktop session. The default sources are simulated and use loopback. The script creates isolated settings and per-viewer counters in `target/live-bench-*`.

```sh
cargo build --locked --release --features live-benchmark --bin monkey-commander
python3 scripts/live_benchmark.py 2 --baseline
python3 scripts/live_benchmark.py 2
python3 scripts/live_benchmark.py 2 --crash
python3 scripts/live_benchmark.py 1 --fullscreen
```

For hardware tests, append `--hardware FIRST_IP SECOND_IP` to each two-viewer command without `--crash`, or `--hardware FIRST_IP` for fullscreen. Supply distinct private IPv4 addresses of available C64 Ultimates with HTTP on port 80 and no network password. This starts and stops live streams and can interrupt other viewers. Restore the ordinary executable with `cargo build --locked --release --bin monkey-commander` before packaging.
