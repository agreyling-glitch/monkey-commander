# File management

Open the folder you want to copy **from** in one pane and the folder you want to copy **to** in the other. Click the source pane to make it active. **Tab** switches sides.

![Sunset.png selected in Library on the left, with the C64 Backup folder on the right](../images/dual-pane-workspace.jpg "1402 0 30 1402 862 | 377 370 The highlight marks the source file. | 1245 123 This pane receives the copy. | 152 742 Select a saved C64 here. | 530 796 F5 copies to the other pane.")

## Safe Mode

Open the **shield** on the menu bar. Select a row to apply one mode across both panes and all connected Ultimates. The shield shows the active protection. Monkey Commander remembers your choice on this PC.

Choose **Permissions** to see how the active mode handles four common tasks. In narrow windows the panel appears below the list. Choose **Permissions** again to hide it. Opening the panel leaves your mode unchanged.

> [!WARNING]
> Changing modes applies to new operations. Let active transfers finish. Save any changes you want to keep and eject writable disks before relying on the new protection. A disk already mounted for writing stays writable.

### Which mode fits my task?

| I want to… | Choose |
|---|---|
| Browse a collection without changing files | **Read only** |
| Organize notes and artwork while keeping disk images intact | **Protect disk images** |
| Back up an Ultimate to my PC | **Protect Ultimate** |
| Add new files without overwriting existing ones | **Protect originals** |
| Rename, replace or delete files deliberately | **Normal** |

### Inspect a disk collection

Choose **Read only** when someone is trying your collection or you are checking an unfamiliar SD card. Browse folders, preview a file with **F3** or mount a disk **Read-only**. Even copying a file to an empty PC folder is blocked because it creates a file.

Choose **Protect disk images** when you also need to work on other files. For example, you can rename a cover picture or extract a PRG from `Games.d64`. Monkey Commander blocks edits to the disk, writable mounts and even a new copy named `Games-backup.d64`. To make a new disk image copy, use **Protect originals** with overwrite off.

### Back up an Ultimate to your PC

