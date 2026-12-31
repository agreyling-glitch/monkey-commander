# Game Library

Open **Tools → Game Library…** to build a shelf of games and music. On a connected Ultimate, **C64 → Game Library…** opens it with that machine selected.

![Cover shelf with Saved games selected, launch controls, save thumbnails and version selector](../images/game-library.png "1146 0 31 1146 832 | 137 306 Filter the shelf to games with saves. | 856 101 Check the selected C64 above. | 426 742 Start fresh or continue a saved game. | 371 829 Pick the exact file and launch profile.")

The library remembers where each file lives. You can organize it and play local games in VICE with the C64 switched off. Connect before scanning an Ultimate’s storage, playing on that machine or loading a saved game.

## Play a local game in VICE

Set the executable once on this PC. Other games use the same path. You still review the selected file and confirm trust each time you launch. Start from **Game Library**. In the file panes, **F3** previews a file and **Enter** on a D64 opens the disk directory.

1. Select a **D64** or **PRG** in the Game Library and choose **Play on…**. You can also right-click the game and choose **Play on… → VICE · This PC…**.
2. Select **VICE** and check **Version & source**. Pick a local PC file. For an Ultimate or archive, copy the game to a local folder and add that folder to the library first. Working offline is supported.
3. On first use, choose **Browse…** and select the application from a trusted local VICE installation. On Linux, choose an executable `x64sc` or `x64`. On Windows, choose `x64sc.exe` or `x64.exe`. Check the folder and choose **Use this executable**. This saves the path on this PC without downloading or starting anything.
4. For a disk, **Attach only** puts the working copy in Drive 8 and waits for manual input. **Attach & start** starts its loader. A PRG uses **Start program**.
5. Choose **Review launch…**. Verify the application, source and action. Confirm that you trust both files and choose **Open in VICE**. If either file changes, review it again.

![VICE disk actions and the launch review button](../images/vice-disk.jpg "722 0 0 722 303 | 251 54 Attach only waits for your input in VICE. | 524 264 Review the executable and game before launching.")

VICE runs as a separate application outside Monkey Commander’s Safe Mode. **Read only** blocks creating a working copy. The selected hardware default stays unchanged and a failed launch never falls back to an Ultimate. To play on hardware instead, select a connected machine and continue to the usual C64 review.

Each launch uses a temporary copy. Save anything you need elsewhere in VICE. Close the emulator before exiting Monkey Commander so it can discard that copy.

## Queue music from Game Library

Select **Music**, choose a SID stored on this PC or the selected Ultimate, and use **Add to SID queue** beside Play or on its right-click menu. The player opens on that device. Adding a tune leaves the current program running and does not count as a play. **Play** opens the same subtune and target review as the file pane. After the Ultimate acknowledges playback, the library updates its play history. Closing the player returns you to the library.

Use **Tools → SID player → Playlists** to save an ordered list for later. SID entries that only exist in an online catalogue keep their existing launch route. Use a local or Ultimate copy to include one in a playlist.

## Add your first games

Click **+** (Add games) at the top. Pick a source and check the status at the bottom of the window.

**Add folder…** scans a PC folder and its subfolders. Extract games from archives first. Start with a small folder so you can check the results before adding a collection.

**Scan SD folder** searches the selected Ultimate over FTP. To limit the scan, make its SD folder the active pane before opening the library. If the folder belongs to another C64 or lies outside `/SD`, the scan starts at `/SD`. Hover over the command to check the path.

**Scan USB folder…** lists the USB drives on the selected Ultimate. Open a drive such as **USB1**, then pick a folder such as **DEMOS** and click **Scan folder**. The scan includes subfolders. To scan the whole drive, click **Scan folder** at its top level. If the active pane is already inside a USB folder on this machine, the picker starts there. Use **Up** to choose another drive. If no drive appears, connect one to the Ultimate and click **Refresh folders**.

**Assembly64…** opens the online catalogue. Select a supported file and choose **Add to Game Library**. The entry stays visible offline. Playing it downloads the file on demand. See **Assembly64** for how to keep a local copy.

### What a scan changes

Scanning leaves game files in place. A second scan adds new locations and updates disk sets it recognizes. Existing entries retain their favourites, play history and linked profiles. **Cancel scan** discards the unfinished scan.

The scanner skips links and Windows junctions. An unreadable starting folder stops the scan. If a subfolder is unreadable, the status bar reports a skipped folder. Hover over a shortened status message to read it in full.

After a successful scan the library clears the search and returns to **All games**. Check **Music** for standalone tracks. If a genre filter is still active, choose **All genres** to see titles that have no details yet.

If you plan to change collections, use **Manage → Library Sources…** while both folders are available. A normal scan keeps entries for absent files, so disconnecting an SD card or external drive leaves the catalogue intact. If you deleted a game on your PC, use **Find missing files…** in Library Sources to remove its entry.

### Understand the counts

The status bar counts **games** by title. **Files** counts the individual media files, including separate disk sides and music. **Music titles** includes both soundtracks and standalone music. **Copies** counts extra locations found to hold identical versions.

For example, put these files in one folder and scan it.

- `Quest (Disk 1 of 2).d64`
- `Quest (Disk 2 of 2).d64`
- `Quest (OneLoad64).crt`
- `Quest.sid`

Look for one game, four files and one music title. **Versions** offers a two-disk edition and a cartridge. **Music** lists the SID. The disk images count as one playable version because they form a set.

## Manage library sources

Open **Tools → Game Library…** and click the **Manage** gear at the top, beside **+**. Choose **Library Sources…**. You can manage a PC collection with the Ultimate switched off.

![Library Sources with a sample OneLoad64 folder and an Ultimate SD card](../images/library-sources-tools.jpg "1002 2 32 998 302 | 463 56 Restore an earlier catalogue from Backups. | 315 76 Limit the view to one folder. | 494 90 Check local files for missing games. | 389 171 Verify the full path and counts. | 670 206 Start a replacement preview.")

**All folders** lists local folders, Ultimate storage and Assembly64 entries in your catalogue. A **title** can include several editions. Each **entry** represents one location or one ordered disk set. A title available from two sources counts in both.

