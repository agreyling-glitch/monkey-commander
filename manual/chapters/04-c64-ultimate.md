# C64 Ultimate

Each connected pane controls one C64. Hover over its **C64** button beside Refresh to check the address. You can leave your folders open and right-click a connected shortcut under **Connections** for the same menu.

- For a live picture, open **Live View**. Its **Machine** menu brings the hardware controls into the viewer.
- For a collection of games or saved sessions, open **Game Library**. This selects the C64 you came from.
- For the current drives, cartridge and firmware, open **Information**. Reading the status leaves the running program alone.
- To find a program inside a disk, open an SD or USB folder and choose **Tools → Disk tools → Search inside disks**. Connect both Ultimates and choose **All connected Ultimates** under **Source** to search both. You can keep Safe Mode on.
- To keep dated copies of saves and disk images, choose **Back up to PC…**. Recover individual files with **Restore from PC…**.

## Identify the right machine

Open **C64 → Information → Capabilities** and select the Ultimate on the left. Check its name, address, identity and active network route. Expand a row to see what Monkey Commander observed.

- **Available** means the application has evidence for that feature on this login. An FTP listing confirms browsing. A drive reply confirms status access. Neither grants write permission.
- **Unavailable** means a known requirement is missing. For example, Wi-Fi can carry file transfers even when there is no verified Ethernet route for Live View.
- **Untested** means the app lacks evidence. A timeout or incomplete configuration reply cannot establish that a feature is missing. Use **Refresh status** to read the device, drive and configuration information again.

