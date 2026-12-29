# Monkey Commander architecture

Monkey Commander is a dual-pane Windows file manager written in Rust. The main window and the C64 Live screen run in the same process. A pane can browse a local folder, a remote server, or the contents of a supported image. The C64 Ultimate's firmware handles machine commands and produces the live video and audio. Monkey Commander can inspect and edit a local D64 with the device switched off.

## Rust workspace

The root package builds the desktop executable. Three library crates separate file-manager rules, application state, and I/O. The workspace manifest records the dependency boundaries. [Cargo.toml](Cargo.toml)

| Package | Responsibilities | Workspace dependencies |
| --- | --- | --- |
| [monkey-commander-domain](crates/domain/src/lib.rs) | Directory entries, path conventions, sorting and selection, PETSCII conversion, and file-operation descriptions (`OpSpec`). | None |
| [monkey-commander-core](crates/core/src/lib.rs) | Tab state (`Panel`), directory loading, folder-size jobs, and the operation queue. Defines the `FileSystem`, `FileOps`, and `Watcher` interfaces. | Domain |
| [monkey-commander-infra](crates/infra/src/lib.rs) | Implements those interfaces and provides Windows shell integration, network clients, archive and disk-image I/O, and Ultimate streaming. | Core and domain |
| [monkey-commander](src/main.rs) | Starts eframe, loads settings, and connects the egui interface to the production adapters. Uses the glow/OpenGL renderer. | All three libraries |

## Panes and background directory loading

`MonkeyCommanderApp` owns two `Side` values. Each side holds a list of tabs and an active tab index. Each tab is a core `Panel` with its own location, navigation history, cursor, marks, and sort order. Keyboard shortcuts and menus dispatch file-manager actions against the active pane. [Application state](src/app.rs) · [Panel](crates/core/src/panel.rs)

When a tab changes directory, it starts a listing worker. The worker calls the filesystem adapter, sorts the entries, sends the result through a channel, and wakes the UI for repaint. Navigating again cancels the old request so a late network response cannot replace the new folder. A watched folder can refresh while its previous rows remain visible. Inactive tabs can defer a refresh until they become visible. [Listing worker](crates/core/src/listing.rs) · [Core interfaces](crates/core/src/ports.rs)

The production filesystem adapter dispatches listings by path. This lets the same panel display native folders, ZIP members, and D64 entries. FTP and FTPS reuse a control connection for listings and small commands and open separate connections for file transfers. Navigation can reuse a recent FTP listing. Refresh requests a new one. [Filesystem adapter](crates/infra/src/stdfs.rs) · [Archive paths](crates/infra/src/archive.rs) · [FTP client](crates/infra/src/ftp.rs)

## Background file operations

An F5 copy illustrates how work moves from the UI to storage.

1. The UI resolves the selected sources and destination into an `OpSpec` and puts it in the core `Queue`. The queue starts one pending operation at a time by calling `FileOps::start`. Pending operations can be reordered and failed operations retried. [Operation descriptions](crates/domain/src/ops.rs) · [Queue](crates/core/src/queue.rs)
2. The production adapter starts a worker and returns a `Job`. The worker uses a `Reporter` to send progress and completion messages and checks a shared cancellation flag. The UI polls the job while the worker copies data. [File operations](crates/infra/src/fsops.rs) · [Job and reporter](crates/core/src/job.rs)
3. On completion, the UI uses `OpSpec::touched_dirs` to refresh affected folders. Storage-specific code handles partial writes. For example, a download to a local file can stage the bytes before replacing its destination, and a D64 import checks that its source image is still current before publishing the edit. [Transfer adapter](crates/infra/src/xfer.rs) · [Staged writes](crates/infra/src/safe_write.rs) · [Disk import](crates/infra/src/disk_import.rs)

## C64 Ultimate integration

