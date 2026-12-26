# Game Library

Open **Tools → Game Library…** to build a shelf of games and music. On a connected Ultimate, **C64 → Game Library…** opens it with that machine selected.

![Cover shelf with Saved games selected, launch controls, save thumbnails and version selector](../images/game-library.png "1146 0 31 1146 832 | 137 306 Filter the shelf to games with saves. | 856 101 Check the selected C64 above. | 426 742 Start fresh or continue a saved game. | 371 829 Pick the exact file and launch profile.")

The library remembers where each file lives. You can organize it with the C64 switched off. Connect before you scan its SD card, play a game or load a save.

## Add your first games

Click **+** (Add games) at the top. Pick a source and check the status at the bottom of the window.

**Add folder…** scans a PC folder and its subfolders. Extract games from archives first. Start with a small folder so you can check the results before adding a collection.

**Scan SD folder** searches the selected Ultimate over FTP. To limit the scan, make its SD folder the active pane before opening the library. If the folder belongs to another C64 or lies outside `/SD`, the scan starts at `/SD`. Hover over the command to check the path.

**Assembly64…** opens the online catalogue. Select a supported file and choose **Add to Game Library**. The entry stays visible offline. Playing it downloads the file on demand. See **Assembly64** for how to keep a local copy.

### What a scan changes

Scanning leaves game files in place. A second scan adds new locations and updates disk sets it recognizes. Existing entries retain their favourites, play history and linked profiles. **Cancel scan** discards the unfinished scan.

The scanner skips links and Windows junctions. An unreadable starting folder stops the scan. If a subfolder is unreadable, the status bar reports a skipped folder. Hover over a shortened status message to read it in full.

After a successful scan the library clears the search and returns to **All games**. Check **Music** for standalone tracks. If a genre filter is still active, choose **All genres** to see titles that have no details yet.

If you moved files, scan their new folder and check **Overview → Location** before removing the old entries. A scan keeps entries for absent files, so disconnecting an SD card or external drive leaves the catalogue intact.

### Understand the counts

The status bar counts **games** by title. **Files** counts the individual media files, including separate disk sides and music. **Music titles** includes both soundtracks and standalone music. **Copies** counts extra locations found to hold identical versions.

For example, put these files in one folder and scan it.

- `Quest (Disk 1 of 2).d64`
- `Quest (Disk 2 of 2).d64`
- `Quest (OneLoad64).crt`
- `Quest.sid`

Look for one game, four files and one music title. **Versions** offers a two-disk edition and a cartridge. **Music** lists the SID. The disk images count as one playable version because they form a set.

## Find a title

Use the two view icons at the top. **Cover shelf** shows box art with controls below. **Library inspector** puts a list beside **Overview**, **Versions**, **Music** and **Config**. Both views share one catalogue. The library remembers your view and category.

Search by title or part of its original name, even after renaming a group. The search ignores case. Sort by **Title**, **Last played** or **Most played**. The genre menu appears as the library finds metadata. A specific genre excludes games with no genre recorded.

Click the star beside a title to add it to **Favourites**. **Recently played** brings the latest launches to the top. For a particular copy, filter by **Local PC**, **Ultimate SD** or **Assembly64**. The same game can appear in all three.

**All games** excludes standalone music. If a game disappears, clear the search, choose **All genres** and return to **All games**. For a lone SID or MOD, use **Music**.

On Windows, right-click the tray icon and choose a connected C64. Under **Tray shortcuts → Game Library → Recently played…**, select one of the ten most recent titles. The library opens with that title’s last-played version selected. You can check the destination and version before launching.

> [!TIP]
> The top gear, **Manage**, controls the whole library. The gear beside **Profile** on the shelf opens **Game settings** for the selection. **•••** opens more actions for that game.

## Play on the right C64

1. **Select the destination**
   Check the device at the top. If disconnected, click **Connect Ultimate…** at the bottom. An SD game needs the C64 that holds it.
2. **Select the edition**
   Click the title once. Check **Version**, the source and, for a disk set, the disk number. In the inspector, **Overview → Location** shows the path.
3. **Choose how to start**
   Save any work on the target first. Starting a program or loading a save can reset that C64 and discard unsaved progress.

| Button | Result |
| --- | --- |
| Play | Runs a PRG, P00, CRT or supported OneLoad64 BIN. |
| Mount & run | Mounts a D64 read-only in A, resets the C64 and runs the first readable PRG. |
| Mount in A | Replaces the disk in A with a read-only image and leaves startup to you. |

The library mounts D64, D71, D81, G64, G71 and firmware-supported G81 images. For a particular PRG on a D64, open the disk with **F3** in the file pane and choose the program there.

If you need to save high scores or work on a disk, use a writable copy through **C64 Ultimate…** in the file pane. A library mount always uses read-only mode, even if you previously mounted that path read/write in the pane.

### When Play is unavailable

Hover over the launch button. **Checking this PRG version…** means the library is testing the local file for Monkey Freeze. Wait for that check, a pending scan or a save operation to finish. Resume a paused game before starting another.