For dated backups, open **C64 → Back up to PC…**. Select the folders to keep and reuse the same PC location for the next backup. See [Back up selected folders](#chapter-04).

For an ordinary folder of files you can open directly in your desktop file manager, use **F5**.

1. **Protect the source**
   Choose **Protect Ultimate**. This blocks writes to storage and saves to flash on every connected Ultimate. Your PC is still writable.
2. **Choose a fresh destination**
   Open the Ultimate’s SD folder in one pane. In the other, use **F7** to create and open a dated backup folder on your PC.
3. **Copy and check**
   Select the source files on the Ultimate. Press **F5**, check the PC destination and leave **Overwrite existing files** off. Keep **Verify after copy** on and choose **Copy**. Look for **Verified** beside each new file in **File results**. Press **Ctrl+J** to reopen the queue if you closed it.

### Add files without replacing originals

Choose **Protect originals** to merge a second batch of programs into an existing collection. Use **F5** with **Overwrite existing files** off. New files can be added. If both folders contain `DEMO.PRG`, the existing copy stays intact. To keep both versions, copy the second one into a separate folder.

The same mode lets a game save to a verified working copy of a local disk. See [Save a game without changing the master](#chapter-04).

### Lock just one Ultimate

When copying from **Studio** to **Den**, you need to read Studio and write to Den. **Protect Ultimate** would block writes to Den too.

1. **Lock the source**
   Connect both machines. Under **Device locks**, switch on **Studio**. Check that it says **Locked**.
2. **Check the destination**
   Choose **Protect originals** and check that **Den** says **Follow mode**. Use **F5** with overwrite off. See [Copy files between C64 Ultimates](#chapter-03) for the illustrated steps.
3. **Keep or remove the lock**
   Leave Studio locked if it holds your master collection. To remove only that lock, switch it off beside Studio while connected.

**Locked** means the device stays protected even in **Normal**. **By mode** means the current mode blocks writes without a separate lock. **Follow mode** means the usual rules for the selected mode apply.

The shield counts saved locks, including offline devices. A lock follows the verified device ID. If you lock Studio on Ethernet and reconnect over Wi-Fi, Studio stays locked. **Unlock all…** followed by **Unlock all devices** clears every saved lock, including offline ones. The selected mode still applies.

### Check a device or link an older lock

The device details panel starts closed. Click the **name or arrow** under **Device locks** to see the shortened ID, firmware, addresses and current storage permissions. The switch at the right changes the lock. Click the name again or close the panel to return to the compact list.

**Active** marks the connection used for files. **Standby** means the other address also answered. **F5 Copy** opens a review of the selection in the active pane. **Recent mounts** opens the drive controls for the device you inspected.

If you see **Address locked**, the lock was saved against an address and HTTP port. It stays in force until you review it.

1. Compare the machine and addresses with the C64. If one address is offline, bring it back online and choose **Check again**.
2. Choose **Review link…** when all configured addresses report the same ID. If you recognize them, tick **I recognize this device and its addresses.**
3. Choose **Link both routes** or **Link device lock** for a single address. Monkey Commander checks again and keeps the device locked. Cancel if you are unsure. Older address-based disk lists stay separate.

If an ID is missing or changes, see [Check a device ID](#chapter-09). These checks and locks operate on this PC. They do not change settings on the Ultimate.

### Return to everyday file management

Choose **Normal** when you have checked the destination and intend to replace an existing file or reorganize the originals. This is the default mode. Terminal shortcuts also require Normal, as do Cut and shell menus on Windows. Check any device locks before writing, then restore your preferred protection when finished.

Safe Mode guards file operations in Monkey Commander. It leaves file permissions unchanged. External tools, programs running on the C64, app preferences, game saves and recordings have their own controls. If an operation is blocked, see [Safe Mode blocked a write](#chapter-09).

## Try a copy

1. **Create a destination**
   In the right pane, open a local folder. Press **F7**, name the new folder `C64 Backup` and open it.
2. **Choose a file**
   Press **Tab**. Highlight a small file, such as the picture on the left in the example. Press **F5**.
3. **Check the destination**
   Look for `C64 Backup` at the end of the path. Leave **Overwrite existing files** off and choose **Copy**. Check the new file in the destination pane.

Both panes can also show remote folders. For a worked example with two SD cards, see [Copy files between C64 Ultimates](#chapter-03) in chapter 03.

## Move around

Double-click a folder or press **Enter**. Click a folder name in the path bar to jump back several levels. Press **Ctrl+L** to type a path, then press **Enter**.

In a C64 Ultimate pane, click the machine name to return to its root. Click **…** to see hidden parent folders on a long path. Click the current folder or the empty part of the bar to select the FTP URL. **Ctrl+C** copies it and **Esc** returns to the folder view. For other locations, double-click the empty part of the bar to edit the path.

**Backspace** or the `..` row goes up one level. **Alt+←** and **Alt+→** retrace your visits. The mouse side buttons use the history of the pane under the pointer.

**On Windows**, **This PC** lists drives and portable devices. When you connect a USB drive, click **Open** in the notification. Hover over a drive in the sidebar to check space. Right-click a removable drive there for **Eject** after transfers finish. **Ctrl+R** refreshes listings and drive information.

**On Linux**, **This PC** lists the filesystem root `/`. Mount removable drives in your desktop file manager, then use **Ctrl+L** to enter the mounted folder in Monkey Commander. Add frequent locations to favourites with **Ctrl+D**. Once the queue finishes, eject the drive from your desktop.

## Keep folders open

**Ctrl+T** duplicates the current tab. Navigate elsewhere in the new tab and click back to the original when you need it. Use **All tabs** to find tabs that no longer fit. A C64 tab pairs the machine name with the current folder. Hover over the chip to check the address and full path.

Right-click a tab to open its location in the other pane. This replaces the folder in the other pane’s current tab. To keep that destination open too, duplicate its tab first.

Middle-click a tab or press **Ctrl+W** to close it. Each pane keeps at least one tab. Drag the pane divider to make room for long names. Double-click it to reset the split. **F12** switches between one and two panes.

## Pin a favorite

Highlight a folder and press **Ctrl+D**. With a file highlighted, this adds its containing folder. Check the path, give the shortcut a name and choose **Save**. An empty folder field points to **This PC**.

Choose a standard icon and colour or a custom image. On Windows you can also use a Windows icon or the folder’s Explorer icon. Drag favorites in the sidebar to reorder them. Right-click one to edit it or remove the shortcut. The folder stays in place.

Use **Tools → Settings → Favorites and menu** to show sidebar labels or drives, edit the list or restore the defaults.

## Arrange the file list

Click a column heading to sort and click again to reverse the order. **View → Sort** also offers name, type, extension, size, attributes and the modified, created and accessed dates.

Drag a column boundary to resize it. Right-click a heading for **Reset column widths** or **Configure columns**. Each pane has its own layout. Check the columns to show, drag rows into order, review the sample and choose **Apply**. Name is always visible.

**F11** shows or hides hidden and dot-prefixed items. **Ctrl+Shift+T** switches the active tab to **Thumbnail View**. Use all four arrows to move through the grid. Press the shortcut again for the list.

## Mark files and folders

With no marks, a copy, move or delete affects the current item. Once you mark items, those commands use the whole marked set. Check **Selected** at the bottom of the pane.

- **Space** toggles a mark. **Insert** toggles and moves down.
- **Ctrl+click** toggles one item. **Shift+click** marks a range. Drag from empty space to draw a selection box.
- **Ctrl+A** marks all visible items. Pressing it when all are marked clears the marks. **Ctrl+Shift+I** inverts visible marks.
- **Esc** or a click in empty space clears the selection.

## Select by name

Press **Ctrl+S** in the file list and enter `*.d64;*.d71;*.d81` to mark three disk formats at once. **Ctrl+Shift+S** removes matching marks. For example, use `test*` to leave test images behind.

A mask matches the entire name regardless of case. A star matches any number of characters. A question mark matches one, so `side?.d64` matches `sideA.d64` and `side2.d64`.

> [!WARNING]
> A name filter can hide marked files. Clear the filter and check the marked set before deleting or moving files.

## Filter this folder

Press **Ctrl+F** and type part of a name. The list changes as you type. **Aa** matches case. **Alt+R** or the `.*` button switches to regular expressions. Try `^demo.*\.prg$` to find PRG names beginning with “demo”.

Choose **Done** to work in the filtered list. Open **Ctrl+F** again and choose **Clear** to show everything. Case and regular expression settings apply across tabs and are also in **Settings → Search**.

## Search subfolders

![Find files with advanced filters open](../images/find-files.jpg "1402 201 63 998 321 | 754 135 Match filenames in the upper field. | 685 183 Search file contents in the second. | 562 229 Confirm the starting folder and depth. | 732 305 Choose Filters to limit size and date.")

**Alt+F7** opens **Find files**. It starts in the current folder, in the folders you marked or on all listed drives if you start at **This PC**. You can also enter several folder paths separated by semicolons.

To find programs and disks, enter `*.prg;*.d64 | Backup\`. The vertical bar starts exclusions. Here the final backslash skips folders with “Backup” anywhere in their names, including `C64 Backup`, and everything below them.

Separate patterns with spaces or semicolons. Quote a name containing spaces. Plain words match part of a name. Leave the name field blank to match all names, or switch to regular expressions.

### Narrow the results

The default search includes all subfolders. Choose only the starting folder or a depth of 1, 2, 3, 5 or 10 levels for a shorter search. Local searches skip links and junctions to avoid following a path back into the same tree.

Choose **Files**, **Folders** or **All**, and decide whether to include hidden items. **In ZIP** searches names inside ZIP archives. Content searches skip the text inside archives.

Enter text to search inside files. Use the controls for case, whole words, regular expressions or files that lack the text. For older documents, enable UTF-16 LE and Windows-1251 decoding with a plain text search.

In a content expression, `^` and `$` mark line boundaries. To find lines beginning with a BASIC line number followed by a space and `REM`, try `^\d+ REM` in a folder of text listings. A tokenized PRG stores BASIC keywords differently.

Open **Filters** for size and modification date. Enter a whole size in B, KB, MB or GB. **Equal to** rounds to the selected unit. To find files exactly 174,848 bytes long, select **B** and enter `174848`. Size and content searches exclude folders from the results.

Choose **Not older than** for recent files, from minutes to years. Use **Range** for inclusive dates in `DD.MM.YYYY` order. You can leave either end open.

### Use a match

Choose **Find** or press **Enter** in a field. Results appear during the search. Click a heading to sort. Select a row to see a preview where available. **Esc** stops a running search and a second press closes it.

The local text preview reads up to 512 KiB, showing at most 5,000 lines and 600 characters per line. A match can be farther into the file. Open the full document in its editor if the preview ends too early.

With the results list focused, **Enter** takes you to the file, **F3** views it and **F4** edits a regular file. Right-click for **Open** or **Copy path**. Reopen **Alt+F7** to return to the results.

**Files to pane** puts the matches in the current pane. File operations there affect the originals. Multiple matches inside one ZIP produce one entry for the archive. Open `..` to return to the folder.

### Find a file inside a disk image

Open a folder on this PC or a connected C64 Ultimate. Choose **Tools → Disk tools → Search inside disks** or press **Alt+F7** and choose **Inside disk images**. Search starts in the active folder or the folders you marked. Check the path and subfolder depth before starting.

- **On an Ultimate**, open a folder such as **/SD** or **/USB1/Games** to limit the search. **Source** also lets you choose a whole device or **All connected Ultimates**. Connect each device first. Whole-device searches cover SD, USB and Temp storage and skip Flash. Search reads D64, D71 and D81 images into memory without mounting, running or changing anything on the device.
- **On this PC**, use **Browse** to change folders. **Include ZIP archives** reads disk images one level inside local ZIP files without unpacking them to disk. From an Ultimate, **Browse PC** switches to a local folder.

Try **LOAD** with **Entry name** and **PRG** to find loaders. A plain word matches anywhere, ignoring case. Use `LOAD*` for names starting with LOAD or **?** for one character. A blank match lists all entries. Choose **Disk label** or **Disk ID** to list entries on matching disks. **All disk fields** checks all three fields. Names are decoded from PETSCII.

Choose **Search**. The progress bar moves while folders are discovered. For an Ultimate search it then shows the image count, percentage and current device path. **Cancel scan** stops further work after the current network request returns. Results already found are marked partial. **Rescan** starts again. Hover over an unavailable button to see why.

The results highlight matching text. The sidebar shows the selected disk and its label and ID when available. Use the arrow keys to select a match, **Enter** to see its directory or **F3** to preview that exact entry. **Show in disk** highlights its slot even when names repeat. **Back to search** keeps your results. Expand **skipped** for paths and reasons. A partial scan may omit matches.

![A search for LOAD inside disk images finds LOADER on an Ultimate](../images/disk-search.jpg "697 0 0 697 430 | 532 84 Check the device and starting folder. | 348 268 The second line identifies the disk containing the match. | 531 392 Open the directory or preview the entry.")

### Find a disk image in the file pane

Select a search result or open its **Disk directory**. The three actions along the bottom refer to the image that contains the entry. For example, if you found `LOADER` in `UltimateTerm.d64`, **Show in folder** selects `UltimateTerm.d64` in the file pane.

| Action | What happens |
|---|---|
| **Show in folder** | Opens the containing folder in the active tab and selects the image. |
| **Open in new tab** | Selects the image in a fresh tab behind Disk tools. The current search or disk directory stays open with your selection and scroll position intact. |
| **Copy path** | Copies the full PC path or Ultimate FTP address and leaves Disk tools open. |

For a disk found inside a local ZIP, the pane selects the ZIP. The copied path includes the image inside it, for example `C:\Games\Collection.zip › Side A.d64`. These actions never extract, mount or run anything.

You can open several matches in separate tabs. From a disk directory, choose **Back to search** to pick another match. When you are ready to use the newest tab, choose **Close** or press **Esc**. Use **Show in folder** to go straight to the file pane instead.

After leaving Disk tools, press **Alt+F7** and choose **Back to disk search** to return to your selected match without another scan. You can also reopen **Tools → Disk tools** and choose **Back to search**. Monkey Commander keeps one search with matches in memory until you exit the app. If you reconnect an Ultimate or change a disk, rescan before relying on the previous results.

Choose a task by name in the **Disk tools** sidebar. When editing a copy, choose **Review & save** to check the result. The footer shows shortcuts or safety reminders for the current task.

Drag an edge or the dotted lower-right corner to resize the entire Disk tools window. The size carries over between pages. In a narrow window the navigation moves above the content.

## Preview without opening

Press **Ctrl+Q** to use the other pane for **Quick view**. Step through the list with the arrows to see photos, the beginning of text files or Commodore disk directories. Handy formats include HEIC and TIFF, even on a Windows share or inside a ZIP.

Press **Ctrl+Q** again to restore the other pane. **Tab** cannot switch to that pane while it displays a preview.

**Enter** opens an ordinary local file in its associated application. On Windows, **F3** also uses the associated app for images, video and audio. On Linux, **F3** uses the built-in viewer. To open a file from an archive in another app on Linux, extract it with **F5** and press **Enter** on the local copy. For supported text, **F3** opens the built-in viewer on either platform. Press **Esc** to close it.

### When a preview is incomplete

**Quick view** reads the first 64 KiB of text and scales large pictures to fit within 2,048 pixels on the long side. **F3** shows up to 512 KiB of supported UTF-8 text. For older encodings, try a suitable external editor on a local copy.

An image over 64 MiB can be too large for the built-in preview. Even a small compressed file may exceed the decoder’s limits of 16,384 pixels per side or 256 MiB of memory. Open the original in your photo viewer to inspect it at full resolution.

## Browse a Commodore Lynx archive

Open the destination folder in one pane. In the other, select a local **.lnx** file and press **Enter** or **F3**, or double-click it. The archive opens read-only alongside a preview of the destination. If the opposite pane shows an Ultimate or another remote location, choose **Browse…** to pick a folder on this PC. Copy an archive from an Ultimate to the PC before opening it.

![Read-only PETSCII preview of README in Night Drive.lnx](../images/lynx-preview.jpg "988 0 0 988 594 | 188 275 The highlighted file is the one being previewed. | 843 135 Switch between text and hex. | 760 550 Go back without losing your marks.")

1. Click a name or use the arrow keys to choose the current file. Press **F3** to preview it. A PRG shows its load address and first bytes. A SEQ opens as PETSCII text and can switch to **Hex**. The preview shows up to 4,096 text bytes or 1,024 hex bytes. Nothing runs.
2. Use **Mark file**, checkboxes or **Insert** to toggle a mark. **Insert** leaves the highlight in place. Move with **↑** or **↓**. **Mark all** selects the whole list. **Back to archive** keeps your marks. With no marks, **F5** uses just the current file.
3. Press **F5 · Copy…** and check the destination and proposed PC names. Unsafe name characters are replaced. **Keep both** numbers new copies when names collide. **Skip existing** leaves those entries out.
4. Choose **Copy & verify**. Monkey Commander rechecks the archive and reads back every temporary copy for SHA-256 verification before saving the files. **Cancel** stops remaining work. **Show in panes** returns to the archive and destination with saved files highlighted.

![Keep both gives NIGHT DRIVE a new name while README is a new file](../images/lynx-conflicts.jpg "735 0 0 735 206 | 483 23 Choose how to handle existing names. | 271 85 The number in parentheses protects the earlier copy.")

**Read only** allows browsing and preview but blocks extraction. Existing files and the archive stay unchanged. If the archive changes, reopen it and review the selection again. If copying stops during the final save, the results identify any verified files already saved.

This reader accepts local Commodore Lynx archives up to 16 MiB with up to 256 PRG or SEQ entries and explicit final-block lengths. An incomplete payload allows directory inspection only. An invalid directory or unsupported file type stops opening. Use a complete, supported copy.

## View Koala pictures

Select a **.koa**, **.kla** or **.koala** file and press **F3** for the full viewer or **Ctrl+Q** to follow the selection in the other pane. Use **2×1 pixels** for double-width pixels or **4:3 display** for the familiar screen shape. **More details** shows the path, byte count and detection result.

![A decoded Koala picture with the two pixel display options](../images/koala-viewer.jpg "740 0 0 740 427 | 481 385 Switch the display shape without changing the picture file.")

A standard picture takes 10,003 bytes including the load address. A **.prg** of this size can also be a program. It opens as hex until you explicitly choose **View as Koala**. Use **View as → Hex** to return to the bytes and **Full hex viewer** for inspection. If the file is incomplete or oversized, the viewer explains why it cannot decode it. The hex preview shows up to the first 512 KiB.

Press **Ctrl+Q** in the full viewer to continue in the other pane with the same display settings. Choose **Full viewer** to switch back. Viewing is read-only, including files on a connected Ultimate. It never runs a program, mounts a disk or changes the source file.

## Inspect Commodore files

**F3** on a D64, D71, D81 or Tapecart volume displays the directory. On a CRT, inspect the cartridge type and CHIP banks. On a SID, check credits, subtunes, hardware and addresses. **Tools → Update HVSC song lengths** refreshes the local timing database for recognized tunes.

**F3** on a PRG with a recognized BASIC V2 listing at $0801 opens **BASIC V2**. Select a line and choose **Line … in hex** to highlight its bytes, including the link and line number. The file offset includes the two-byte load address. The C64 address starts after it. A loader can have machine code after the BASIC listing. Use **Hex** for the full preview or **PETSCII** for a character view. Nothing runs. In Disk tools, **BASIC & hex** keeps the source disk in view. Select a numbered line to follow it into the byte view.

Other PRGs, USR and BIN files open in the read-only hex viewer. It shows up to the first 512 KiB in rows of 16 bytes alongside PETSCII characters. Use the font slider and switch character sets to make embedded messages readable.

### Check and compare disks

Focus an image and press **F3 → Check disk**. Standard 35-track D64s show the directory, file chains, shared or repeated sectors, recorded errors and block allocation map (BAM). **Details · Track map** starts closed. Expand it and click a track and a sector to see its owner. Click a warning location to jump straight there. For a loop, the warning identifies the link back to a sector you have already visited. The map marks both ends. D71, D81 and extended D64 images get a directory-only check.

Focus one standard D64 in each pane. Choose **F3 → Compare with other pane**. Confirm the two images, then select a difference. The viewer compares file bytes, even when sizes match. The samples highlight the first difference and show the file offset and each disk’s track and sector when available. Swap the sides to reverse the comparison. Directory, allocation and unused-sector differences appear separately. Clear **Differences only** to include identical entries. **Unknown** stays visible for ambiguous names or unreliable data. Check either disk for details. The comparison cannot tell which copy is newer or which files are saved games.

### Edit a D64 working copy

Select a standalone, standard 35-track D64 on this PC and choose **F3 → Edit a copy…**. The same button appears in disk search results, the disk directory and **Check disk**. For an Ultimate or ZIP member, first copy or extract the image into a local PC folder. Hover over an unavailable button for the reason.

Monkey Commander checks the directory, ownership of every allocated block and the free-space map. A damaged image, a shared or looping chain, a locked or unclosed file, a recorded drive error or an unsupported layout such as GEOS or REL keeps the image read-only. Use **Check disk** for details. D71, D81 and extended D64 images remain available for inspection.

![A working copy of a D64 with MENU selected below SPLASH](../images/disk-editor.jpg "697 0 0 697 480 | 193 82 Compare your working copy with the original. | 240 282 Select an entry to move or rename. | 125 419 Move MENU ahead of SPLASH.")

1. In **Working copy**, select a file and choose **Move to first**, **Up** or **Down**. For example, move `MENU` ahead of `SPLASH` to change which directory entry appears first.
2. Use **Rename…** or **F2** to change a name. **Edit label & ID** changes the disk header. Use up to 16 PETSCII characters for a name or label, and two letters or digits for the ID. The preview shows the uppercase text. A duplicate name blocks Apply.
3. **Scratch…** removes the selected entry from the proposed copy after confirmation. Its blocks become free. The underlying data is not securely erased.
4. Switch to **Original** to compare. Use **Ctrl+Z**, **Ctrl+Y** or a history entry to revisit an earlier version. A new edit replaces the redo history. You can stage up to 64 steps. **Discard draft** clears the edits and history after confirmation.

**Back to search** keeps the results and staged changes. **Open in new tab** keeps Disk tools open. After closing the dialog, use **Tools → Disk tools → Resume draft** to return. One unsaved draft stays in memory until you discard it or exit Monkey Commander. Apply an open form before leaving it. Save or discard the draft before editing another disk.

### Review and verify the new image

Choose **Review changes**. Compare the first entry, order, names, disk label, ID and free space. A program can depend on a filename or the original load order. Verification checks the saved image and its retained files. It cannot test whether a game still runs.

Choose an existing local folder and a new filename ending in `.d64`. Expand **Verification · Required** for the checks, then choose **Save as & verify**. **Normal**, **Protect Ultimate** and **Protect originals** allow a new PC image. **Read only** and **Protect disk images** allow reviewing a draft but block the save.

Monkey Commander rechecks the original, writes a temporary copy, reads it back and checks its directory, chains, free blocks, retained file bytes and SHA-256 digest. It checks the destination and protection again before making the new file visible. Nothing is mounted or launched. Cancellation, a changed source, an occupied filename or a failed check leaves the original intact and the draft available. If the source changed, review it again from a fresh copy before editing.

### Recover a scratched file

On a Commodore disk, scratching a file can leave its directory slot and data behind. Stop adding files to that disk. For an Ultimate or archive, first use **F5** to copy or extract the image to the PC. Select the local, standard 35-track D64 and choose **F3 → Recover files…**. You can also choose **Recover files** in Disk tools. The scan reads the original directory, including when an editor draft is open. To inspect a scratch you staged yourself, save the new image and scan that copy.

1. Select an entry. Each row gives its directory slot, recorded blocks and status. Expand **Details · Sector chain** to inspect a track and sector. The first sector of an intact chain shows up to 12 surviving bytes.
2. Choose **Review recovery** for an intact chain. Pick a local parent folder and a new filename ending in `.bin`. Check the full path. For example, recovering `STAR MAP` from `Workshop.d64` creates `Workshop - recovery/STAR MAP.bin`. A second recovery uses a new numbered folder.
3. Choose **Recover & verify**. Monkey Commander rechecks the source and chain and compares the staged file with the surviving bytes using SHA-256. **Back to scan** returns to the candidates. **Read only** permits scanning and blocks export. **Protect disk images** permits a new raw file.

Recovery stops at a reused or shared sector, loop, invalid link, read error or length mismatch. An unreliable directory or allocation map can block the entire scan. Hover over an unavailable action for the reason. No missing sectors are guessed, no directory is rewritten and nothing runs automatically.

> [!WARNING]
> An intact chain proves only that the recorded sectors can be read now. The bytes may have changed since deletion and the original file type is unknown. Treat an exported file as untrusted data.

### Create a verified blank disk

Choose **File → Create blank disk…** or **Create blank disk** in the copy editor. Select a format, enter a label of up to 16 PETSCII characters and a two-letter or two-digit ID (letters and digits may be mixed). Choose an existing PC folder and enter a filename without an extension. For example, select **D71** and enter `Work Disk` to create `Work Disk.d71`.

| Image | Drive | Tracks | Free blocks |
|---|---|---:|---:|
| D64 | 1541 | 35 | 664 |
| D71 | 1571 | 70 | 1,328 |
| D81 | 1581 | 80 | 3,160 |

**Create & verify** checks the header, empty directory, allocation map, capacity and SHA-256 readback before publishing the file. Existing names are protected. **Read only** and **Protect disk images** block creation. Nothing is mounted. D71 and D81 creation is limited to blank images. Existing images of these formats remain available for read-only browsing and extraction. To create a D64 directly in a connected Ultimate folder, use the separate **File → Create blank D64…** command.

### Save a disk listing

Choose **Save listing** from search results, or mark images in a pane and open **Tools → Disk tools → Save listing**. Switch between **Search results** and **Selected disks** to choose what to save. Check the disks you want and review the entry count. From a comparison, **Save listings** selects both directories. Review the preview and choose **CSV** or **Plain text**. The listing includes the source path, disk label, ID, entry name, type and blocks. CSV prefixes formula-like names with an apostrophe. Check the paths before sharing a listing.

Choose an existing local PC folder and enter a new name without its extension. The viewer adds **.csv** or **.txt** and never replaces a file. **Read only** Safe Mode allows the preview and blocks saving.

### Find a byte or message

**Ctrl+G** jumps to a hexadecimal file offset. For a PRG, you can also choose **C64 address**. If the load address is `$0801`, that address points to file offset 2, immediately after the two-byte header.

Press **Ctrl+F** to search for **Hex bytes** such as `A9 00` or for **PETSCII** text. Use **Previous** and **Next** to step through matches. Drag across either column to select a range. **Ctrl+C** copies hex. **Copy PETSCII** uses the displayed character set.

## Check a download or copy

Right-click a file and choose **Calculate SHA-256 HASH**. Paste the publisher's 64 hexadecimal digits, or one line beginning with the hash from a `.sha256` file, into **Published checksum**.

The calculation reads the entire file, even when the viewer shows only its beginning. For a file inside an archive, compare against the checksum for that member. The whole archive has its own checksum.

To check a transfer, use **Copy hash** on the source file and paste it into the destination file's checksum window. If the checksums differ, check the filenames and versions and repeat the transfer before using the copy.

## Create and edit files

**F7** creates a folder. Enter `Games\Demos` on Windows or `Games/Demos` on Linux to create two levels at once in a local folder. **F9** creates an empty file. Include an extension such as `.txt`. On Windows, right-click empty space and choose **New** to use an installed application's template.

**F4** opens your external editor. Set it under **Tools → Settings → View and files → External editor**. Use `%f` where the filename belongs in the command. Otherwise the path is appended. Leave the field empty for the default editor.

**Shift+F4** opens the built-in editor for UTF-8 text up to 4 MiB. Press **Ctrl+S** or **F2** to save. **Esc** or **F10** closes the editor and prompts about unsaved changes.

## Rename a series

For one name, press **F2**, type the new name and press **Enter**. The extension starts outside the selection. For a batch, mark the items and press **Ctrl+M** or **F2**.

Try **Name mask** `[P]_[C]` and **Extension** `[E]`. Set the counter to start at 1 with step 1 and three digits. In a folder called `Demos`, the first two PRGs become `Demos_001.prg` and `Demos_002.prg`. Choose 1 to 12 digits for the minimum width.

### Build a name mask

Click a token button to insert it at the cursor.

| Token | Inserts |
|---|---|
| `[N]` and `[E]` | Base name and extension |
| `[N2-5]` and `[N-4-]` | Characters 2–5 and last four |
| `[P]` and `[G]` | Parent and grandparent folders |
| `[C10+5:3]` | 010, 015, 020 and so on |
| `[Y-M-D]` and `[hms]` | Modified date and time |
| `[S]` | Size in bytes |

For a name starting with `Disk12`, `[N2]` returns `i`, `[N2,3]` returns `isk` and `[N3-]` keeps everything from the third character onward. The same ranges work on `[E]`. Use `[[]` and `[]]` for literal brackets.

Use `[U]`, `[L]`, `[F]` or `[n]` to switch the following text to uppercase, lowercase, title case or its original case.

### Check the preview

**Find** and **Replace with** apply after the masks. For two plain substitutions, find `IMG_|DSC_` and replace with `Photo_|Shot_`. **Case** applies last.

In regular expression mode, find `^Disk (\d+)` and replace with `Side $1`. This turns `Disk 12.d64` into `Side 12.d64`. The parentheses capture the digits, and `$1` puts those digits back.

Read **Before** and **After**. Click a row to exclude it. The header checkbox toggles all rows. Hover over a red conflict to see what needs fixing. Check for existing names, duplicates, trailing dots and reserved Windows names such as `CON` or `NUL`.

Choose **Rename** when the preview looks right. Use **Ctrl+Z** to undo the batch. To repeat a naming pattern later, pick it from the **Name mask** history.

## Copy, move or drag

**F5** copies and **F6** moves. Review the proposed destination even in single-pane mode. With one file you can enter a new filename. With several files a new destination becomes a folder. Existing files are skipped unless you allow replacement.

### Verify a remote transfer

When copying to or from an Ultimate or another server, check the direction shown below the filename. The counts of new files and matching names come from the open panes when available. Monkey Commander checks the destination again when the job runs.

- **Verify after copy** starts on for every **F5** transfer. Monkey Commander reads the copy back and compares its SHA-256 checksum with the bytes sent. This takes extra time. Clear the box to skip that check for new files in this job only. Replacements are always checked.
- **Overwrite existing files** starts off. Leave it off to keep files with matching names. With **Protect originals** active, you can add new files but cannot replace or move originals.
- **Verify before removing originals** stays on for **F6**. A move between machines checks the destination and confirms the source is unchanged before removing each original. A move on one server can use a direct rename. To keep a protected source, use **F5**.

Ordinary PC-to-PC copies, updates inside archives and imports into disk images use their own dialogs.

### Review names before copying to an Ultimate

An Ultimate can accept a file but later report its name as `?` over FTP. Monkey Commander checks the planned file and folder names, including subfolders, before writing anything. Compatible names need no extra step. To avoid unreadable names it flags non-ASCII characters, including some that may work on your device, and names that would cause problems on Windows.

1. Start the transfer as usual. If a name needs attention, **Review Ultimate names** appears in the Operations Queue. The whole transfer waits, including files with ordinary names.
2. Compare each original with its suggested destination. For example, `Lønningdal.crt` becomes `Lonningdal.crt`. Edit the suggestion or use the circular arrow to restore it. Keep the extension so the file opens as expected. If a suggested name is taken or matches another item, choose a different one.
3. Choose **Use names & copy** to apply the reviewed names on the Ultimate only. **Cancel** stops the entire job before copying. For **Use names & move**, the usual move rules still apply. Use **F5** to keep the originals.

**Retry incomplete…** uses the destinations you approved. This check does not change files already on the Ultimate. See [Backup or restore stopped](#chapter-09) for an existing `?` entry.

### Use the clipboard or drag files

On Linux, use **F5** to copy files and **F6** to move them. Clipboard shortcuts work for text, including paths and checksums. File cut, copy and paste are available on Windows.

For ordinary Windows files, **Ctrl+C** copies and **Ctrl+X** cuts. Go to the destination and press **Ctrl+V**. A cut takes effect on paste. These keys also work with File Explorer. Copying into the same folder adds a “- Copy” suffix.

Drag a filename, icon or marked row onto a folder or into the other pane. Check the highlighted destination. A normal drop in Monkey Commander copies, even on the same drive. Hold **Shift** to move ordinary files. **Ctrl** forces a copy. **Esc** cancels a drag before you drop.

A folder cannot be dropped into itself or one of its subfolders. On Linux, drag between the panes. To drag a file into another app, start the drag in your desktop file manager.

On Windows, drag local files into Explorer or another Windows application, or drop files from Explorer into a pane. For server or archive files, first press **F5** to make local copies.

## Follow the queue

Press **Ctrl+J** to see job progress, skipped items and errors. Jobs run one at a time. **Pause** lets the active job finish and holds the next jobs. Reorder waiting jobs with the arrows, remove one with **×**, or choose **Resume**.

The red **×** on a running job requests cancellation. Completed files stay in place. If you stop a move, some originals may already have moved.

For a remote transfer, expand **File results** to check individual files. Choose it again to collapse the list. **Verified** means the checksums matched. **Copied** means the transfer finished without a read-back check. **Skipped** can mean a file with the same name was already there. Use **Open destination** to inspect the receiving folder.

Click a problem row under **File results**, then choose **Show in folder** to inspect the source or **Show destination** to inspect the receiving side when available. Monkey Commander opens the containing folder in a pane and selects the exact name if it is present. It never runs the file. If the connection has closed, reconnect the original device first.

If a transfer stops, reconnect both sides, then choose **Retry incomplete…**. Review the remaining names and clear any you want to leave for later. For example, choose **Retry 2 files** to send just the two checked files. Completed and skipped files stay out of the retry. See [Recover an interrupted transfer](#chapter-03) for lost connections and recovery copies.

Jobs without a file list still offer **Retry** after cancellation or failure. Check both folders first. **Clear finished** removes queue entries and their results. Keep the entry until you have resolved any errors.

### Check a backup or restore

Expand **File results** for individual files. Backup, test restore and device restore always use SHA-256 verification. Turning off verification for ordinary copies has no effect on these jobs.

- After a backup finishes, choose **Preview restore** to inspect that date.
- After a PC test, use **Open folder** to inspect the recovered files.
- If a job stops, choose **Review backup** or **Review restore…**. Check the files again before retrying.

For a restore, keep the PC backup folder until you have checked the result. Use [Roll back a replacement](#chapter-04) to recover the previous file. **Ctrl+Z** does not undo an Ultimate restore.

### Keep a verified game copy

Jobs from **Copy to and play…** (see [Copy a game to another Ultimate](#chapter-06)) always verify every file with SHA-256. The ordinary copy verification preference has no effect on them. Expand **File results** to see what needs attention. A failed, cancelled, skipped or unconfirmed file keeps **Review launch** unavailable.

**Done** closes the queue and leaves the game on the destination. **Review launch** rechecks the original device and its files, then lets you choose a drive or program. Neither button starts anything. Keep the entry if you want to come back to it with **Ctrl+J**. See [Troubleshooting](#chapter-09) if a file or connection changes.

## Repeat a folder copy

Use **Tools → Repeat copy…** or **Ctrl+J → Repeat copy…** to update the same destination on demand. For example, you can send new demos from Brown Bread Bin’s `/SD/Demos` to Goldie’s `/USB1/Demos` without removing files you keep only on Goldie.

1. Connect the original Ultimate or both Ultimates. Open the source and destination folders in the two panes and activate the **source** pane. One end can be a local PC folder.
2. Open **Repeat copy…**. If you already have saved copies, choose **New from panes…**. Check **From** and **To** carefully. These are the two folders whose contents will be compared, including subfolders.
3. Give the pair a name. Temporary files (`*.tmp`) are excluded by default. You can also exclude text files (`*.txt`). Choose **Save & compare**.
4. Check the saved route and read **Folder comparison**. Choose **Refresh** if either folder has changed. Use **Check hashes** for a content comparison, especially when files have the same size or different clocks. A fresh comparison selects only new files.
5. Select the files to send. Press **F5** or choose **Review copy**. Check the exact destination names and confirm any selected replacements. Choose **Copy & verify** to start the queue job.

| Comparison | What to do |
| --- | --- |
| New | Selected by default. Clear a file to leave it out. |
| Different | Select only the files you want to replace. Use **New only** to clear all replacements. |
| Same size & time | A tentative match. Use **Check hashes** to tell matching content from a same-size edit. |
| Identical | SHA-256 matches. No copy is needed. |
| Target only | Kept at the destination. Repeat copy never deletes these files. |

You can also choose **Save as repeat copy…** on a completed, verified **F5** copy of one folder in the Operations Queue. Check the resulting folder pair before saving. A single file, a move or a copy with skipped items cannot become a saved folder copy.

**Edit saved copy…** changes the name and exclusions. Exclusion changes in the comparison apply to that run unless you save them. **Remove…** forgets the pair and its name changes. It leaves both folders intact. Saved copies run only when you start them. They store no sign-in details or replacement permissions.

For unsupported destination names, review the suggested replacements and choose **Use names & compare**. Keep the file extension and choose a name that is free in the destination folder. You can remember the names for this folder pair or use them once. The source stays unchanged. Expand **Approved destination names** to review a saved mapping. If an unrelated file now occupies that name, choose another free name.

**Protect Ultimate** still allows comparison and hash checks. Device locks and Safe Mode still control writes. Repeat copy checks the original device IDs and the selected files again, and always verifies copied files with SHA-256. If a job stops, choose **Compare again…** in **Ctrl+J** and review the current contents. Earlier verified copies may already be in place.

## Delete and recover

Press **F8** or **Delete** and check the confirmation. On supported drives, local items go to the Windows Recycle Bin or the Linux desktop Trash. If Linux cannot move an item to Trash, it leaves the item in place.

Choose **Undo** in the notification or press **Ctrl+Z** to restore the last recoverable deletion. On Linux, Undo needs the GVfs Trash service and restores only the exact item you deleted. If the service is unavailable, Undo cannot identify the item or the original name is in use, open **Trash** in your desktop file manager. Undo leaves existing files untouched.

You can also undo a move or batch rename. Overwritten files and items merged into existing folders may be impossible to recover.

> [!WARNING]
> **Shift+Delete** and **Shift+F8** delete permanently. Deleting inside an archive or on FTP, FTPS, SFTP or an MTP device is also permanent. Keep a separate copy before editing important files.

## Browse and unpack archives

For a **.lnx** file, follow [Browse a Commodore Lynx archive](#chapter-02). Open it first and use **F5** inside the archive to review the output names and verify each copy.

Press **Enter** on a local ZIP, 7z, RAR, tar.gz or tgz file. Browse folders, preview a member with **F3** and press **F5** to extract selected items. **Backspace** at the archive root returns to its containing folder.

To unpack whole ZIP, 7z, RAR or supported tar archives, select them and press **Alt+F6**. Check the destination and whether each archive gets a separate folder. Leave **Overwrite existing files** off to keep previous versions.

If a ZIP entry is missing or extraction fails, try an empty local folder with no links or junctions. Monkey Commander hides unsafe ZIP paths and checks data integrity during extraction. For a checksum or corruption error, obtain a fresh copy of the archive.

## Create an archive

Mark files or folders, right-click and choose **Create archive**. Pick ZIP, 7z or tar.gz, then check the output folder and filename. **Alt+F5** goes straight to ZIP.

ZIP and 7z offer **Encrypt with password**. ZIP offers three AES strengths. 7z uses AES-256 and can also **Encrypt filenames**. Keep the password somewhere safe. When opening or extracting a protected ZIP or 7z, enter it when prompted.

## Work inside an archive

For an unencrypted ZIP, 7z or tar.gz, open the destination folder inside the archive in one pane. Mark local files or whole folders in the other and press **F5**. You can also drag local items onto the archive or into its open folder.

Inside the archive, **F7** creates a folder, **F9** creates a file and **F2** renames an entry. **F6** moves items within the same archive. Enter an existing folder such as `/Docs` or use `/` for the root.

**Shift+F4** edits UTF-8 text directly. **F4** edits a temporary copy. Save in your external editor, then choose **Save to archive** when Monkey Commander detects the change. **Skip this edit** leaves the archive as it was.

For RAR or protected archives, extract the files before editing. A D64 inside a ZIP is also read-only. See **C64 Ultimate** for adding programs to a standalone D64 or Tapecart volume.

## Measure folders

Select one or more folders and press **Alt+Enter**, or choose **View → Sizes of all folders** for every visible folder. Watch the Size column. An ellipsis means work is pending. A **≥** means the total is a lower bound. Hover for skipped items.

The total counts file lengths, including hidden and nested files. Links and inaccessible items can be skipped. Sort by size to find large folders or choose **Cancel size calculation**. Refreshing or changing folders resets the figures.

## Convert images

Select photos or folders and press **Ctrl+Shift+E**. Folder conversion includes subfolders. Choose JPEG, PNG, WebP, AVIF, BMP, TIFF, GIF, ICO, TGA or QOI. Adjust the available quality, lossless or compression options and check the size estimate.

Try JPEG for a batch of HEIC photos. Transparent areas become white. Choose **Next to the originals** or a destination folder. Keep the `_conv` suffix to identify the copies. Removing it and enabling overwrite can replace same-format originals.

**Keep file modification date** preserves the file timestamp. For JPEG or PNG, **Keep original EXIF** also copies embedded camera data, which can include GPS coordinates. Leave it off when you want to omit that information.

## Find duplicate photos and videos

Choose **Tools → Find duplicate photos and videos**. Select a local folder or SMB share, choose **Photos**, **Videos** or both and click **Scan**. The search groups files with identical sizes and SHA-256 hashes. Resized or recompressed photos can look alike and still differ.

### Which files are compared

- **Photos** include JPG, JPEG, PNG, GIF, WebP, BMP, TIF, TIFF, HEIC, HEIF, HIF, AVIF, DNG, CR2, CR3, NEF and ARW.
- **Videos** include MP4, MOV, MKV, AVI, WMV, WebM, M4V, MTS, M2TS, MPG, MPEG, 3GP, FLV and TS.

The scan skips links, the configured duplicate archive and, on Linux, desktop Trash folders. Empty media files appear among skipped items. Some RAW previews require an installed Windows image codec. A missing thumbnail doesn’t prevent a file from being compared.

### Choose which copies to keep

Select a group, check the paths and click the copy to **Keep**. The suggested keeper is the first path alphabetically whose filename lacks a standalone “Copy” marker. If all have the marker, the first path wins.

Drag a window edge to make room for long paths. Click a photo thumbnail to enlarge it. Use **View skipped** to investigate inaccessible items.

> [!WARNING]
> Review the keepers on every page. Confirmation applies to all groups across all pages.

**Move to archive** is the default. Choose **Review move…** and confirm to move extras to the archive subfolder, initially named `Duplicates`. Change the destination name under **Settings → Search → Duplicate media**. Use `DupeHarbor Duplicates` to share new move journals with DupeHarbor.

**Undo last move…** restores the last archived batch for the scanned folder, skipping occupied destinations.

On Linux, you can select **Move to Trash**, choose **Review copies…** and confirm with **Move to Trash**. Restore those copies through **Trash** in your desktop file manager. On Windows, select **Send to Recycle Bin**, choose **Review recycling…** and restore through the Recycle Bin. Scan again to refresh the list.

## Desktop tools

On Windows, **Shift+F10** opens the Windows context menu for the selection, including installed shell commands such as **Open with** where available. **Ctrl+Alt+Enter** opens Properties for the selected items. Right-click empty space for commands on the folder itself.

On Linux, use **File → Open in file manager** and check properties there. On Windows, **File → Open in Explorer** shows the active folder.

**Ctrl+Shift+P** opens a terminal in the current folder, using `x-terminal-emulator` on Linux or PowerShell on Windows. Inside a local archive, the terminal starts in the folder containing the archive. In an SFTP folder, this shortcut starts an SSH terminal instead.

## Preferences and updates

Use **Tools → Settings** to change startup folders, window behavior, fonts and themes. See **Settings reference** for the defaults, tray controls, editor commands and instructions for moving profiles to another computer.

**Help → Changelog** lets you browse releases or search and filter changes. **About Monkey Commander** shows the version, recent changes and credits.

Finish file operations before upgrading. On Linux, **Help → Check for updates** opens the download page in your browser. Download and verify the new archive, close the old app and extract the new copy. If you installed a launcher, follow `README-Linux.txt` to update it.

On Windows, accepting an update closes Monkey Commander when Windows Setup opens. Setup installs a separate copy if you’re using the portable version.
