# Troubleshooting

Start with the first check that fails. File browsing, device control and live video use different connections. You can usually narrow down the cause without restarting the C64.

| What to check | What a pass tells you |
|---|---|
| **Ctrl+K → Test connections** | The C64’s web service answers. |
| **Connect** and open a folder | FTP login and a directory transfer work. |
| **C64 → Information** | You can read machine status. |
| A changing Live View picture | Incoming video reaches the PC. |

## No C64 in the results

Check **Network Services & Timezone → Ultimate Ident Service**. If you just enabled it, save your work and restart the C64. **Find Ultimate devices** sends a broadcast to UDP 64. A VPN, guest network or separate subnet can block it.

If only Wi-Fi appears, check that the C64 has a cable connected and a valid address under **Wired Network Setup**. Choose **Scan again**. Some routers do not resolve the C64’s hostname to its wired address. In that case, enter the wired address under **Ethernet** in **Ctrl+K** and choose **Test connections**.

To connect without discovery, check **Wired Network Setup** or **Wi-Fi Network Setup** on the C64. Enter the address under the matching interface in **Ctrl+K**.

An empty address or `0.0.0.0` means you still need a working network connection. Check the cable or Wi-Fi connection and DHCP. If both machines can reach the internet but cannot see each other, check whether the access point isolates clients.

## Test connections says Offline

![C64 Ultimate Services with Web Remote Control Service highlighted and Enabled at right](../images/c64u-web.png "384 31 0 322 64 | 268 47 Test connections checks this service.")

Hover over the status for the HTTP error. Confirm the address and **HTTP port**. Enable **Web Remote Control Service** on the C64, save the change and exit its menu. Check the device password if you see a permission error.

For a simple read-only check, enter `http://192.168.1.64/v1/info` in a browser on the same PC, substituting your C64’s wired address. A response with the product and firmware confirms the web service. A password-protected device can return **403 Forbidden** to the browser. Retest with the password in Monkey Commander.

**Cannot pair addresses** means two responding interfaces didn’t supply matching IDs. Start with the single address shown on the intended C64. Verify the second interface before adding it back. Never guess which machine owns a saved address.

## Online, but Connect fails

**Online** tests HTTP. Check **FTP File Service**, FTP port 21 and the sign-in fields separately. The C64’s FTP client is for outgoing connections. A blank user means anonymous. Use the C64’s device password if configured. If the login works but a listing stalls, check whether the network allows FTP data connections.

If you can see files but there’s no **C64** button, check **Protocol**. Create a **C64 Ultimate** profile if you connected as plain FTP. Open the C64’s own tab. A local folder in the same pane has no C64 button.

For a NAS or other server, check the protocol, port and credentials in **Connections**. For SMB, open a share before copying. For SFTP, verify any changed server key with its owner.

## The connection dropped

Check **Ctrl+J** and the destination folder before retrying a transfer. A partial file may already exist. Press **Ctrl+R** for a fresh listing. If you were moving files, check the originals too. Compare a local copy before deleting anything.

Check the address again after a router or C64 restart. Reconnect to use **Auto fallback**. If the wired address changed, update the profile and check the Live View firewall rules for that address. Run discovery again to restore Wake.

### The machine won’t wake

Check standby power, the C64’s Wi-Fi connection and **Wake On Wi-Fi**. Ethernet can be your preferred route once the machine starts. The wireless MAC is still needed to wake it.

With the C64 on, use **Find Ultimate devices → Use this device** and look for the Wi-Fi MAC. Save the profile again. A single click on its sidebar shortcut now tries to wake the C64 if neither address answers. Right-click **Connect** to skip wake. If the network blocks wake broadcasts, switch the C64 on locally.

## Live View shows a sunset

The sunset is a waiting screen. Read the message at the bottom. If a stream stopped, choose **Stream → Start stream**. If the picture is black inside a vintage monitor, check the monitor’s **POWER** switch too.

![Windows Live View offering Configure firewall after a video rule check](../images/live-firewall.png)

