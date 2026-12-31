# Assembly64

Open **Tools → Assembly64…** or **Game Library → + → Assembly64…**. You need internet access to browse this catalogue. You can search, preview and download before connecting a C64.

[Assembly64](https://hackerswithstyle.se/assembly/) is an independent service that brings together collections including CSDb, GameBase64, HVSC, OneLoad64 and C64.com. It supplies the listings, preview data and downloads. MonkeyTactics does not host or control this content.

Check **Source** to see which collection lists a release. Copyright and other rights remain with their owners. You’re responsible for checking that you have the right to download, use or share each file.

![Assembly64 in Dark Sunset with the source list open and six Commodore apps in the results](../images/assembly64-sources.jpg "1402 26 49 1350 492 | 356 122 Enter a title or an AQL query, or leave the box blank. | 553 262 Choose a source such as Commodore. | 598 122 Pick a category available from that source. | 1129 157 Click Search to apply the filters.")

A **release** is one edition from a collection. It can include a program, several disk sides, instructions and pictures. Open the release to choose an individual file.

## Find a release

Type part of a title and press **Enter** in the search box. For recent additions, leave the search blank or click **Latest**. **Latest** clears your filters and searches by most recently updated. The collection tiles open recent releases from a single source.

Choose a source first. The **All types** menu lists just the categories available from that source. For example, choose **Commodore**, then **Apps** and click **Search**. Try **HVSC** and **Music** for soundtracks or **OneLoad64** and **Games** for cartridges.

Switching sources keeps the selected type if available. Otherwise the menu returns to **All types**. Choose **Any source** to see every category, or **Reset search** to clear all filters.

### Search filters

| Field | Available choices |
| --- | --- |
| Any source | Collections currently listed by Assembly64 |
| All types | Categories for the selected source, such as Games, Demos or Music |
| Any rating | 7+, 8+, 9+ or exactly 10 |
| Any time | Past week or Past month |
| Default order | Latest first, Top rated or Newest year |

Assembly64 refreshes these lists each time you open the browser. If that fails, click **Retry**. The last successful list stays available during this session. You can still type a title or AQL query while the filters load.

An unrated title may vanish behind a minimum rating. For a broader search, return to **Any rating** and **Any time** before removing the source filter.

**Latest first** sorts by catalogue update. **Newest year** sorts by release year. An older game can head the first list if its record was recently updated.

Compare **Source**, **Group**, **Released** and **Rating**. A dash means that detail is missing. Widen the window if the group column is hidden. Ratings are out of ten. The result count covers the current page. Use the arrows beside **Page** for more results, up to 50 per page.

### Search with AQL

Use AQL to combine conditions in the search box. Click **Reset search** first so earlier filters don’t add extra conditions. Start with one of these examples.

| What to find | Search text |
| --- | --- |
| Games from 1987 | `year:1987 category:games` |
| A soundtrack in HVSC | `name:"Wizball" repo:hvsc category:music` |
| CSDb demos rated 8 or higher | `repo:csdb category:demos rating:>=8` |

You can still add filters to a typed query. For example, use **Past month** and **Top rated** with the demo search. AQL also accepts `latest:1month` and `sort:rating order:desc` for those choices.

Monkey Commander treats text containing a colon as an AQL query. A plain title becomes a name search automatically. If Assembly64 rejects a search, reset the filters and try a shorter title without punctuation.

### Save a search or a release

Enter a **Search name** and click **Save search** to keep the current query and filters. Hover over a saved name to see its query. Reuse the same name to update it or click its **×** to remove it.

Click a saved name to run a fresh search. The filters return to their defaults because the search box now contains the complete query. Edit that text to change a condition. For example, change `rating:>=8` to `rating:>=7` and search again.

Click a release, then press **F7** or click its star. **Favourites** brings back the bookmarked releases. Press **F7** again inside one to remove it. Assembly64 favourites are separate from starred games in Game Library.

Saved searches and favourites are stored in the PC’s settings and travel with **Settings → Export…**. A saved search remembers what to ask for. A favourite remembers a particular release, including its source. Both need the online service to retrieve files.

## Inspect the files

Click a release to see its file list and ID. **Runnable** keeps the formats Monkey Commander can send to an Ultimate. Use **All** to see instructions, images and other files. Hover over a shortened name for its full path. **Back** returns to results. **Esc** closes the browser.

The file count and row numbers refer to the complete release. Gaps in the numbers under **Runnable** indicate hidden files. If you see **No runnable files**, switch to **All** and look for a text file or an archive you can download and inspect on the PC.

Click a file name and press **F3**, click the eye, or click the empty preview. Press **F3** again to close the preview. If a shortcut does nothing, click the file row to leave the search field.

| File | Preview |
| --- | --- |
| D64 | Disk directory with selectable programs |
| D71, D81 | Directory listing |
| SID | Tune details and known subtune lengths |
| PRG, P00 | Load address, size and hexadecimal sample |
| PNG, JPEG, GIF, BMP, WebP | Picture scaled to fit the panel |
| TXT, NFO, ASM, BAS, MD | First 16 KiB of text |
| Other files | Up to 512 bytes in hexadecimal |

The preview fetches the selected file into memory. Switching rows clears it. To inspect a long document or a full-size image, download the file and press **F3** on the PC copy.

### What Enter does

With the cursor in the search box, **Enter** searches. In **Search name**, it saves the query under that name. With a file selected and the text fields inactive, **Enter** can launch software on the selected C64. Use **F3** to inspect a file before sending it.

## Keep a file for later

**Add to Game Library** saves a link to the selected supported file. Repeat for each file you need. The library fetches the contents when you launch it. A second click on the same file reports **Already in Game Library**. Different files from one release can appear as versions under the same title.

For an offline copy, check **Download folder…** at the bottom. Each time you open Assembly64, it looks for a suitable folder in the active pane first and then the other pane. Choose another folder if needed. If no folder is shown, **F5** prompts you to choose one.

Press **F5** or click the download icon on a row to save that file. Check the status for the saved path. To put the result on the C64’s SD card, close Assembly64, select the local file opposite the Ultimate FTP pane and press **F5** there to copy it.

Downloads use the file’s name without its online folder structure. If a name already exists, choose another folder or rename the local copy first. Each file is limited to **32 MiB**, including previews and files sent to a C64.

For example, `Side A/start.prg` and `Side B/start.prg` both download as `start.prg`. Put them in separate local folders to keep both. Add the folders with **Game Library → + → Add folder…**. The PC can then send the local copies to a connected C64 without internet access.

> [!TIP]
> For a multi-disk game, download every side into one folder. Give them names such as `Quest (Disk 1 of 2).d64` and `Quest (Disk 2 of 2).d64`. Use **Game Library → + → Add folder…** to get a disk selector.

If the download is a **.lnx** archive, open the local download folder in a pane and follow [Browse a Commodore Lynx archive](#chapter-02). Extract a supported PRG before adding its folder to the library.

### Copy an edition directly to an Ultimate

Select a disk or PRG in the release and choose **Copy to and play…**. This works without adding a library link first. Check the proposed list. Matching numbered disks or lettered sides can travel together. Check the **From** paths when different folders contain the same filename. The preview gives each file a distinct destination name.

Select any accompanying documents or pictures you want. They start unchecked. Choose the destination and a fresh folder, then **Copy & verify**. Each selected extra must pass the same check as the game. Only disks or the selected PRG appear in the launch review. See [Copy a game to another Ultimate](#chapter-06).

## Send a file to an Ultimate

Click **Ultimate disconnected** (or **Connect** in a narrow window) and connect. The browser returns to the release. When you close it, the Ultimate FTP tab is available alongside your previous folder. With two C64s connected, check the device at the top right before each launch.

Reopening Assembly64 during the same app session can bring back the release you were inspecting. Check the download folder and target again. The device selector starts on the first available Ultimate each time you open the browser.

Save your work on the target C64 first. A launch can replace the running program. Select the file and press **Enter** or click the action icon on its row. Monkey Commander sends the file from memory. Use **F5** separately if you want to keep it on the PC.

| File | Enter on the file row |
| --- | --- |
| PRG, P00 | Run the program |
| CRT, supported OneLoad64 BIN | Start the cartridge |
| SID, Amiga MOD | Play the music |
| D64, D71, D81, G64, G71, G81 | Mount read-only in the selected drive |

**Runnable** checks the filename. A BIN needs a supported OneLoad64 Magic Desk or Hucky loader, and MOD playback and G81 mounting depend on firmware. A disabled action may mean **Download only** or that you need to connect. Hover over its icon to see the reason.

### Start a program on a D64

Choose **Drive A** or **Drive B**. Many games expect device 8, usually Drive A. Mounting replaces the image in the selected drive. **Mount & Run** also resets the C64.

To start the **first readable PRG**, select the D64 and click **Mount & Run** before opening a preview.

To start a **specific PRG**, press **F3** on the D64, select the program in the directory and click **Mount & Run**. You can also double-click that PRG or right-click it and choose **Run on Ultimate**.

The image stays mounted for later loads. When a game requests the next side, select that image and use the drive icon or **Enter** to change disks without restarting.

**Mount & Run** in Assembly64 is available for D64 images. For a D71 or D81, use the drive icon to mount the disk and load the program from the C64. To choose a write mode or use a persistent working copy, download the image first and open **C64 Ultimate…** from the file pane.

## If a request fails

Read the message at the bottom. Hover over it for the full text. **Cancel** stops waiting for a pending request. **Reload** retries an empty file list. If you clicked a launch action and the browser closed, check the C64 before sending it a second time.

**Expected … bytes, received …** means the downloaded size disagrees with the listing. Reopen the release to refresh the file list. Empty and incomplete downloads are rejected. **Unsafe or unsupported filename** can appear for a reserved Windows name or a filename ending in a dot or space. Choose another file or release.

An AQL error (463) means the service rejected the query. For a client ID error (464), use your assigned ID in the Windows environment variable `MONKEY_COMMANDER_ASSEMBLY64_CLIENT_ID` and restart Monkey Commander. Normally the built-in ID is sufficient.

If file access on the C64 still works, check internet access on the PC. Catalogue requests use HTTPS to `hackerswithstyle.se` and time out after 30 seconds. The Assembly64 client ID is independent of the Ultimate’s password.
