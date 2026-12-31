# Settings reference

![Settings on the View and files page](../images/settings.jpg "1402 237 126 928 668 | 427 166 Filter the list of settings. | 420 213 Pick a group on the left. | 903 552 Set columns for each pane. | 803 761 Import or export your preferences.")

Open **Tools → Settings…** in the main window or press **Ctrl+P** and type `settings`. These preferences belong to your local user account. For the C64 itself, use **C64 → Configuration…**. For game launch and save preferences, use **Game Library → Manage → Library settings…**.

Type a keyword such as `editor` or `columns` in **Search settings** to narrow the groups on the left. Clear the search with **×** to see them all. In **Keyboard shortcuts**, you can also search by key combination.

Most changes take effect immediately. Choose **Apply** in the column editor, **Save** in a favorite and **Done** to close Settings. **Esc** leaves changes already applied in place. To try a different setup and keep a way back, **Export** first.

## View and files

This group holds both display options and startup behavior. Scroll past the pane controls for the window and editor choices, plus tray settings on Windows. Search for `editor` if you want to set up **F4** first.

### Language and file icons

**Interface language** starts in Russian if the Windows display language or Linux locale is Russian and English otherwise. Switching languages updates menus and the standard favorite names. Custom names stay as you entered them.

| Setting | Default and effect |
|---|---|
| Show hidden files | Off. **F11** reveals hidden and dot-prefixed names across tabs. |
| Associated application icons | Windows only, off by default. Linux uses built-in icons in panes and search results. |
| Two panes | On. **F12** switches layouts. Drag the divider to resize or double-click it to restore equal widths. |

### File pane columns

Both panes start with **Name**, **Modified**, **Size** and **Type**. Select **Left pane columns…** or **Right pane columns…**. Check the fields you want, drag them into order and inspect the preview. **Name** always stays visible and takes the remaining space.

| Optional column | Useful for |
|---|---|
| Extension | Sorting by suffix, such as PRG or D64 |
| Created | Checking when a copy appeared on this drive |
| Accessed | Seeing the last access reported by the file system |
| Attributes | Spotting read-only files and links |

In **Attributes**, R means read-only, H hidden, S system, A archive, D directory, L link, C compressed and E encrypted. The archive attribute is a file flag. It can appear on ordinary documents.

Use **Reset** in the column editor to restore the default fields and order, then choose **Apply**. To keep your fields and fix their widths, right-click a heading in the pane and choose **Reset column widths**.

### Startup and tabs

**Reopen folders from the last session** is on. Monkey Commander remembers the folder tabs on each side, the selected tabs and the active pane. Finish queued work before exiting. Marks, filters and pending jobs are outside the saved session.

- A missing local folder opens at its nearest available parent. With no accessible parent, the tab shows **This PC**.
- On Windows, share paths can reopen. On Linux, SMB tabs return to **This PC**. Use a saved connection to reopen the share.
- FTP, FTPS, SFTP and portable device tabs return to **This PC**. Reconnect from the sidebar or open the device again.

With session restore off, the left pane starts at **Home folder** and the right at the first available drive, falling back to Home.

### One window or several

On Linux, launching again opens another file manager window. To open a folder in a new tab of the same window, press **Ctrl+T** and enter the path with **Ctrl+L**.

On Windows, **Allow multiple Monkey Commander windows** is off by default. Launching again brings the running window forward. Pass an existing folder as the first command-line argument to open it. For example, append `"D:\C64 Games"` after the program path in a Windows shortcut.

On a fresh launch, that folder opens in a new tab on the left. In a running window, it opens on the active side, reusing a matching tab if one is already there.

On Windows, enable this option for independent file manager windows. On either platform the windows share one settings file, so change preferences in one window at a time. Each C64 can have its own Live View even with just one file manager window.

### Notification area and updates

On Linux, minimise the main window to let jobs continue. There is no tray icon.

On Windows, **Tray icon** is on by default. Click the icon to show the window. Right-click for connected C64 controls or **Exit**. **Hide to tray on close** is off. Turning it on keeps the icon visible and lets background jobs continue when you click the window’s **×**.

Use **F10** in the main window or **Exit** to quit. If jobs remain, choose **Stay** to let them finish. **Abort and exit** interrupts the current operation and cancels waiting jobs. Check both folders before trying again.