Refresh never starts a stream, sends controller input, reads C64 memory, mounts a disk or resets the C64. Video, input and memory access are confirmed through ordinary use. A fresh login starts with fresh observations. **Last seen** identifies earlier results kept in memory while offline. See [Work offline with all Ultimates](#chapter-03).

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

Press **F3** to inspect a SID file. A single file can hold a game’s title, level and high-score tunes. To play one, right-click it, choose **Play SID**, check the machine and subtune, then confirm **Play on**. Starting a SID interrupts the program currently running on that machine.

### Prepare music without interrupting a game

Use **Add music** to choose files, **SID queue** to arrange them and **Playlists** to reuse a saved list. The highlighted name shows which view is open.

1. Connect your Ultimate and open **Tools → SID player**. Select the playback device in the left column. Each verified Ultimate has its own queue. Switching devices only changes which queue you control.
2. Choose **Add music**. **File pane** lists SID files in the two open folders. **Game Library** lists catalogued files on the PC and the selected Ultimate. **This PC → Browse** lets you choose another file. You can also right-click a SID in a pane and choose **Add to SID queue**. With multiple connected machines, select the destination for a PC file.
3. Check the title, artist, SID model, clock and subtune. **Add to SID queue** keeps the current program running. **Play now** opens a review. Confirm only when you are ready to interrupt the displayed machine.
4. In **SID queue**, select a row. Use the arrows to reorder it or the bin to remove it from the queue. Play a different file before removing the current one. **Previous file** and **Next file** move between queue entries. **Subtune** selects a song within one file. Changing the playing subtune opens a restart review.

For example, start music on Brown Bread Bin, switch the controls to Goldie and prepare its queue while a game runs. Closing the player leaves the C64 running. Reopen **Tools → SID player** to return to the queues during this session.

![SID queue showing Night Shift, the current subtune and the next files](../images/sid-queue.jpg "735 0 0 735 530 | 397 151 Change files with Previous file or Next file. | 658 150 Switch subtunes within this file. | 272 319 Follow the highlighted file in the queue.")

**Playlists** live on this PC. Choose **Save playlist**, enter a new name and save before exiting Monkey Commander. The list stores the order, locations, device identity for Ultimate files and subtune numbers. It contains no music or login details. To reuse it, choose a playlist and **Append to queue**. Monkey Commander checks all entries before adding any. If a source is missing, reconnect the original machine or restore the file at its saved location. Reopening a list alone does not read the referenced files or start playback.

**Playback safeguards.** The queue checks the device identity, device lock, Safe Mode and source again before sending the reviewed bytes. A changed file must be added again. An unreadable header, oversized file (over 1 MiB), unavailable subtune or rejected launch leaves the queue position unchanged. Read only blocks queue playback and saving a playlist. A device lock blocks queue playback on that machine. Protect Ultimate permits playback from memory without writing to device storage.

### Follow playback in Live View or the tray

Choose **Live View** in the player. **Open Live View** starts or focuses the selected Ultimate’s viewer. **Now playing** expands or hides the controls below the picture. Use **Previous** or **Next** for files and **Subtune** for a song within the current file. **Open SID queue** returns to that machine’s list. Review the machine and file in Monkey Commander before confirming a change.

In the SID player, open **Quick controls** on Linux or **Tray controls** on Windows. Changing **Playback device** leaves both machines running. **Start queue** opens a review for the first file.

On Windows you can also right-click the Monkey Commander tray icon, choose the Ultimate if more than one is listed, then choose **SID controls…**. The compact panel opens in the main window.

### Advance at a known song length

Manual advance is the default. To play a sequence, queue at least two files and start the first one manually. Choose **Timing settings** or **Auto-advance**, check the next file and enable **Advance automatically at the HVSC length**. This authorizes subsequent files in that queue without another prompt.

The timer continues while Monkey Commander is running, even with the player closed. You can minimise the app or hide it in the Windows tray. Turning off auto-advance leaves the tune playing. Exiting the app cancels all timers.

The PC estimates elapsed time from the acknowledged launch. The Ultimate does not report the actual position. A tune can still be playing at the recorded length. Turn the timer off before using another controller or starting a different program directly on the C64. Monkey Commander cannot detect every external change.

The timer stops at the last file or on a subtune without a matching length. A dash indicates an unknown length. Editing the queue, changing playback manually, losing the connection or changing protection also stops timing. If a check or launch fails, inspect **Auto-advance**, correct the problem and start playback manually. The player never loops, retries a failed launch or resets the machine automatically.

### Existing C64 playback controls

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

Press **F3** on an image in a connected Ultimate pane and choose **Check disk**, **Compare with other pane**, **BASIC & hex** or **Save listing**. Disk tools read a snapshot and leave both drives alone. You can compare standard 35-track D64s from two Ultimates or an Ultimate and your PC. Reopen the image after changing it elsewhere. **Search inside disks** can search both connected Ultimates directly.

To reorganize a disk, use **F5** to copy the image to an ordinary PC folder, then select that local file and choose **F3 → Edit a copy…**. The editor only saves a new, verified local D64. It never writes back to the Ultimate, mounts a disk or resets the C64. See **File management → Edit a D64 working copy**.

A disk image stores the contents of a floppy in one file. You can inspect local images with the C64 switched off.

| Image | Typical drive |
|---|---|
| D64 or G64 | 1541 |
| D71 or G71 | 1571 |
| D81 or G81 | 1581 |

Use **F3** on a D64, D71 or D81 for its label, ID, DOS type, tracks, directory and free blocks when available. File sizes use disk blocks. Check the lock and unclosed flags. Control characters appear as hex values such as `[0D]`.

In Disk tools, **Show in folder** takes you to the image on the source Ultimate. **Open in new tab** selects the image in a separate tab and keeps your search or directory open. Choose **Close** or press **Esc** when you want to use that tab. **Copy path** copies the full FTP address. Press **Alt+F7** and choose **Back to disk search** after visiting the folder to return to the same match. If the original connection changed, reconnect and scan again.

Press **Enter** on a D64, D71 or D81 to browse its directory in a pane. Mark entries and press **F5** to extract them to the opposite folder. **Backspace** returns to the containing folder. G-series images are for mounting. G81 needs compatible firmware.

Extract closed PRG, SEQ or USR files, or the record data of a REL file. REL side sectors hold indexes and stay in the image. Keep the whole disk for GEOS VLIR files, unclosed entries or programs that depend on track layout.

## Build a disk of your own

1. **Create a blank disk**
   On the PC choose **File → Create blank disk… → D64**. Enter `Practice`, a label of up to 16 PETSCII characters and a disk ID such as `01`. Choose **Create & verify**, then close the dialog. In a connected Ultimate folder the separate **File → Create blank D64…** command creates `Practice.d64` directly on the device when protection permits.
2. **Open the new image**
   The selected 35-track disk starts with 664 blocks free. Press **Enter** to use it as your destination.
3. **Copy programs**
   Press **Tab**. Mark the PRG programs or SEQ data files in the other pane and press **F5**. Check that the destination names the D64. Inspect the resulting directory before mounting it.

Make a working copy first. Eject an image on the Ultimate before adding files. A mounted disk can still have pending writes. Only a standalone D64 accepts this import. D71, D81 and images in ZIPs support browsing and extraction.

For scratched-file recovery, copy a standard D64 to the PC with **F5**, then choose **F3 → Recover files…** on the local image. For blank D71 and D81 images use **Create blank disk…** on the PC. You can transfer a verified image separately with **F5**. Neither operation writes to the Ultimate, mounts a disk or resets the machine.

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

### Recent mounts

Open **C64 → Drives** in a connected pane or **Machine → Drives** in Live View. Windows also offers tray controls for your Ultimate. Select a disk under **Recent mounts** for Drive A or B. Recent disks always open read-only. First save and eject a disk that is writable, temporary or of unknown status.

Monkey Commander keeps up to ten local and on-device image paths for each drive on each verified Ultimate. Mount a disk in Drive A on Ethernet and reconnect over Wi-Fi. You’ll find it in Drive A’s list on the same machine. Drive B and your other C64 have their own lists. One-off memory uploads are excluded.

Open the shield, click the machine name under **Device locks** and choose **Recent mounts**. On Linux, choose Drive A or B in the submenu. On Windows, select the machine and drive in **Drives**. Hover over a name to see its path. Choose **Clear this drive’s history** to forget that list on both routes without deleting any files.

Recent mounts are hidden while the ID is unavailable, another machine answers or an older address lock needs review. [Check a device or link an older lock](#chapter-02) first. Older address-based lists remain separate on this PC. Mount a trusted image again to add it to the verified device’s history.

### Choose what survives an eject

| Mode | What happens to writes |
|---|---|
| Read-only | The drive blocks them. |
| Temporary | They stay in memory until eject or remount. |
| Read/write | They change the image on the Ultimate. |

For a local image, **Read-only** and **Temporary** send the disk directly. For **Read/write**, choose **Browse…** or edit the destination. **Copy and mount** uploads and checks a new copy, normally under `/SD/Monkey Commander/Disks`. Existing files stay intact.

Pick a permanent volume already on the C64. Keep the image extension and use a nonempty image up to 16 MiB. If uploading succeeds but mounting fails, check the reported path in the FTP pane. Mount that verified copy there to avoid creating another one.

To resume a saved game, mount the copy in the C64’s FTP pane next time. The original PC image still contains the old data. Monkey Commander remembers the last successful mode for that device address, HTTP port and image path.

### Save a game without changing the master

Suppose you keep `Adventure.d64` on your PC and want to save progress on the Ultimate.

1. **Protect the master**
   Open the shield and choose **Protect originals**. Check that the target Ultimate says **Follow mode**. In **Permissions**, **Copy only** means you can mount a new working copy for writing.
2. **Make a working disk**
   Right-click the local image and choose **C64 Ultimate…**. Select the drive and **Read/write**. Choose a new destination such as `/SD/Monkey Commander/Disks/Adventure-play.d64` and select **Copy and mount**. Wait for the upload and verification to finish.
3. **Save to the copy**
   Start the game from that mounted disk. Use the game’s save command and wait for disk activity to stop before ejecting. The saved progress is on the Ultimate.

To load the save later, open the working copy on the Ultimate. [Recent mounts](#chapter-04) always opens disks read-only. To keep writing to the same copy, check its path carefully, choose **Normal** with that Ultimate unlocked and mount the copy **Read/write**. Restore your preferred [Safe Mode](#chapter-02) after ejecting it.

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

Already have a grouped edition on the connected Ultimate? In **Game Library**, choose **Use as disk set**. You can start on any side, join a disk already in the drive or choose a program to run. See [Change disks during play](#chapter-06).

In the C64 FTP pane, right-click a file like `Demo - side 1.d64` and choose **Create disk set…**. Matching numbered sides in that folder are grouped in order. For unrelated names, mark two or more different disk images in the same pane first.

Both routes open **Use as disk set**. Check the Ultimate and choose Drive A or B. Use the arrows beside a disk to change the order, or choose **Original order** to undo the moves. Select the side you want to start on. **Locate…** lets you replace a missing side on the same Ultimate.

From the file pane you can give the set a name and click **Save set** before mounting anything. Reopen it under **C64 → Disk sets… → Saved disk sets**. If the drive contains an unrelated image, eject it before starting the set.

Automatic grouping needs distinct side, disk, disc or part numbers. If a folder contains two editions of disk 1, mark just the matching files by hand. Give a different order on the same drive a new set name.

### Start or join a set

![Choosing the first of three disks from the file pane](../images/disk-order.jpg "706 0 0 706 409 | 58 86 Choose the side to insert first. | 455 299 Check the read-only mount summary. | 590 351 Start set inserts the disk without running a program.")

- **Start set** mounts the highlighted side read-only and leaves the running program alone. When another side is selected in the file pane, **Mount first disk** is a shortcut to disk 1.
- **Mount & run…** opens **Play on**. Choose the starting disk and a readable PRG on a D64, D71 or D81. Blank names appear as **(unnamed)**. Check the PRG number to tell them apart. Only **Reset & run** replaces the running program. **Mount only** and **Back to disk order** never reset the C64.
- **Join current** uses a matching mounted side without remounting it. In the file pane, check the reported disk number and save any changes before swapping. The library requires a known read-only mount.

The set mounts disks read-only. Save changes before leaving a writable disk. When the game asks for the next side, choose **Next disk** or **Previous disk** on Live View’s bottom bar. Click **Disk 1 of 3** or the current position in Drives to pick a specific side.

**Alt+Right** and **Alt+Left** also work in full screen and use Drive A first if both sets are active. You can pick a side from the C64 menu, sidebar or Windows tray. The program keeps running. Follow its prompt after the swap.

Sets started or joined from Game Library also appear in **C64 → Disk sets…**. If you already saved a different order under that name on the same drive, the library adds a number to the new name. Mounting a single disk from the library ends the active set on that drive and keeps the saved list.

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

**Lights off** switches off both effects and disables **Auto SID** where supported, so music cannot turn the lights back on. **Restore lights** brings back the previous effect and Auto SID settings for each zone. Choosing **Off** in a zone's effect list also disables Auto SID for that zone. These controls and **Defaults** follow the same preview or apply choice. Defaults affects lighting alone. **Save to flash…** persists all current Ultimate settings, including changes made elsewhere.

Enter a name of up to 48 characters and choose **Save preset** to store the displayed settings on this PC. Recall them with **Load preset**. Replacing a preset changes it for every linked game. Deleting it removes its links. To link one, right-click **Play** or **Mount & run** in Game Library and choose **Lighting**. See **Game Library** for supported launch modes.

## Use the Windows tray

On Linux, use the connected pane’s **C64** menu or the sidebar shortcut for that machine. Minimise the file manager to keep work running in the background.

Right-click the Monkey Commander icon and choose a machine. For a disconnected profile, use **Connect**, **Wake & Connect** or **Edit connection…**. **Set up Wake & Connect…** helps when there’s no saved wireless MAC.

For an online C64, the menu includes disks, Quick Commands, Live View, hardware and power controls. Choose **Performance**, **Swap joystick ports** or **Video standard** to read the current choices. **Drives** brings Monkey Commander forward with that C64’s panels.

### Tray shortcuts

**Game Library → Recently played…** opens the chosen title in Game Library. **Lighting** offers saved presets and direct modes. **Audio** includes stereo, mono, muting drives and tape, real or emulated SID and mixer defaults. Lighting and mixer shortcuts change the running device without saving to flash.

Use **Ultimate Menu → Read current menu…** to inspect an already open menu. **Browse on device** can open it and pause the C64. Hovering sends no input. Choose **Select only** to move the cursor or **Activate (Return)** to enter an item. A new popup shows the result.

**Navigation** offers Back, arrows and function keys. Use **Interactive viewer…** for text entry and prompts. Dismissing the popup leaves the firmware menu open. Choose **Close device menu** to return to the C64.

## Back up selected folders

For example, before updating firmware, save your game progress to disk and eject writable images. A folder backup captures files already on storage. Use [Back up expansion memory](#chapter-04) separately for live REU or GeoRAM contents.

1. **Protect the Ultimate**
   Select **Protect Ultimate** in the shield menu. Open **C64 → Back up to PC…** and check the source name and device ID. Monkey Commander only reads the source.
2. **Choose a location on this PC**
   Under **Backup location on This PC**, choose **Browse…** to select a local folder. Return to the same location each time to keep earlier versions and reuse unchanged files.
3. **Choose what to keep**
   Click a folder name to browse. Check its box to include that folder and all subfolders. For example, click **SD**, then check **Saves** to include just `/SD/Saves`. Under **Exclusions**, review **Skip log files**. Select **Configuration profile** to include the device settings as a separate JSON file.
4. **Back up and verify**
   Choose **Back up & verify** as soon as you have selected your folders or configuration profile. The Operations Queue scans the selection automatically before saving anything. Press **Ctrl+J** to follow the scan and expand **File results** during copying and verification. Wait for the dated backup to finish before disconnecting storage.

**SD unavailable** means the Ultimate could not read the card. Monkey Commander leaves the unavailable slot out of new selections. Insert or check the card, then click **Refresh folders** beside **Storage**. If you already selected SD or a folder on it, the backup stops until you reconnect the card or explicitly remove the selection.

**Check files** is an optional preview. **This backup** shows how much space the new files need on your PC and counts new, changed and reusable files. **Included** shows the file count and size for each folder. **Partial** means you selected subfolders inside that folder. Expand **Reviewed files** or **Excluded** to check individual paths. The preview creates no backup. Changing the selection or location clears it.

![A checked backup with one new file, two changed files and seven reusable files](../images/backup-summary.jpg "702 0 0 702 443 | 305 42 The PC needs 227 KB for this update. | 520 100 Seven verified files can be reused. | 460 365 Expand the review to see individual files.")

The progress bar moves while Monkey Commander discovers folders. Once the file count is known, the bar and percentage track the current stage. Hover over a shortened path to read it in full. If the scan stops, use **Show in folder** in the preview or queue to inspect the affected location.

Both routes check the source and require SHA-256 verification. Reading a large collection can take time even when few files need copying. If a reviewed file changes, the scan cannot verify a folder or the device identity changes, the backup stops. Check the message, correct the problem and use **Review backup** in the queue to try again.

Every completed backup records the device, date, file paths, sizes and SHA-256 hashes. Removing a file from the Ultimate leaves earlier backups intact. Empty folders have no files to recover.

> [!IMPORTANT]
> Keep the whole PC backup folder together. The dated records in `snapshots` share verified file contents in `objects`. Deleting or renaming one of those files can damage several backups. Use a test restore to get ordinary files you can open.

The optional device profile excludes network settings, credentials and SID sockets. Monkey Commander skips known credential filenames. Review your own folders before sharing a backup. A filename check cannot detect passwords inside an ordinary text file.

## Restore selected files

For example, to bring back yesterday’s save without changing the rest of the game, select just its save disk.

1. **Choose the backup**
   Open **C64 → Restore from PC…**. Select the same PC backup folder. Each dated backup shows the local date and time above the device name. Check the time when you have several backups from the same day. A check mark identifies the selected backup. Pick the folder containing the save under **Inside this backup**.
2. **Compare the destination**
   Under **Compare with**, choose the receiving Ultimate. Wait for verification to finish. Only missing files are selected initially. Choose **Clear** and check just the save you need. Check your selection again after changing folders, switching devices or checking hashes.

![Restore compares four files and selects the missing disk](../images/restore-check.jpg "704 0 0 704 421 | 503 60 Check hashes resolves uncertain matches. | 274 243 Only the missing disk is selected here.")

| Result | What to do |
|---|---|
| **Missing** | Select the file to create it. |
| **Different** | Check the name carefully before choosing to replace the current file. |
| **Identical** | The file already matches. Leave it in place. |
| **Uncertain** | Choose **Check hashes** to compare contents before deciding. |
| **Blocked** | Resolve the reported problem before trying again. |

### Test a restore on this PC

Choose **Tools → Restore from PC…** to work offline. Select **This PC · Offline test** under **Compare with**. All files in the current view start checked. Clear any you want to leave out.

Click **Test restore to folder…**, choose a local parent folder and click **Test & verify**. Monkey Commander checks the backup and writes the selected files to a new folder, then verifies them again. Press **Ctrl+J** and choose **Open folder** to inspect the recovered files without connecting a C64.

The PC test is optional. Keep it separate from the backup folder. To recover the configuration profile, restore its JSON file to the PC, then use **Configuration… → Open JSON…** and [Restore selected settings](#chapter-04).

Use the PC test for empty files and for protected content such as firmware, ROMs, cartridges, expansion images and Monkey Freeze saves. These files cannot go directly to the Ultimate through a folder restore.

### Restore to an Ultimate

Save any changes and eject affected images first. Check the device lock and [Safe Mode](#chapter-02). **Protect Ultimate** prevents writing to the device. On an unlocked Ultimate, **Protect originals** lets you recover missing files while blocking replacements. For a disk image replacement, use **Normal**.

Choose **Review restore…**. Check the backup date and source on the left, then check the destination and replacement count. **Only these files** lists the selected paths and their combined size. Confirm any replacements and any change of device. Choose **Restore selected**. Monkey Commander saves and verifies the displaced files on the PC before replacing them, then checks the restored files against the backup.

Other files on the Ultimate stay in place. The operation never mounts a disk or resets the machine. Return to your preferred protection level after checking the result.

### Roll back a replacement

Press **Ctrl+J** and choose **Review rollback…** on the completed restore. You can also open **Restore from PC…** and choose the dated **Rollback** entry. Reconnect the original receiving Ultimate.

Select the previous versions you need, click **Review rollback…** and check the destination. Confirm the replacements and choose **Restore originals**. Rollback protects edits made since the restore and leaves newly added files in place. See [Backup or restore stopped](#chapter-09) if the current contents have changed.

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

## Compare saved profiles offline

Choose **Tools → Compare saved profiles…** or **Configuration → Profiles → Compare saved…**. You can compare settings with both Ultimates turned off.

1. Pick a profile in **Saved profile** and another in **Compare with**. You can include a recovery snapshot. **Open JSON…** reads a local file for this comparison without adding it to your saved profiles.
2. **Differences only** starts on. Clear it to see matching settings too. The comparison groups settings by category and highlights changed values. **Unknown** means a setting is missing, unsupported or stored in incompatible formats. It stays visible and does not mean **Off**.
3. Choose an **Optional baseline** to mark which values differ from a known setup. For example, compare two gaming profiles against your everyday setup. The diamond markers follow the baseline. The filter and totals still compare the first two profiles.
4. Use **Swap sides** to reverse the first two columns while keeping the baseline.

This is a read-only view. It cannot apply settings, reset the C64 or write to flash. **Portable library…** opens the [Game Library](#chapter-06) archive tools separately.

## Prepare a firmware update

Open **C64 → Configuration… → Firmware**. This updates the C64 separately from **Help → Check for updates**, which checks for a new version of Monkey Commander.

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

On Windows or Linux, choose **C64 → REU…** in the connected Ultimate FTP pane or **Machine → C64 → REU…** in Live View. Check the selected Ultimate before continuing.

Pick **Disabled**, **REU** or **GeoRAM** and a memory size supported by your firmware. **Command Interface** allows C64 programs to issue Ultimate commands. Enable it only when needed.

**Preload** selects an image for startup. Enter a path on the Ultimate such as `/SD/GEOS.reu` or use **Browse…** and choose the offset. The startup browser looks for `.reu` even in GeoRAM mode. Use **Load GeoRAM image…** for an immediate transfer of a `.georam` file.

Save work before changing modes or size. **Apply** reviews the settings, saves a recovery profile and verifies the change. **Refresh** discards pending edits. Resolve pending edits before starting a transfer. **Save to flash…** saves the whole device configuration.

## Back up expansion memory

> [!WARNING]
> The C64 keeps running during transfers. Wait until your game or GEOS has stopped using the memory. A changing RAM disk can produce an inconsistent backup. Loading or clearing can destroy its contents.

Export needs FTP and **Telnet Remote Menu Service**. Use the F1 action menu layout and check that the remote browser opens without a password prompt. Leave room in `/Temp` on the Ultimate for the full configured size. Use these services on a trusted LAN.

Live video can slow FTP and DMA transfers. In Live View, choose **Stream → Stop stream** and wait for the stream to stop before transferring. Choose **Stream → Start stream** when the transfer finishes.

Choose **Save image…** for a raw `.reu` or **Save GeoRAM image…** for a raw `.georam` file. Pick a local folder or an SMB share. Use a new filename to keep earlier copies. With expansion disabled, either option captures the same storage and leaves expansion off.

To use a share on Linux, connect with **Ctrl+K → SMB** before saving or loading. Choose the mounted folder in the file dialog. Keep the share connected until the transfer finishes. See [Open an SMB share on Linux](#chapter-03).

The firmware may use a temporary `.reu` name for both formats. The app checks the size and download before publishing the file and removing its temporary copy. An expansion image contains memory bytes only. For a resumable game, see **Freeze a game**.

### Load, clear and recover

Loading, clearing and restoring also require **Ultimate DMA Service**. Confirm the selected machine, mode, capacity and filename. A cartridge can take precedence over GeoRAM even if the transfer succeeds.

Choose **Load image…** or **Load GeoRAM image…**. Select **PC or SMB share…** for a local or shared file, or **Ultimate storage…** for a file on the C64. Choose a nonempty image that fits in memory. REU accepts `.reu` and GeoRAM accepts `.georam`. With expansion disabled you can load either format.

**Back up, load and verify** saves the entire previous contents before writing at offset zero. A short image leaves the remaining bytes unchanged. Verification reads back the whole expansion. The preload offset, mode and cartridge stay as they were.

**Clear memory…** or **Clear GeoRAM…** writes zeros across the entire capacity after backup. When disabled, select the recovery file format. **Back up, clear and verify** clears the shared storage for both modes.

Choose **Cancel transfer**, close any open file dialog and wait for cleanup. On Linux, cancellation waits for the current DMA command. Memory may be partly written. Monkey Commander never rolls back automatically.

After a timeout, lost connection or failed verification, keep the backup and check **Transfer diagnostics**. The contents are uncertain. Let any pending write finish and confirm that memory is stable before restoring.

### Restore a recovery image

1. **Choose the backup**
   Once expansion memory is idle, use **Restore backup…** for the recovery image shown in the window. To browse earlier backups, choose **Load image…** or **Load GeoRAM image…**, then **Saved backups…**.
2. **Check the machine and size**
   A raw file has no device ID. Check that it belongs to the selected Ultimate. A restore requires a compatible format and the full configured size.
3. **Back up, restore and verify**
   This saves the current memory first, replaces the entire expansion and checks every byte. Keep the original backup until you have checked the result on the C64.

The default recovery folder is `~/.config/Monkey Commander/REU backups` on Linux and `%APPDATA%\Monkey Commander\REU backups` on Windows. See [Find and back up your files](#chapter-11) if you use a different Linux configuration folder.
