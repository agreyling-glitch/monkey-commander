# C64 Ultimate

Each connected pane controls one C64. Hover over its **C64** button beside Refresh to check the address. You can leave your folders open and right-click a connected shortcut under **Connections** for the same menu.

- For a live picture, open **Live View**. Its **Machine** menu brings the hardware controls into the viewer.
- For a collection of games or saved sessions, open **Game Library**. This selects the C64 you came from.
- For the current drives, cartridge and firmware, open **Information**. Reading the status leaves the running program alone.

## Identify the right machine

**Drives and peripherals** lists Drive A and B, their device numbers and mounted images. Hover over an image for its path. Check the software IEC drive’s type, partitions and last DOS status, and the emulated printer’s device number.

**Configured cartridge** is the startup choice. **Temporary cartridge** tracks the last successful launch from Monkey Commander in this session. A cartridge changed directly on the C64 may differ.

**Firmware and versions** shows the firmware, FPGA, C64 core, firmware build and REST API. Reopen Information for a fresh reading. In a file’s **C64 Ultimate…** dialog, use **Refresh status** and expand **Device details**.

## Run a program or cartridge

Save your work on the C64 first. In a local folder, an SMB share or the Ultimate’s FTP pane, right-click a file. A direct launch can replace the running program immediately.

| File | Command |
|---|---|
| PRG or PC64 P00 | Run on C64 Ultimate |
| CRT cartridge | Run Cart |
| Supported OneLoad64 BIN | Run BIN on C64 Ultimate |
| SID music | Play SID |
| Amiga tracker module | Play MOD |

A P00 wraps a PRG. Monkey Commander removes the wrapper and keeps the program’s load address. MOD playback needs firmware support.

**Run BIN** recognizes OneLoad64 Magic Desk and Hucky loaders. The ROM needs complete 8 KiB banks, up to 1 MiB. Hucky needs eight banks (64 KiB). Renaming another ROM to BIN won’t change its layout. Use a matching CRT when available.

A file in a C64 pane runs on that C64. With two devices online, open the submenu for a local file and choose the target. To review the file and drives together, choose **C64 Ultimate…** and select the machine before clicking a launch button.

If you want a permanent copy on the C64, transfer it to the SD card or a USB device with **F5**. Extract files from ordinary archives first.

## Play a SID collection

Press **F3** to read the SID’s title, credits and subtunes. A single file can hold the game’s title, level and high-score tunes. Choose **Play SID** and open the connected machine’s **C64** menu.

Use **Previous subtune** or **Next subtune** to switch songs, **Pause / resume SID** for a break and **Fast forward SID** to skip ahead. The subtune number follows launches from this app. Changes made on the C64 may leave it out of step.

If the controls are grey, start the SID through this connection. Close the device menu before changing subtunes or fast forwarding. Stepping past the last subtune returns to the first.

**User Interface Settings → Interface Type** on the Ultimate determines how pause works. **Freeze** opens the menu and pauses the machine. Resume closes the menu. **Overlay on HDMI** sends Space to the player, so the player must respond to that key.

> [!WARNING]
> **Stop SID (reset C64)** resets the machine. To silence only the PC, use **Media → Audio → Mute** in Live View.

### Song lengths and visualisers

The first SID preview or launch can fetch the High Voltage SID Collection timing database. Matching takes place on the PC. The lookup sends no filenames or tunes to HVSC. Recognized subtunes show durations, and playback uses timings rounded up to whole seconds.

Unmatched files, files larger than 1 MiB or a missing database use the firmware’s normal timing. Choose **Tools → Update HVSC song lengths** and reopen the preview or restart the SID. The last working database is available offline.

See **Live View** for stereo plots, the three voices, piano roll and SID Studio. The audio visualiser works with ordinary stereo sound. Individual voice data needs an additional register feed.

## Browse a disk without mounting it

A disk image stores the contents of a floppy in one file. You can inspect local images with the C64 switched off.