An **Ultimate** connection profile identifies both the FTP filesystem and the firmware's HTTP control service. FTP handles pane browsing and file transfers. The blocking `UltimateClient` handles device information, drive and peripheral status, machine commands, media launches, and stream control. The UI sends device requests on workers and polls their replies. The target connection matters: a file selected on that Ultimate's FTP pane can be addressed by its device path, while a local program or cartridge is uploaded for launch. [Connection UI](src/app/remote.rs) · [Device dialog and media dispatch](src/app/ultimate.rs) · [Firmware client](crates/infra/src/ultimate.rs)

A disk set associates an ordered list of device image paths with a client and drive. Next and Previous use the last confirmed mount and check the drive's actual image before swapping, so an external disk change invalidates the old position. SID playback has its own controls. Both C64 menus use the Game Library quick-save workflow for native Wizball and Frogger checkpoints or an active Action Replay session. [Disk-set state](src/app/ultimate/disk_set.rs) · [Drive checks](crates/infra/src/ultimate/disk_set.rs) · [Freeze implementation](crates/infra/src/ultimate/freeze.rs)

### REU and GeoRAM transfers

The [configuration UI](src/app/ultimate/configuration.rs) uses firmware options for the expansion mode, size, preload and command interface. Applying settings and saving to flash are separate operations. Configuration profiles hold settings only. The [transfer code](crates/infra/src/ultimate/reu.rs) treats Disabled as a mode in which either file format can access the same backing store. The extension identifies the intended controller, but neither raw format contains registers, a device identifier or a machine snapshot.

1. **Export.** The [remote menu reader](crates/infra/src/ultimate/reu/terminal.rs) follows the firmware prompts over Telnet. The Ultimate saves a temporary REU image in `/Temp` for both modes. FTP retrieves the expected number of bytes. Once the save and file size are confirmed, download recovery revalidates the same file before reusing it. A running C64 can change the data during export.
2. **Write.** The [DMA path](crates/infra/src/ultimate/reu/dma.rs) retains a full backup and rechecks the device and mapping before sending 32 KiB commands on TCP port 64. A short load replaces the prefix of the backup in the expected image. A clear expects zeroes throughout. Cancellation stops between commands and can leave a partial write.
3. **Verify.** The writer closes the DMA connection before comparing a fresh export with the complete expected image. Transient readback failures allow up to three verification attempts in total. Retries never resend DMA. An interrupted verification leaves the result uncertain. Restoring a backup is a separate, explicit write.

Native capture holds the game at a supported interrupt during export. Restore starts from idle BASIC and uses the same verified DMA path under the existing media lock. The [Game Library worker](src/app/games/states/expansion.rs) validates the selected profile and expansion before handing off to the native loader. A raw recovery image can repair expansion bytes only. Returning to the saved instruction requires the complete checkpoint.

### Experimental native restoration

The [native restore engine](crates/infra/src/ultimate/freeze/native.rs) starts from idle PAL BASIC with no cartridge selected. It distinguishes KERNAL interrupt frames from Wizball’s hardware IRQ frame. The experimental `restore_frogger_native` method reads a recognised local checkpoint as data. The Game Library keeps its existing launch path for standalone CRT saves. The [6510 routine](crates/infra/src/ultimate/freeze/native.asm) runs at `$C000`, banks out ROM and I/O and echoes the five hidden 4 KiB blocks for independent verification. The host restores ordinary RAM, colour RAM and the saved stack. The counter uses unused stack space at `$0100–$011F` for the handoff. Frogger uses its workspace at `$C2E0` to preserve the lower stack. Both return via the KERNAL register pulls and RTI. An interrupted restore can leave execution parked. Reset to BASIC before trying again.

The opt-in [hardware test](crates/infra/src/ultimate/freeze/expansion_counter.rs) pairs a cooperative counter with a 128 KiB expansion image. It resets the C64, erases the counter, restores the expansion first and then restores the machine. Once the counter acknowledges a fresh IRQ the host can safely replace the 32 borrowed bytes and compare the complete address space including the CPU ports. It also checks the display, selected VIC-II and CIA controls and the exact next tick. The test program selects its own expansion registers. Arbitrary programs, SID internals, exact timer phase and peripheral state are outside this profile.

### Native REU checkpoints