**Inferred** means the original scan did not record the starting folder. Check the path and count. If you see several folders for a single collection, use **Choose existing folder…**, browse to their common parent and click **Show collection**. You can also select a smaller subfolder. **All folders** returns to the full list.

**Add folder…** previews new locations without changing existing entries. Use **Replace collection…** on a local folder to upgrade the collection and carry your choices forward. The ordinary **+ → Add folder…** command still scans immediately.

## Replace OneLoad64 v5 with v6

Extract both collections into separate folders. Keep v5 in its original location. The Windows example below covers **Games** and **Extras**. On Linux, browse to the equivalent folders.

1. **Select the old collection**
   Find `C:\C64\OneLoad64-Games-Collection-v5` under **All folders**. Check its entry count and click **Replace collection…**.
2. **Choose the new folder**
   Click **Browse…** or paste `C:\C64\OneLoad64-Games-Collection-v6\OneLoad64-v6-Early-Access`. Choose its **Games** subfolder only if you want to exclude alternative formats such as PRG and BIN.
3. **Preview changes**
   Click **Preview changes** and allow a few minutes for the comparison. **Cancel** leaves the catalogue as it was.

![The migration preview compares v5 and v6 editions, including crunched and uncrunched programs](../images/library-preview.jpg "1002 2 32 998 674 | 559 133 Check the destination folder. | 731 167 Filter the results by change or save status. | 446 372 Compare different editions of one game. | 255 638 Keep older games missing from the new release. | 196 677 Review the full operation.")

### Read the preview

Choose a count above the list to filter it. Search by title, filename or folder name. Hover over a row to compare the full paths, or click it to keep them visible. Filters help you inspect the plan. **Review changes…** always covers the whole selected collection.

| Filter | Meaning |
| --- | --- |
| New | A new entry without a matched original. |
| Updated | A matching edition with different file contents. |
| Unchanged | Identical contents in the same format, even if the path changed. |
| Missing | An original without a counterpart in the new folder. |
| Review | An uncertain or unreadable match. The editions stay separate. |
| Saves | Originals retained for possible save links. These rows also appear in the other counts. |
| Existing | An unmatched destination entry already in the library. It stays in place. |

Monkey Commander compares SHA-256 digests within a format and reads disk sides in order. It then checks filenames and edition folders for updates. For example, a crunched PRG and an uncrunched PRG may have the same filename. Different editions of the same title can give different results.

### Keep history and protect saves

Leave **Keep unmatched originals** selected on your first upgrade. Clearing it forgets unmatched entries without history, linked artwork, custom settings or saves. Check rows marked **Forget**. Files stay on disk.

Matched entries keep their title, favourites, launch counts, preferred version, profiles and artwork links. An original marked **Keep for saves** remains available beside the new version. The library counts its previous launches only once.

> [!IMPORTANT]
> Keep the original files wherever a save or local picture still needs them. Native and Action Replay checkpoints can depend on the path. Monkey Freeze checks the contents of the PRG. Matching titles alone cannot guarantee that a newer edition will load an old save.

![Final replacement review shows the two paths, transfer counts and saved game protection](../images/library-replace.jpg "1002 2 32 998 336 | 615 180 Check the new collection. | 569 221 Read the number of originals retained. | 425 268 Check save protection. | 350 338 Apply only after reviewing both paths.")

4. **Confirm the change**
   Click **Review changes…** and check both paths and the totals. Choose **Back to preview** to make changes or **Replace collection** to confirm.
5. **Verify a favourite**
   Click **Done**. Check **Library inspector → Overview → Location**. Open **Versions** to see retained editions. If there are multiple locations, pick one and click **Preferred** to use it by default.
6. **Check your saves**
   Open **Saved Games** before retiring any old files. For a missing checkpoint, select the original version or check **Unlinked**. You may still see v5 under **All folders** because some originals were kept.

If the scan reports unreadable folders, reconnect the drive or check access. If files or save links changed during review, start a fresh preview. If the catalogue changed on disk, reopen Monkey Commander before trying again.

### Remove a collection

Choose **Remove…** beside the source. Check the selected path and entries. **Keep entries with saved games** is selected when save links are found. Clearing it can leave those saves unlinked. Choose **Review changes… → Remove collection** to forget the selected entries, including their history. The original files and saves stay on disk.

### Undo a change

Before applying a change in **Library Sources**, Monkey Commander backs up the complete catalogue. Open **Backups**, choose the date and time just before the change, click **Restore…** and confirm with **Restore catalogue**. This restores every collection and its preferences to that point. A new backup preserves the catalogue you just replaced.

**Open backup folder** shows the dated files. These backups contain catalogue records and links. Keep a separate copy of your game files, pictures, profiles and saves. If a backup cannot be created, the change stops.

## Find missing files

Deleting a file outside Monkey Commander leaves its entry on the shelf. If you moved one game, right-click it and choose **Locate replacement…**. For a whole collection, use **Replace collection…** to keep its history. Use **Find missing files…** to review and remove missing entries in bulk. Other versions of the same game remain playable.

1. **Choose which folders to check**
   Open **Tools → Game Library… → Manage → Library Sources…**. Start from **All folders** to check the whole local library. To check just one collection, click **Choose existing folder…**, pick its folder and click **Show collection**.
2. **Run the check**
   Click **Find missing files…**. The scan checks local game and music entries, including every side of a disk set. It skips Ultimate SD and USB storage, Assembly64, network shares and virtual locations. You can leave the C64 switched off.
3. **Read the results**
   **All** shows only entries that need attention. Click a status to filter the list or type part of a title, filename or path. Hover over a row to see all its paths.

| Result | What to do |
| --- | --- |
| Missing | Every file in this entry is absent and its folders are accessible. Check the path before selecting it. |
| Incomplete | At least one disk remains. The row identifies a missing side. Restore it and scan again. |
| Unavailable | The drive, folder or file could not be checked safely. Reconnect the drive or check the folder and permissions. |
| Possible saves | A missing entry may have linked saves. This count overlaps **Missing**. Leave protection on if you are unsure. |

### Select a batch