| Image | Typical drive |
|---|---|
| D64 or G64 | 1541 |
| D71 or G71 | 1571 |
| D81 or G81 | 1581 |

Use **F3** on a D64, D71 or D81 for its label, ID, DOS type, tracks, directory and free blocks when available. File sizes use disk blocks. Check the lock and unclosed flags. Control characters appear as hex values such as `[0D]`.

Press **Enter** on a D64, D71 or D81 to browse its directory in a pane. Mark entries and press **F5** to extract them to the opposite folder. **Backspace** returns to the containing folder. G-series images are for mounting. G81 needs compatible firmware.

Extract closed PRG, SEQ or USR files, or the record data of a REL file. REL side sectors hold indexes and stay in the image. Keep the whole disk for GEOS VLIR files, unclosed entries or programs that depend on track layout.

## Build a disk of your own

1. **Create a blank disk**
   In a local folder or connected Ultimate folder, choose **File → Create blank D64…**. Enter a filename such as `Practice.d64`, a label of up to 16 PETSCII characters and a two-character disk ID such as `01`.
2. **Open the new image**
   The selected 35-track disk starts with 664 blocks free. Press **Enter** to use it as your destination.
3. **Copy programs**
   Press **Tab**. Mark the PRG programs or SEQ data files in the other pane and press **F5**. Check that the destination names the D64. Inspect the resulting directory before mounting it.

Make a working copy first. Eject an image on the Ultimate before adding files. A mounted disk can still have pending writes. Only a standalone D64 accepts this import. D71, D81 and images in ZIPs support browsing and extraction.

### If Create or Copy is unavailable

Leave search results, archives and disk directories. Open a regular local folder or a volume such as `/SD` in a **C64 Ultimate** connection. At the top level of the FTP server, choose the volume first. These location rules also apply to creating Tapecart volumes.

**F5** drops the extension and converts the filename to a maximum of 16 PETSCII bytes. For example, `demo.prg` becomes `DEMO`. Two long names may become identical. Shorten the names before copying.

Matching files are skipped unless you enable **Overwrite matching files in the disk image**. Only ordinary closed, unlocked PRG and SEQ entries can be replaced. Check free blocks and directory space separately. Preserve the original if the writer reports damage.

## Make a Tapecart volume

For a set of single-file programs, choose **File → Create Tapecart volume…**. Enter a `.tcrt` filename and volume label. Open the volume in one pane, mark PRGs in the other and use **F5**. Use 1–16 printable ASCII characters for the label and for each program name before the extension.

The volume can hold up to 126 programs within its 2 MiB capacity. **F3** previews the directory. Browse the volume, right-click a PRG and choose **Run on C64 Ultimate**. Existing images need a compatible version 1 browser directory.

## Mount a disk

Mounting puts the image into a virtual drive. The C64 can then load programs or request another side. It won’t automatically run a program unless you choose a launch action.

1. **Select an image**
   Right-click the disk and choose **C64 Ultimate…**. Check the device and choose an enabled drive. Many loaders expect device 8, usually Drive A.
2. **Choose how to handle writes**
   Start with **Read-only** to protect a master disk. For saves, choose a writable copy. Check the mode even on a familiar image.
3. **Mount**
   Click **Mount disk** or **Replace disk**. Wait for the drive name and image to update. Open **C64 → Drives** to check it again later.

### Choose what survives an eject

| Mode | What happens to writes |
|---|---|
| Read-only | The drive blocks them. |
| Temporary | They stay in memory until eject or remount. |
| Read/write | They change the image on the Ultimate. |

For a local image, **Read-only** and **Temporary** send the disk directly. For **Read/write**, choose **Browse…** or edit the destination. **Copy and mount** uploads and checks a new copy, normally under `/SD/Monkey Commander/Disks`. Existing files stay intact.