The experimental [checkpoint API](crates/infra/src/ultimate/freeze/reu_checkpoint.rs) recognises the expansion counter, Frogger and Wizball. It requires a cartridge-free PAL C64 Ultimate with REU enabled, preload off and the command interface disabled. The Game Library exposes the Frogger and Wizball profiles. Counter files are reserved for hardware testing.

`capture_native_reu` parks the program at the supported interrupt while reading RAM, including the pages under ROM and I/O, and exporting the full REU through the remote menu and FTP. The trap samples `$DF01–$DF0A` and leaves the status register alone. Capture rejects armed transfers, enabled REU interrupts and changes to the parked frame. The host releases the program and restores the temporary workspace before publishing the file.

Version 1 of `.mcreu` stores the magic and version, program profile, little-endian expansion length, 64 KiB RAM, colour RAM, CPU state, supported VIC-II and CIA state, ten REU registers and the expansion bytes. A trailing SHA-256 digest detects corruption. Only open trusted files because the checkpoint contains executable code.

`restore_native_reu` validates the file, exact capacity and idle PAL BASIC environment. It backs up the current expansion, loads it via DMA and verifies a fresh export before restoring the machine. Verification retries never repeat DMA. The 6510 restores and reads back the idle controller registers before the interrupt return. The opt-in `live_reu_checkpoint` test checks the full 128 KiB image, the saved tick, the first resumed tick and continued execution after a reset and program erasure.

### Native GeoRAM checkpoints

`capture_native_georam` and `restore_native_georam` share the native machine and expansion transfer code. Version 1 of `.mcgeo` uses the same layout as `.mcreu` with a distinct `MCGEO` signature. Its ten controller bytes hold the page, bank and eight reserved zero bytes. The loader checks the digest, profile, expansion type, capacity and configuration before writing. Backups use the raw `.georam` format.

The KERNAL capture trap copies the live `$DE00–$DEFF` window before borrowing its buffer for hidden RAM. Command 96 samples it again after the expansion export. Both samples must match. The PAL counter selects bank 5 and page 3 at offset `$014300`, so its profile verifies that page directly. Frogger and Wizball require exactly one matching aligned 256-byte page in the image. The page index divided by 64 gives the bank and the remainder gives the page. An absent or ambiguous match aborts capture. This method supports up to 4 MiB of addressable GeoRAM. After DMA verification the restore routine writes the bank to `$DFFF` and the page to `$DFFE`, then echoes the window for comparison before the first resumed IRQ.

The opt-in `live_georam_checkpoint` test requires `MC_COUNTER_MODE=georam` and `MC_COUNTER_CONSENT=checkpoint-and-restore` alongside the device identity and backup directory. It replaces the current session. Run only from idle cartridge-free PAL BASIC with a verified original 128 KiB expansion backup.

### Launching the Wizball CRT with an expansion

With REU or GeoRAM enabled on the C64 Ultimate, [Game Library Play](src/app/games.rs) uses the [Wizball RAM launcher](crates/infra/src/ultimate/freeze/wizball_launch.rs). It checks the full SHA-256 of the 90,352-byte PAL OneLoad64 v5 CRT, requires idle cartridge-free PAL BASIC and checks the expansion mapping under the media lock. The first eight CHIP payloads supply the RAM image. The three extra banks and cartridge intro are skipped. With expansion disabled the firmware runs the CRT normally.

The [6510 loader](crates/infra/src/ultimate/freeze/wizball-launch.asm) runs from the cassette buffer at `$033C`. It banks out ROM and I/O to copy five hidden 4 KiB blocks through `$8000` and echoes each through `$9000` for comparison. The host then verifies the visible ranges `$0400–$9FFF` and `$C000–$CFFF` and rechecks the mapping. Command `$FF` starts the game at `$6389`. The launcher checks the interrupt vectors, IRQ signature and changing raster split index. A failed load requires a reset to BASIC. The launcher never retries the handoff or falls back to the cartridge runner.

On PAL firmware 1.2.1 with 128 KiB in each mode, the REU registers retained their idle values. The firmware cartridge runner previously left Wizball with an unstable GeoRAM window. With the RAM launcher, two CPU samples before and two after Game Library capture all matched bank 0, page 0 uniquely. HTTP reads alone could not identify the page. Both full expansion exports matched the original memory.

