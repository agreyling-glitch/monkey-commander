# Monkey Freeze Level 2

This offline pilot uses the 50 OneLoad64 v6 crunched PRGs listed in freeze_pilot.txt. The list is curated and includes the five hardware test cases. It is not a random sample. Run from the workspace root with Python 3.10+, Cargo and VICE 3.9 x64sc. Set $vice and $games to the executable and Crunched folder paths.

```powershell
cargo build -p monkey-commander-infra --features vice-pilot --example freeze_pilot
python scripts/freeze_pilot.py $vice $games --strict --seconds 30 --jobs 4 --output target/run1
python scripts/freeze_results.py target/run1
```

Use a fresh output folder for each run. Test files include game memory and are kept under target. The adapter starts an isolated VICE process per test and connects to its local monitor. It exposes a temporary memory endpoint on loopback for the Rust helper. Only use trusted local PRGs and snapshots. The physical C64 and source files are left alone.

The Rust helper calls the real PRG parser, upload routine, stack poll, cartridge capture, image save and reload, checked transparent restore and release. The monitor triggers the cartridge NMI. The test takes three samples per stage and watches for IRQ vector reads. Sampling uses wall-clock intervals in warp mode, so scene and timing vary. A smoke pass can occur in a title screen or demo. CPU activity and a changing display cannot establish that sound, controls or long-running gameplay work.

The adapter substitutes a ready signal for the Ultimate 6510 stream. The raw fallback image tests transparent transfer alone. The game candidate separately exercises the application checks using VICE monitor evidence. A matched cold start additionally uses the saved game trace through the real cold-start routine. The profile-only test selects the timer release commands from the matched snapshot, bypassing live profile detection in this isolated emulator.

The default run samples 30 seconds of PAL CPU cycles after each resume and restore. Use `--seconds 0` for the original short run. Extended runs check instruction history for JAM and watch for the IRQ and NMI vector fetches seen at launch. A missing fetch merits review because a game can intentionally switch interrupt modes. The monitor runs with sound disabled. Verify music and controls on hardware.

## 0.9P.1 strict pilot

Use `--strict` on every run, including retries. It requires at least 30 emulated PAL seconds for each of the resume and restore checks. The Rust helper stops on a rejected application plan. Without this flag the older diagnostic path can still try a raw transfer. Keep strict and legacy reports in separate folders.

For retries, pass `--only` with the game numbers and a fresh output directory. Specify both directories in order, for example `python scripts/freeze_results.py target/run1 target/retry --previous reports/monkey-freeze-09n-50/monkey-freeze-level2.csv --output reports/monkey-freeze-09p1`. The report groups attempts by the exact PRG hash. Emulator errors are retained in the logs. A pass alongside a failed game test is marked Mixed. A blocked restore has no post-load observation window.

The pilot samples the game NMI for live release selection. It lacks the Ultimate’s continuous register write history, including the Timer B programming sequence required by Arkanoid. Missing evidence and conservative rejections do not establish a game crash. IRQ sampling can also miss games that wait for player input.

## Application restore checks

The feature-gated helper uses two VICE IRQ fetches and monitor readings for the raster comparator, VIC mode and interrupt masks. These are emulator observations, without physical packet coverage or SID write history. The pilot saves a temporary game candidate, runs the application restore plan against the second pause and checks the recovery copy. A blocked check is reported separately even when the raw transfer succeeds.

Use `--only 14 --references snapshot.csv --live-reference` to load a matching Uridium save from a running PRG. This mode requires the checked plan and never falls back. Use a CSV containing only the desired reference for a specific slot. The helper checks the PRG hash and the snapshot contents again. For a cold boot omit `--live-reference`.

## Focused follow-ups

With the Level 1 snapshot CSV available, run the following commands. The helper checks exact PRG identity. The cold test chooses the latest eligible non-recovery file by timestamp. Use a separate output folder for retries and include it in the final report command.

```powershell
$refs = 'reports/monkey-freeze-snapshots.csv'
python scripts/freeze_pilot.py $vice $games --only 29 37 --output target/stack
python scripts/freeze_pilot.py $vice $games --only 48 5 --probe --output target/probe
python scripts/freeze_pilot.py $vice $games --only 48 --probe --breakpoint 0513 --output target/timer
python scripts/freeze_pilot.py $vice $games --only 8 49 --input-mask 20 --output target/input
python scripts/freeze_pilot.py $vice $games --only 5 --references $refs --profile-only --probe --output target/profile
python scripts/freeze_pilot.py $vice $games --end 5 --references $refs --output target/cold
python scripts/freeze_results.py target/run1 target/stack target/probe target/timer target/input target/profile target/cold
```

The report groups follow-ups by SHA-256. Review the evidence in reports/monkey-freeze-level2.html and the raw samples in reports/monkey-freeze-traces.json. Input mask 20 simulates left and fire via CIA1 port A. Confirm the transition visually because an animated menu can also change on its own. Monitor timeouts are harness errors. Retry these before assessing the game.

## 0.9Q.1 paired pilot

After the strict run above, use fresh folders to stage its saved game candidates and test the same files in new VICE processes.

```powershell
python scripts/freeze_matrix.py --live target/run1 --stage target/staged
python scripts/freeze_pilot.py $vice $games --strict --seconds 30 --jobs 4 --cold-from target/staged --irq-steps 55 --output target/cold1
python scripts/freeze_matrix.py --live target/run1 --cold target/cold1 --output reports/monkey-freeze-09q1
```

Supply retries in chronological order as additional folders after --live or --cold. Use --only with the one-based game numbers for retries. Stage after live retries. Each PRG fingerprint gets the first live pass with a candidate, otherwise the first usable candidate, so even a live refusal can be checked independently for cold start. The report checks the candidate and PRG hashes. Use --previous with a strict pilot CSV to compare the same PRGs.

Live checks resume and reload for 30 emulated seconds each. Cold checks boot, original slot reload, then refreeze and resume for 30 emulated seconds each. Interrupted runs stop at the failed step. Open index.html to review outcomes, games.csv for the summary and attempts.csv for all attempts and timings. An emulator or transport error can be retried. Conflicting game outcomes remain mixed. Possible interrupted calls are diagnostic clues from the stacked return address and capture log. The report never changes game memory or grants a restore.