Pick a permanent volume already on the C64. Keep the image extension and use a nonempty image up to 16 MiB. If uploading succeeds but mounting fails, check the reported path in the FTP pane. Mount that verified copy there to avoid creating another one.

To resume a saved game, mount the copy in the C64’s FTP pane next time. The original PC image still contains the old data. Monkey Commander remembers the last successful mode for that device address, HTTP port and image path.

## Start a program from a disk

In an **F3** disk preview, choose the drive and select a runnable PRG. Click **Mount & Run**, double-click the row or use its right-click run action. From inside a disk directory in a pane, **Run on C64 Ultimate** uses Drive A.

This replaces the mounted image with a read-only disk and resets the C64 to start that PRG. The disk remains available for further loads. Choose the loader if the disk contains several programs.

For a writable session, mount the working copy in **Read/write** mode first. At an idle BASIC prompt with device 8, type `LOAD"*",8,1`, press RETURN, wait for READY and type `RUN` for a program that starts from BASIC. **Quick Commands** includes a preset for this sequence. Follow the software’s own instructions for other loaders.

## Manage Drive A and Drive B

Open **C64 → Drives**, **Machine → Drives** in Live View or the named C64’s **Drives** command in the Windows tray. Wait for disk activity to finish before any change.

- **Eject** removes the disk. Use **Enable drive** or **Disable drive** with the drive empty.
- **Reset drive** restarts just that drive. To change **Type**, enable the drive and eject its disk. Switching models reloads the drive ROM and replaces a temporary ROM.
- The **Remount** choices reopen the image with a different write mode. They require a full image path from the Ultimate. Ejecting or remounting discards temporary writes.

A padlock shows the mode last applied in this connection. The firmware doesn’t report the current mode. **Protection unknown** can mean the disk was mounted elsewhere. Changes made to the same path outside the app may go undetected.

## Switch disks during a game

In the C64 FTP pane, right-click a file like `Demo - side 1.d64` and choose **Create disk set…**. Matching numbered sides in that folder are grouped in order. For unrelated names, mark two or more different disk images in the same pane first.

Enter a set name, use **Move up** and **Move down** to fix the order, choose Drive A or B and click **Save set**. Reopen the list under **C64 → Disk sets…**. An unrelated disk must be ejected before starting the set.

Automatic grouping needs distinct side, disk, disc or part numbers. If a folder contains two editions of disk 1, mark just the matching files by hand. Give a different order on the same drive a new set name.

### Start or join a set

- **Mount first disk** inserts disk 1. **Mount selected** inserts the highlighted side.
- **Mount & Run** also replaces the running program with the first runnable PRG on disk 1 for D64, D71 or D81.
- **Use mounted disk** joins the set at the matching side while the current program continues.

The set mounts disks read-only. Save changes before leaving a writable disk. When the game asks for the next side, choose **Next disk** or **Previous disk** on Live View’s bottom bar. Click **Disk 1 of 3** or the current position in Drives to pick a specific side.

**Alt+Right** and **Alt+Left** also work in full screen and use Drive A first if both sets are active. You can pick a side from the C64 menu, sidebar or tray. The program keeps running. Follow its prompt after the swap.

After reconnecting, controls return when the same drive reports the last confirmed image path. Reconnecting leaves the disk alone. **Forget set** removes the list and keeps the files and mounted disk.

If sets seem to disappear after an address change, check the connection. The PC uses the saved wake MAC address when it has one. Otherwise it looks up the set by host and HTTP port.

## Operate the Ultimate menu

**C64 Ultimate Menu** acts like the menu switch on the C64. Choose it again to return. **Interactive Ultimate Menu** opens a separate viewer that reads the actual menu over HTTP, even without video streaming.

![Interactive Ultimate Menu showing the network setup choices and function keys](../images/interactive-menu.png "722 1 30 720 721 | 221 54 Close the device menu to return to play. | 544 98 Search the current screen or copy it. | 469 232 The colored bar follows the C64 cursor. | 650 582 Read the current key hints below.")