If both C64s have `/SD/Games/Quest.prg`, the path alone cannot tell you which copy you chose. Use **Versions** and hover over an entry to read its location. Select the matching device. To play on the other machine, use a PC copy or select a version stored on that machine.

### Change disks during play

Keep images of the same format in one folder. Names like `Quest (Disk 1 of 2).d64` and `Quest (Disk 2 of 2).d64` give you one version with a **Disk** selector. The scanner also recognizes labels such as `Disc 2` and `Side B`.

If you see two versions instead of a disk selector, check that the part before the disk label is identical, including capitalization. Put the label at the end, just before the extension. Use one or two digits, or a single letter. Disk numbers sort numerically, so disk 10 follows disk 9.

Start on disk 1. When prompted, select disk 2 and click **Mount in A**. Return to the game and follow its prompt. **Mount & run** would restart the C64.

The library groups files during a scan. For drive B, custom ordering, or **Alt+Left** and **Alt+Right** swaps in Live View, create a separate set from the Ultimate FTP pane. See **C64 Ultimate → Switch disks during a game**.

### Play music

**Music** lists SID and Amiga MOD files, including standalone tracks. In the inspector choose **Music** and a track, then **Play soundtrack**. For a game with linked music, **Soundtrack** and **Game** switch between the two. Playback uses the selected Ultimate and can interrupt a running game.

## Choose a default version

Several editions can share one shelf entry, star, artwork and play history. Choose **Version** on the shelf or **Versions** in the inspector. If identical copies have been found, choose a location in the inspector. Click **Preferred** to remember that version and location. Click again to clear it. Music has its own preference.

For titles without a preference, open **Manage → Library settings… → Format priority**. The options below appear in the default order. Select one to move it to the front. The others retain their relative order.

| Priority | Formats |
| --- | --- |
| Cartridge | CRT |
| Program | PRG or P00 |
| Disk | D64, D71 or D81 |
| GCR disk | G64, G71 or G81 |
| BIN | Supported OneLoad64 ROM |

For example, select **Program** if you normally use Monkey Freeze. Where available, a program comes first. A title with its cartridge marked **Preferred** still opens on the cartridge. Check that the program is an eligible local PRG before using the freezer.

### Check duplicate copies

The library compares local copies of the same title and format in the background using SHA-256. Identical copies share a version with a locations menu. All original files stay in place.

Open **Game settings → Manage versions** on the shelf or **Manage…** in the inspector. **Check copies across sources…** reads all versions of this title, including connected SD files and Assembly64 downloads. Use it when you need to know whether two copies really are the same release.

The comparison includes every side of a disk set in order. Different formats stay separate even if they play the same game. Empty, unreadable and oversized files stay separate too. The comparison limit is 64 MiB per local or SD file and 32 MiB per Assembly64 file.

Read **Checked … of … locations** in the status bar. If some are unavailable, reconnect the relevant storage and run the check again. Results last for this session and a new scan clears them.

### Correct a grouping

The scanner ignores case, converts underscores to spaces and removes familiar trailing labels such as `(OneLoad64)`, `(crunched)` and `[t+3]`. It keeps sequel numbers and region names. For example, `Quest II` and `Quest (USA)` remain distinct from `Quest`.

Check the locations, then use **Game settings → Manage versions** on the shelf or **Manage…** in the inspector.

- **Rename title** changes how the group appears in the library. Enter up to 100 characters.
- **Split selected file or disk set** gives that location its own shelf entry. Rename it to distinguish the editions.
- **Merge this title into** shows up to six search results. Hover to check a location. Click a result to place the whole group under that name.

To move only one edition to another group, split that edition first. Select the new entry and merge it into the intended title. The destination supplies the group name and profile. A different profile from the incoming group can become a version override. Recheck **Preferred** and **Config** after merging.

For a local file, **••• → Open containing folder** takes you to the original. **Remove from library** in that menu, or **Remove** in the inspector, drops the selected location or disk set. Files and saves stay on disk. A later scan can add the entry again.

## Set up a game profile

Save the desired hardware settings with **C64 → Configuration… → Profiles → New profile**. For example, keep a profile for a disk release that expects a 1541 drive and another for an edition that needs a 1581.

Choose a saved Ultimate **Profile** for the title. To use different settings for one copy, open **Game settings → Version override** or **Config → Override** in the inspector. An asterisk beside **Profile** marks an override. Choose **Use game profile** to clear it.

Before playing, click **Game settings → Review configuration…** on the shelf or **Review…** in the inspector. Check and apply the changes in Configuration. **Play** uses the device’s current settings. The library leaves any changes in place after the game.

Choose **Current settings** to unlink the title’s default. Clear any **Override** separately. If you see **Missing profile**, the linked file is unavailable. Restore or import it through Configuration, reopen the library and select the saved profile again.

### Joystick ports and lighting

Use the joystick selector or right-click **Play** or **Mount & run** and open **Joystick ports**. **Auto** means **Learn on launch**. It remembers the Ultimate’s current **Normal** or **Swapped** setting. You can also choose either explicitly.