![In this sample library four entries are missing and three can be selected with save protection on](../images/library-missing.jpg "1002 2 32 998 690 | 323 100 Check the folder and totals. | 297 201 Protect possible saves. | 153 259 Select eligible rows. | 572 330 Check play history. | 738 494 Find the missing side. | 279 701 Review the selection count.")

Tick individual entries or click **Select shown** to add every eligible result, including rows below the window. The count beside **Review removal…** includes earlier selections hidden by filters. **Clear selection** clears them all.

In the example, **Frogger** stays protected. **Actionauts** still has a disk and the **Comet Rally** folder is unavailable. **Select shown** ticks three entries. Untick **Moon Patrol** to keep its history and preferences. Two entries remain selected.

> [!IMPORTANT]
> A missing PRG cannot be compared with Monkey Freeze snapshots. Clearing **Keep entries with possible saves** lets you select it and risks unlinking a save. Turning protection back on deselects protected entries.

### Confirm the removal

![After unticking Moon Patrol only Space Courier and Star Port 9 appear in the final review](../images/library-missing-confirm.jpg "1002 2 32 998 239 | 304 95 Confirm how many entries will be removed. | 548 201 Check each full path.")

1. **Review removal…**
   Check every selected path, including those hidden by filters. Choose **Back to results** to adjust the selection or **Cancel** to leave the catalogue unchanged.
2. **Remove selected**
   Monkey Commander rechecks files and save links. If a file returns, a folder becomes unavailable or save protection changes, it stops. Scan again. Otherwise it backs up the catalogue and removes the selected entries, including their history and preferences. Game files and saves stay on disk.
3. **Restore a catalogue if needed**
   Under **Backups**, choose the previous catalogue and click **Restore… → Restore catalogue**. This rolls back the whole library. Restore deleted files separately to their original paths.

## Find a title

Use the two view icons at the top. **Cover shelf** shows box art with controls below. **Library inspector** puts a list beside **Overview**, **Versions**, **Music** and **Config**. Both views share one catalogue. The library remembers your view and category.

Search by title or part of its original name, even after renaming a group. The search ignores case. Sort by **Title**, **Last played** or **Most played**. The genre menu appears as the library finds metadata. A specific genre excludes games with no genre recorded.

Click the star beside a title to add it to **Favourites**. **Recently played** brings the latest launches to the top. For a particular copy, filter by **Local PC**, **Ultimate SD / USB** or **Assembly64**. The same game can appear in all three. Use **Manage → Library Sources…** to narrow the list to one scanned folder.

**All games** excludes standalone music. If a game disappears, clear the search, choose **All genres** and return to **All games**. For a lone SID or MOD, use **Music**.

On Windows, right-click the tray icon and choose a connected C64. Under **Tray shortcuts → Game Library → Recently played…**, select one of the ten most recent titles. The library opens with that title’s last-played version selected. You can check the destination and version before launching.

> [!TIP]
> The top gear, **Manage**, controls the whole library. The gear beside **Profile** offers **Game settings…** and shortcuts for the selected game. **•••** opens more actions for that game.

### Adjust the cover shelf

Drag **Cover size** below the filters to fit more games across the shelf or enlarge the artwork. The scale runs from 80% to 160%. Click the percentage to return to 100%. In a narrow window, use **Manage → Library settings… → Cover shelf**. The library remembers your choices.

![A sample shelf with an incomplete disk set and a missing cartridge that has another version](../images/library-badges.jpg "1002 2 32 996 449 | 105 462 Adjust the size of every cover. | 699 275 Check which disk is missing. | 869 275 The selected cartridge is missing. | 929 296 Two game versions share this title. | 935 123 A star marks a favourite.")

Under **Cover shelf**, clear **Show cover badges** for plain covers or switch individual badges on and off.

| Badge | How to read it |
|---|---|
| Favourites | A gold star applies to the whole title. Press **Ctrl+D** to toggle it. |
| Saved games | Shows save and Monkey Freeze information. A play symbol means **Continue** is available for this version. |
| Versions | **×2** means two distinct editions. Identical copies count once. A linked soundtrack does not add another game edition. |
| Format and source | **D64 · PC** is a local disk image. **SD** and **USB** identify storage on the Ultimate. **A64** means Assembly64. |
| Missing files | **Missing** means the local files are gone. **Incomplete** means only part of a disk set was found. |

Local file checks run as you browse. An inaccessible folder can be offline. Reconnect the drive and run **Manage → Library Sources… → Find missing files…** before removing entries.

## Use the game menu

Right-click a cover or an inspector row. The game under the pointer becomes the selection. If it was already selected, the library keeps your version and disk. You can also press **Shift+F10** or click **•••** on the shelf.

![The game menu for a local copy of 10th Frame with C64 Goldie selected](../images/library-game-menu.jpg "1002 375 117 365 614 | 678 179 Check the source and destination. | 572 245 Launch the selected version. | 618 278 Pick a C64 for one launch. | 617 403 Inspect the versions. | 617 531 Enlarge or replace the cover. | 622 692 Review a library removal.")

**Read the heading first.** In this example **10th Frame.crt** is on the PC. **Play** sends it to **C64 Goldie**. For an SD or USB copy the heading names the Ultimate holding the file. For a disk set, check the disk number. Hover over the heading for the full path or release location.

If **Play** is dimmed, hover over it to find out why. You can still use the library and file commands. Short windows hide the section headings to make room for the commands.

| To do this | Choose |
|---|---|
| Switch editions or compare locations | **Versions & copies**. A tick marks the current copy and a star marks the preferred one. Use **Select disk** for another side. For one file, choose **Manage versions…**. |
| Prepare several sides for swapping | **Use as disk set** for a grouped edition on the selected Ultimate. |
| Resume a game | **Continue** to review the latest playable save, or **Saved Games…** to browse. |
| Adjust controls, lighting or a profile | **Game settings…**. Check the selected edition before changing a version override. |
| Change the display name | **Rename title…** or **F2**. All editions share the new title. Filenames stay the same. |
| Correct a match or a picture | **Game details…** for metadata, or **Artwork** for covers and screenshots. |
| Find a local file | **Open containing folder** opens its folder. **Copy file path** copies the selected side’s location. |