**Open menu** can pause the C64. **Close menu** returns control to the C64. Closing only the viewer window leaves the device menu as it was.

The viewer draws the C64’s menu text on the PC. **Classic** uses bitmap lettering and the firmware colors. **Modern**, shown here, uses the PC theme. Resize the window to scale the grid. **Auto-show** brings the viewer forward when the device menu appears. **Refresh** reads the screen again.

Click a row to move the cursor. Double-click to activate. Scroll to step through rows and right-click to go back. For a prompt, click a choice to highlight it and press Return or double-click it to confirm.

Use the arrows, **Enter**, **Backspace** and **F1–F8** when scrolling or an unclear highlight makes clicking difficult. **Esc** sends RUN/STOP. **Ctrl+F** finds text on the visible screen. Press **Enter** to finish searching. Use **Copy screen** or **Ctrl+C** outside the search field for a text copy.

## Pause, reset or turn off the C64

- **Pause C64** stops the processor immediately. **Resume C64** restarts it. Hardware timers continue, which can affect timing-sensitive software.
- **Reset C64** stops the program and keeps the current cartridge configuration.
- **Reboot C64** stops the program and reloads the saved cartridge choice. Use it after a temporary CRT.
- **Power off C64** turns off the machine. **Wake C64** needs prior Wi-Fi discovery and a powered standby connection. See **Connections**.

Save progress and wait for disk activity and file transfers to finish. Check the machine name on the reset, reboot or power-off confirmation. If power-off gets no complete reply, check the C64 before trying again.

## Speed, video and ports

Choose **C64 → Performance**. The dial shows the configured speed. **1×** turns turbo off. A faster preset selects manual turbo. Under **Turbo control**, a register mode lets software choose its effective speed.

Leave **Badline timing** enabled for video timing compatibility. **SuperCPU detection** exposes the detection register to programs. **Restore CPU defaults** resets the displayed performance controls. Changes take effect immediately and stay out of flash unless you save the whole configuration.

**Video standard** changes the C64’s PAL or NTSC timing and can interrupt a game. Stop recording first. To change only the PC’s screen appearance use Live View’s picture controls.

**Swap joystick ports** changes routing on the C64. The PC’s controller assignments stay in place. For a game that expects port 2, check the Live View status bar before swapping. See **Live View → Set up a joystick**.

**Normal** keeps the port numbers. **Swapped** exchanges them. On machines offering **WASD Port 1** or **WASD Port 2**, the firmware routes those keys to the indicated joystick port. Return to Normal before diagnosing a mouse or a second controller.

## Set case and keyboard lighting

Open **C64 → Lighting…**. Choose the effect for **Case LEDs** and **Keyboard** separately. For a steady color, choose **Fixed Color** and select a swatch. Available modes, patterns, brightness, tints and SID sources depend on the device.

**Link zones** copies compatible edits to the other zone. **Apply** sends pending edits. **Live preview** sends edits automatically and leaves them active when you close the window. **Refresh** discards pending edits and reads both zones again.

**Lights off**, **Restore lights** and **Defaults** follow the same preview or apply choice. Defaults affects lighting alone. **Save to flash…** persists all current Ultimate settings, including changes made elsewhere.

Enter a name of up to 48 characters and choose **Save preset** to store the displayed settings on this PC. Recall them with **Load preset**. Replacing a preset changes it for every linked game. Deleting it removes its links. To link one, right-click **Play** or **Mount & run** in Game Library and choose **Lighting**. See **Game Library** for supported launch modes.

## Use the Windows tray

Right-click the Monkey Commander icon and choose a machine. For a disconnected profile, use **Connect**, **Wake & Connect** or **Edit connection…**. **Set up Wake & Connect…** helps when there’s no saved wireless MAC.

For an online C64, the menu includes disks, Quick Commands, Live View, hardware and power controls. Choose **Performance**, **Swap joystick ports** or **Video standard** to read the current choices. **Drives** brings Monkey Commander forward with that C64’s panels.

