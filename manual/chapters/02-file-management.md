# File management

Open the folder you want to copy **from** in one pane and the folder you want to copy **to** in the other. Click the source pane to make it active. **Tab** switches sides.

![Sunset.png selected in Library on the left, with the C64 Backup folder on the right](../images/dual-pane-workspace.jpg "1402 0 30 1402 862 | 377 370 The highlight marks the source file. | 1245 123 This pane receives the copy. | 152 742 Select a saved C64 here. | 530 796 F5 copies to the other pane.")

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

**This PC** lists drives and portable devices. When you connect a USB drive, click **Open** in the notification. Hover over a drive in the sidebar to check space. Right-click a removable drive there for **Eject** after transfers finish. **Ctrl+R** refreshes listings and drive information.

## Keep folders open

**Ctrl+T** duplicates the current tab. Navigate elsewhere in the new tab and click back to the original when you need it. Use **All tabs** to find tabs that no longer fit. A C64 tab pairs the machine name with the current folder. Hover over the chip to check the address and full path.

Right-click a tab to open its location in the other pane. This replaces the folder in the other pane’s current tab. To keep that destination open too, duplicate its tab first.

Middle-click a tab or press **Ctrl+W** to close it. Each pane keeps at least one tab. Drag the pane divider to make room for long names. Double-click it to reset the split. **F12** switches between one and two panes.

## Pin a favorite

Highlight a folder and press **Ctrl+D**. With a file highlighted, this adds its containing folder. Check the path, give the shortcut a name and choose **Save**. An empty folder field points to **This PC**.

Choose a standard icon and color, a Windows icon, the folder's Explorer icon or a custom file. Drag favorites in the sidebar to reorder them. Right-click one to edit it or remove the shortcut. The folder stays in place.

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

## Preview without opening

Press **Ctrl+Q** to use the other pane for **Quick view**. Step through the list with the arrows to see photos, the beginning of text files or Commodore disk directories. Handy formats include HEIC and TIFF, even on a Windows share or inside a ZIP.

Press **Ctrl+Q** again to restore the other pane. **Tab** cannot switch to that pane while it displays a preview.

**Enter** opens an ordinary file in its associated application. On Windows, **F3** also uses the associated app for images, video and audio. For supported text, **F3** opens the built-in viewer. Press **Esc** to close it.

### When a preview is incomplete

**Quick view** reads the first 64 KiB of text and scales large pictures to fit within 2,048 pixels on the long side. **F3** shows up to 512 KiB of supported UTF-8 text. For older encodings, try a suitable external editor on a local copy.

An image over 64 MiB can be too large for the built-in preview. Even a small compressed file may exceed the decoder’s limits of 16,384 pixels per side or 256 MiB of memory. Open the original in a Windows photo viewer to inspect it at full resolution.

## Inspect Commodore files

**F3** on a D64, D71, D81 or Tapecart volume displays the directory. On a CRT, inspect the cartridge type and CHIP banks. On a SID, check credits, subtunes, hardware and addresses. **Tools → Update HVSC song lengths** refreshes the local timing database for recognized tunes.

**F3** on a PRG, USR or BIN opens a read-only hex viewer. It shows up to the first 512 KiB in rows of 16 bytes alongside PETSCII characters. Use the font slider and switch character sets to make embedded messages readable.

### Find a byte or message

**Ctrl+G** jumps to a hexadecimal file offset. For a PRG, you can also choose **C64 address**. If the load address is `$0801`, that address points to file offset 2, immediately after the two-byte header.

Press **Ctrl+F** to search for **Hex bytes** such as `A9 00` or for **PETSCII** text. Use **Previous** and **Next** to step through matches. Drag across either column to select a range. **Ctrl+C** copies hex. **Copy PETSCII** uses the displayed character set.

## Check a download or copy

Right-click a file and choose **Calculate SHA-256 HASH**. Paste the publisher's 64 hexadecimal digits, or one line beginning with the hash from a `.sha256` file, into **Published checksum**.

The calculation reads the entire file, even when the viewer shows only its beginning. For a file inside an archive, compare against the checksum for that member. The whole archive has its own checksum.

To check a transfer, use **Copy hash** on the source file and paste it into the destination file's checksum window. If the checksums differ, check the filenames and versions and repeat the transfer before using the copy.

## Create and edit files