The commands depend on the source and format. For an Assembly64 entry, use **Copy release location** or **Download a local copy…**. Pick a folder with no file of the same name. The download leaves the Assembly64 entry intact. Scan the destination folder to add the PC copy to your library.

## Play on the right C64

1. **Select the destination**
   Check the device at the top. If disconnected, click **Connect Ultimate…** at the bottom. An SD or USB game needs the C64 that holds it.
2. **Select the edition**
   Click the title once. Check **Version**, the source and, for a disk set, the disk number. In the inspector, **Overview → Location** shows the path.
3. **Choose how to start**
   Save any work on the target first. Starting a program or loading a save can reset that C64 and discard unsaved progress.

**Play** runs a PRG, P00, CRT or supported OneLoad64 BIN. For a PRG, **Enter** still uses **Play**. To check the destination first, choose **Play on…** from the game menu and review **Run program**. **Load only** stays unavailable until the Ultimate can confirm support.

### Review a disk before playing

On a larger window, the left side of the review shows the cover, the selected version and the connected Ultimates. Choose **Commands** to find a game action or recent mount, or **Queue** to check an operation. The shortcuts shown follow your keyboard settings. On smaller windows, close the review to reach the library toolbar.

Switch between **Use as disk set** and **Play on…** to keep your disk order, starting side and drive while you decide how to start. Switching screens does not mount or reset anything. Changing **Version** starts a fresh review when that action is available. Check the target again. For a verified copy, the version is fixed to keep the launch tied to the files that passed verification.

Select a disk and press **Enter** or click its launch button. **Play on** opens for that one side. Check the C64, file and drive before you confirm. Choose **Drive A** or **Drive B** to match the game’s instructions. Many loaders expect device 8, usually Drive A.

| Action | What happens |
| --- | --- |
| **Mount only** | Inserts the image read-only. The C64 keeps running. Use this for a disk change or to type your own loading commands. |
| **Mount & run** | Inserts the image read-only and starts the selected PRG when you confirm **Reset & run**. The reset ends the current program. |

A D64 opens with **Mount & run** selected when a readable program is available. Use **Mount in A** to open it with **Mount only** selected instead. Other formats default to **Mount only**. On D64, D71 and D81 images, click anywhere on a program row to select the loader. If two programs have the same name, check their PRG numbers and sizes. Monkey Commander remembers the exact directory entry you select. Read the highlighted reset warning and confirm the device, drive and program before choosing **Reset & run**.

If the directory contains no readable PRG, **Mount only** is selected automatically. G64, G71 and firmware-supported G81 images also use **Mount only**. For automatic side controls, start with **Use as disk set** instead of opening one side.

The drive must be enabled and either empty or holding a disk that Monkey Commander knows is read-only. Save any changes and eject writable, temporary or unknown mounts in **Drives** before continuing. If the disk or drive changes during review, check the new selection before trying again.

If you need to save high scores or work on a disk, use a writable copy through **C64 Ultimate…** in the file pane. A library mount always uses read-only mode.

### Send one game to a second Ultimate

Suppose the library normally plays on the living-room C64 and you want to try a game on the desk C64. Connect both machines and check their names in the device list.

1. **Choose the file**
   Right-click the game. Select a **Local PC** copy under **Versions & copies** if necessary. Reopen the menu and verify the filename. An SD or USB entry can only run on the Ultimate holding that file.
2. **Check the other machine**
   Save any work on the desk C64. Point to **Play on…** and read the destinations under **Use once for this launch**. For a disk that defaults to **Mount only**, look for **Mount on…**.
3. **Choose the desk C64**
   For a PRG or disk, review the action on the desk C64 before confirming it. Other formats can start immediately. Follow any Monkey Freeze prompts. The device at the top of the library stays on the living-room C64.

For a permanent preference, choose **Play on… → Set default C64** and select a machine. This selects the device without launching a game. The library uses it when you reopen from **Tools** with that device connected. Choose **No default** to clear the preference. Opening the library from a specific C64 selects that machine for the session.

> [!TIP]
> After a one-time launch, select the same C64 at the top before mounting disk 2 or loading a save. If the current device disconnects while another is connected, the selector reads **Offline**. Reconnect the original machine or choose another one explicitly.

### Copy a game to another Ultimate

Use **Copy to and play…** to keep a playable copy on the destination. For example, copy both sides of a game from the living-room C64 to the desk C64 while the desk C64 continues running. Your selected library version and default Ultimate stay the same.

The queue’s verification bar counts files that passed SHA-256. Keep the original version selected to see its library panel beside the queue in a larger window. Use **Done** to leave the copy on the destination, or **Review launch** to check how to start it. Neither action starts the program.

