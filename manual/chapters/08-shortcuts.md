# Shortcuts

These are the defaults. In the main window, press **F1** to see your current assignments or click the function keys along the bottom. The focused window determines what a key does.

## Find a command

Press **Ctrl+P** in the main window or Game Library. Type a command name or shortcut, such as `rename` or `F5`. Choose a menu to narrow the list to its commands, or choose **All** to include connected Ultimates and the selected library version. Use **↑** and **↓** to move between available commands, **Enter** to open one or **Esc** to close the finder.

**Find a recent disk.** Try a filename, part of a folder, a device name or several words together, such as `night drive b`. Each result identifies the Ultimate and drive. Click a row to see the path and check the device address, especially when two machines have the same image. Choose **Review mount**, check the current disk, then choose **Mount read-only** to confirm. This leaves the C64 running. Choose **Back** to return to the list.

**Use the selected version.** Leave Game Library open on a disk edition or PRG. Search for the title, `play on`, `disk set` or `copy to and play`. The available actions depend on the source and destination. **Review set** opens the side order for an existing set. **Review copy** lets you check the destination and required files. Copies always include verification. Open the transfer in **Operations Queue** to review the results and decide when to start. A completed copy never resets the C64 automatically.

Click an unavailable result to see why it is blocked. A disabled drive must be enabled first. Save changes and eject a writable or unrecognized disk before replacing it. Search for `device locks` to review protection on a particular Ultimate. If the connection or selected version changes, reopen the finder.

If a command is disabled, check the active pane, folder type and selection. For example, open a folder inside a network share before creating a file.

## Function keys in a pane

| Key | Command |
|---|---|
| F1 | Keyboard shortcuts |
| F2 | Rename or multi-rename |
| F3 | View the current item |
| F4 | External editor |
| Shift+F4 | Built-in text editor |
| F5 | Copy to the other pane |
| F6 | Move |

| Key | Command |
|---|---|
| F7 | New folder |
| F8 or Delete | Delete |
| Shift+F8 or Shift+Delete | Delete permanently |
| F9 | New file |
| F10 | Exit Monkey Commander |
| F11 | Show or hide hidden items |
| F12 | One or two panes |

**F5** also extracts from an open archive or disk image and adds supported files to an open archive, D64 or Tapecart volume. **F6** inside a writable archive moves entries within that archive.

## Folders and tabs

| Key | Command |
|---|---|
| ↑ and ↓ | Move one row |
| ← and → | Move across thumbnails |
| PgUp and PgDn | Move one page |
| Home and End | First or last item |
| Enter | Open current item |
| Backspace or Alt+↑ | Parent folder |
| Alt+← and Alt+→ | Back and forward |

| Key | Command |
|---|---|
| Tab | Switch panes |
| Ctrl+T | Duplicate current tab |
| Ctrl+W | Close current tab |
| Ctrl+L | Enter a path or select the current C64 FTP URL |
| Ctrl+D | Add to favorites |
| Ctrl+R | Refresh listings |
| Ctrl+K | Manage connections |

## Select and organize

| Key | Command |
|---|---|
| Space | Toggle a mark |
| Insert | Toggle and move down |
| Ctrl+A | Mark all visible items or clear all |
| Esc | Clear marks |
| Ctrl+S | Select by mask |
| Ctrl+Shift+S | Deselect by mask |
| Ctrl+Shift+I | Invert visible marks |

| Key | Command |
|---|---|
| Ctrl+C and Ctrl+X | Copy and cut files on Windows |
| Ctrl+V | Paste files into this folder on Windows |
| Ctrl+Z | Undo a supported action |
| Ctrl+M | Multi-rename |
| Alt+F5 | Create ZIP |
| Alt+F6 | Unpack supported general archives. For Lynx, use F5 inside the archive. |
| Ctrl+Shift+E | Convert images |

Clipboard keys work in text fields on both platforms. For files on Linux, use **F5** to copy and **F6** to move. Use the same keys for FTP, FTPS, SFTP and portable devices.

## Search, view and tools