Swapping ports through Monkey Commander while the game is active updates the preference for all its versions. Special modes such as WASD are left alone. Set PC controller bindings separately in Live View.

Save a preset in **C64 → Lighting…**. Right-click the launch button, choose **Lighting** and select the preset. It applies after a regular game launch and stays active until changed. **Leave unchanged** removes the association. Replacing a preset changes it for every linked game.

Mounting a disk alone leaves lighting and joystick settings alone. Soundtracks, Monkey Freeze and Action Replay launches also skip the lighting preset.

If the status bar shows **Started** followed by a lighting or joystick warning, check the running C64 before clicking **Play** again. The game can start successfully even if a hardware change fails.

## Pick up where you left off

For a compatible local single-load PRG, **Launch with Monkey Freeze** starts a temporary freezer cartridge by default. Clear the box for an ordinary launch. **Switch to PRG**, when offered, selects a compatible version without starting it. Hover over the compatibility label for details.

**Saved games** filters the library to titles with saves. On the shelf, click a save thumbnail to enlarge it. A teal outline marks the last loaded Monkey Freeze save when known. Right-click a Monkey Freeze thumbnail to load, rename, use it as the cover, review history or delete it.

**Continue** loads the latest playable save. To choose one visually, open **Continue playing**. It shows the newest compatible save per game. Search by title or save name, then sort by newest save, oldest save or title.

| In Continue playing | Keyboard or gamepad |
| --- | --- |
| Move | Arrows or D-pad |
| Preview | Space or X |
| Continue | Enter or A |
| Browse saves | Gamepad Y or **••• → Saved games** |

On Windows, the library uses the first connected XInput controller. Give the library window focus, close any open menus and leave the search field before using the D-pad.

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

Use a PNG, JPEG or WebP file up to 12 MiB. To pick another picture, use **••• → Choose custom cover…** or the inspector’s **Overview** tab. Keep the picture at that location. A cached shelf thumbnail can remain visible after the original has moved.

To use a moment from play, choose **••• → Use saved screenshot…**, enlarge a save image and choose **Use as cover**. **Restore cover** returns all versions to matched artwork and keeps the local file. This choice survives rescanning.

### Correct a title’s details

In **Overview**, read the year, genre, credits and description. **Read synopsis · Wikipedia** fetches and caches an English introduction when a linked article exists. Check the edition before relying on the date or credits.

Open **Details…** from **Overview** or **•••**. **Find a match** filters the downloaded artwork and Wikidata lists. Search by an alternate spelling without renaming the game. Each list displays up to 80 matches. Type more of the name to narrow the choices.

**Artwork** lets you choose a regional image, stay with **Automatic** or select **No online artwork**. A local cover stays in front unless you tick **Replace my local cover link with the online match**. Entries marked **screenshot only** use a gameplay image.

Under **Wikidata match**, choose a record by title, year, publisher and ID. Use **Clear details** for a blank manual entry. You can edit the year, genre, publisher and developer and add a description up to 3,000 characters long.

**Save details** applies these choices across the title. Use **Reset** followed by **Save details** to return to automatic artwork and details. Use **Restore cover** separately to remove a local picture.

## Fill gaps across the shelf

Open **Manage → Artwork & data… → Coverage**. Search **Missing artwork**, **Missing details** or **Review**. Counts cover grouped games and include images available for download. Music-only titles are excluded.

**Review** flags ambiguous matches, such as two editions with the same title. A game can appear under several filters. A title with one known field counts as having details, so inspect **Overview** if you need a particular credit.

1. **Find a candidate**
   Click **Match…** beside a title or **Match sources…** in Game settings. Search GameBase64 or CSDb. The search sends the displayed title to Assembly64. Use a short title without quotes or backslashes.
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

Before going offline, browse the titles you want and open important pictures and synopses. Enable **Use cached artwork and data only** to stop new online lookups for artwork and details. Existing requests can finish. This setting leaves Assembly64 downloads and SD access independent.

**Media cache** reports space used by downloaded images and synopses. **Clear cache… → Confirm clear** removes these files. Indexes, original pictures, saved matches and games are kept. Online browsing can download pictures again.

## Back up the catalogue

On Windows, close Monkey Commander before copying library data from `%APPDATA%\Monkey Commander`. The main app’s **Settings → Export…** saves Assembly64 searches and favourites. Back up these library files separately.

| File or folder | Contents |
| --- | --- |
| game-library.json | Catalogue, corrections, preferences, play history and lighting presets |
| Game covers | Cached thumbnails of local artwork |
| Saved game covers | Pictures chosen from saves |
| Game metadata | Source indexes, downloaded artwork and synopses |
| Ultimate profiles | Profiles linked to games and versions |

Keep a separate backup of the original game files, custom images and saved games. Preserve folder paths where possible. On a new PC, check **Location** and **Profile** before playing.

When upgrading a catalogue from before version grouping, the library keeps the original as `game-library.before-versions.json`. Restoring that file as `game-library.json` rolls back later catalogue edits. Close the app and keep a copy of the current file first.