The [live return](crates/infra/src/ultimate/freeze.rs) skips the Magic Desk bank write at `$DE00` to protect GeoRAM. Cold boot still needs that write. Wizball's 73,936-byte CRT stores only the machine snapshot and loader.

### Native Wizball expansion checkpoints

The experimental native API uses profile 3 in version 1 `.mcreu` and `.mcgeo` files. It shares the existing [Wizball capture guard](crates/infra/src/ultimate/freeze.rs) and always attempts release on capture or export errors. The [parked routine](crates/infra/src/ultimate/freeze/capture.asm) samples the GeoRAM window with command 16 or idle REU registers with command 17 before and after export. The host compares both samples and verifies that the hardware interrupt frame is unchanged. Capture rejects a missing or ambiguous GeoRAM page.

Wizball uses two observed 6510 `$00/$01` pairs, `$2F/$35` and `$22/$3D`. Both expose I/O. With DDR `$22`, LORAM is an input, so writing `$30` to the data port alone can leave I/O visible. The [capture routine](crates/infra/src/ultimate/freeze/capture.asm) sets the latch low, enables the LORAM output and checks that both LORAM and HIRAM read low before copying each page from `$D000–$DFFF`. It restores the port and DDR and verifies the I/O mapping before acknowledging the page. Reply `$81` aborts capture on a failed switch. Native checkpoints require an exact supported pair and matching RAM and CPU fields. The return routine restores the captured pair.

Restore requires idle cartridge-free PAL BASIC and the matching expansion mode and size. The host validates the profile, hardware interrupt stack, vectors, handlers, raster split and CIA controls before DMA. After backing up and verifying the expansion transfer, the 6510 reads back the controller or selected page. The [native loader](crates/infra/src/ultimate/freeze/native.asm) prepares the [CIA2 timer](crates/infra/src/ultimate/freeze/wizball-clock.asm) and waits at `$0160` while the host restores the loader workspace. It enters the return routine at `$0105`, skipping the cartridge write. A changing raster split and recognised interrupt handlers confirm resumption. The loader reserves `$0100–$015F` for the return code and `$0160–$016F` for the temporary wait loop. While the loop runs, IRQs and timer NMIs are masked. It jumps to the return code before restoring the stack pointer and enabling the timer. The first NMI can therefore reuse the wait loop space. The saved SP must be `$70–$FC`, and the return code independently requires eight bytes of headroom. A real GeoRAM capture at SP `$72`, status `$21`, PC `$6FCB` exposed the previous double reservation.

The [Game Library worker](src/app/games/states/expansion.rs) selects the profile for the current game on manual and quick saves. Disabled expansion keeps the standalone CRT workflow. Import and load check the embedded game profile. Before resetting a running Wizball round to BASIC, the worker checks the file, expansion configuration and running game. The opt-in `live_library_wizball` test exercises quick save, export, cross-game rejection, import and resume in an isolated library. It replaces the running round. Use the same device, image, CRT and mode variables as the native test below, start a supported round and set `MC_LIBRARY_CONSENT=save-and-resume`.

**Observing a running game.** Keep full-page reads inside the guarded capture path. In a PAL 1.2.1 GeoRAM trial, the fifth live 256-byte read at `$DE00`, interleaved with vector and raster checks, coincided with stationary sprites and ROM becoming visible. The vectors at `$FFFA` changed to `43 FE E2 FC 48 FF` and `$B1D0` read `$BC`, the value also seen in BASIC. With ROM visible, that byte no longer reports the game’s raster index.

The [NMI guard](crates/infra/src/ultimate/freeze/wizball-guard.asm) accounts for DMA delaying Wizball's raster-dependent dispatch. The exact trigger remains unconfirmed. Isolated GeoRAM reads and a matched ordinary-RAM trial did not reproduce the same failure. For manual endurance tests, use the [VIC video receiver](crates/infra/src/ultimate/video.rs) instead of polling live memory. Changing video can confirm animation but cannot establish joystick response or byte integrity.