| Key | Command |
|---|---|
| Ctrl+F | Filter this folder by name |
| Alt+R | Toggle regular expressions |
| Alt+F7 | Find files in subfolders |
| Ctrl+Q | Toggle Quick view |
| Ctrl+Shift+T | Toggle Thumbnail View |
| Ctrl+J | Show or hide the queue |

| Key | Command |
|---|---|
| Alt+Enter | Calculate folder sizes |
| Ctrl+Alt+Enter | Windows Properties |
| Shift+F10 | Windows context menu |
| Ctrl+Shift+P | Local or SSH terminal |
| Ctrl+P | Command finder |

## Change a shortcut

![Keyboard shortcut assignments in Settings](../images/key-bindings.jpg "1402 480 136 676 445 | 704 253 Reset all bindings together. | 935 342 Click a key label to replace it. | 1043 294 The plus sign adds another shortcut. | 1114 374 The cross clears that command’s keys.")

1. **Find the action**
   Choose **F1 → Change shortcuts** or **Tools → Settings → Keyboard shortcuts**. Search by name or key combination.
2. **Record the keys**
   Click an existing shortcut to replace it, or **+** to add another. Press the new combination. **Esc** cancels recording.
3. **Resolve a conflict**
   **Reassign** removes the combination from its previous command. Choose **Cancel** to leave it there.

Right-click one shortcut to remove it. The **×** on a row clears every shortcut for that command. Use the reset arrow for one command or **Reset all to defaults** for the full list.

Plain navigation keys, **Enter**, **Esc**, **Tab**, **Space**, **Insert**, **Backspace** and the standard clipboard combinations are reserved. You can give keys to actions that start without one, such as **Settings** or **Find duplicate photos and videos**.

Test the new key with the file list focused. If the old key still works, check the active assignment in **F1**. To preserve a new layout before restarting, choose **Export…** in Settings. You can restore it with **Import…** if needed.

## Inside dialogs

**Find files** uses **Enter** in a field to start searching. In the results list use **↑** and **↓**, **PgUp** and **PgDn** or **Home** and **End** to select. **Enter** goes to a file, **F3** views it and **F4** edits it. **Esc** stops a running search or closes an idle dialog.

**Built-in viewer** closes with **F3**, **Esc** or **F10**. In the hex viewer, **Ctrl+G** jumps to an offset or PRG address. **Ctrl+F** finds hex bytes or PETSCII. In the search field, **Enter** and **Shift+Enter** cycle through hits. **Ctrl+C** copies selected bytes as hex.

**Built-in editor** saves with **Ctrl+S** or **F2**. **Esc** or **F10** closes it. In **Multi-rename**, **Enter** applies the previewed changes and **Esc** cancels.

### Inside disk images