1. **Check the route**
   Plug in Ethernet on the C64. Confirm the wired address under **Ethernet** in the profile, even if Wi-Fi file browsing works. Reconnect after correcting it.
2. **Check the Linux firewall**
   On Linux, check that your firewall allows incoming UDP from the C64’s Ethernet address. To retry, choose **Stream → Stop stream** and then **Start stream**. See [Allow Live View through the firewall](#chapter-01) for the three UDP source ports.
3. **Use the wizard on Windows**
   If Live View found a matching video rule, click **Restart stream** on the sunset screen. If you see **Configure firewall…**, check the C64’s wired IP and choose **Review rules**. Verify the adapter, profile and program before choosing **Allow streams**. Approve the Windows prompt. The stream restarts automatically when Windows saves the rules for this C64.
4. **Compare the feeds**
   Sound with no picture points to video, UDP 53248. Video without audio packets points to UDP 54272. If **LAN multicast** is shown, the local network must pass multicast traffic.

If one of two C64s works, check the second profile’s IP and firewall rules separately. Each Live View window belongs to a specific machine.

## The picture stutters

Open **Stream → Performance diagnostics**. Increasing incomplete frames suggest lost or late data. Try a wired connection for the PC and pause other large transfers. If only preview skips increase, reduce PC rendering work by turning off **CRT shader**.

Try **Balanced** or **Quality** if sound breaks up in **Low Latency**. Compare one change at a time. Leave Gaming Mode before comparing your usual settings. Use [12 · Live View reference](#chapter-12) to interpret the counters.

## No sound or no SID voices

Test with a program known to produce sound. Under **Media → Audio**, check Mute, volume, balance and **Restart audio** when offered. Check the PC’s default audio output device. If the meters move, check PC playback and monitor power before changing the C64’s mixer.

If audio packets arrive but the meters stay flat, open **Media → Audio → Audio & SID settings…**. Check volume and mute under **Mixer**. If you chose **Real SID only**, check **Routing & sockets** for a physical chip and verify its address. Hardware mixer changes also affect recordings.

If stereo works but the voices stay blank, turn on [Native SID music](#chapter-05). Check **Data Streams → Debug Stream Mode → 6510 Only** and the firewall rule for UDP source port 6510. **Ultimate Ident Service** affects discovery alone.

Play a tune that writes to the primary SID. Dashes can mean the program hasn’t written that register since tracking began. If Monkey Freeze also waits for data, check the same inbound UDP rule in your Linux firewall or run **Stream → Configure firewall…** again on Windows.

## Keys, controllers or mouse go astray

Press **Esc** to release input in ordinary Live View. In Gaming Mode it opens the game menu. In Quick Commands it closes the drawer. Select the correct window, return to live playback and click the picture to recapture.

On Linux, use **Keyboard keys** for joystick input. PC gamepads require Windows XInput.

If typing moves a joystick, check **Input → Joystick** for a keyboard assignment. Check the port indicators while moving the stick. A game that ignores input may expect port 2 or have the hardware ports swapped. See **Live View** before changing both assignments.

For a 1351 mouse, use firmware 1.2.1 or later and the matching mouse driver in the C64 software. The first click captures the pointer. Press **Esc** to get it back.

### The C64 seems paused

Closing the interactive viewer or a Windows tray popup can leave the device menu open. Choose **Close menu** in the viewer or **Close device menu** in the tray. For an intentional CPU pause, choose **Resume C64**. If a freezer is active, follow its **Resume** instructions first.

## Check a device ID

**ID unavailable.** A single-address connection may still allow FTP browsing. Writes to that Ultimate and recent mounts are on hold. Check **Web Remote Control Service**, the HTTP port and the device password. Open the shield, click the device name and choose **Check again**.

**Different device at this address.** Stop and compare the Ethernet and Wi-Fi addresses in **Ctrl+K** with the C64’s network settings. After a router restart, one machine may have taken another’s address. Use **Find Ultimate devices** to locate the intended machine, correct its profile and reconnect. If a saved address now belongs to a different C64, use a separate, unused address for that C64. The original lock and disk history stay with the original device.

**Address locked.** An older lock needs your confirmation before it can follow the device across connections. See [Check a device or link an older lock](#chapter-02). You can leave it locked while you check the addresses.

## Safe Mode blocked a write

Open the shield and choose **Permissions**. Check the destination and the active mode, then look under **Device locks**. A device lock can block a write even when the panel says **Yes**.

**I can browse an Ultimate but can’t copy to my PC.** **Read only** also blocks new files on the PC. To make a backup while protecting the device, see [Back up an Ultimate to your PC](#chapter-02).

**The destination is empty but the copy fails.** In **Protect originals**, clear **Overwrite existing files** before starting the copy. In **Protect disk images**, even a new D64 is protected. Use **Protect originals** for a fresh copy.

**Normal is selected but one Ultimate is still protected.** Check for **Locked** beside that machine. If you intend to write to it, switch off only its own lock. See [Lock just one Ultimate](#chapter-02).

**A queued job was blocked.** Monkey Commander checks protection when you queue a job and again when it starts. Check the current rules and what reached the destination before retrying.

## Backup or restore stopped

**An earlier upload has an unreadable name.** Check the storage directly on a PC before renaming anything. Match the original name, size and date, then use a simple name such as `Lonningdal.crt` and retry the backup. Copying another file under a new name leaves the original entry in place. For future uploads see [Review names before copying to an Ultimate](#chapter-02).

**SD unavailable or FTP 451.** Some Ultimates still show an SD folder, sometimes even `/SD/SD`, with an empty slot. The card may also be unreadable or still starting up. Check the card, wait until it is ready, then choose **Refresh folders** beside **Storage**. To back up other storage only, remove any existing SD selection from **Included**. A 451 in another folder stops the scan so you can check that folder.

**Show in folder** opens the containing folder without opening the file. If the device reports an ambiguous name such as `?`, use the size and date in the message to identify it on the storage device. Monkey Commander leaves the file unselected.

**The Ultimate reports a filename as `?`.** The device may be unable to show a character in the original name over FTP. Monkey Commander stops the backup and shows the folder, the reported name, the size in bytes and the modification time when available. It never guesses a name or skips the file. Check **Ctrl+J** for the full message, or run **Check files** for a preview.

Finish any writes and safely disconnect the storage before checking it on a PC. Use the folder and file details to identify the entry. If you are sure which file it is, give it a unique name using simple letters and numbers, keeping its extension. Reconnect the storage and retry. Earlier backups are unchanged.

**A drive is offline.** Reconnect the original SD card or USB drive. To proceed without it, clear that folder and review the smaller backup. Confirm the source device ID before continuing.

**A file changed during backup.** Finish saving on the C64, close the file and eject any writable disk. Check **Ctrl+J → File results** and review the backup again. Earlier backups remain available.

**The backup fails verification.** Check that you selected the whole PC backup folder with both `snapshots` and `objects`. A missing or changed file can affect several dates. Try another verified backup and [Test a restore on this PC](#chapter-04) before writing to an Ultimate.

**Restore is blocked.** Check the destination device ID, storage, drive mounts and device lock. Compare again if the destination changed. Free enough space on the PC for the previous versions. A replacement cannot proceed without verified rollback data.

**A restore was interrupted.** Review the file results and compare the destination again. Some files may already have been restored. Keep the PC recovery files. If the restored copy has since been edited, preserve those changes separately before choosing an older version.

## Repeat copy stopped

- **Cannot verify the saved device ID**. Connect the original Ultimate and retry. A machine using the same network address is not enough. If two sessions match one device, keep only the intended session open.
- **Folder or file changed**. Refresh the comparison after other transfers finish. **Check hashes** can distinguish an unchanged file from a same-size edit. Select replacements again only after reviewing the new list.
- **Unclear filename**. Choose **Show in folder** when offered. If the Ultimate reports a file as `?`, the exact name is unknown. Check the storage on a PC. A saved replacement name cannot identify that file. Never guess which file to replace.
- **Copy is unavailable**. Check the destination lock, Safe Mode and the selected rows. Deselect empty files when copying to an Ultimate. Files present only on the target are always kept.

## A portable library will not import

Use **Preview import…** on the original, unchanged ZIP. If verification fails, obtain a fresh archive from the source PC. Choose a local folder with enough free space. Import creates a separate folder and never merges with the main catalogue. Missing game files can be relinked later. See [Take your library to another PC](#chapter-06).

## A Lynx archive will not open or extract

**The archive is on an Ultimate or share.** Copy the complete .lnx to a local folder first. Use a regular folder on this PC as the destination. Avoid shortcuts, symbolic links and junctions.

**I see names but cannot preview files.** An incomplete payload can leave the directory readable. Get a complete copy. Check the format limits in [Browse a Commodore Lynx archive](#chapter-02).

**Copy is unavailable.** Check **Safe Mode** and the message on the button. **Read only** prevents extraction. If **Skip existing** skips every file, pick an empty folder or use **Keep both**.

**The archive changed or I cancelled.** Check the results for files already saved. Reopen a changed archive and review the names again. To resume without creating numbered copies, mark only the missing entries.

## VICE is missing or the launch stopped

Open **Game Library → Play on…** with a local D64 or PRG. Copy remote files to the PC and add their folder first. If VICE moved, use **Browse…** to choose its trusted executable again. **Read only** prevents creation of the temporary copy.

A change to the program or game invalidates the review. Inspect both paths again. Only confirm trust if you recognize both files. See [Play a local game in VICE](#chapter-06).

## The SID queue stopped advancing

Confirm the playback device and look for a duration on the current subtune. A dash means the timer has no known end time. Use **Next file** manually. After reconnecting, changing the queue or returning from offline work, review the next tune and enable the timer again if wanted. See [Advance at a known song length](#chapter-04).

## Review launch after a game copy is unavailable

Open **Ctrl+J** and expand **File results** for the game. Every selected file must verify, even a manual or picture. Choose **Retry incomplete…** to review interrupted files on the original connection. If a file arrived before the connection dropped, Monkey Commander checks its digest before deciding whether it needs another upload.

**The folder already exists.** Return to **Copy to and play…** and choose **Use new folder**. This suggests a free name. Confirm **Copy & verify** when the path is right.

**The device changed.** For a finished copy, reconnect the original Ultimate at the same address and choose **Recheck original device**. Monkey Commander checks the device ID and the files. Choose **Review launch** separately. A different Ultimate with the same address cannot inherit the job.

**A disk changed or is missing.** Check the destination folder. If a verified file has changed, the copy is incomplete after a new login, or the original connection cannot be restored, copy the complete version again to a fresh folder. The existing folder stays intact.

## Disk problems

If **Search** is unavailable, hover over it for the reason. For an Ultimate, open its saved connection and check the device identity, then reopen Disk tools in the storage folder. An ordinary FTP connection does not identify an Ultimate. Search works in Read Only mode. For a missing SD card, select the USB folder directly. If the connection changes, reconnect the original device and rescan.

**I found a program but cannot find its folder.** A match can be an entry inside a disk. **Show in folder** selects the disk image. Use **Open in new tab** to keep the results, then return with **Back to search** from a directory. See [Find a disk image in the file pane](#chapter-02).

If **Search inside disks** skips an image, expand the warning for its path and reason. Links and unsafe names are skipped. On the PC, choose a folder without junctions. ZIP scanning skips nested archives, unsafe or duplicate member names and oversized archives. Limits per ZIP are 512 MiB, an 8 MiB directory, 16,384 entries and 128 MiB of disk images. Narrow large searches if you reach 25,000 matches, 10,000 images or 250,000 items. If the image changed, choose **Rescan** before opening the result.

**Check disk** never repairs an image. A loop follows the same sector twice. A cross-link means two chains claim one sector. Expand **Special entries** to see which files were not checked. GEOS records, REL indexes and other custom layouts can make ownership uncertain even on a working disk. Keep the original and compare with a known good copy. A readable directory alone does not confirm file integrity or that a program will run.

**No disk swaps available.** Check the drive letter and the full path in **Drives**. For a grouped edition in Game Library, choose **Use as disk set** and select the same drive. The library offers **Join current** for a recognised read-only side. For a saved set, open **C64 → Disk sets…**, check the matching side and choose **Join current**. Avoid **Reset & run** mid-game. It starts the program again.

**A side is missing or appears twice.** Check the selected edition and C64. In **Use as disk set**, choose **Locate…** on the affected side. If the folder has moved, use the up arrow to find the new folder or type a full path such as `/SD/Games/Quest/Side B.d64`. Select a distinct image and click **Use disk**. The correction applies to this set. To repair a local catalogue entry, use **Locate replacement…**.

**Mount & run is unavailable.** G64, G71 and supported G81 images use **Mount only**. On a D64, D71 or D81, check for a readable PRG on the selected side. The loader may be on disk 1. You can also mount the image and follow the game’s loading instructions on the C64.

**My save disappeared.** A temporary mount loses changes on eject or remount. A writable PC image creates a separate copy on the Ultimate. Reopen that copy. Check the drive number, write mode and free space before saving again.

**Can’t add a PRG.** Wait for activity to stop, eject the disk and open a standalone D64 in the other pane. Use **F5**. For a protected or unusual image, preserve it and create a blank D64 for your files.

## A save or recording is unavailable

**Play is disabled.** Check the target C64 and the selected version’s path. Reconnect a share or Ultimate that holds the file. Check that a library entry from Assembly64 has an available release file. A catalog entry can outlive its source.

**A saved game will not load.** Check the save method, exact game version, PAL requirements and expansion configuration. Some mounted-disk captures are for inspection only. Preserve all companion files and review **Freeze a game** before resetting or replacing a slot.

**Recording or replay is unavailable.** Wait for both live video and audio, finish any export and check the capture folder and free space. Choose **Original stereo** if you want the incoming sound while monitoring on mute. Enable Instant replay before the moment you want to save.

## An expansion transfer failed

Leave the current program idle. Check **Transfer diagnostics**. Keep the recovery image and note any path shown under `/Temp`. Check FTP, Telnet Remote Menu, free space and the DMA service for writes. A Telnet password prompt or another menu session can prevent verification.

A verification failure can leave changed memory. Check the target, mode and capacity before **Restore backup…**. A settings profile cannot recover the bytes. See **C64 Ultimate → Back up expansion memory**.

## Find help and recover the guide

Press **F1** in the main window for shortcuts. **Ctrl+P** searches commands.

Choose **Help → Feedback / Report a bug…** to open the form in your browser with Monkey Commander selected. Choose **Bug**, **Feature** or **Feedback**. Review your message and any screenshot before you choose **Send feedback**.

For a bug, include the steps, what you expected, the exact error and your version from **Help → About Monkey Commander**. Mention the C64 firmware and file type if relevant. Remove passwords and private addresses from text and screenshots.

Open **Help → User guide** again after restarting Monkey Commander. Keep the app open while reading. Click an image to enlarge it. Use **A−**, **A** and **A+** for text size or the printer button for paper or PDF.

In the app, **Edit chapter** opens an editable Markdown file. Save as UTF-8 to refresh. First back up the `manual` folder in your profile. See [Find and back up your files](#chapter-11). To restore one bundled chapter, close the app, move that chapter outside the folder and reopen the guide after starting the app again.

If a chapter still shows older instructions, save a copy of your edits first. An update refreshes recognized stock chapters when you open the guide. It preserves your edited chapters. Compare them with the standalone guide before merging any changes.

The standalone HTML and PDF are reading copies. The HTML has search, zoom and print controls. Open the guide from Help for editing and saved text size. To recover other preferences, see [11 · Settings reference](#chapter-11).