The opt-in [live_wizball_checkpoint test](crates/infra/src/ultimate/freeze/frogger_hardware.rs) replaces the session. Start at idle cartridge-free PAL BASIC with the same 128 KiB image in expansion memory and in `original.reu` under `MC_WIZBALL_DIR`. Set `MC_REU_HOST`, `MC_REU_DEVICE_ID`, `MC_WIZBALL_CRT` (local OneLoad64 v5), `MC_WIZBALL_MODE` (`reu` or `georam`) and `MC_WIZBALL_CONSENT=checkpoint-and-restore`. The test captures gameplay, resets, erases the IRQ entry and changes the first and last expansion bytes. It restores from the checkpoint, monitors interrupt and sprite activity for two minutes, then captures again to compare the controller and full image. It returns to BASIC and checks the expansion and backed-up user RAM. Set `MC_WIZBALL_STACK=deep` to require a real gameplay capture below `$78` before the destructive test. The test tries up to eight captures and fails if it cannot reproduce that stack depth. For a separate GeoRAM test, set `MC_WIZBALL_MAP=alternate` with the stack option unset. The test starts from a separate copy of a baseline checkpoint with the alternate port pair, captures the running machine again, and uses that fresh capture for the restore. It compares the 4 KiB under I/O and the 6510 mapping again after two minutes. Hidden RAM, firmware settings and cartridge restoration are handled separately.

### Frogger expansion checkpoints

For crunched PAL Frogger PRGs on a C64 Ultimate with GeoRAM, [Game Library Play](src/app/games.rs) bypasses the firmware PRG runner. On firmware 1.2.1 the visible page changed across capture after a runner launch. The client holds the media lock, validates the single-load BASIC PRG before any reset, and requires idle BASIC or a recognised Frogger round. It rechecks the mapping, loads at `$0801`, verifies the program and BASIC pointers and queues `RUN`. The crunched REU and expansion-disabled paths keep the firmware runner.

With either expansion active, the [RAM launcher](crates/infra/src/ultimate/freeze/reu_checkpoint.rs) checks the full SHA-256 of the OneLoad64 v5 `$0314` PRG or 65,728-byte Magic Desk CRT before any reset. For the CRT it maps eight ordered 8 KiB CHIP payloads to RAM offsets and supplies a one-shot IRQ at `$033C` to restore KERNAL vectors, initialise I/O and enter the game at `$5E0F`. This leaves the expansion mapped. With expansion disabled the firmware runs the CRT normally. Under the same lock and BASIC checks, it loads and verifies `$033C–$038B`, `$0800–$9FFF` and `$C000–$CFFF`, leaving ROM and I/O alone. It pauses briefly to check and install the IRQ vector, attempts resume even on an error, and waits for the speed prompt or selection. Failed direct loads never fall back to the runner.

The [Game Library worker](src/app/games/states/expansion.rs) checks the running game and reads the expansion configuration for manual and quick saves. With expansion disabled it selects the existing CRT capture path. An incompatible active expansion stops the save. Action Replay sessions take precedence over native capture.

Each slot can include an optional `memory` field in `state.json` identifying the expansion and byte count. The field determines the fixed name `state.mcreu` or `state.mcgeo`. Older slots omit it. The library verifies the slot digest, embedded checksum, selected game profile, type and capacity before restoring from the same in-memory bytes. Import and export keep the native format. Quick load requires a second press for the same slot and digest within five seconds.

Loads require matching cartridge-free PAL settings. A recognised running round with the expected RAM autostart header can be reset to BASIC after confirmation. The restore worker clears the RAM signature to prevent automatic re-entry, resets once and checks the BASIC prompt and IRQ vectors. It leaves unrelated programs alone. The existing transfer monitor reports backup, DMA, verification and handoff progress. Cancellation is cooperative up to the final machine handoff. Raw recovery images go to the same `REU backups` directory as the expansion settings panel.