1. Select a PRG, a disk image or a complete disk version. Right-click the game or open **•••** and choose **Copy to and play…**. You can also press **Ctrl+P** with focus on the shelf or inspector and search for the title and destination.
2. Check **From** and **To**. A PC or [Assembly64](#chapter-07) source needs one connected Ultimate. For a copy between two machines, connect both and select a different machine as the destination. Two addresses for the same device count as one machine.
3. Choose **Browse…** to change the parent folder, then **Use folder**. Check **New folder** and every filename. If the folder exists, **Use new folder** suggests an unused name. You can still edit it. Existing files are never replaced.
   If a folder name may be unreadable over FTP, choose **Use suggestion** or type a compatible name. For affected files, review **Copy as**, keep each extension and select **Use these filenames on the Ultimate**. The source names and game library entries stay unchanged.
4. Choose **Copy & verify**. Open **File results** in the Operations Queue to follow each file. SHA-256 verification is required for every selected file, including extras. The copy never mounts a disk, starts a program or resets either C64.
5. Choose **Done** to leave the copy on the device or **Review launch** to check the device and files again. Return with **Ctrl+J** while the completed job is still in the queue.

For a set, select the starting side and drive. **Start set** mounts read-only and keeps the C64 running. **Join current** adopts a matching read-only side. For one disk, **Mount only** also leaves the current program running. To start a loader, choose **Mount & run**, select the PRG and confirm **Reset & run**. A standalone PRG has a separate **Run program** button. Save your work before using either run command.

Clearing a finished entry or exiting Monkey Commander leaves the files on the Ultimate. To keep a permanent library entry, add the destination folder to your library.

### When Play is unavailable

Hover over the launch button. **Checking this PRG version…** means the library is testing the local file for Monkey Freeze. Wait for that check, a pending scan or a save operation to finish. Resume a paused game before starting another.

For an **Incomplete** local set, a missing side cannot start. Other sides remain available. Choose **Locate replacement…** to repair the local entry. For a grouped set on an Ultimate, use **Locate…** as described below.

If both C64s have `/SD/Games/Quest.prg`, the path alone cannot tell you which copy you chose. Use **Versions** and hover over an entry to read its location. Select the matching device. To play on the other machine, use **Copy to and play…**, a PC copy or a version already on that machine.

### Change disks during play

Keep images of the same format in one folder. Names like `Quest (Disk 1 of 2).d64` and `Quest (Disk 2 of 2).d64` give you one version with a **Disk** selector. The scanner also recognizes labels such as `Disc 2` and `Side B`.

If you see two versions instead of a disk selector, check that the part before the disk label is identical, including capitalization. Put the label at the end, just before the extension. Use one or two digits, or a single letter. Disk numbers sort numerically, so disk 10 follows disk 9.

For a PC copy, select the next disk when prompted. Open **Play on**, choose the same drive and confirm **Mount only**. Return to the game and follow its prompt.

For swaps from Live View, keep the images together on one Ultimate. If the images have unrelated names, create a set from the C64 FTP pane as described in [Switch disks during a game](#chapter-04).

1. **Choose one edition**
   Select the verified C64 holding the files. In **Versions & copies**, choose its grouped edition. Open the game menu and choose **Use as disk set**. Check every side, especially if you keep copies on two machines.
2. **Check the paths**
   If a side is missing or repeats another image, choose **Locate…**. The list opens in that side’s folder on the same Ultimate. Click a folder to open it or use the up arrow to visit its parent. Disks marked **Already in this set** are unavailable.
   Select the replacement image or type its full path, such as `/SD/Games/Quest/Side B.d64`. Leave out the FTP address. Click **Use disk** to recheck this set or **Cancel** to return to the disk order. Your files and the original library entry stay in place.
3. **Set the order and drive**
   Arrange the sides in the order the game asks for them. Choose drive A or B and the side to start on. Finish saving before replacing a disk.

| If you want to… | Choose |
| --- | --- |
| Insert a side and keep the C64 running | **Start set**. This mounts the selected side read-only without a reset. |
| Continue a game with a side already in the drive | Select that side, then **Join current**. The full path must match a member that Monkey Commander knows is mounted read-only. Joining leaves the drive and program alone. |
| Start the game from a loader | **Mount & run…**. Review the ordered set in **Play on**, choose the PRG and confirm **Reset & run** when you are ready to restart the C64. |

When the game asks for another disk, wait for drive activity to finish. In **Live View**, use **Previous disk** or **Next disk**, press **Alt+Left** or **Alt+Right**, or click the disk number to pick a side. If both drives have sets, the shortcuts use A first. You can also select a side from the C64 menu or that Ultimate’s Windows tray menu.

The set is saved under **C64 → Disk sets…** after a successful start, join or run. Opening one disk separately and mounting it ends the active set on that drive. See [Switch disks during a game](#chapter-04) for saved sets and reconnecting.

### Play music

**Music** lists SID and Amiga MOD files, including standalone tracks. In the inspector choose **Music** and a track, then **Play soundtrack**. For a game with linked music, **Soundtrack** and **Game** switch between the two. Playback uses the selected Ultimate and can interrupt a running game.

## Choose a default version

Several editions can share one shelf entry, star, artwork and play history. Choose **Version** on the shelf or **Versions** in the inspector. If identical copies have been found, choose a location in the inspector. Click **Preferred** to remember that version and location. Click again to clear it. Music has its own preference.

You can also right-click the title, select the exact copy under **Versions & copies**, then reopen that submenu and choose **Make preferred version**. A star beside a location marks the preference. **Clear preferred version** returns the choice to the format priority.

For titles without a preference, open **Manage → Library settings… → Format priority**. The options below appear in the default order. Select one to move it to the front. The others retain their relative order.

| Priority | Formats |
| --- | --- |
| Cartridge | CRT |
| Program | PRG or P00 |
| Disk | D64, D71 or D81 |
| GCR disk | G64, G71 or G81 |
| BIN | Supported OneLoad64 ROM |

For example, select **Program** if you normally use Monkey Freeze. Where available, a program comes first. A title with its cartridge marked **Preferred** still opens on the cartridge. Check that the program is an eligible local PRG before using the freezer.

## Compare versions and locations

Right-click a game and choose **Versions & copies → Manage versions…**. For a single file, **Manage versions…** appears directly on the game menu. You can also use the gear beside **Profile** on the shelf or **Manage…** in the inspector.

The sample library has three copies of **Agent USA.crt**. Read **Source** to tell the PC copy from those on **C64 Goldie** and **C64 Brown Bread Bin**. The two PRGs are both local, so use **Folder** to distinguish them.

**Source** identifies the machine holding the file. Changing the play destination leaves that name alone. Saved connections work offline, including a configured Wi-Fi address. If the library cannot identify a single machine, it shows the host address. Hover over a shortened name to read it in full.

![The same cartridge on a PC and two C64 Ultimates](../images/library-versions-devices.jpg "1002 64 80 874 642 | 365 257 Select the cartridge on the PC. | 575 301 Find the copy on C64 Goldie. | 435 345 Identify the second Ultimate. | 782 389 Compare the PRG folders. | 269 583 Copy the selected location.")

1. **Select a row**
   Click anywhere on a row to select that location. **Plays** counts launches from that particular entry. Selecting a row leaves the C64 running as it was.
2. **Check the full path**
   Read **Selected location** below the table. A disk set lists each side in order. Use the copy icon to copy the full path or all paths in the set, one per line.
3. **Keep your choice**
   Choose **Make preferred** to mark the location with a star. **Clear preferred** restores the usual format order. Click **Done** to return to the selected edition. You can also choose **Done** without changing the preference.

### Check duplicate copies

The library compares local copies of the same title and format in the background using SHA-256. Identical copies share a version with a locations menu. All original files stay in place.

In **Manage versions**, choose **Check copies across sources…** to read all versions of this title, including connected SD and USB files and Assembly64 downloads. Use it when you need to know whether two files with the same name really are the same release.

The comparison includes every side of a disk set in order. Different formats stay separate even if they play the same game. Empty, unreadable and oversized files stay separate too. The comparison limit is 64 MiB per local, SD or USB file and 32 MiB per Assembly64 file.

Read **Checked … of … locations** above the buttons or in the status bar. Identical files appear together as **Copy 1 of 2**, **Copy 2 of 2** and so on. They count as one version. If some are unavailable, reconnect the relevant storage and run the check again. Results last for this session and a new scan clears them.

### Correct a grouping

The scanner ignores case, converts underscores to spaces and removes familiar trailing labels such as `(OneLoad64)`, `(crunched)` and `[t+3]`. It keeps sequel numbers and region names. For example, `Quest II` and `Quest (USA)` remain distinct from `Quest`.

In **Manage versions**, check the selected location before choosing an action.

- **Rename…** changes how the whole group appears in the library. Enter up to 100 characters and choose **Rename title**.
- **Split…** gives one file or disk set its own shelf entry. Check the path and choose **Split version**. The original files stay in place.
- **Merge…** moves the whole group under another title. Type part of the destination title to see up to six matches. Hover to check a location, select the result and choose **Merge titles**. **Cancel** returns to the table without merging.

To move only one edition to another group, split that edition first. Select the new entry and merge it into the intended title. The destination supplies the group name and profile. A different profile from the incoming group can become a version override. Recheck **Preferred** and **Config** after merging.

## Reconnect a moved game

Use **Locate replacement…** when you move or rename a local file and want to keep its library entry. For this example, the first side of **Actionauts** moved to another folder. The other side is still in place.

1. **Check the version**
   Right-click the title and verify the format and filename. If necessary, choose the correct copy under **Versions & copies**. Open **Locate replacement…**.
2. **Match the sides**
   Click **Browse…** beside **Disk 1** or paste its full new path. Leave **Disk 2** unchanged if its file hasn’t moved. Keep the same edition, format and disk order.
3. **Update the entry**
   Check every path and click **Update location**. Each disk needs a different, accessible local file. A file already listed under another entry cannot be reused.

![Locate replacement shows the original locations and one editable path per disk](../images/library-locate.jpg "1002 206 191 590 420 | 396 303 Read the original path above each field. | 654 372 Browse for the first side. | 654 470 Keep the second side in its original slot. | 470 581 Apply all paths together.")

The entry keeps its title, favourite, play history, profile and artwork links. Check **Saved Games** afterwards. A save tied to the old path or different file contents may no longer match. Keep the original files until you have verified the new locations.

## Remove a game from the library

Right-click and choose **Remove from library…**, press **Delete**, or click **Remove** in the inspector. Check the list before confirming. A disk set counts as one entry, even if you had disk 2 selected.

![Removing just the Archon cartridge leaves its disk version and soundtrack in the sample library](../images/library-remove.jpg "1002 206 241 590 320 | 727 325 Leave this clear to keep the other versions. | 653 407 Verify the exact file. | 502 531 Confirm only the listed location.")

- **Remove one copy.** Leave **Remove all versions and copies** clear. In this example **Remove from library** forgets the missing cartridge. The D64 and SID remain.
- **Remove the whole title.** Tick **Remove all versions and copies**. Review every location, including linked soundtracks, then choose **Remove all versions**.
- **Keep the entry.** Click **Cancel** if you plan to reconnect a drive or locate a replacement.

Removal forgets the listed entries and their play history. Game files and saves stay on disk. Saves may lose their links. A later scan can add files again without restoring their earlier history.

### Undo a removal or location change

Click **Undo** within 12 seconds, before editing or playing another game. If the catalogue has changed or the prompt has closed, use **Manage → Library Sources… → Backups**. Choose the backup just before the change and review it carefully. Restoring a backup rolls back the entire catalogue.

## Set up a game profile

Right-click a cover or inspector row and choose **Game settings…**. On the shelf, you can also choose **Game settings…** from **•••** or the gear beside **Profile**.

Check the format, source and file under the title. For a disk set, check the disk number too. Hover over the file information to read the path.

The source tells you where the game is stored. The name beside **Review configuration…** tells you which C64 you will configure. If you see **Offline**, you can still edit the links. Connect the Ultimate before reviewing them.

**Done** closes the window. The library saves your choices automatically. Linking a profile alone does not change the C64. **Play** uses the current hardware configuration.

![Game settings for 10th Frame with example lighting and hardware profiles](../images/library-game-settings.jpg "1002 75 145 853 511 | 470 242 Check the selected copy. | 363 382 Choose a joystick port order. | 339 520 Link a lighting preset. | 727 376 Set the profile for all versions. | 727 448 Override just this copy. | 844 527 Check which C64 you will configure.")

### Link and apply a hardware profile

1. **Save a profile**
   Use **C64 → Configuration… → Profiles → New profile**. For example, keep one profile for games that use a 1541 drive and another for a disk edition that needs a 1581.
2. **Set the default**
   In **Game settings**, choose a **Game profile**. This links the profile to every version of the title.
3. **Make an exception**
   Select the copy in the library and choose a **Version override**. For a disk set, the override covers all its disks. An asterisk beside **Profile** on the shelf marks an override.
4. **Apply before playing**
   Check the C64 name, click **Review configuration…** and apply the changes in Configuration. Applied changes stay in place after the game. The inspector also offers **Config → Override** and **Review…**.

Choose **Use game profile** to clear an override. Choose **Current settings** to unlink the title’s default. Existing overrides stay in place.

If you see **Missing profile**, restore or import the file through Configuration, reopen the library and select it again.

### Joystick ports and lighting

Under **Controls & lighting**, click **Auto** to learn the Ultimate’s port order on the next launch. Choose **Normal** for the standard order or **Swapped** to exchange ports 1 and 2. The check mark shows the active choice. The shelf joystick selector and the **Joystick ports** menu on the launch button control the same preference.

Swapping ports through Monkey Commander while the game is active updates the preference for all its versions. Special modes such as WASD are left alone. Set PC controller bindings separately in Live View.

Save a preset in **C64 → Lighting…**. Choose it under **Lighting preset** for all versions, or right-click the launch button and choose **Lighting**. It applies after a regular game launch and stays active until changed. **Leave unchanged** removes the association. Replacing a preset changes it for every linked game.

Mounting a disk alone leaves lighting and joystick settings alone. Soundtracks, Monkey Freeze and Action Replay launches also skip the lighting preset.

If the status bar shows **Started** followed by a lighting or joystick warning, check the running C64 before clicking **Play** again. The game can start successfully even if a hardware change fails.

## Pick up where you left off

For a compatible local single-load PRG, **Launch with Monkey Freeze** starts a temporary freezer cartridge by default. Clear the box for an ordinary launch. **Switch to PRG**, when offered, selects a compatible version without starting it. Hover over the compatibility label for details.

**Saved games** filters the library to titles with saves. On the shelf, click a save thumbnail to enlarge it. A teal outline marks the last loaded Monkey Freeze save when known. Right-click a Monkey Freeze thumbnail to load, rename, use it as the cover, review history or delete it.

**Continue** loads the latest playable save. To choose one visually, open **Continue playing**. It shows the newest compatible save per game. Search by title or save name, then sort by newest save, oldest save or title.

| In Continue playing | Keyboard or Windows gamepad |
| --- | --- |
| Move | Arrows or D-pad |
| Preview | Space or X |
| Continue | Enter or A |
| Browse saves | Gamepad Y or **••• → Saved games** |

On Linux, use the keyboard or click the controls. On Windows, the library uses the first connected XInput controller. Give the library window focus, close any open menus and leave the search field before using the D-pad.

### Find a specific save

Choose **View all** beside a game’s saves. The gallery combines editions. Use **All versions** to narrow the list to one file or disk set. **Missing versions** appears when the library can associate a save with a title but cannot find an exact source.

Open **Saved Games** at the top for the whole collection. Search for a game, save name or `slot 3`. Choose **Unlinked** to find saves with no matching version. **Refresh** rechecks the files if you added or moved saves outside the app.

Monkey Freeze checks the contents of the local PRG. A matching title alone cannot establish compatibility. Native and Action Replay checkpoints use the original path, ordered disk set or Assembly64 release and file IDs. Moving a file or choosing a different copy can change which checkpoints appear.

**Save history** shows earlier captures. **Advanced** contains capture and compatibility controls. Right-click **Play** on a PRG and choose **Saved Games…** to go straight to that version.

### Set defaults for future games

Open **Manage → Library settings…**. Changes are saved automatically on this PC.

| Section | Use it to |
| --- | --- |
| Monkey Freeze | Remember the launch choice per version, control automatic resume, confirm C64 resets or show technical information. |
| Advanced settings | Keep up to 20 previous saves per slot, retain live restore backups, review history or choose an Action Replay cartridge. |
| Developer tools | Enable diagnostics, hardware tracking, test cartridges and compatibility reports. |

See **Freeze a game** for defaults, restore checks, import options and instructions for each save method.

## Inspect the artwork

Double-click a cover or press **F3**. Switch between **Cover** and **Screenshot**. **←** and **→** browse the filtered list without changing your launch selection. **Esc** closes the viewer.

Point at a detail and turn the wheel to zoom around it. Use **+** and **−** for centered zoom. Drag to pan. Double-click or choose **Fit** to reset. The viewer’s 100% means the picture fits the window. You can zoom to 16 times that size.

The bottom line shows the image dimensions and source. **Cached preview** means the original is unavailable. Reconnect to the source and reopen the picture for more detail. The viewer scales large images to the graphics device’s limit or 4096 pixels on the longer side, whichever is smaller.

### Use your own cover

Place `Quest.jpg` beside `Quest.d64` before scanning, or use `cover.png` as the folder default. A title-specific picture wins over the folder default. For `Quest (Disk 1 of 2).d64`, use the shared title `Quest.jpg`.

Use a PNG, JPEG or WebP file up to 12 MiB. To pick another picture, use **••• → Artwork → Choose custom cover…** or the inspector’s **Overview** tab. Keep the picture at that location. A cached shelf thumbnail can remain visible after the original has moved.

To use a moment from play, choose **••• → Artwork → Use saved screenshot…**, enlarge a save image and choose **Use as cover**. **Restore cover** returns all versions to matched artwork and keeps the local file. This choice survives rescanning.

### Correct a title’s details

In **Overview**, read the year, genre, credits and description. **Read synopsis · Wikipedia** fetches and caches an English introduction when a linked article exists. Check the edition before relying on the date or credits.

Right-click a game and choose **Game details…**, or open **Details…** from **Overview**. You can correct the picture and the game information independently.

**Automatic** follows your artwork preferences. **None** switches off online pictures for this title. A linked local cover keeps its place on the shelf unless you tick **Replace local cover link on save**. This removes the link and leaves the original file on disk.

![Choosing a cover for Frogger without changing its credits](../images/library-details.jpg "1002 44 80 914 642 | 702 143 Try a shorter search. | 374 358 Check the large preview. | 376 491 Browse the next three pictures. | 315 570 Select the matching edition. | 801 263 Check the Wikidata record.")

1. **Find a match**
   Try a shorter or alternate spelling. In the illustration, searching for **Frog** finds seven pictures. The title on the shelf stays **Frogger**.
2. **Compare the pictures**
   Use the arrows to browse. Click a thumbnail to see it at a larger size. A tick marks your choice. Check the region and hover for the full name. Some editions have only a screenshot. **Not cached** means the image is unavailable in cached-only mode.
3. **Check the credits**
   **Wikidata match** shows up to 80 results for the same search. Check the year, publisher and ID, or choose **Clear details** for a blank entry. You can edit the year, genre, publisher and developer and enter a description of up to 3,000 characters.
4. **Save or discard**
   Choose **Save details** to apply your choices to every version of this title. **Cancel** discards the draft. **Reset** followed by **Save details** restores automatic matching for both the artwork and the game information.

## Fill gaps across the shelf

Open **Manage → Artwork & data… → Coverage**. Search **Missing artwork**, **Missing details** or **Review**. Counts cover grouped games and include images available for download. Music-only titles are excluded.

**Review** flags ambiguous matches, such as two editions with the same title. A game can appear under several filters. A title with one known field counts as having details, so inspect **Overview** if you need a particular credit.

1. **Find a candidate**
   Click **Match…** beside a title or choose **Match sources…** from the gear beside **Profile**. Search GameBase64 or CSDb. The search sends the displayed title to Assembly64. Use a short title without quotes or backslashes.
2. **Check the edition**
   **Verify…** checks the ID and title with the provider. Compare the date, publisher or release group, then choose **Use this match**.
3. **Correct a bad match**
   Choose **Ignore GameBase64** or **Unlink CSDb**. **Automatic matching** clears manual source links. Corrections saved in **Details…** remain.

The same number can identify unrelated games in GameBase64 and CSDb. Check the source as well as the ID. A CSDb group is credited for its release and can differ from the game’s original publisher. If verification reports a title mismatch, choose another release or enter the details manually.

### Import local artwork

In **Sources & cache**, choose **Import GameBase64…** and select the extracted folder containing the `.mdb` database and images. The library matches known GameBase64 IDs or unique titles. If two editions share a title, open **Match sources…**, inspect **Local GameBase64** and click **Use** beside the right edition.

For a folder of pictures without a database, put `Quest.jpg` in the chosen folder and `Quest.png` in its `Screenshots` subfolder. Use one picture of each kind per title. Duplicate choices of the same kind can leave the match unresolved.

The importer recognizes JPEG, PNG, WebP, GIF and BMP images. Each successful import replaces the previous local index. Keep the original pictures in place and reimport after moving them. You can still choose imported records while offline.

## Sources and offline use

The library downloads public artwork and game indexes on first use. It matches games locally. Image requests identify the artwork you view. The automatic matching process keeps your catalogue, paths and file hashes on your PC.

**Manage → Artwork & data… → Sources & cache** shows provider counts. These overlap because a game can use several sources. Defaults favor GameBase64 where available. Local covers and your edits take precedence.

| Preference | Effect when enabled |
| --- | --- |
| Libretro boxes | Try a Libretro cover before GameBase64 box art. |
| Wikidata credits | Keep Wikidata fields and fill gaps from GameBase64. |
| CSDb screenshots | Try the linked CSDb screenshot first when choosing a screenshot. |

### Refresh or clear the cache

Use **Refresh indexes** to update the Libretro and Wikidata lists. A failed refresh keeps the previous entries. **Retry missing images** lets the shelf request pictures again as they come into view.

Before going offline, browse the titles you want and open important pictures and synopses. Enable **Use cached artwork and data only** to stop new online lookups for artwork and details. Existing requests can finish. This setting leaves Assembly64 downloads and Ultimate storage access independent.

**Media cache** reports space used by downloaded images and synopses. **Clear cache… → Confirm clear** removes these files. Indexes, original pictures, saved matches and games are kept. Online browsing can download pictures again.

## Take your library to another PC

Open **Game Library → Manage → Portable library…** to make a verified ZIP or inspect one before importing it. This is useful when the games are already on a drive you will attach to the other PC.

### Create a portable library

1. Choose a local folder in **Save archive to**. The catalogue includes titles, versions, favourites, play history and links to media.
2. Review **Artwork**. Available local covers are selected by default. **Named profiles** and **Saved games** are optional. Select individual supported standalone Monkey Freeze PRG saves. These may contain game memory and a screenshot. The sizes beside the selected items and the total above them show the uncompressed contents, including converted covers. The final ZIP size can differ.
3. Choose **Create & verify**. Monkey Commander checks the ZIP and its SHA-256 hashes before publishing a new dated archive. Keep a separate copy of the original game files.

Game media, ROMs, native and Action Replay checkpoints, expansion memory and recovery profiles stay out of the ZIP. Connections, credentials, Safe Mode and device locks stay on the original PC. Remote and Assembly64 entries travel as offline filenames.

### Preview and open a separate copy

1. On the receiving PC, choose **Preview import…** and select the ZIP. You can also use **Review import…** immediately after export. Only open archives from a trusted source. Hashes can detect damaged files but cannot establish who made the archive.
2. Choose where to create the new **Imported library** folder. Use **Relink…** to point a media group at its local game folder and check the match count. **Clear** leaves a group offline. You can reconnect missing files later in **Library Sources**.
3. Choose **Import as a copy**. Monkey Commander checks the archive again and writes to a new folder. The main library and existing files are kept. Importing does not apply a profile or start a game.
4. Choose **Open imported copy** to switch libraries for this session. Use **Manage → Return to main library** to switch back. After restarting, use **Portable library… → Open imported folder…** and select the imported folder. Keep its catalogue, supporting files and `portable-origin.sha256` together.

**Read only** allows archive preview. Creating and importing a library require permission to write new PC files.

## Back up the catalogue

Close Monkey Commander before copying library data. Open `%APPDATA%\Monkey Commander` on Windows or `~/.config/Monkey Commander` on Linux. See [Find and back up your files](#chapter-11) for custom locations. The main app’s **Settings → Export…** saves Assembly64 searches and favourites. Back up these library files separately.

| File or folder | Contents |
| --- | --- |
| game-library.json | Catalogue, corrections, preferences, play history and lighting presets |
| Library backups | Dated catalogue snapshots created by Library Sources |
| Game saves | Native and Action Replay checkpoints |
| Game covers | Cached thumbnails of local artwork |
| Saved game covers | Pictures chosen from saves |
| Game metadata | Source indexes, downloaded artwork and synopses |
| Ultimate profiles | Profiles linked to games and versions |

Keep a separate backup of the original game files, custom images and saved games. Preserve folder paths where possible. On a new PC, check **Location** and **Profile** before playing.

When upgrading a catalogue from before version grouping, the library keeps the original as `game-library.before-versions.json`. Restoring that file as `game-library.json` rolls back later catalogue edits. Close the app and keep a copy of the current file first.