**Help → Check for updates…** opens the download page on Linux. Follow `README-Linux.txt` in the new archive to install it and refresh the launcher. On Windows you can download the update and launch Setup from the app. Check C64 firmware separately under **Configuration → Firmware**.

### External editor

Leave **Command (F4)** empty to use the default editor. On Windows this is Notepad. On Linux, Monkey Commander checks `VISUAL`, then `EDITOR`, then the system file association.

For a custom editor, enter its program path and arguments. A Linux example is `xed "%f"` if Xed is installed. A Windows example follows.

`"C:\Program Files\Editor\editor.exe" "%f"`

Quote paths that contain spaces. Monkey Commander substitutes the full filename for `%f` or appends it if you leave out the placeholder. It launches the program directly in the file’s folder. Shell operators such as pipes are unavailable.

Try **F4** on a local text file with spaces in its name. If the editor opens a blank document, check the quotes and the position of `%f`. **Shift+F4** still opens the built-in editor. **Edit chapter** in this guide uses the default editor.

## Appearance

**Font** starts with the bundled Montserrat. Other choices appear when installed, including Segoe UI, Arial, Calibri, Verdana, Tahoma, Trebuchet MS, Georgia and Candara. If a font makes names harder to read, try widening the Name column.

**Corner rounding** starts at 100%. Use **Rounding** in 5% steps down to 0% for square corners. **Reset** restores 100%.

**Colour theme** starts at **Light · Classic**. Open the list to choose a **Light** or **Dark** preset. Each mode remembers its own choice. Presets change both the accent color and the tint of the interface.

The available palettes are Classic, Graphite, Ocean, Forest, Sunset, Lavender, Rose, Studio, Charcoal, Midnight, Dusk, Glow, Nordic, Solar, Ember and Contrast.

For C64 colors, use Live View’s picture settings. This guide has its own **A−**, **A** and **A+** controls. Its text size ranges from 14 to 24 pixels. **A** restores 17.

## Search

Start here when a filename filter behaves unexpectedly or you want to change where duplicate photos go. For a one-time search through subfolders, use **Alt+F7** in the file pane.

### Filter by name

**Regular expressions** and **Match letter case** both start off. The default **Ctrl+F** filter matches part of a name, so `demo` finds `Demo1.prg`. With case matching on, only the same capitalization matches.

The **Aa** and `.*` buttons in the filter change these settings across tabs. Check **Alt+R** if a period or bracket suddenly behaves like a pattern. **Alt+F7** has its own search options. **Ctrl+S** in a pane uses selection masks.

### Duplicate media

**Duplicate folder name** starts at `Duplicates`. Moving extra copies puts them in a subfolder of the scanned folder, such as `Pictures/Duplicates`. Change the name for future moves. Existing folders stay where they are.

Enter a single folder name. Avoid paths, trailing spaces or dots, reserved names such as `CON` and the journal name `.dupeharbor-journal`. If **Done** or **Export** is disabled, correct the highlighted name. Choose **Done** to keep it.

## Favorites and menu

**Show labels** is off for a compact sidebar. Turn it on to see profile names beside their icons, especially with two C64s connected. **Show drives** is on. On Windows, drives remain accessible under **This PC** if you hide them here. On Linux, **This PC** lists `/`. Add mounted folders to your favourites to reach them quickly.

The initial favorites include **This PC** and **Home folder**, plus Desktop, Documents, Downloads, Pictures, Music and Videos where available. Windows may keep some of these folders in OneDrive.

Use **+** to add the current folder. Double-click a row or choose the pencil to edit it. Use the arrows to reorder the list and **−** to remove a shortcut. Your files stay in place.

Choose a coloured symbol or a custom ICO, PNG, JPEG, SVG, BMP, GIF or WebP image. Windows also offers system and folder icons, including those in EXE or DLL files. Keep custom files at the selected paths.

> [!WARNING]
> **Restore default favorites** immediately replaces your list, including custom entries. Export your settings first if you want to recover the old list.

## Keyboard shortcuts

Press **F1** in the main window to see your current keys. Use this group to change a binding, assign an extra key or give a command its first shortcut. **Settings** and **Find duplicate photos and videos** start without one.

Use the reset arrow for a single command. **Reset all to defaults** replaces all custom assignments. See **Shortcuts** for conflict handling, reserved keys and the controls in other windows.