The public compatibility probe acquires the media lock. Both checkpoint paths already hold it and call `check_frogger_locked` directly. The game code, workspace checksum, IRQ vectors, timer configuration, clock and moving game data must match the PAL profile. For expansion checkpoints the restore routine uses `$C2E0–$C2FF` for the handoff to preserve the entire stack. The host restores the last 32 workspace bytes after seeing a fresh KERNAL tick.

The opt-in [Frogger hardware test](crates/infra/src/ultimate/freeze/frogger_hardware.rs) replaces the session. It requires idle cartridge-free PAL BASIC, a verified 128 KiB `original.reu` in `MC_FROGGER_DIR`, `MC_REU_HOST`, `MC_REU_DEVICE_ID`, `MC_FROGGER_MODE` set to `reu` or `georam`, the local OneLoad64 v5 crunched PRG in `MC_FROGGER_PRG` and `MC_FROGGER_CONSENT=checkpoint-and-restore`. It waits for the speed prompt, captures active play, clears the recognised RAM autostart signature for reset, erases game code and changes two expansion bytes. After restore it checks the game heartbeat, workspace, lower stack and full expansion. It resets to BASIC and restores the saved user RAM. Firmware configuration and Action Replay restoration are separate from this test.

## Live screen

The Ultimate dialog owns the Live screen and presents it in a separate egui viewport. Its stream session runs independently of the file-operation queue, so the user can switch to the main window and copy files over FTP during playback. Stopping the stream leaves the viewport open. Closing the viewer ends the session. [Live viewport](src/app/ultimate/live_window.rs) · [Session lifecycle](crates/infra/src/ultimate/live.rs)

| Path | How it works |
| --- | --- |
| Video | The session binds a UDP receiver and asks the firmware over HTTP to send VIC video to it. It can retry using LAN multicast if the firmware cannot resolve the unicast destination. The receiver assembles packets into complete frames, converts VIC color indices to RGB, and supplies the latest frame for rendering. [Video receiver](crates/infra/src/ultimate/video.rs) |
| Picture | The viewer applies cropping, scaling, color controls, optional sharp bilinear filtering and CRT effects when drawing the frame. The Cyberpunk monitor and clickable keyboard are viewer artwork. Full screen can show just the active C64 picture. [Picture renderer](src/app/ultimate/live_screen/picture.rs) · [Fragment shader](src/app/ultimate/live_screen/picture.frag) |
| Audio | A separate UDP receiver buffers stereo samples. Native playback feeds the PC's default audio output through CPAL. The viewer can mute or restart audio while video continues. [Audio receiver](crates/infra/src/ultimate/audio.rs) · [Playback](crates/infra/src/ultimate/playback.rs) |
| Keyboard | The viewer maps physical keys, pictured keys, and PETSCII palette choices to C64 input. An ordered worker sends events through the firmware API. Releasing capture clears the viewer's held inputs. [Keyboard mapping](src/app/ultimate/keyboard.rs) · [Input worker](crates/infra/src/ultimate/keyboard.rs) |

On Windows, four seconds of silence after an accepted video request trigger a [read-only rule check](installer/check-live-firewall.ps1). [Live View](src/app/ultimate/live_screen/firewall.rs) offers a stream restart when a rule matches. A successful rule save for the current C64 triggers one automatic restart if the stream is active and no capture or game tracking would be interrupted. Restart waits for the old session to stop and its keyboard worker to finish. Native SID resumes after the new video request is accepted.

The viewer collects the Ultimate’s wired address and displays the rule scope before requesting administrator approval. The MSI retains its standalone prompts. The [firewall helper](src/live_firewall.rs) rechecks the network before saving [inbound UDP rules](installer/live-firewall.ps1) scoped to the executable, selected Ultimate IPv4 address, adapter and network profile. On firmware 1.2.1 the Ultimate sends video from port 53248, audio from port 54272 and Native SID data from port 6510. The PC chooses its receiving ports when the session starts.

## Disk images and cartridge inspection