Press **Alt+F7** in a folder and select **Inside disk images**. In the results, **Enter** opens the disk directory. **F3** previews the matched entry. **Back to search** restores the list. Use **Open in new tab** to select the containing image while keeping the results open. See [Find a disk image in the file pane](#chapter-02).

### Inside a Lynx archive

Select a local **.lnx** file and press **Enter** or **F3** to open it. The keys below apply inside the archive.

| Key | Action |
|---|---|
| ↑ or ↓ | Change the highlighted entry |
| Insert | Mark or unmark that entry without moving |
| F3 | Switch between the list and the read-only preview |
| F5 | Review marked entries, or the current one if none are marked |
| Esc | Go back, close the list or request cancellation during a copy |

Choose **Copy & verify** in the review to write files. See [Browse a Commodore Lynx archive](#chapter-02).

## Live View

Controller buttons in this chapter refer to Windows XInput gamepads. On Linux, use the keyboard or on-screen controls.

Click the picture to capture input. **Esc** releases captured input. Focus the file manager again before using file commands. With two Live View windows, check the machine name in the title bar first.

| Key | Live View action |
|---|---|
| F11 | Toggle full screen |
| Ctrl+F11 | Toggle Gaming Mode |
| Esc or Windows controller Start | Gaming Mode menu |
| Alt+F2 | Screen shot |
| Alt+F3 | Save last 30 seconds when replay is enabled |

| Key | When configured |
|---|---|
| Alt+1 through Alt+9 | Send assigned Quick Command |
| Alt+← and Alt+→ | Previous and next disk in a set, Drive A first |
| F6 and F8 | Native or Action Replay quick save and load when reserved under Capture. Press F8 twice within five seconds to load. |
| F5 and F9 | Monkey Freeze quick save and load in the paused slot chooser |

### Gaming Mode and replay

If the replay timeline is open, **Esc** returns to live playback first. In the Gaming Mode menu, use **↑** and **↓** or the D-pad to move, **Enter** or controller **A** to choose and **Esc** or **B** to go back. **Resume** closes the menu.

**F11** also toggles full screen in **SID Studio**. On a USB keyboard plugged directly into the Ultimate, **F11** can activate the freezer. Check which keyboard and window you are using before a save.

### Captured C64 keyboard

**Ctrl** sends CTRL and **Alt** sends the Commodore key. **Enter** sends RETURN. **Backspace** and **Delete** send DEL. **Insert** sends INST. **Home** sends HOME and **Shift+Home** sends CLR. Left and Up include C64 Shift automatically.

**F1** through **F8** send the corresponding C64 function keys unless reserved for saves. **F9** sends RUN/STOP. **F12** sends RESTORE.

For **RUN/STOP + RESTORE**, hold **F9**, tap **F12**, then release **F9**.

If Quick Commands is open, **Esc** hides the drawer. Use **Stop sending** to interrupt a running command.

### Interactive Ultimate Menu

Use the arrows, **Enter** for RETURN, **Backspace** for Back and **F1** through **F8** for firmware commands. With menu navigation focused, **Esc** or **F9** sends RUN/STOP. **Ctrl+F** searches visible rows.

### Paused Monkey Freeze PRG

| Key or Windows controller | Action |
|---|---|
| 1–9, arrows or D-pad | Choose a slot |
| Enter or A | Save to an empty slot or load an occupied slot |
| Controller X or Y | Save or load the chosen slot |
| Esc or B | Back out of a prompt or resume |

To use **F9** for quick load during play, release keyboard capture with **Esc** first. With input captured, **F9** sends RUN/STOP.

## Library and catalog

### Game Library

Use these keys with the cover shelf or inspector selected. Click a game to leave a text field. Check the selected C64, version and disk before pressing **Enter**.

| Key | Action |
|---|---|
| Ctrl+P | Open the command finder with the selected version. |
| Ctrl+J | Open the Operations Queue to review transfers. |
| Ctrl+F | Focus the search box and select the current search text. |
| ← and → | Move one title at a time in the filtered list. |
| ↑ and ↓ | Move one row on the shelf or one title in the inspector. |
| Shift+F10 | Open the same menu as right-click or **•••**. |
| Enter | Open **Play on** to review the selected disk, drive and action. For a PRG, use the usual **Play** shortcut. |
| Ctrl+D | Add the title to Favourites or remove its star. |
| F2 | Rename the title across versions. Press Enter to apply the name. |
| F3 | Enlarge available artwork. Use ← and → to browse and Esc to close. |
| Delete | Review **Remove from library**. You can cancel before changing the catalogue. |

### Continue playing and Saved Games

In **Continue playing** and **Saved Games**, leave the search field before using these controls. Check the connected C64 and the selected game before loading.

| Key or Windows controller | Action |
|---|---|
| Arrows or D-pad | Choose a game. Use ↑ and ↓ in the save list. |
| Space or X | Preview a save |
| Enter or A | Continue or request a load when available |
| Controller Y or **••• → Saved games** | Browse saves from Continue playing |
| ← and → | Browse enlarged save screenshots |

### Assembly64

In **Assembly64**, open a release. **F7** toggles the release as a favorite. With a file selected, **F3** toggles its preview and **F5** downloads it. **Enter** can run, play or mount the file on the selected Ultimate. Check the target before pressing it.

## In this guide

Use **←** and **→**, or **PgUp** and **PgDn**, to turn pages. **Home** and **End** jump to the covers. **Ctrl+F** searches the guide. **Enter** in the search box opens the first result. **Esc** dismisses the contents or results drawer.

Use **Tab** to focus a picture, then **Enter** or **Space** to enlarge it. **Esc** closes the enlarged view.