## Move settings to another PC

1. **Export a copy**
   Choose **Export…** at the bottom of Settings. Save the text file under a distinct name. On the destination PC, export its existing settings too if you might want to go back.
2. **Import on the destination**
   Choose **Import…** and open the file. Imported preferences and saved connections replace the current ones. The current tabs stay open.
3. **Check local paths**
   Verify favorites, custom icons, the external editor, SSH keys, disk sets and the capture folder. Copy required files separately and update paths if drive letters changed.
4. **Reconnect**
   Open **Ctrl+K** and check the addresses and accounts. Enter any required passwords or passphrases. With two Ultimates, test each profile before sending a file.

### What the export contains

The text includes preferences, favorites, connection details, shortcuts and saved tab paths. Each history for file search masks, search text and rename masks can hold up to 15 items. The export can also contain Live View profiles, Quick Commands, disk sets, remembered image choices and Assembly64 searches and favorites.

Treat the file as private. Account names, network addresses, wake addresses, key file paths, search text and commands can all be readable.

Settings and exports omit remembered passwords and SFTP key passphrases. They stay in Windows Credential Manager or the Linux desktop keyring. After import, a matching local profile with the same account and key file can reuse a credential already saved on that computer. Otherwise, enter it again in **Ctrl+K**.

If transfer reports a password in an address, check saved servers, favorites and tab paths for a password embedded in a URL. Remove it and use the connection dialog’s password field. Close any affected tabs and save a clean session before exporting again.

## Find and back up your files

On Windows, paste `%APPDATA%\Monkey Commander` into File Explorer’s address bar. Installed and portable copies both use this folder.

On Linux, open `~/.config/Monkey Commander` in your file manager. If you set `XDG_CONFIG_HOME`, look for the `Monkey Commander` folder there instead.

Before copying the folder for a backup, finish transfers and exit every Monkey Commander window, including any hidden in the Windows tray.

| File or folder | Contents |
|---|---|
| `settings.txt` | Current preferences in plain text |
| `settings.bak` | Previous readable settings saved during a change |
| `settings.lock` | Coordinates saves between windows. It can remain after exit. |
| `game-library.json` | Library catalog and preferences |
| `Game covers` and `Saved game covers` | Local artwork |
| `Game metadata` | Library metadata |
| `Game saves` | Local save data |

| File or folder | Contents |
|---|---|
| `REU backups` | Expansion memory backups |
| `Ultimate profiles` | Saved hardware configurations |
| `Firmware history` | Firmware records |
| `manual` | Installed guide and personal edits |
| `vice-path.json` | Path shared by local VICE launches for this user account |
| `guide-font-size.txt` | Reader text size |
| `crash.log` | Diagnostic report if the app encountered a Rust panic |

If you move to a new PC, check [Play a local game in VICE](#chapter-06) before launching. Keep your games and dated Ultimate backups separately. See [Take your library to another PC](#chapter-06). The settings file alone cannot restore them.

A settings export leaves these separate files behind. Back up your games, media, recordings and freeze captures wherever you store them. See **Game Library** and **Freeze a game** for save locations.

You can download the HVSC timing cache again. On Windows, look in `%LOCALAPPDATA%\Monkey Commander\HVSC`. On Linux, look in `~/.cache/Monkey Commander/HVSC` or, if you set `XDG_CACHE_HOME`, in its `Monkey Commander/HVSC` subfolder.

### Recover preferences

On startup, Monkey Commander tries `settings.bak` if `settings.txt` is missing, empty or unreadable. A read error can disable saving even when the backup opens. Keep a separate export because a later save can replace the backup.

1. **Preserve both files**
   Exit all instances. Copy the whole settings folder to a safe location before making changes.
2. **Check access**
   Make sure your user account can read and write the folder. If the settings file is damaged, move it outside the folder. Copy a known good backup or settings export into place as `settings.txt`.
3. **Restart and verify**
   Check favorites and **Ctrl+K**. Change a harmless preference, close the app and reopen it to confirm the change persists.

For users moving from Quokka, if there is no Monkey Commander settings file or usable backup, the app checks `Quokka/settings.txt` in the same configuration root, alongside the `Monkey Commander` folder. It clears the old remember-password flags. Enter passwords again when connecting.