| User operation | Supported formats and implementation |
| --- | --- |
| View a directory | F3 reads D64, D71, and D81 images from a local folder or the Ultimate's FTP pane. The viewer bounds the read by format and passes the bytes to the directory parser. The display includes PETSCII names, file types, block counts, and free blocks when available. Ctrl+Q provides an in-pane D64 preview. [F3 viewer](src/app/preview/disk.rs) · [Format selection](crates/infra/src/d64/directory_view.rs) · [Quick View](src/app/quickview.rs) |
| Browse and extract | Enter opens a D64 as a virtual directory. F5 copies selected extractable entries to the opposite pane. A directory slot identifies an entry even when two names match. The reader follows the file's sector chain to obtain its payload. [D64 reader](crates/infra/src/d64.rs) · [Virtual filesystem](crates/infra/src/archive.rs) |
| Create or edit | A blank D64 uses the requested label and ID and starts with 35 tracks and 664 free blocks. F5 into an open D64 accepts PRG and SEQ files. The writer updates the directory, sector chains, and block allocation map together. [Blank image creation](crates/infra/src/d64/blank.rs) · [D64 writer](crates/infra/src/d64/writer.rs) |
| Inspect a cartridge | F3 parses a CRT header and its CHIP packets to show cartridge hardware and bank layout. Launching that cartridge on the C64 is a separate firmware command. [CRT viewer](src/app/preview/crt.rs) |

**Writing a D64 on the Ultimate** needs both FTP and HTTP. The import worker checks that the image is unmounted, downloads a snapshot, and prepares the edit locally. It stages the edited image on the device, verifies its bytes, and rechecks the original and mount state before replacement. It retains a backup during the rename and verifies the final file. If recovery would overwrite a competing file, it reports the backup location. Local imports use a checked, staged replacement on the PC. [Local import](crates/infra/src/disk_import.rs) · [Ultimate FTP import and recovery](crates/infra/src/disk_import/ultimate_ftp.rs)

## Testing

Run the workspace suite from the repository root. Windows integration tests share shell state, so the release script runs them serially. [Local release script](.github/scripts/build-windows.ps1)

```powershell
cargo test --workspace --locked -- --test-threads=1
```

Core tests exercise panels and the queue with in-memory filesystem and operation adapters. Infrastructure tests cover disk parsing and writing, temporary files, loopback servers, and packet handling. Tests that exercise a physical Ultimate are opt-in and marked `#[ignore]`. Read the setup and device effects for the specific test before running it. [Core test adapters](crates/core/src/fake.rs) · [Infrastructure integration tests](crates/infra/tests)

### Expansion regression on hardware

The [transfer tests](crates/infra/tests/reu_hardware.rs) and native checkpoint tests share one physical expansion. Run them one at a time. Record the device identity, configuration, drive and cartridge, and save the original RAM and a verified full expansion image before any destructive test. Keep the backup outside the test's temporary directory.

| Starting state | Exercise | Evidence |
| --- | --- | --- |
| Expansion disabled, software idle | Export both formats, load a pattern and clear each format, cancel an REU write | Full exports agree, clears contain only zeroes and cancellation changes only the first 32 KiB |
| Idle cartridge-free PAL BASIC with GeoRAM active | Cancel a GeoRAM write | Compare with the pre-activation image before DMA and after recovery |
| Idle cartridge-free PAL BASIC with each controller active | Counter, Frogger and Wizball round trips | Verify the next counter tick, game activity, controller or window and full expansion image |

The test harnesses deliberately replace programs and memory. Returning to BASIC does not restore the original hardware setup. Restore the saved user and hidden RAM, cartridge and temporary settings, then compare a fresh expansion export and settings snapshot with the originals. Leave flash unchanged.

**Verified scope.** On 17 December 2026, the PAL C64 Ultimate regression on firmware 1.2.1 passed all eight transfer tests and the counter, crunched OneLoad64 v5 Frogger PRG and Wizball CRT checkpoint tests in both 128 KiB modes. Each Wizball run produced 13 distinct sprite samples over 120 seconds. Recapture matched the controller and expansion, including GeoRAM bank 0, page 0. Both final exports matched the original 131,072 bytes with Action Replay Professional v5 restored and expansion disabled. This run did not cover other capacities, NTSC or general GEOS session restoration.