**F7** creates a folder. Enter `Games\Demos` to create two levels at once in a local folder. **F9** creates an empty file. Include an extension such as `.txt`. On Windows, right-click empty space and choose **New** to use an installed application's template.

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

For ordinary Windows files, **Ctrl+C** copies and **Ctrl+X** cuts. Go to the destination and press **Ctrl+V**. A cut takes effect on paste. These keys also work with File Explorer. Copying into the same folder adds a “- Copy” suffix.

Drag a filename, icon or marked row onto a folder or into the other pane. Check the highlighted destination. A normal drop in Monkey Commander copies, even on the same drive. Hold **Shift** to move ordinary files. **Ctrl** forces a copy. **Esc** cancels a drag before you drop.

A folder cannot be dropped into itself or one of its subfolders. For a second copy in the same folder, use **Ctrl+C** and **Ctrl+V**.

Drag local files into Explorer or another Windows application, or drop files from Explorer into a pane. For server or archive files, first press **F5** to make local copies.

## Follow the queue

Press **Ctrl+J** to see job progress, skipped items and errors. Jobs run one at a time. **Pause** lets the active job finish and holds the next jobs. Reorder waiting jobs with the arrows, remove one with **×**, or choose **Resume**.

The red **×** on a running job requests cancellation. Files already transferred can remain. Check both folders before using **Retry** on a cancelled or failed job. **Clear finished** removes entries from the list.

## Delete and recover

**F8** or **Delete** asks to move local items to the Windows Recycle Bin where supported. **Shift+Delete** or **Shift+F8** requests permanent deletion. Check the confirmation, especially for folders and network locations.

Use **Undo** in the notification or **Ctrl+Z** for the last recoverable recycle, move or batch rename. A move can involve copying before deleting the source. Overwritten files and items merged into existing folders may be impossible to recover.

> [!WARNING]
> Deleting inside an archive or on FTP, FTPS, SFTP or an MTP device is permanent. Keep a separate copy before editing important files.

## Browse and unpack archives

Press **Enter** on a local ZIP, 7z, RAR, tar.gz or tgz file. Browse folders, preview a member with **F3** and press **F5** to extract selected items. **Backspace** at the archive root returns to its containing folder.

To unpack whole archives, select them and press **Alt+F6**. Check the destination and whether each archive gets a separate folder. Leave **Overwrite existing files** off to keep previous versions.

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

The scan skips links and the configured duplicate archive. Empty media files appear among skipped items. A file can qualify for comparison even if Windows cannot display a thumbnail.

### Choose which copies to keep

Select a group, check the paths and click the copy to **Keep**. The suggested keeper is the first path alphabetically whose filename lacks a standalone “Copy” marker. If all have the marker, the first path wins.

Drag a window edge to make room for long paths. Click a photo thumbnail to enlarge it. Use **View skipped** to investigate inaccessible items.

> [!WARNING]
> Review the keepers on every page. Confirmation applies to all groups across all pages.

**Move to archive** moves extras to a subfolder named `Duplicates` by default. Choose **Review move** and confirm. Change the destination name under **Settings → Search → Duplicate media**. Use `DupeHarbor Duplicates` to share new move journals with DupeHarbor.

**Undo last move** restores the last archived batch for the scanned folder, skipping occupied destinations. For **Send to Recycle Bin**, use **Review recycling** and restore through the Windows Recycle Bin. Scan again to refresh the list.

## Windows tools

**Shift+F10** opens the Windows context menu for the selection, including installed shell commands such as **Open with** where available. **Ctrl+Alt+Enter** opens Properties for the selected items. Right-click empty space for commands on the folder itself.

**File → Open in Explorer** shows the active folder. **Ctrl+Shift+P** opens Windows PowerShell there. Inside a local archive, the terminal starts in the folder containing the archive. In an SFTP folder, this shortcut starts an SSH terminal instead.

## Preferences and updates

Use **Tools → Settings** to change startup folders, window behavior, fonts and themes. See **Settings reference** for the defaults, tray controls, editor commands and instructions for moving profiles to another computer.

**Help → Changelog** lets you browse releases or search and filter changes. **About Monkey Commander** shows the version, recent changes and credits.

Finish file operations before choosing **Help → Check for updates**. If you accept an update, Monkey Commander closes when Windows Setup opens. Setup installs a separate copy if you're using the portable version.