### Tray shortcuts

**Game Library → Recently played…** opens the chosen title in Game Library. **Lighting** offers saved presets and direct modes. **Audio** includes stereo, mono, muting drives and tape, real or emulated SID and mixer defaults. Lighting and mixer shortcuts change the running device without saving to flash.

Use **Ultimate Menu → Read current menu…** to inspect an already open menu. **Browse on device** can open it and pause the C64. Hovering sends no input. Choose **Select only** to move the cursor or **Activate (Return)** to enter an item. A new popup shows the result.

**Navigation** offers Back, arrows and function keys. Use **Interactive viewer…** for text entry and prompts. Dismissing the popup leaves the firmware menu open. Choose **Close device menu** to return to the C64.

## Save device settings

Open **C64 → Configuration…**. Choose **Refresh** to read the connected device. **All settings**, **Machine**, **Drives**, **Audio & SID** and **Live View** group related values. Available controls depend on the firmware.

- **Profiles → New profile** captures the current settings on this PC. Name it for the task, such as GEOS, and choose **Save profile**.
- **Backup → Save JSON…** writes a portable settings file with the model, firmware, date and optional description.
- Clear **Include Live View preferences** for a device-only backup. The optional PC settings include picture, palette, sound, controller assignments and recording options. Capture folders stay on this PC.

> [!IMPORTANT]
> Configuration backups omit network settings, credentials and SID sockets. They contain no disk data, live expansion memory or game progress.

In **Profiles**, filter by **Saved** or **Recovery**. Use a profile’s **…** menu to duplicate it, rename or edit it, export JSON or delete it. **Open JSON…** lets you import a backup as a named profile. **Profile storage** opens or copies the folder path.

Use up to 90 characters for a name and 350 for a description. Include the program, video standard and any unusual device numbers. Configuration JSON has a 2 MiB limit. Check **Firmware → Device details** for the excluded categories on your machine.

### Restore selected settings

1. **Compare**
   Choose **Restore** to open a JSON file for comparison, or **Compare** beside a saved profile. You can also use **Compare with**. Check the model, firmware and **Current** and **Saved** columns.
2. **Choose the changes**
   Search by setting or enable **Differences only**. Select individual values or compatible groups. **Select all** includes compatible differences across categories. **Clear** removes the selection.
3. **Review**
   Eject disks before changing drive settings. Check the **Review** count, including selections hidden by filters. Choose **Apply selected** to make the changes.

Monkey Commander skips unsupported values, saves a recovery profile before writing and checks the result. Some settings can interrupt playback or require a reboot. Device changes are temporary. If a write fails, refresh and compare with the recovery copy before retrying.

### Flash tools

**Save to flash** replaces the entire startup configuration with current device settings. This includes changes outside the selected profile. **Reload from flash** discards unsaved settings. **Factory defaults** resets settings in memory until you choose to save them.

These actions can affect network access. Keep a record of your network settings and access to the physical C64. A recovery profile cannot recreate excluded settings or the previous flash contents.

## Prepare a firmware update

Open **C64 → Configuration… → Firmware**. This updates the C64 separately from **Help → Check for updates**, which checks the Windows app.

1. **Read the release notes**
   Use **Check for updates**. Compare **Installed** and **Latest release**. Review **What’s new** and **Changelog**. If a check fails, **Last known** is an earlier result. **Check every 24 hours** enables periodic checks while Configuration is open.
2. **Take a fresh backup**
   Choose **Save pre-upgrade profile**. Decide whether to include Live View preferences. Keep a separate record of network settings.
3. **Download and transfer**
   If an update is available, choose **Download firmware** and a PC folder. When the app can identify the right file, select **Transfer to Ultimate…**, check the device and choose **Copy file**.

