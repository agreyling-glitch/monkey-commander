# Monkey Freeze feasibility — Phase 1

## Decision

Prototype an original cartridge ROM using an existing Ultimate mapper. Keep the physical cartridge freezer as the reference trigger. Do not expose a one-click remote freezer until a hardware test reaches the cartridge's own handler without a reset or a physical switch press.

## Device evidence

Read-only inspection of the connected C64 Ultimate returned firmware 1.2.1, FPGA 126, core 1.50, build `31687dbd` and REST version 0.1. Action Replay Professional was configured with automatic cartridge preference. This does not identify a temporary cartridge. The REU and Command Interface were disabled. The built-in web UI referenced the Ultimate menu button and RESTORE. No setting was changed, no input was sent and no game was launched.

The build prefix did not resolve in the public GideonZ/1541ultimate repository. Public source is reference evidence only. Release binaries and the installed FPGA image were not verified against source.

## Cartridge design

The [Ultimate cartridge table](https://1541u-documentation.readthedocs.io/en/latest/howto/cartridges.html) lists Action Replay (CRT type 1) and Retro Replay (36). A CRT supplies a program and selects existing cartridge hardware. It cannot add a new FPGA signal. Start the cartridge before the game. Installing it with `run_crt` resets the machine.

Use a tiny original 6510 ROM with separate cold-start, NMI and IRQ markers. Test the simpler Action Replay type first. Compare Retro Replay if we need extra RAM or different I/O mapping. Keep the existing Action Replay v5 workflow separate. Its checks in [action_replay.rs](../crates/infra/src/ultimate/freeze/action_replay.rs) depend on a specific menu and ROM layout.

[Individual Computers' Retro Replay design](https://wiki.icomp.de/wiki/Retro_Replay) describes the reference sequence. A freezer request arms interrupt logic. After the three stack writes, the cartridge changes the mapping for vector fetch. In freeze mode bank 0 ROM appears at $E000–$FFFF. Bit 6 at $DE00 releases freeze mode. The original board has 32 KiB RAM, with only limited windows available at entry. Verify the emulated capacity and window behaviour before relying on them. Cartridge RAM can hold registers and scratch data. A full 64 KiB snapshot still needs a transfer path or more storage.

## Remote trigger candidates

| Interface | Finding |
| --- | --- |
| [REST machine and runner calls](https://1541u-documentation.readthedocs.io/en/master/api/api_calls.html) | Pause holds DMA and leaves timers running. The menu button toggles the firmware UI. Loading a CRT resets the C64. None of these documents entry into the cartridge freezer. |
| Keyboard injection | RESTORE is a standalone tap. The [Ultimate 64 multi-button guide](https://1541u-documentation.readthedocs.io/en/latest/u64/multi_button.html) describes a held switch plus RESTORE. The REST menu toggle offers no documented held-switch state. A plain NMI alone does not establish the cartridge mapping. |
| [UCI control target](https://1541u-documentation.readthedocs.io/en/latest/uci/control_target.html) | $04 $05 is named CTRL_CMD_FREEZE. The documentation mentions a menu and an outstanding acknowledgement. This is a C64-side transaction with the interface enabled. The public implementation below resolves it to the menu event. |
| Cooperative software | A game or installed IRQ hook could poll a mailbox and branch to a monitor if the cartridge remains reachable. This depends on the game and memory map. A dormant ROM cannot poll while the game runs. |
| [6510 debug stream](../README.md) | Use for observing interrupt entry, stack writes and vector reads. It supplies no trigger. |

## Public implementation evidence

Read-only review of pinned revision `ba9798d87a82759eddc59f94e0c3e7d7ccea2e80`. RepoWatch checked 3,594 of 4,801 files. The request limit left 1,083 files unchecked, 30 had binary-content errors and 94 were skipped (media, archives, binaries or linked paths). The 34 review items included build and workflow settings, uninspected executables, linked content and possible prompt injection in unrelated USB VHDL. Analysis was limited to checked, unflagged source excerpts. No external project code was installed or run. Some Ultimate 64-specific files were outside coverage.

- [CRT loader](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/c64/c64_crt.cc#L21-L46) distinguishes the type 1 and 36 variants. Its comments suggest four and eight 8 KiB ROM banks respectively. These are ROM layout hints, not measured writable capacity.
- [Top-level signals](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/fpga/fpga_top/ultimate_fpga/vhdl_source/ultimate_logic_32.vhd#L918-L931) and [slot logic](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/fpga/cart_slot/vhdl_source/slot_server_v4.vhd#L445-L446) accept an emulated freeze input alongside the button. The [freezer state machine](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/fpga/cart_slot/vhdl_source/freezer.vhd#L47-L82) requires a trigger edge followed by three consecutive CPU writes or an external activation signal, depending on the build. [Action and Retro logic](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/fpga/cart_slot/vhdl_source/all_carts_v5.vhd#L576-L619) drives IRQ and NMI and selects Ultimax. The control register write requires an enabled cartridge. Bit 6 releases the freezer. [RAM mapping](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/fpga/cart_slot/vhdl_source/all_carts_v5.vhd#L757-L780) includes an 8 KiB window and conditional I/O windows. Test which ones are actually available in each mode.
- [UCI freeze](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/command_interface/control_target.cc#L130-L133) dispatches the same C64_PUSH_BUTTON event used by the [REST menu route](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/api/route_machine.cc#L66-L78). The [subsystem](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/c64/c64_subsys.cc#L264-L266) calls [setButtonPushed](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/c64/c64.cc#L1717-L1743), which sets a software flag. No cartridge trigger appeared there or in the [TCP DMA command list](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/network/socket_dma.cc#L28-L57).
- [USB F11](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/usb/keyboard_usb.cc#L415-L442) sets a distinct USB freeze bit. [Keyboard matrix output](https://github.com/GideonZ/1541ultimate/blob/ba9798d87a82759eddc59f94e0c3e7d7ccea2e80/software/io/usb/keyboard_usb.cc#L225-L230) gates that bit on keyboard matrix enable. REST-injected RESTORE and USB F12 feed a different bit. No standard REST event for USB F11 was identified.
- First bench test, before writing a ROM, should use a physical USB keyboard connected to the Ultimate, with an active known freezer cartridge and a disposable BASIC session outside the menu. Compare F11 with the physical freezer. If confirmed, a PC-controlled USB HID bridge connected as a keyboard to the Ultimate could send F11 without changing Ultimate firmware. That would require an additional device. A PC keyboard attached only to the PC does not test this path.

## Bench acceptance test

1. Use a disposable counter program, with the user ready for a reset. Start a temporary test CRT without replacing the configured cartridge. Check the cold-start marker and that normal program execution proceeds.
2. With the game-side code running, confirm the physical freezer enters the cartridge handler. Record the 6510 stack sequence, vector reads, cartridge mapping and a unique handler marker. Distinguish a reboot, Ultimate menu or ordinary RESTORE path by their different markers.
3. Test cartridge RAM for bank aliasing and confirm which windows are readable by the CPU and host. Preserve stack, port values, game RAM and any transfer buffer. Test release and resume with a counter and checksums before trying a game.
4. Test any remote candidate separately against the same markers. Require repeated successful resumes without manual intervention. Do not infer success from HTTP status, a paused display or a menu alone.
5. If no trigger passes, support physical entry with automated PC-side transfer and keep the existing native IRQ experiments available. Compare against Head Over Heels only after the counter tests pass. Its observed $95E0 IRQ is a useful post-resume reference. Compatibility remains unverified.


## Monkey Freeze 0.9E

Monkey Freeze appears to the right of the live picture. Drag the divider to resize the panel. The slots run from 1 at the top to 3 at the bottom. Scroll within the panel for additional details. During gameplay choose **»** to collapse the panel or **«** to reopen it. Freezing also opens the panel.

Click a slot thumbnail to enlarge the saved picture without loading the state. Game captures use the full stored frame. Thumbnail-only files use their 160 × 120 preview. Click the picture or backdrop, press Escape or choose **Close** to return to the same pause.

Press the physical freezer during play. **Save** writes a new timestamped snapshot and verifies the file before resuming. Older saves remain in history. For a matching single-load PRG, **Load** checks the selected snapshot against the frozen game, verifies a recovery copy, replaces the pause, checks restored memory and resumes automatically. The compact view shows the latest save in each slot. Mounted disks support saving only.

Load is experimental and replaces the current state with one click. Use trusted saves. Keep Live View open while the transfer runs. Failed checks do not trigger automatic resume. If the pause is intact you can resume manually. After an interrupted restore, follow the recovery instructions below.

Select **Advanced** for the manual sequence described below, including **Capture**, **Check restore**, **History and backups**, register reports and a separate **Resume** step. The selection lasts for the current link.

## Monkey Freeze 0.9D.1 and 0.9D.2

Use only trusted captures of the same single-load PRG. Loading replaces the paused program and eventually executes saved machine code. File checksums detect corruption but do not authenticate the file. Disk and peripheral state are outside the snapshot.

1. Launch the same PRG through **0.9 Game**. Once gameplay has started, press the physical freezer once. Leave Live View open throughout the transfer.
2. Choose **Check restore** on a slot or pick a file under **History and backups**. This checks file integrity and game identity, captures the current pause and compares the two states. Cancel leaves the original pause available to resume.
3. Review the file, PC, IRQ, raster and SID policy. **Load slot** checks the file and pause again, writes a new timestamped Recovery file in the game's directory and verifies it from disk before replacing memory. Original slots remain intact.
4. Wait for **Memory verified**. Check the picture and saved PC. Choose **Resume** to release the CPU. Live View checks for new IRQ hits after release. Check controls, room transitions and sound yourself. IRQ activity alone cannot establish correct gameplay.
5. To return to the previous pause, freeze again and select the Recovery file under **History and backups**. It must pass the same checks. If a transfer is interrupted after replacement begins, resume is unavailable. Restart the PRG through Monkey Freeze and check the recovery file from a new pause. Recovery is not guaranteed.

The initial profile requires continuous tracking, RAM vectors, the same CPU mapping, matching IRQ routine prefix, a matching raster target, raster-only VIC interrupts, matching VIC mode and bank, and matching idle CIA timers with evidence for cleared CIA masks. The raster target and masks may be inferred. They are preserved in place. Unexplained readable register differences block loading. RAM beneath I/O must match and is read back instead of rewritten to avoid contaminating trace evidence. The saved stack receives the current cartridge token.

The cartridge restores RAM and colour RAM with readback and applies supported VIC-II settings. It preserves CIA timers, interrupt masks and raster comparator settings. SID writes require all 25 confirmed values, otherwise current SID state is retained. Oscillator phase, interrupt timing and actual SID sound cannot be verified. A check can fail during an interrupt or while the loader is still active. Resume and freeze during stable play to check again.

## Monkey Freeze 0.9C.2.1

Open a slot to recalculate its report without rewriting the capture. Direct hardware samples take priority for readable bits. When an inferred write disagrees with those bits but the full trace byte matches RAM at the same address, the report lists it as probable RAM under I/O. Coincidences are possible. Confirmed discrepancies and other mismatches remain unexplained.

Live View mutes its local audio output while a transparent freeze is detected, including during transfers. Playback follows the current mute preference once the pause clears or the link closes. Audio from the physical C64 can still be audible.

## Monkey Freeze 0.9C.1 and 0.9C.2

**0.9 Game** now offers three capture-only slots. Start the game through Monkey Freeze, wait for it to finish loading and press the physical freezer once. Keep Live View open. Wait until the picture has settled, choose **Capture** in any slot and leave the C64 alone until **File verified** appears. Open **Readback report** to inspect the comparison or copy it. Click **Resume** to continue from the current pause. Avoid freezing during disk access.

Each capture creates a new timestamped file in `Monkey Freeze/Games/<identity>/` under the enabled capture folder or your home folder. The panel shows the latest file for each slot. Older files remain on disk. PRGs are grouped by SHA-256 of the original program including the load address. Mounted disks use the device 8 image path and name at launch, or a session identifier when the drive cannot be identified. A disk reference does not include drive state or media contents.

The version 9 file includes the stack record with CPU registers, 64 KiB of logical memory (including the port bytes and borrowed freeze stack), 1 KiB of colour RAM, a direct hardware sample, available trace observations, game identity, slot, timestamp and an RGB preview and full-resolution Live View frame when available. The app checks the stack and launch token, verifies memory transfers, restores the borrowed workspace, checks RAM and colour CRCs and verifies the complete file using SHA-256 and disk readback. Checksums detect corruption. They do not establish compatibility or prove that a snapshot can be restored.

**Readback report** compares observed register writes with independently sampled readable bits. It masks unused VIC bits, compares the low seven bits of $D011, checks supported CIA controls and checks CIA2 bank pins only when configured as outputs. A tilde identifies inferred writes. Matching bits do not promote an inferred write to confirmed. The report excludes SID write-only configuration, the raster comparator, collision latches, CIA interrupt masks and timer phase. It never reads destructive interrupt status registers to check a mask. Unchecked counts refer to observed writes without comparable readback. If tracking is missing or stale the file retains direct readings only. Gaps and differences are recorded separately from file integrity.

Game captures are rejected by the 0.7 and 0.8 restore paths. Game loading uses the separate 0.9D compatibility check. Do not rely on a capture as a recoverable save.

## Monkey Freeze 0.9A and 0.9B

**0.9 Game** combines a resident freezer with automatic 6510 tracking. Launch only trusted software on a trusted network. Debug traffic can expose bus data over multicast. Save your work before launching. The cartridge resets the C64.

1. Open **Live View → Machine → C64 → Monkey Freeze… → 0.9 Game**. Set the Ultimate debug stream to **6510 Only** and allow the debug stream through the firewall.
2. Use **Choose PRG…** for a local, single-load $0801 program. For Head Over Heels use the OneLoad64 **AlternativeFormats → PRGs → Crunched** edition. Its BASIC line calls SYS 2061. A game CRT would replace the freezer.
3. Alternatively, mount a disk in drive A on device 8 before opening the dialog. Choose **Mounted disk**. After **Reset & launch**, wait for the link and BASIC READY, then enter `LOAD"*",8,1` and `RUN` as appropriate for that disk. Avoid freezing during disk activity.
4. Check that the game runs and the packet count advances. For the tested PRG, look for IRQ $95E0 after unpacking. Press the physical freezer once or USB F11. Check the frozen PC, SP, flags, registers and interrupted banking. Click **Resume** and confirm input, animation and music recover. Repeat during gameplay. Keep the link open while paused.
5. Stop link after resuming to end automatic tracking. A pre-existing tracking session remains enabled. Reboot the Ultimate to reload its configured cartridge.

The app waits for decoded debug traffic before sending the CRT. The cartridge copies its launch ID to $CFF0 and exits to BASIC. The loader checks this ID and READY, writes the PRG into RAM in 4 KiB chunks and reads back the visible ranges. Reads from $A000–$BFFF return BASIC ROM, so hidden RAM there cannot be verified by that check. Files reaching BASIC ROM must have a single literal SYS line targeting code in the payload and end before $CFF0. Shorter BASIC programs use RUN. The loader checks the link and tracking again before queueing keys. A cancelled or failed transfer after reset may leave BASIC with a partial upload.

### 0.9B.1 hardware tracking

Game mode and Freeze diagnostics show distinct register writes since tracking began or the last packet gap. The green counts require observed CPU port and DDR writes that select I/O. With known RAM mapping, writes in the I/O range are ignored. If mapping is uncertain, including the all-zero bus readings seen on the Ultimate, canonical chip addresses contribute to inferred counts only. For example, `3+~2/25` means three confirmed SID registers and two additional possible SID registers. The remaining twenty are unknown. These observations can include RAM writes and cannot establish the full chip state.

A tilde marks an inferred raster target or mask. The raster target combines the last writes to $D011 and $D012. CIA masks combine individual set and clear operations. A later uncertain write removes the affected register or mask bits from the confirmed set. Only confirmed values can be used by the separate 0.8 restoration tests. A frozen port reading describes one instant and cannot certify earlier writes.

The tracker identifies interrupt vectors from stack pushes and vector reads. IRQ changes can include normal boot transitions. Mask values require observed writes and complete CIA mask information. The live $01 and DDR indicators describe bus observations. Frozen CPU fields show the captured values before the freezer changed banking. Packet loss clears affected evidence. A dash means unknown.

This is an experimental CPU pause. Allow 24 free stack bytes. Timers, SID envelopes, drive activity and video continue independently. Games may change behaviour on resume. No game-specific code is patched. Only the demo modes support restoration.

## Monkey Freeze 0.8

In Live View, open **Machine → C64 → Monkey Freeze…**. Launching resets the C64. Save any work first.

1. Choose **0.8 Raster test**. Wait for the background to change and listen for a short SID tone.
2. Press the physical freezer once. Save a slot and note the colour and IRQ FRAME. Expect IRQ 200, SID 25/25 and CIA 1/4. The CIA count shows timers eligible for reload.
3. Resume, wait for a different colour, then freeze and load the slot. Check that the saved colour and counter return while paused. Resume and check that the counter, colour changes and tones continue.
4. For **0.8 BASIC**, try the counter program in the dialog. Use **Track chips** after launch and before running your program to collect additional writes. A dash means the raster target is unknown. Zero SID or CIA coverage is normal for a BASIC counter.

The 128-byte hardware record is covered by the file checksum. Version 0.7 files restore CPU and memory without changing chip settings. Loading first backs up the current state. Keep the link open until resume and allow 24 free stack bytes. Load trusted files only.

The cartridge samples readable VIC-II settings and CIA counters during transfer. It avoids collision and interrupt status reads. It changes the VIC bank only when the bank pins are outputs and writes $D011 and $D012 together only for a known comparator. Readback checks cover restored VIC settings, bank outputs, timer controls and stopped timer counts. SID write-only registers and interrupt masks cannot be verified by reading them back.

The bundled raster program keeps a SID shadow and uses a known interrupt setup. Other programs rely on recent, uninterrupted tracking started after launch, with observed I/O mapping. Only known SID writes, supported timer modes and complete CIA masks are eligible. CIA2 interrupt sources are never enabled by restore. Unknown settings are left alone. This does not preserve beam position, pending interrupts, exact timer phase, SID oscillator or envelope phase, or external drive state. General game compatibility remains unverified.

## Monkey Freeze 0.7

From Live View open **Machine → C64 → Monkey Freeze…**. **Reset & launch** replaces the running program. Start with disposable work. The two 0.7 modes use the 0.6 stack-only pause and resume mechanism plus on-demand memory transfers.

1. Choose **0.7 Raster test** and wait for the hexadecimal IRQ counter to advance. Alternatively, choose **0.7 BASIC** and enter `10 A=A+1:PRINT A:GOTO 10`, then `RUN`. The BASIC variable makes progress part of program memory.
2. Tap the physical freezer once. Wait for **Frozen**. Click **Save** under one of the three slots. Note the counter or BASIC value. The thumbnail samples the latest available raw Live View frame when saving or confirming a restore. It can lag the CPU stop slightly.
3. Click **Resume**. After progress advances, freeze again. Click **Load** on the saved slot and **Restore snapshot**. The PC first saves a backup of the current state. Wait for verification and check the earlier value, then click **Resume**.
4. **History and backups** also lists previous timestamped saves and automatic backups. The three slots show the latest files by name. Images are stored in the displayed **Monkey Freeze/Raster** or **Monkey Freeze/BASIC** folder below the enabled capture folder or the home directory. Keep snapshots private and only restore trusted files. A snapshot can contain executable code and prior RAM contents. The checksum detects corruption but does not authenticate the author.

Keep Live View connected throughout. Do not press the freezer again or switch programs during a transfer. If communication fails mid-transfer, reboot and relaunch the matching mode before loading a known good file. While paused, the cartridge switches from Ultimax to 8 KiB ROM at $8000 to keep the VIC-II character ROM visible. The screen can still change briefly during a transfer. The 22-byte free stack requirement still applies. These are CPU and memory snapshots. CIA timers, interrupt masks, VIC-II and SID internal state, drive state and raster phase are outside this format. Use 0.5 for the older controlled-counter files.

### Transfer and verification

The [0.7 cartridge](../crates/infra/src/ultimate/freeze/monkey-freeze-07.asm) waits in ROM. The PC reads low RAM twice, then requests a stackless transfer routine at $0200–$03FF. The routine releases freeze mode, banks out ROM and I/O for RAM transfers, and uses $1000–$1FFF as a temporary 4 KiB window. The PC preserves that window first. Each upper RAM block and colour RAM are sampled twice. The cartridge returns to the 8 KiB ROM before the PC restores the low workspace. It re-enters Ultimax to restore the saved CPU port immediately before resume. The program remains paused until Resume.

Restoration validates the file, mode, interrupt record and checksums. It substitutes the current launch identifier in the free stack area. The PC checks each staged write, reads the destination through the CPU again, restores colour and the transfer window, and installs the saved low memory and stack. The cartridge restores the saved CPU port and direction register. The PC reads back the low workspace and stack before unlocking. The CPU resumes at the saved PC via RTI.

The 24-byte header starts with ASCII MFREEZE, version 7, mode (0 BASIC or 1 raster), pre-interrupt SP, little-endian RAM and colour CRCs and ten zero bytes. It precedes 65,536 logical RAM bytes (DDR and port at $0000–$0001), 1,024 colour bytes, an optional 160 × 120 RGB preview and a little-endian CRC of all preceding bytes. CRCs use CRC-16/CCITT-FALSE.

## Monkey Freeze 0.6

Open **Machine → C64 → Monkey Freeze…** in Live View. **Reset & launch** replaces the running program. Use a disposable session. Keep Live View and the network connection open. If the link is closed or the cartridge stops responding, reboot the Ultimate. The screen can change while the cartridge is mapped. Use the Live View status for the freeze indication.

1. Start **0.6 Raster test**. The cartridge installs a standalone program at $C000 and switches itself out. Check for an advancing hexadecimal **IRQ FRAME**. Press the physical freezer once, wait for **Frozen** and inspect PC, SP, A, X, Y, P, DDR and the CPU port. Click **Resume**. Check the counter advances again. A red border means the program detected a register mismatch. Repeat several times.
2. For **0.6 BASIC**, wait for READY. Enter `10 PRINT TI:GOTO 10` and then `RUN`. Freeze and resume during scrolling. BASIC and KERNAL addresses are both expected. To keep the freezer installed, load programs from BASIC without resetting the machine or replacing the cartridge.
3. **Track chips** optionally enables the existing 6510 debug stream. Use it only on a trusted network because packets can be multicast. Enable before the activity of interest. The counts show registers observed since tracking began. **Freeze diagnostics** shows the individual observations. Use **Stop tracking** when finished. Tracking is independent of the freezer link.
4. Choose **0.5 Snapshots** for file capture and restore of the controlled counter. The 0.6 tests pause and resume in place. They do not save arbitrary programs to disk.

### How 0.6 returns

The [type 1 cartridge](../crates/infra/src/ultimate/freeze/monkey-freeze-06.asm) stays in Ultimax ROM during the pause. It leaves the CPU port, zero page, screen, colour RAM, CIA ports and interrupt masks alone. The handler reads the current CPU port pins and direction register. The hardware interrupt frame already holds status and PC. The handler pushes A, X, Y, DDR, port pins, the launch identifier, a command byte and a ready marker. Live View polls the stack page and only accepts one complete record for this launch. A click on Resume rechecks it before writing $5A to the command byte.

The handler reuses the record to build a short return routine below the saved registers, releases the cartridge with $46, pulls Y, X and A, then executes RTI. **Freeze released** means the matching record disappeared after the command. Verify execution by watching the program. No return address is patched into the program.

The handler requires 22 available stack bytes including the hardware frame (pre-interrupt SP at least $15 and no other live data below it). The bytes used in that free area remain changed. A stack too close to wrap can require a reset. Do not assume compatibility with programs storing data in unused stack space, nested NMIs, unusual interrupt handling or cycle-critical code. The CPU waits while VIC-II, CIA timers and SID continue running. Debug observations do not reconstruct internal chip state or replay missed interrupts. General game compatibility remains unverified.

## Monkey Freeze 0.5

Choose **Machine → C64 → Monkey Freeze… → 0.5 Snapshots**. Check the output folder and choose **Reset & launch**. This resets the C64 and discards unsaved progress. The cartridge runs its own test counter. It cannot freeze or restore games.

1. Wait for **ARMED**, then press the physical freezer once. Allow the PC to finish saving. Note the filename and hexadecimal frame count. Click **Resume**.
2. After the counter advances, freeze again. The current state is automatically saved before **Restore…** becomes available.
3. Choose **Restore…** and select the first snapshot. The list reads the displayed Monkey Freeze directory. Copy older counter files there before opening the list. Choose **Restore snapshot** to replace the frozen state. Leave Live View open and avoid machine commands during transfer.
4. Check **Restored frame** against the first snapshot. The restored state stays paused. Click **Resume** and look for **CPU OK**, **RESUMED OK** and an advancing frame count. The restored freeze and resume counters also return to their saved values.
5. **F1** exits to BASIC. Reboot to reload the configured cartridge. An invalid file fails before the first write. If a transfer is interrupted after loading starts, the machine may contain a partial snapshot. Exit with F1 or reboot and relaunch the cartridge. The previous automatic save remains on disk.

### Restore checks

The 0.5 file uses the 0.4 layout below with version byte 5. Validation covers exact size, both CRCs, the colour mirror, saved CPU and stack frame, monitor and task bytes, guard values, backup memory and instruction boundaries. Use only trusted counter snapshots. CRCs detect accidental damage and do not authenticate files.

The receiver keeps its executable pages and per-launch identifier. Importing 0.4 updates the monitor extension and title. The PC computes the expected CRC of that adapted image. **File CRC** names the original checksum. The restored RAM checksum can differ across launches.

After checking the current session, command $40 locks local resume. The PC writes each 4 KiB block to $3000, reads it back and issues $50–$5F for the cartridge to copy it. Block 3 goes last and restores colour RAM. The cartridge reads colour back, computes the logical RAM checksum with ROM and I/O hidden, and publishes $A6. Only matching CPU state, frame, session and checksum permit $FE to unlock. Resume uses the existing $FF command and interrupt return checks.

## Monkey Freeze 0.4

In the earlier 0.4 build, choose **0.4 Memory & PC** in the Monkey Freeze dialog. Check the displayed output folder before **Reset & launch**. This resets the C64 and discards unsaved work. The PC automatically saves one file per completed transfer under **Monkey Freeze** in the enabled Live View capture folder, falling back to the user's home directory. Memory can include remnants of earlier programs. Keep these files private.

1. Wait for **ARMED** and a moving frame count. The **4447** checksum still refers to cartridge RAM. The cartridge's **LINK** test still checks its local register round trip.
2. Press the freezer button once or use USB F11. Leave the keyboard alone while the cartridge computes its full RAM checksum and Live View downloads the blocks. This can take several seconds. The PC checksum varies per capture.
3. Look for **CRC … OK** and the new file in Live View. Hover the filename for the path. **Resume** sends a command to that frozen session. Look for **RESUMED OK**, **CPU OK** and an advancing frame count. Repeat to save another file.
4. **Stop link** or closing Live View stops PC monitoring. **F3** works locally even if communication fails. **F5** repeats the local checks and republishes the frozen image, which starts a new save when the link is active. If the PC reports an error, relaunch the test for a fresh connection. **F1** exits to BASIC. Reboot to restore your configured cartridge.

### Transfer protocol

Commander patches a fresh eight-byte identifier at CRT offset $1F48 before launch. The cartridge copies it to $19F8. The PC polls $1F00 via Ultimate HTTP readmem. Byte 0 signals running ($A5), frozen ($A4) or exit ($EE). Bytes 1–8 identify the launch, 9–17 hold CPU state, 18 counts freezes, 19–21 hold the frame count and 22–23 hold the RAM CRC. Byte 24 accepts commands and byte 25 acknowledges staged blocks. The identifier guards against stale sessions. It does not secure the network.

The monitor records colour RAM in the first KiB of the otherwise zeroed $3000–$3FFF transfer window. It banks out ROM and I/O to checksum the full logical address space, then publishes the mailbox. Commander reads the original transfer window first. Commands $80–$8F except $83 stage each remaining 4 KiB block into the window. This includes RAM beneath BASIC, I/O and KERNAL. Commander checks the session and acknowledgements, verifies CRC and CPU metadata, writes a new file, syncs it and reads it back. Only then can Resume request $FF. The cartridge rebuilds its window and runs the 0.3 checks before returning to the counter.

### Diagnostic file format

Each 66,592-byte file contains a 32-byte header, 65,536 bytes of logical RAM and 1,024 colour nibbles stored one per byte. Multibyte values use little-endian order. All checksums use CRC-16/CCITT-FALSE.

| Offset | Contents |
| --- | --- |
| 0–7 | ASCII MFREEZE and version byte 4 |
| 8–16 | A, X, Y, SP, P, PC low, PC high, DDR, port |
| 17–20 | Freeze count then three-byte frame count |
| 21–24 | RAM CRC then colour CRC |
| 25–31 | Reserved, zero |

The RAM image represents the frozen monitor just before it publishes the mailbox. $0000/$0001 contain the saved 6510 DDR and port. $1F00–$1FFF is the cleared mailbox. The monitor owns low RAM, screen, stack space and transfer buffers. This is a diagnostic dump of the controlled program. It does not reconstruct arbitrary pre-interrupt memory, capture peripheral timing or support loading a saved file.

## Monkey Freeze 0.3

Open **C64 → Monkey Freeze…** or **Machine → C64 → Monkey Freeze…** in Live View. Choose **0.3 CPU capture & resume**, then **Reset & launch**. Launch resets the C64 and discards unsaved data. Use this only with the included counter program. It owns low RAM, the screen, CIA keyboard settings and a reference buffer. It does not support arbitrary programs or save states.

1. Allow a few seconds for the memory tests. Expect **ARMED**, CRC **4447** and a moving hexadecimal frame counter. Dots indicate checks that have not yet run.
2. Press the hardware freezer once. Wait for **FROZEN** before pressing a key. The counter should stop, and the register fields and interrupt source should appear. The USB F11 key on the Ultimate is an alternative. A second freezer request outside the armed test may exit to BASIC.
3. **F5** repeats the memory, code and stack checks while frozen. **F3** validates the frame and attempts an interrupt return. Wait for **RESUMED OK**, **CPU OK**, an incremented resume count and a moving frame counter. Repeat the cycle. If a check shows **BAD**, record the screen. The cartridge blocks further resume attempts.
4. **F1** exits to BASIC. Use **Reboot** to restore the configured cartridge before loading a game.

### How the checks work

The Ultimate 0.2 hardware report showed independent readbacks and marker retention with $DE00 set to $23. The [0.3 assembly](../crates/infra/src/ultimate/freeze/monkey-freeze-03.asm) uses that mapping in the [new CRT](../crates/infra/src/ultimate/freeze/monkey-freeze-03.crt). Each pass writes the entire $8000–$9FFF window before reading it back. The two address patterns form a unique byte pair per address to expose aliasing. Both passes switch through ROM bank 3 and compare all 8,192 underlying bytes with a backup at $4000. The final pattern is checked byte for byte and by CRC-16/CCITT-FALSE after freezing. LINK checks a nine-byte cartridge RAM round trip of the CPU record, restores the displaced bytes and verifies memory again.

The interrupt stubs save A, X, Y, SP, stacked P and PC, DDR and the readable $01 port pins. Pin readings cannot recover every internal port latch. This test uses SP $FF, reserves the bottom 64 stack bytes for the monitor and checks the other stack bytes outside the three interrupt slots. The test code page, frame counter, CPU record copy and live interrupt slots are checked before return. The monitor temporarily places a three-byte jump at the stacked PC in the controlled RAM program. RTI uses the actual interrupt frame. At that address the verifier records the returned state, restores the three bytes, checks registers and flags, and transfers control back to the original instruction. Success is reported only when the program advances its frame counter. These checks cover this test program and its fixed memory layout. They do not preserve arbitrary VIC, SID or CIA state.

VICE x64sc 3.9 passed five consecutive freezes and resumes. Separate deliberate changes to the stack guard, saved SP, program code and underlying RAM blocked resume. Physical Ultimate verification of 0.3 is pending.

## Phase 2 test cartridge

The [original assembly](../crates/infra/src/ultimate/freeze/monkey-freeze.asm) builds a [type 1 CRT](../crates/infra/src/ultimate/freeze/monkey-freeze.crt) without any third-party ROM. Monkey Commander embeds this file and sends it once through the existing temporary cartridge runner after confirmation. **Launching resets the C64 and discards current work.** Use a disposable session only. The physical switch and Ultimate USB F11 input share the cartridge handler. The user has confirmed both inputs on Action Replay. On the Ultimate, Monkey Freeze 0.1 reached its NMI marker three times with a passing ROM check and a failing RAM byte test. The 0.2 table is designed to isolate that difference.

1. Open **C64 → Monkey Freeze…** or **Machine → C64 → Monkey Freeze…** in Live View. Select **0.2 RAM mapping** and choose **Reset & launch**.
2. Allow several seconds for testing. ROM BANKS checks a different marker in each of four 8 KiB banks. Read the five RAM rows below. Even if a row fails, continue with the freezer test once ARMED appears.
3. Wait for **ARMED** and a moving hexadecimal frame counter. Tap the rightmost physical freezer button. Expect a green border, **FREEZE DETECTED**, an NMI or IRQ marker and freeze count 01. The frame count should hold steady.
4. Press **F3** on the C64, check that the frame counter advances again, then repeat the physical freeze. Expect count 02. USB F11 on the Ultimate is an alternative trigger.
5. **F1** enters BASIC. Use **Reboot** to reload the configured cartridge before returning to games. A normal reset may restart the temporary cartridge.

Cold start uses the CBM80 entry at $8009. The two interrupt vectors point to separate stubs in bank zero at $E100 and $E104. The stubs reinstall the test in low RAM before releasing the cartridge mapping. They overwrite the display and reset the stack. Re-arming restarts the test loop without restoring the interrupted CPU context. This test cannot capture or resume other software.

### Reading the 0.2 diagnostics

All addresses and values are hexadecimal. The first three rows test $8000 through $9FFF with $DE00 set to $20, $21 and $23. Each row stops on its first mismatch. The last two rows sample $DF40 in the $DF00 I/O window using $20 and $22. The test avoids the REU control registers. Each cell is tested separately, so passing does not establish the number of distinct RAM cells or rule out aliasing.

| Column | Meaning |
| --- | --- |
| DE / ADDR | Cartridge control value and the first failing address, or the last address checked on success. |
| 55 / AA | Actual readback after each write at ADDR. |
| CPU | Underlying C64 RAM at ADDR after both writes. 3C means the initial marker remained. AA shows write-through, which could damage a game's memory. |
| SEP | Readback after writing 3C to the underlying RAM with the cartridge hidden. AA indicates an independent value. |
| TEST | PASS requires both patterns and an independent AA readback. A pass can still show CPU write-through. |
| BK | Readback of 5A after switching to ROM bank 3 and back. |
| FR | Pending until the physical freeze, then the readback of A5 before re-running any write tests. F3 plants fresh markers. |

The five retention addresses are $8000, $8001, $8002, $DF40 and $DF41 in row order. The test puts 3C in the backing RAM to detect false passes. TEST, BK and FR are separate checks. Record the full screen after freezing, including the rightmost column. Red marks mismatches. Neither a passing row nor a retained marker authorises using that address in a game.

### Rebuild

With Kick Assembler 5.25 installed, run the following from the repository root, substituting your local JAR path. The binary includes the complete CRT container. Omit the PRG load address by keeping the -binfile switch.

```powershell
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-09.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-09.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-08.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-08.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-07.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-07.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-06.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-06.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-05.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-05.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-04.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-04.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze-03.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze-03.crt -symbolfiledir target
java -jar C:/C64/KickAssembler/KickAss.jar crates/infra/src/ultimate/freeze/monkey-freeze.asm -binfile -o crates/infra/src/ultimate/freeze/monkey-freeze.crt -symbolfiledir target
cargo test --offline --bin monkey-commander -- monkey_freeze
```

In VICE x64sc 3.9 the cartridge booted, both checks passed, and two monitor cartfreeze events reached the NMI handler with re-arming between them. Simulating the CIA keyboard input bits exercised the F3 and F1 paths through BASIC READY. Test again on the actual Ultimate before proceeding to capture.
