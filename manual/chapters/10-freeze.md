# Freeze a game

Use **Game Library → Saved Games** to save progress you can return to. A screenshot or instant replay records what you saw. A game save can run on the C64 again. Pick a method **before starting play**.

- **Monkey Freeze** gives compatible local PRGs nine slots, quick saves and history in Live View. Mounted disks support capture only.
- **Native checkpoints** support specific PAL OneLoad64 editions of Wizball and Frogger, including some expansion memory configurations.
- **Action Replay Professional v5** uses your own freezer cartridge or CRT to back up suitable PAL games.

> [!WARNING]

To protect the files on an SD card or USB drive before a session, see [Back up selected folders](#chapter-04). A folder backup alone cannot restore a game running in C64 memory.
> Starting a freezer cartridge or loading a save can reset the C64 and discard progress. Check the device name, game version and time before confirming. Only open trusted saves. They can contain executable code and data from C64 memory.

## Start with Monkey Freeze

1. **Prepare the stream**
   Connect the Ultimate over Ethernet. On the Ultimate, set **Data Streams → Debug Stream Mode → 6510 Only**. Use a trusted LAN because CPU activity may be multicast. Check the streaming and firewall steps in **Getting started**.
2. **Choose a version**
   In **Game Library**, select a local, single-load PRG in **Version**. Leave **Launch with Monkey Freeze** checked. Hover over a disabled checkbox for the reason. For OneLoad64, try the crunched PRG.
3. **Start the game**
   Click **Play**, review the filename and target, then choose **Start & play**. Live View waits for a debug packet before resetting the machine and starting the temporary freezer cartridge. Keep the window open through every transfer.

If the launch stalls at **Waiting for 6510 packets…**, check the debug mode and inbound firewall rule. A working picture alone does not confirm that debug packets are arriving. Clear **Launch with Monkey Freeze** to use a regular launch instead.

### Check compatibility

Look at the compatibility label beside the version. Green marks a successful hardware test, blue a VICE emulator test, orange an experimental version, grey an untested one and red an unsupported one. Test an early save before relying on it. Timing, sound or a later level may behave differently.

Under **Saved Games → Advanced → My Ultimate restore test**, choose **Works** or **Failed** to record your result for this version. **Clear** restores the original assessment.

## Make your first save

![Tracking and the first saved slot in Monkey Freeze](../images/live-screen.png "1164 814 64 350 436 | 1111 176 Confirm the game and version. | 886 261 Check for active tracking. | 1087 423 Inspect the slot picture and timestamp. | 1112 472 Load or replace just this slot.")

Play to a stable point after loading. In the Live View **Monkey Freeze** panel, select **Save to empty Slot** or **Save** beside an existing slot. Use **Cancel** to clear a pending save.

Press the **physical freezer button** once, or press **F11 on a USB keyboard plugged into the Ultimate**. F11 on your PC toggles full screen. The app checks the pause and the slot, captures memory and verifies the file. Live View mutes during the pause.

The game resumes automatically after a successful save by default. If you turned this off, choose **Resume**. Verify that your new screenshot and timestamp appear. The pencil renames a slot. Click a thumbnail to enlarge it, or the slot name to inspect details.

### Choose a slot while paused

You can also freeze first, then choose a slot. The panel reopens even if collapsed. Use **Side panel** for a vertical list or **Overlay** for large cards. These controls apply to Monkey Freeze PRGs while paused.

| Key or Windows controller | Action |
| --- | --- |
| 1–9, arrows or D-pad | Select a slot |
| Enter or A | Save to an empty slot or load an occupied one |
| Controller X or Y | Save or load the selected slot |
| F5 or F9 | Quick save or quick load |
| Esc or B | Back out of a prompt or resume |

Quick saves have their own history, separate from slot 9. **Manage saves** lets you browse while paused. **Resume & exit to library** resumes the C64 and ends the link.

## Load a Monkey Freeze snapshot

From **Continue playing**, select the latest eligible save for a title. For a specific save, choose **Saved Games → Load…** or **Load** beside a slot in Live View. Confirm the timestamp and choose **Load & play**. Some compatible snapshots can start without the original PRG.

During play, click **Quick load** for the latest quick save. To use **F9**, first release PC keyboard capture with **Esc**. Otherwise F9 sends RUN/STOP to the C64.

If the save reports **live load only**, start the original PRG through Monkey Freeze and use **Live restore with backup**. Some games need a timer value from the running program. For a file change warning, refresh **Saved Games** and review the selection again.

> [!WARNING]
> A normal load restarts the C64 directly from the snapshot. It makes no backup and needs no freezer press. Save current progress first, or use a live restore with backup.

On the review screen, **Space** enlarges the preview. **F2** opens **Advanced options** with the path, folder and hardware details. **Enter** confirms. **Esc** goes back. On a Windows XInput controller the corresponding buttons are **X**, **Y**, **A** and **B**.

**Don’t ask again this session** skips later load confirmations until Live View closes. To restore prompts sooner, open the panel’s settings cog and enable **Confirm before restarting to load**.

### Live restore with backup

For a save from the exact running PRG version, open the settings cog and enable **Live restore with backup**. This replaces the paused game. To retain a recovery copy, enable **Keep live restore backups** in Library settings before starting the session.

1. **Select the save**
   Choose **Load**. If the game is running, press the physical freezer or the Ultimate’s USB F11 when prompted.
2. **Review the pause**
   Choose **Load & resume**, or **Load game** if automatic resume is off. With **Review verified plan before loading** enabled, use **Check load** and approve the slot separately.
3. **Wait for verification**
   Monkey Commander verifies a backup before replacing memory and checks the restored bytes. Wait for completion before resuming or touching the controls.

Click the tracking status to inspect compatibility, hardware observations and paused CPU registers. A tilde marks an inferred value and a dash marks an unknown one. **Include inferred SID writes** is experimental and may affect the restored sound.

If a pause fails checks and **Resume** is available, try again during stable gameplay. If a transfer fails after memory replacement begins, keep the reported backup. Restart the same PRG with Monkey Freeze and review the live backup in **Save history**. Recovery depends on the same compatibility checks. **Reboot C64** reloads the configured cartridge and loses unsaved work.

## Keep or recover older saves

Open **Saved Games → Save history**. Filter by game and version, then check each screenshot and timestamp. Choose **Load…** to use an older snapshot. **Copy to slot** or **Make current quick save** creates a new current version from it.

Use **Export…** to keep a separate `.mfreeze` file. Use **Import snapshot…** to bring a trusted PRG snapshot back. In **All games**, check **Unlinked** if the original program has moved. Deleting one snapshot can make an earlier version current.

### Set defaults for future sessions

Open **Game Library → Manage → Library settings… → Monkey Freeze**. Choose whether to remember each version’s launch preference, show technical information and confirm resets. Automatic resume after saving and after live restore have separate switches. The Live View cog changes the current session.

Under **Advanced settings → Monkey Freeze · Save history**, set **Previous saves per slot** from 0 to 20. The default is 3. Zero keeps just the current save. New sessions apply the limit after a verified save in that slot. Imports and copies can also trim history.

**Keep live restore backups** retains at least one backup per slot when enabled. With retention off, the verified backup is temporary and is removed after successful restoration.

To free space now, filter **Save history** and use **Clear save history…**. Review the files before confirming. This permanently deletes the listed older versions and live backups. Current slots, current quick saves and native and Action Replay checkpoints stay in place.

### Where snapshots live

Look under **Monkey Freeze → Games** in the enabled capture folder, or in your home folder by default. The library also searches the original home location. Back up these folders before moving PCs. Exported snapshots leave local slot names and hardware ratings behind.

### Try another PRG or a mounted disk

Choose **Saved Games → Advanced → Other PRG or mounted disk…**. For **PRG**, use **Choose PRG…**. Pick a single-load BASIC program starting at $0801 and ending before $CFF0. Try **Use crunched copy** when offered.

For **Mounted disk**, mount the disk first. **Reset & launch** resets the C64. At `READY.`, wait for tracking. For a standard game on device 8, type `LOAD"*",8,1`, press Return, wait for loading to finish and enter `RUN`.

Disk snapshots capture memory only. They omit drive state and disk contents. You can save them for inspection, but Monkey Freeze cannot restore them. The library’s snapshot browser lists PRG captures.

## Native checkpoints

For PAL OneLoad64 **Wizball** use the CRT. For **Frogger**, choose the CRT, crunched PRG or uncrunched PRG. Frogger support is experimental. Choose the correct version in the library and clear **Launch with Monkey Freeze** for a regular PRG launch.

Start a round with **Play**. Choose a speed in Frogger. Close the Ultimate menu and open **Saved Games → Advanced → Check compatibility**. This inspects the running game without writing to C64 memory. If the game is still starting or the stack check fails, let it advance and retry.

Enter an optional name and select **Save state**. A blank name uses the date and time. Keep Live View streaming for a thumbnail. Choose **Load** beside a checkpoint to restore it on the matching PAL machine.

With expansion memory disabled, native saves are standalone CRTs. Use **Export…** and then **Run Cart** to start one outside the library. **Import save…** accepts matching CRT and native expansion files. A missing preview does not prevent loading.

### Include REU or GeoRAM

Expansion checkpoints are experimental. Use the original OneLoad64 v5 releases. Start from idle PAL BASIC with no cartridge active, the desired expansion enabled, REU preload off and the command interface disabled. Capture needs **Telnet Remote Menu Service** and **FTP File Service**. Loading also needs **Ultimate DMA Service**.

With an expansion active, compatible CRTs start directly in RAM. Native saves include the active expansion as `.mcreu` or `.mcgeo`. Restore with the same type and size. Ordinary CRT and Action Replay checkpoints omit expansion memory.

> [!WARNING]
> Loading an expansion save replaces the entire expansion. Start from idle cartridge-free PAL BASIC or a supported round of the same game. A running round will be reset. Keep the raw backup in the **REU backups** folder in your Monkey Commander profile.

**Cancel transfer** stops at a safe boundary. A reset and bytes already transferred cannot be undone. If interrupted, open **C64 → REU…**, choose **Load image…** or **Load GeoRAM image…**, then **Saved backups…** and select the reported file. See [Restore a recovery image](#chapter-04). The final handoff to the game cannot be cancelled.

If GeoRAM capture stops because its visible page changed or cannot be identified, wait for a quieter point in the game. If Wizball stalls after loading, stop other tools that repeatedly read C64 memory. Return to idle cartridge-free PAL BASIC and retry the same checkpoint.

## Action Replay Professional v5

For an experimental PAL backup, connect with FTP access and leave **Drive A** empty as a 1541 on device 8. Eject any disk yourself after drive activity stops. Pick a single-load BASIC PRG starting at $0801 and ending below $A000.

In **Saved Games → Advanced → Capture options**, expand **Launch with a local Action Replay CRT**. Use **Choose cartridge…** to select your own v5 CRT. After the file and program pass their checks, choose **Play with Action Replay**. This replaces the running program. You can also manage the CRT under **Library settings → Advanced settings**.

### Link a game already running

Select the exact PRG or disk version in Game Library. In **Saved Games → Advanced**, choose **Refresh** to check for Action Replay. If detection is uncertain, press the physical freezer and leave the full v5 freezer menu open. Choose **Link running game**. This links the session without restarting. **Unlink game** before switching games outside Monkey Commander.

Disk backups omit disk contents and drive state. Keep the original disk available. Multi-load games may fail to resume.

### Capture and restore

1. **Request a checkpoint**
   Under **Saved Games → Advanced**, enter an optional name and click **Save state**. Press the physical freezer within 90 seconds when prompted. Leave an already open freezer menu alone. **Cancel wait** stops the wait before detection.
2. **Wait for the disk backup**
   Leave the controls alone. The app prepares a temporary D64, requests a standard backup, verifies it, cleans up and asks the cartridge to restart the game. Allow several minutes. On failure, check the reported disk under `/Temp` before ejecting it.
3. **Resume**
   Choose **Load** for the matching checkpoint. A single-part save exports as a standalone PRG. Start a new Action Replay session to capture again.

**Action Replay · D64 (2 parts)** keeps `MCSAVE` and `1MCSAVE` together. Export the entire disk. To import, choose **Saved Games → Advanced → Import two-part D64…** and select a trusted 35-track D64 containing just those files. A PAL restore resets the C64 and loads both parts automatically.

## Quick saves for linked checkpoints

After launching, linking or restoring a native or Action Replay game, use **Capture → Quick save** in that Ultimate’s Live View. **Saved Games → Advanced → Freeze active session** offers the same request. Blue means ready, grey means unavailable or busy, and orange means waiting for the physical freezer. Use **Cancel freeze** to stop waiting.

Choose **Quick load** twice within five seconds to replace current progress with the latest quick save for that version. Enable **Use F6 / F8 for save states** to use **F6** for save and **F8** twice for load. Leave it off to pass those function keys to the C64.

Find these checkpoints under **Monkey Commander → Game saves** in roaming app data. They’re associated with the game path or Assembly64 release and file ID. **Rename** changes the display name. **Delete…** removes the library copy and preview after confirmation. Export anything you want to keep first.

## Developer tools

In **Manage → Library settings…**, enable **Developer tools** for optional tests. Normal Monkey Freeze play already starts its own tracking.

Choose **Freeze diagnostics…** and **Scan 5 seconds** during play with **6510 Only** active. This observes the CPU while the game runs. For activity from startup, right-click **Play** or **Mount & run** and choose **Play with hardware tracking**, or click **Start tracking** before a manual launch.

**Overview** summarizes the scan. **Memory** maps CPU reads and writes by page. **Interrupts** shows timing and stack use. **Banking** reports observed bus activity. **Registers** lists recent chip writes. **Readiness** suggests possible memory ranges and an interrupt strategy.

Move to another scene in the same game and click **Validate** for a second scan. Quiet pages may still be in use. A packet gap limits the results. Restart tracking for a fresh history. **Copy report** includes all tabs. Scanning neither creates a save nor enables unsupported restores.

Closing diagnostics cancels a scan. Continuous tracking runs until **Stop tracking** or Live View closes. **Compatibility reports…** opens saved reports for offline review. A new tracking session clears the previous tracking history, so copy any report you need first.

### Test cartridges

**Developer tools → Test cartridges…** checks individual freezer functions. Each **Reset & launch** replaces the running program with a temporary cartridge. Save your work first. Keep Live View open and use a disposable session. Use **Reboot C64** afterwards to reload the configured cartridge.

**0.2 RAM mapping** checks memory across a bank switch and a freeze. Wait for ARMED, press the physical freezer once and read the table after FREEZE DETECTED. Look for BK = 5A and FR = A5. Press F3 to repeat or F1 for BASIC.

**0.3 CPU capture & resume** tests a return to the running program. Freeze at ARMED. At FROZEN, press F3. Look for RESUMED OK and a moving frame counter. A failed check blocks resume. F5 rechecks while frozen and F1 exits to BASIC.

**0.5 Snapshots** saves and verifies 64 KiB of RAM and 1 KiB of colour RAM when you freeze at ARMED. Wait for the checksum result. Choose **Restore…** for a previous counter snapshot or **Resume** to continue. The dialog shows where the `.mfreeze` files go.

**0.8 BASIC** lets you check that a running counter resumes from a saved value. At READY, type the line shown in the dialog and enter `RUN`. Freeze, save a slot and resume. Let the count advance, freeze again and load the slot. Check the count on resume.

**0.8 Raster test** adds changing colours and a quiet SID tone. Save while paused, resume until the colour changes, then freeze and reload the slot. Check the original colour and IRQ FRAME before resuming.

Both 0.8 tests need 24 free stack bytes. **Track chips** adds observed register writes. Unknown settings are skipped. Review the filename before **Restore snapshot** and resume manually. A successful test checks one function under controlled conditions. Test a real game separately.