Wait for a verified path under `/SD/Firmware`. The transfer keeps existing files. If the package can’t be matched to your installed version, use the official release instructions. **Installation is a separate step on the C64.** Follow Commodore’s instructions for your model and leave power connected throughout the update.

The download is a ZIP of up to 32 MiB. Monkey Commander can reuse an identical local file. Choose another folder if a different ZIP already has the same name. Transfer checks the machine and installed firmware again and takes the selected image from the original download. Editing the saved ZIP has no effect on the transfer.

### Compare after upgrading

Reconnect and choose **Firmware → Compare previous settings**. Monkey Commander keeps the latest successful configuration scan and one previous firmware snapshot. It identifies the device by unique ID when available, otherwise by model and HTTP address. A changed address can start a new history.

Look for new, missing and changed settings. **Review a migrated copy** can match compatible names that changed spacing, punctuation or capitalization. Check the proposed matches and use **Review** before applying anything. Keep the original backup.

## Configure REU or GeoRAM

An REU adds expansion RAM. GeoRAM gives compatible software access through a banked memory window. A GEOS RAM disk is one use. Both modes share the same underlying storage. Switching modes won’t create a spare copy.

Open **C64 → REU…**. Pick **Disabled**, **REU** or **GeoRAM** and the memory size supported by your firmware. **Command Interface** allows C64 programs to issue Ultimate commands. Enable it only when needed.

**Preload** selects an image for startup. Enter a path on the Ultimate such as `/SD/GEOS.reu` or use **Browse…** and choose the offset. The startup browser looks for `.reu` even in GeoRAM mode. Use **Load GeoRAM image…** for an immediate transfer of a `.georam` file.

Save work before changing modes or size. **Apply** reviews the settings, saves a recovery profile and verifies the change. **Refresh** discards pending edits. Resolve pending edits before starting a transfer. **Save to flash…** saves the whole device configuration.

## Back up expansion memory

> [!WARNING]
> The C64 keeps running during transfers. Wait until your game or GEOS has stopped using the memory. A changing RAM disk can produce an inconsistent backup. Loading or clearing can destroy its contents.

On Windows, export needs FTP and **Telnet Remote Menu Service**, the F1 action menu layout, a remote browser that opens without a password prompt and space in `/Temp` for the full configured size. Use these services on a trusted LAN. A password prompt prevents automated export.

Choose **Save image…** for a raw `.reu` or **Save GeoRAM image…** for a raw `.georam` file. Pick a PC or SMB location. With expansion disabled, either captures the same storage and leaves expansion off.

The firmware may use a temporary `.reu` name for both formats. The app checks the size and download before publishing the file and removing its temporary copy. An expansion image contains memory bytes only. For a resumable game, see **Freeze a game**.

### Load, clear and recover

Loading, clearing and restoring also require **Ultimate DMA Service**. Confirm the selected machine, mode, capacity and filename. A cartridge can take precedence over GeoRAM even if the transfer succeeds.

Use **Load image…** or **Load GeoRAM image…**. Choose **PC or SMB share…**, **Ultimate storage…** or **Saved backups…**. Pick the matching format. An image must be nonempty and fit in the configured memory.

**Back up, load and verify** saves the entire previous contents before writing at offset zero. A short image leaves the remaining bytes unchanged. Verification reads back the whole expansion. The preload offset, mode and cartridge stay as they were.

**Clear memory…** or **Clear GeoRAM…** writes zeros across the entire capacity after backup. When disabled, select the recovery file format. **Back up, clear and verify** clears the shared storage for both modes.

Use **Cancel transfer** to stop and wait for cleanup. A failed verification or an interrupted write can leave memory changed. Check **Transfer diagnostics** and the reported temporary path. Once safe, use **Restore backup…** for a matching full backup or reopen it through **Saved backups…**.

Recovery images are kept under `%APPDATA%\Monkey Commander\REU backups`. Check the machine and capacity before choosing **Back up, restore and verify**. Keep the original backup until you have checked the result on the C64.
