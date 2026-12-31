# Changelog

Monkey Commander enhancements are recorded here from the original clone of Quokka File Manager 0.4.0 onward. [Upstream baseline at f972205](https://github.com/Natterum/quokka-file-manager/commit/f9722059cad7ed8dc67cbb0e326d47b6cdc142fa)

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.19.0] — 2026-12-31

### Added

- On Linux Mint with X11, each Live View taskbar icon shows the monkey with a chip badge in the connection’s accent colour. The file manager keeps its plain icon.
- On Linux, **C64 → REU…** in the Ultimate FTP pane and Live View can save and load raw `.reu` and `.georam` images on the PC or a mounted SMB share. **Saved backups…** lets you reopen a full-size recovery image. Loading or restoring backs up the current memory first and verifies every byte after writing.

### Fixed

- **Help → About** and **Copy build info** now identify Linux correctly. Crash reports go to `crash.log` beside the settings file. On Linux, SID song lengths use the desktop cache folder.
- Linux menus, the command finder and shortcuts now omit unavailable Windows file and controller commands. Use **F5** and **F6** for file transfers, **Open in file manager** for local folders and **Quick controls** in the SID Player.
- The user guide and website explain how file transfers, recording formats, controllers and desktop features differ on Windows and Linux.
- Linux expansion transfers now wait for an Ultimate reply after each small DMA write. Cancelling waits for the current command, and a lost reply stops the transfer without resending the write. The recovery image stays available. The editor explains how to stop Live View streaming when transfers slow down.
- On Linux, if the Ultimate cannot resolve the PC’s address for direct video or audio, Live View sends one ping to the Ultimate’s Ethernet address and retries on the same port before switching to LAN multicast. You can leave the FTP pane open. Live View also retries once if the control connection times out before it sends the start request.

## [0.18.1] — 2026-12-30

### Fixed

- The Windows installer can now remove Monkey Commander when the optional Live screen firewall rules were never installed or have already been removed.

## [0.18.0] — 2026-12-30

### Added

- Monkey Commander is now available for Linux x86-64 on Wayland and X11. Extract the archive and run `./monkey-commander`. The package includes a setup guide and an optional desktop launcher.
- Windows and Linux packages and their SHA-256 checksums have versioned links on `downloads.monkeytactics.com`. Existing download links continue to work.
- **Help → Feedback / Report a bug…** opens the feedback form in your browser with Monkey Commander selected. Use it to report a bug, request a feature or send feedback.
- On Linux, **Ctrl+K → SMB** lets you browse and filter shares on a server or open a shared folder directly. Save a server or folder for next time. **F5** and **F6** can copy or move files to new names on the share.
- On Linux, saved connections can now reuse passwords and SFTP key passphrases from the desktop keyring. Settings and exports leave these out.
- On Linux, **Delete** and **F8** move local files and folders to the desktop Trash. If Trash is unavailable, the item stays in place. **Undo** and **Ctrl+Z** restore the exact item without replacing an existing file. Duplicate media scans skip Trash and offer **Move to Trash** for extra copies.
- Quick Commands can wait for the C64 BASIC prompt with **Insert key or wait → Wait for READY** (`{WAIT READY}`). The stock load-and-run and directory presets use it before RUN and LIST. A BASIC error, a failed read or a 60-second timeout stops the macro.
- Live View’s **Stream → Performance diagnostics** shows estimated audio output latency and a running audio underrun count for each C64 on Windows and Linux.
- On Windows and Linux, each C64 Ultimate opens Live View in a separate process. Reopening the same machine reuses its window. Closing one viewer leaves the others running.
- The [Monkey Commander privacy policy](https://commander.monkeytactics.com/privacy) explains what the Windows app saves, when it connects to devices and online services, and how to remove saved data. Open it from the website footer.
- The Assembly64 browser, website, user guide and third-party notices now explain where catalogue files come from and remind you to check your rights before downloading, using or sharing them.
- The Live View and Shortcuts chapters now explain how to send RUN/STOP + RESTORE. The Live View table lists F9 and F12 separately.

### Fixed

- Upgrading from 0.17.0 refreshes the original Getting started and C64 Ultimate guide chapters while preserving personal edits.
- The Linux x86-64 build now targets glibc 2.35. Linux Mint 21.3 no longer prints a missing `GLIBC_2.39` warning at startup.
- **Ctrl+K** rejects passwords embedded in server addresses. Changing the SFTP key file or forgetting a login clears the recalled secret. Saving a duplicate profile can no longer erase an existing login from **+ New**.
- **Find Ultimate devices** opens a larger window with one entry per C64, Ethernet and Wi-Fi addresses side by side and a **Scan again** button. On Windows and Linux, if the C64 replies over Wi-Fi, discovery can find its wired address by hostname and verify it against the device ID and Ethernet MAC.
- Linux Live View requests a 1,024-frame audio buffer in VirtualBox to reduce recurring sound dropouts. It falls back to the device default if the request fails.
- On Wayland desktops where apps draw their own title bars, the file manager and each Live View now show window titles. Each viewer displays the C64 name or address.
- On Wayland, focused text fields such as the filename in **Create ZIP archive** no longer trigger constant redraws while waiting for input.
- On Wayland in VirtualBox with VMSVGA, the file manager and each Live View now use software rendering to prevent black windows during previews, dialogs and extended streaming. Explicit Mesa renderer choices still apply to both.
- On Linux, **Tools → Find duplicate photos and videos** stops continuously redrawing while waiting for a folder, scan or preview.
- Linux Save dialogs now fill in the suggested filename even when the file is new. You can accept it or type a different name.
- On Linux, **Help → User guide** uses the desktop portal to open the bundled guide in the default browser, including when Monkey Commander starts under XWayland.
- On Linux, Open and Save dialogs now work for settings, C64 media, checkpoints, palettes and library transfers. You can also browse for SSH keys, custom icons and a local VICE executable. Live View asks for a recording folder when no capture destination is enabled.
- On Linux, **Capture → Capture to folder** now opens the folder picker so Live View can save screenshots as timestamped PNG files.
- On native Wayland, Live View keeps updating in full screen even when the desktop stops redrawing the file manager behind it. F11 returns to the window without restarting the stream.
- On Linux, maximizing Live View over the file manager no longer stalls the preview on Ubuntu Wayland or slows it to one frame per second on XWayland, including with Vintage Monitor enabled.
- **Lights off** now disables Auto SID as well as the lighting effect, so music cannot keep the case or keyboard pulsing. **Restore lights** restores both settings for each zone.
- On Linux, creating folders and renaming files inside archives now preserves accented names such as `Café` and `naïve.txt`.

## [0.17.0] — 2026-12-28

### Added

- Browse local Commodore Lynx (.lnx) archives read-only, mark PRG and SEQ entries, and preview PETSCII text, hex bytes and program load addresses with F3.
- Extract marked entries or the current file to a local PC folder with F5. Review PC filenames, keep both or skip conflicts, follow progress, cancel and see per-file results. Source rechecks, mandatory SHA-256 readback and Safe Mode protect the transfer. Existing files and the source archive stay unchanged.

- **Game Library → Play on…** can start a local D64 or PRG in a trusted VICE installation. Review the application and file for each launch, attach a disk with or without autostart and use a disposable copy. The default Ultimate stays unchanged.
- **Koala picture preview** in F3 and Quick View displays C64 multicolour pictures with a palette, aspect options and hex fallback. A possible picture stored as a PRG requires manual selection. Preview never executes the file.

- **C64 → Information → Capabilities** shows which features have been observed on the selected Ultimate and network route. Expand a row for the evidence or reason. Read-only refresh leaves programs, input, memory and streams alone.
- **Tools → Ultimate connections** reviews active work before going offline across all Ultimates. Check a queued operation and return to the review without interrupting it. Transfers and verification must finish first. Confirmation stops Live View and disarms SID timers. Device access remains paused across restarts until you resume and reconnect. Local files, NAS connections and protection preferences stay available.
- **Now playing in Live View** shares the selected Ultimate’s SID queue, current subtune, estimated progress and next file. Open the queue, SID Studio or hardware mixer from the player. **SID controls** in the Windows tray opens a compact device selector with playback reviews.
- **Auto-advance** is optional for each playback session. A known HVSC subtune length can start the next verified file while Monkey Commander is in the tray. Queue edits, interrupted playback, connection or protection changes and failed checks stop timing. There is no automatic retry, reset or loop.

- **Tools → SID player** reads PSID and RSID details, default subtunes and HVSC lengths from file panes, This PC and Game Library. Choose **Add to SID queue** to prepare music without interrupting the Ultimate.
- **Separate SID queues and saved playlists** support file changes, reordering and individual subtunes per verified Ultimate. Review the target before playback. Monkey Commander checks the identity, protection settings and file contents again and advances only on an acknowledged manual launch. Saved lists keep references on the PC.

- **Recover files** scans scratched slots on local 35-track D64s. Inspect the sector chain and see why a candidate is blocked. Export only intact, unambiguous chains as SHA-256-verified raw `.bin` files in new PC folders. Recovery leaves the original directory untouched and never runs the result.

- **File → Create blank disk** creates new local D64, D71 and D81 images. It checks the empty directory, header, allocation map, free space and SHA-256 readback before saving. Safe Mode and no-overwrite checks apply. Existing D71 and D81 images stay read-only, and direct Ultimate D64 creation remains available.

- **Edit a copy** stages changes to a checked 35-track D64 on the PC. Move files, rename entries, edit the label and ID, or scratch a file with confirmation. Compare with the original, undo or redo changes and resume one draft from Disk tools during the session.

- **Review & save** shows the resulting order, first entry, names, header and free blocks. **Save as & verify** requires a new local filename. It rechecks the source, destination and Safe Mode, verifies the directory, allocation, retained file contents and SHA-256 readback, and never overwrites a file. Ultimate and archive sources stay read-only.

- **Disk tools** now resizes as a whole. In disk search results and the disk directory, use **Show in folder**, **Open in new tab** or **Copy path** for the selected image. After navigating to the pane, **Alt+F7 → Back to disk search** restores the selected match without rescanning. For images inside a ZIP, navigation selects the archive and the copied path includes the member.

- Drag anywhere on the dotted corner grip to resize embedded windows. **Find files** explains why **Files to pane** is disabled when there are no results.

- **Search inside disks** now reads D64, D71 and D81 directories on a connected Ultimate or across all connected Ultimates. Results show device names and storage paths. A progress bar tracks discovery and image reads. Cancel keeps completed matches marked as partial. Disk tools explain disabled actions on hover.

- Disk tools now share a read-only workspace for highlighted directory searches, disk checks, side-by-side byte comparisons, BASIC and hex previews, and listing exports. The collapsible track map shows both ends of a file loop. Changed files show the first differing byte and its location on each disk.

- Back up to PC, Restore from PC, saved profiles, Portable library and Repeat copy now keep the source and review details together. Backup previews show partial folder selections and per-folder totals. Restore confirmation keeps the date, destination and selected files visible. Repeat copy groups the comparison and review controls together.
- Portable library measures the selected catalogue, converted covers, named profiles and supported saves in the background and shows their uncompressed sizes before export and after verification.

- **Game Library → + → Scan USB folder…** browses the selected Ultimate’s USB drives and scans one drive or folder with its subfolders. The library remembers the source and keeps existing favourites, profiles and play history.
- **Create disk set…**, **C64 → Disk sets…** and the Game Library share the disk order, starting side, drive, missing disk and program reviews. Select a side by its filename or folder. Blank program names show **(unnamed)** beside the PRG number. The file pane retains named sets, first-disk mounting, joining and live swaps. **Start set** mounts read-only. Running a selected program requires **Reset & run** and a fresh check of the reviewed image.
- **Game Library** keeps the cover, version picker, connected Ultimates, **Commands** and **Queue** alongside disk and copy reviews on larger windows. The command finder and the selected version’s queue show the same context. Compact windows retain the existing controls.
- **Use as disk set** highlights the starting side and keeps the order and drive when you switch to **Play on** and back. Separate **Mount only** and **Mount & run** choices explain the reset, and the program list highlights the selected directory entry. Live View shows the current disk filename.
- **Copy to and play** shows a verification bar and a separate launch review in the Operations Queue. The original stays selected. Completing the copy never runs or mounts anything.

- **Disk search** in Find files and Tools searches D64, D71 and D81 entries, labels and IDs, including optional ZIP members on this PC. Open the matching directory slot or preview the entry without launching it.
- **Read-only disk checks and comparison** in F3 inspect standard 35-track D64 chains, allocation and sector errors, with a collapsible track map and file-by-file differences across panes. GEOS and other special entries are identified separately from structural warnings. Other supported layouts show directory-only results.
- **BASIC V2 preview and disk listings** add line-to-hex navigation, PETSCII viewing and new-file-only CSV or text export for matches and selected disks.

- **Repeat copy…** in Tools and the Operations Queue saves one-way folder comparisons for a PC and an Ultimate or two verified Ultimates. Save a completed verified folder copy or start from two panes. Review exclusions, compatible destination names and optional hash comparisons. Only new files start selected. Replacements require fresh confirmation, copied files require SHA-256 verification and destination-only files are kept.
- **Compare saved profiles…** compares two local Ultimate configurations offline with an optional baseline, a differences filter and explicit unknown values. Viewing a profile never applies it to a device.
- **Portable library…** creates and verifies a catalogue ZIP with optional artwork, named profiles and selected standalone Monkey Freeze saves. Preview and relink media before importing into a separate library folder. Switch between the imported copy and the main library without replacing either.
- **Review Ultimate names** checks file and folder names before an Ultimate copy or move writes anything. The Operations Queue offers editable ASCII replacements, checks for conflicting names and keeps the approved destinations for retries. **Copy to and play…** offers compatible folder and file names in the Game Library review.
- **Backup progress** shows a moving bar during folder discovery and a file count and percentage for each measured stage in **Check files** and the Operations Queue. **Show in folder** opens the problem location and selects a known filename. Transfer errors also offer **Show destination** when available.
- **Back up to PC…** detects an unavailable SD slot, explains FTP 451 and lets you refresh after inserting a card. Unavailable SD storage stays out of new selections. A previously selected folder must be reconnected or explicitly removed.
- **Back up to PC…** creates dated backups of selected Ultimate folders and an optional configuration profile. **Back up & verify** scans automatically in the Operations Queue. **Check files** optionally previews changes. Both paths keep mandatory SHA-256 checks, reuse verified file contents and preserve earlier versions without writing to the source.
- Ultimate backups retain the original FTP bytes of accented filenames. When a device reports only `?`, the backup stops and displays the folder, size and available modification time so the affected file can be identified on a PC.
- **Restore from PC…** compares files with a verified Ultimate and offers an offline test restore into a new PC folder. Only missing files start selected on a device. Replacements require confirmation and a verified rollback copy. **Review rollback…** checks for later edits before restoring previous versions. Restores never remove unrelated files, mount disks or reset the C64.
- **Command finder** (**Ctrl+P**) now searches recent mounts by Ultimate, drive, filename and path, shows why an action is unavailable and offers a checked read-only mount review. Open it from the Game Library for the selected version’s launch, disk set, copy and queue actions.
- **Copy to and play…** copies a PRG or disk edition from a PC, another Ultimate or Assembly64 to a fresh Ultimate folder. Review the names, disks and optional release extras before copying. The Operations Queue requires SHA-256 verification of every selected file and checks the original device and contents again before launch. Completion never mounts a disk, starts a program or resets the C64.
- In the Game Library, **Use as disk set** checks the disks in one version on a verified Ultimate. Reorder the sides, locate missing images and choose a starting disk. **Start set** mounts it read-only without a reset. **Join current** adopts a confirmed read-only side without remounting it. Use the existing Live View and tray controls for swaps.
- **Play on** now shows the destination and drive before mounting a library disk. Choose **Mount only** or pick a readable PRG from a D64, D71 or D81 and confirm **Reset & run**. The drive and the reviewed image are checked again before launch.
- Safe Mode now follows a verified Ultimate across Ethernet and Wi-Fi. Click a name under **Device locks** to open the optional details panel, check the active connection and firmware, or review an older address lock before linking it.
- **Recent mounts** shares each drive’s list across verified connections to the same C64. The Windows **Drives** dialog lets you switch device and drive. Older address-based lists stay separate.
- **F5 Copy** and **F6 Move** show the active route, device ID status and which lock blocks a transfer. **Device locks** opens the relevant details. **Reverse direction** in Copy reviews the other pane’s selection before you confirm.
- Ultimate logins check saved device IDs before opening a file session. A mismatch blocks the connection, including fallback. An unavailable ID blocks writes and hides recent mounts until verified.
- **F5 Copy** between a PC and a server or between servers now shows the transfer direction and checks new copies by default. Clear **Verify after copy** for a faster transfer of new files. Replacements always get a SHA-256 check.
- **F6 Move** checks both the destination and the unchanged source before removing each original when a remote move needs a copy. Same-server renames still use the direct route.
- **Ctrl+J → File results** expands and collapses per-file progress, verification, skips and errors. **Retry incomplete…** rechecks uncertain uploads and lets you choose which unfinished files to send. **Open destination** takes you to the receiving folder.
- FTP and FTPS file transfers now upload to a temporary folder before publishing a complete file. A failed replacement keeps the previous version or identifies the recovery location if the server cannot confirm a rollback.
- The user guide now covers choosing a Safe Mode, backing up an Ultimate, locking one device during a transfer, saving to a working disk and resolving blocked writes.
- Safe Mode now shows a short explanation beside each choice, a count of saved device locks and an optional **Permissions** panel with examples for the active mode.
- The menu bar shield offers five Safe Mode choices and independent storage locks for connected Ultimates. File operations check the current protection when queued and again when started.
- **C64 → Drives → Recent mounts** and the tray remember up to ten disks per drive and Ultimate. Recent mounts open read-only. Save and eject a writable, temporary or unrecognized disk first.

- On Windows, Live View checks for a matching firewall rule if no video packets arrive within four seconds of the Ultimate accepting a stream. The sunset screen offers **Configure firewall…** when the rule is missing or can’t be verified.
- Live View offers **Restart stream** when a matching video rule exists. The wired IP field and rule confirmation now appear in the viewer. Windows still asks for administrator approval to save the rules.
- Live View automatically restarts the active stream once Windows saves the rules for the current C64. It resumes Native SID if it was running. Stopped streams, recordings and replay buffers stay undisturbed.
- A translucent confirmation in Live View shows that firewall setup succeeded while the stream restarts. It clears with the first complete video frame or gives way to connection help if no packets arrive.
- Click a disconnected C64 in the Connections sidebar to wake it automatically if it has a saved Wi-Fi MAC and neither address responds. The shortcut shows progress through login. Right-click and choose **Connect** to skip wake.
- Live View’s **Media → Audio → Audio & SID settings…** brings the hardware mixer, UltiSID controls and SID routing together. Stereo meters stay visible across all three tabs. Saving the entire Ultimate configuration to flash requires a separate confirmation in the window.
- The Live View chapter of the User guide now shows the **Mixer**, **UltiSID** and **Routing & sockets** tabs and explains all six mixer presets. Click a screenshot to enlarge it.

### Changed

- Updated all 15 User Guide chapters, including disk search navigation, verified backups, VICE setup and a hands-on Lynx extraction project. Added annotated screenshots, shortcut tables and troubleshooting advice.
- Refreshed the standalone HTML and PDF guides and the website’s illustrated walkthroughs. The redesigned homepage offers a five-part screenshot tour, a guide to the new tools and direct downloads for the Windows installer and portable ZIP.
- Reduced the download size by bundling only artwork used by the current user guide.

### Fixed

- Kept bold shortcuts inline in numbered instructions and the illustrated missing-games review visible at the largest guide text size.

- **Ctrl+Q** switches from the picture viewer to Quick View without closing Monkey Commander. Dialogs also ignore the framework’s default Quit shortcut while a file loads.

- **Disk tools and SID player** now show task names without development labels. The disk editor, recovery and creation screens keep their keyboard shortcuts and safety reminders in the footer.

- **Open in new tab** now keeps Disk tools open on the same search result or directory entry, with the scroll position intact. After closing Disk tools, **Alt+F7 → Back to disk search** restores the most recent matches without rescanning.

- **Restore from PC** shows each backup’s local date and time above the device name so long names no longer hide the date. A check mark identifies the selected snapshot.

- **F5 Copy** and **F6 Move** now explain when an FTP server accepts a zero-byte upload without creating the file. The queue marks it **Failed** even with verification off. The source and any existing destination file stay intact.

## [0.16.0] — 2026-12-26

### Added

- Right-click a Game Library cover or inspector row, use the shelf’s **•••** menu or press Shift+F10 for game actions. **Play on…** selects a connected Ultimate for one launch or sets a default. The library remembers the selected machine across reconnections and checks SD ownership.
- Game Library now confirms single-copy and whole-title removals, reconnects moved files and disk sets with **Locate replacement…**, and offers Undo after either change. Customizable cover badges, a cover size slider and keyboard shortcuts are documented in the illustrated User Guide.
- Game Library → Manage → Library Sources → Find missing files… checks local folders and lets you review and remove missing entries in bulk. The scan protects possible saves by default, separates incomplete disk sets and unavailable folders, and rechecks selections before backing up the catalogue. The User Guide includes an illustrated cleanup tutorial.
- Game Library → Manage → Library Sources lists collections and previews folder imports, replacements and removals. Replacements compare editions across folder layouts, carry forward history and settings, and retain original locations for saved games. Automatic catalogue backups support rollback. The User Guide includes an illustrated OneLoad64 v5 to v6 walkthrough.

### Changed

- C64 Ultimate tabs, breadcrumbs and the active window title now use the connection name. Each profile has an automatic, preset or custom accent colour, a chip icon and a green connection indicator. Hover for FTP details or press Ctrl+L to copy or edit the URL. The illustrated User Guide shows two colour-coded C64s and a transfer between them.
- **Game settings…** now shows the cover, selected file and source alongside illustrated joystick choices, lighting presets and hardware profiles. The window distinguishes settings shared by all versions from a single copy’s override and identifies the Ultimate for configuration review. Open it from the game menu or the gear beside **Profile**.
- The Game Library’s right-click and **•••** menus show the selected cover, file format, disk, source and launch destination. Grouped commands, icons, shortcut keycaps and a compact layout make the same actions easier to find on the shelf and in the inspector.
- The Game Library’s **Source** columns in the inspector and Manage versions, version picker and game menu now identify the C64 Ultimate that holds each SD copy. Saved Ethernet and Wi-Fi addresses work offline. Unrecognised or ambiguous connections show the host.
- **Game details…** now shows a large preview and a gallery of selectable covers and screenshots beside editable game information. Search, compare regional editions and save a choice without replacing a linked local cover unless you choose to.
- Game Library’s **Manage versions…** now opens a dedicated window with cover art, colour-coded formats, source folders, play counts and copyable paths. Pick a preferred location from the table and review splits and merges before applying them.
- Assembly64 loads source and category choices from the catalogue when opened. Choosing a source narrows the available types. A failed refresh keeps the most recent list for the session and offers Retry.
- Adopted the shared MonkeyTactics footer on all three website pages. Monkey Commander’s guide, changelog, notices, attribution and checksums stay together above it.
- Recaptured the two-C64 feature preview and the Quick start copy dialog in the Dark Sunset theme. The dual-pane preview now shows example Library and Backups folders.

## [0.15.0] — 2026-12-25

### Added

- Open Live View for multiple C64 Ultimates at once. Each machine has its own window, audio controls and capture session. Keyboard and joystick input follow the focused window.

- Live View now remembers picture, sound, joystick assignments and normal window placement per C64. Choose **Stream → Live View settings…** to copy another C64’s preferences, restore defaults or set defaults for new machines. Existing preferences become the initial defaults.

- Save named disk sets per C64 and drive, detect numbered sides, and start the first disk with Mount & Run. Switch sides from Live View, the blue C64 menu, Connections or the Windows tray. Reconnecting restores the controls when the drive still holds the expected image.

- Added Quick Commands in Live View’s Input menu, the blue C64 menu, connected sidebar shortcuts and the Windows tray. Send BASIC presets, review clipboard text, or save macros with waits, special keys, favorites and per-window Live View shortcuts.

- Added native Windows tray controls for connected Ultimates. Browse the current firmware menu, use drive, audio, lighting and machine commands, or open Live View, configuration and recently played titles. Opening the tray leaves the C64 running.

- Added **C64 → Lighting…** for case LEDs and keyboard lighting. Link compatible controls, preview changes, save named presets on the PC and assign them to games from the Play menu.

- Show saved, disconnected C64 Ultimates in the Windows tray with Connect, Wake & Connect and Edit connection. Profiles without a saved Wi-Fi MAC offer wake setup.

- Right-click a connected C64 in the Connections sidebar for the full C64 dropdown, Disconnect and Edit connection. Offline shortcuts offer Connect, Wake & Connect and Edit connection. Game Library opens with the chosen C64 selected.

- Expanded **Help → User guide** with illustrated walkthroughs for connecting one or two C64 Ultimates, firmware and firewall requirements, file management, device controls, Live View, Game Library, Assembly64 and save recovery. Contents now links directly to sections. Unedited starter chapters from 0.14.0 update automatically.

- Added **Copy files between C64 Ultimates** to chapter 03 of the **User guide**. A transfer diagram and seven annotated screenshots follow a program from one SD card to another through the two panes, the F5 copy dialog and SHA-256 verification. Links in chapters 01, 02 and 14 open the tutorial directly in the reader and PDF.

- Added numbered screenshot callouts, ten hands-on projects and a linked glossary to the **User guide**. New reference chapters cover Windows settings, Live View diagnostics, hardware compatibility and firmware changes. Printed copies include chapter links.

- Added a website sitemap, crawler instructions, canonical links, social previews and structured data for the app, downloads and supporting pages.

- Added SID Studio to the website feature tour with a zoomable screenshot and links to the music guides.

### Changed

- Redesigned Live View’s Input menu with a dedicated Quick Commands button, matching Keyboard and Joystick tabs, a keyboard capture switch and an evenly spaced PETSCII keypad. Hovering over a symbol shows its key combination and hexadecimal code.

- Refreshed the Quick Commands drawer and window with search by name or command text, clearer selection and shortcut badges, separate play buttons and a scrollable macro editor with Send and Save kept in view.

- Combined Live View’s disk controls and status into one bottom bar with the Quick Commands keyboard icon first. Drag the drawer’s top edge to resize it. Monkey Commander remembers the height across sessions and fits the drawer to smaller windows.

- Quick Commands slides up in an opaque drawer and keeps unsaved edits while the stream is open. On smaller screens, switch between commands and the editor. The standalone window remains available without a live stream.

- Use Up and Down in Quick Commands to select commands without running them. Navigation follows the filtered list, with favorites first, and scrolls the selection into view.

- Left-aligned command names in the Quick Commands drawer and window.

- Clicking anywhere on a Quick Commands row except the play button now selects the command for editing, including clicks directly on its name.

- Replaced the paired C64 cursor keys with four arrows in a modern inverted-T layout on all virtual keyboards. The vintage keyboard case now fits the arrow keys and MENU below F7 and F8.

- Moved the virtual keyboard’s MENU key directly below F7 and F8 and reduced it to their combined width in all keyboard styles.

- Redesigned the Performance tab with a CPU speed dial, highlighted turbo mode and full-row compatibility switches.

- Unified the Drives panel across Live View, the blue C64 dropdown, connected sidebar shortcuts and the Windows tray. The tray opens the selected C64’s panel in Monkey Commander with drive status, disk set navigation and mount options.

- Redesigned Machine → Drives with separate panels for each drive, clearer mount status and direct Previous disk, Next disk and side selection for the active disk set.

- Matched each connected Ultimate’s Windows tray menu to the blue C64 dropdown. Hardware choices come from the selected device. Native menu browsing, recent games, lighting presets and audio presets remain available under Tray shortcuts.

- Keep the current build version visible above long Unreleased notes in About.

- Replaced the PC viewer image in **Getting started** with native C64 Ultimate menu and Services captures. The guide now distinguishes the two services for manual connections from Ultimate Ident for discovery and Telnet and DMA for expansion memory. **Native SID music** shows the C64’s 6510 debug stream setting for the Voices display.

- Labelled the four illustrated website examples separately from app screenshots.

- Replaced the website’s Game Library, Live View, Assembly64 and Interactive Ultimate Menu illustrations with screenshots that open in a shared zoomable viewer.

- Updated the homepage and feature tour with a two-C64 transfer, the new Live View controls, searchable setup instructions and a downloadable illustrated User Guide.

### Fixed

- Fixed F5 copying files and folders directly from ZIP archives to FTP and SFTP destinations, including USB drives on a C64 Ultimate.

- Fixed the clipped bottom edges of the Send to C64 and Save buttons in Quick Commands.

- Corrected the Windows installer’s Live View setup page to describe the three inbound firewall rules for video, audio and Native SID.

## [0.14.0] — 2026-12-20

### Highlights

- Save compatible C64 games with Monkey Freeze, browse screenshots and resume from the Game Library.
- Explore SID Studio, vintage monitors and an Instant Replay timeline with clip export in Live View.
- Updated the website tour with a full-size workspace screenshot and a guide to using a PC keyboard and headset with a C64 Ultimate in another room.

### Changed

- Marked the User guide as a work in progress in the Help menu.

- Switching between Cover Shelf and Library Inspector preserves cached saved-game thumbnails and no longer restarts the library scan.

- Pinned the Game Library connection link, collection totals and activity messages to a dedicated status bar along the bottom of the window.

- Left and Right cycle saved screenshots in the current title or filtered save list. The Game Library thumbnail grid has a darker inset and a more defined rim.

- Saved Games screenshot previews now resize with a drag bar or corner grip, keep their 4:3 display shape and show save actions directly below the image without a nested scrolling pane. Closing a gallery preview returns directly to the library.

- Redesigned the Game Library shelf with grouped launch controls, a responsive saved-game gallery, screenshot actions, compatible PRG switching and compact version, profile and artwork menus.

- Game Library warms a saved-game preview cache at startup and keeps existing saves visible while it verifies files and matches the rest of the PRG collection in the background.

- Added a joystick selector beside Play showing the saved port setting for each title. Enlarged Saved Games previews can now supply custom covers across all versions, stored independently of the original save.

- Kept saved-game previews visible when the Game Library finishes checking for duplicate files on first open or after a manual copy check.

- Fixed saved-game previews disappearing while changing joystick ports from the Play menu. Preference changes now keep the existing save catalogue in place.

- Game Library remembers verified Normal or Swapped joystick ports per title across versions and applies them on game launches and linked Monkey Freeze cold starts. Right-click Play to choose a mode or learn it on the next launch. WASD modes and PC assignments are preserved.

- Added a joystick shortcut beside Live View’s camera button to swap or restore Ultimate ports while keeping PC input assignments. The icon highlights when ports are swapped.

- Simplified the Monkey Freeze panel. Tracking now groups compatibility, hardware and paused CPU details. The settings cog provides independent resume, live backup, plan review, SID replay and restart confirmation controls. Manage saves provides access to save history.

- Moved Continue playing into the Game Library sidebar with searchable screenshot cards, the latest compatible save per title, keyboard and controller navigation, and shortcuts to saved games and save history. The library remembers the last category. Saved games includes titles with incompatible saves too.

- Saved Games now groups previous slot versions, quick saves and live backups in Save history. New saves retain three previous versions by default. Advanced settings control retention, and clearing filtered history requires confirmation and protects current saves.

- Monkey Freeze now loads snapshots directly from Live View and the Game Library by restarting the C64. Quick Load (F9) works during play. The confirmation can be skipped for the current Live View session. Advanced retains live restore with a verified recovery backup.

- Saved Games now shows saves across all versions of a library title, including when a cartridge is selected. Filter by version, see each save’s source and continue the latest compatible snapshot without changing the Play selection.

- Monkey Freeze now shows game details, session time, tracking health and saved slots in Live View during play. Preview, rename or inspect saves, prepare a save or load before pressing the freezer button, and review a restore before it runs.

- Monkey Freeze groups advanced restore settings, hardware details and file actions in a compact panel. Hover over the filename to see the full path.

- Monkey Freeze now shows separate game launch, cold start and live load reviews with clickable artwork, save timestamps, integrity and compatibility indicators, advanced options and keyboard and controller shortcuts. Live View reports upload and restore progress. Library settings control launch preferences, reset confirmations, automatic resume, recovery retention and technical details.

- Game Library defaults to Monkey Freeze for eligible local PRGs and remembers the launch checkbox for each version. **Saved Games** brings Monkey Freeze snapshots, native checkpoints and Action Replay saves together with previews, recovery history, search, a **Has saved games** filter and keyboard and controller navigation. Action Replay setup is under **Advanced settings**.

### Added

- Game Library adds **Launch with Monkey Freeze** beside Play in the shelf and inspector. It remembers the choice for each PRG version, opens the selected file directly and explains why incompatible versions are disabled.

- Game Library settings now include an opt-in Developer tools section for Freeze diagnostics, hardware tracking, compatibility reports and Monkey Freeze test cartridges 0.2–0.8. Normal game setup opens directly to the PRG and mounted disk options.

- Game Library now brings together Monkey Freeze setup, legacy Freeze and save management. The C64 dropdown opens Game Library without duplicating those actions.
- Continue playing, cover badges, version-specific startup preferences and compatibility ratings link local PRGs to their snapshots by content. Manage saves includes previews, import, export, recovery copies, rollback and unlinked files.
- A pause overlay and optional side panel offer nine slots, quick save and load with three retained predecessors, Windows controller navigation, checked live loads and a return to Game Library.

- Monkey Freeze 0.9Q.1 pairs strict VICE live restores with cold starts from the same pilot snapshots, checks a second freeze and resume, and reports per-game failures, blocked checks and retries in HTML and CSV.

- Monkey Freeze 0.9P.1 adds strict VICE compatibility testing with checked save and restore, 30-second activity windows and separate reports for rejected loads, emulator errors and runtime failures.

### Fixed

- Monkey Freeze 0.9Q.2.1 recognises Paperboy’s gameplay raster splits and checks each jump target against its scheduled line before permitting a restore.

- Monkey Freeze 0.9Q.2 validates interrupted JSRs against the stacked return address and exact caller and destination code. It recovers the tested Head Over Heels and Paperboy pauses, rejects older saves with those damaged PCs, and checks the keyboard mapping switch and stopped CIA1 timer before live reload.

- Monkey Freeze 0.9P.6 supports both crunched sides of Barbarian – The Ultimate Warrior. It checks each side’s interrupt routines, raster line and music timer table before restoring both CIA1 counters and reload values. The VICE pilot records timer latches separately from counter readings.

- Monkey Freeze 0.9P.5 recognises Pac-Mania’s seven-stage raster chain and single-line handler. The PRG picker offers a matching Crunched file when an incompatible Uncrunched file is selected.

- Monkey Freeze 0.9P.4 synchronises VIC-II tracking after verified cold starts and live restores. Readable display registers take priority over inferred writes, with clearer IRQ diagnostics and strict checks for write-only settings. The VICE pilot can reload the original cold-start slot and freeze again with `--cold-reload`.

- Monkey Freeze 0.9P.3 recognises the verified four-stage raster interrupt cycle in The Great Giana Sisters for live loads and cold starts. The VICE pilot now checks activity immediately after cold startup and supports varying the freeze point with `--irq-steps`.

- Monkey Freeze 0.9P.2 repairs interrupted subroutine calls before save or resume for verified crunched releases of The Great Giana Sisters, Pac-Mania and Barbarian (Side 1). The correction checks the PRG fingerprint, CPU state, stacked return address and both code locations.

- Monkey Freeze 0.9O verifies raster-first interrupt chains and Uridium’s alternating title IRQ, enabling checked restores between matching title and gameplay routines. The VICE pilot now reports application restore checks separately from raw transfers.

- Monkey Freeze 0.9N synchronises CIA2 Timer A to PAL raster line 31 for Wizball’s raster-dependent NMI on resume and restore. The VICE pilot now checks for CPU jams and lost interrupts for 30 emulated seconds after each operation.

- Monkey Freeze 0.9M handles stack records that wrap within page one, including the low stacks seen in Delta and IK+. The game cartridge resynchronises the matching CIA2 frame NMI and CIA1 Timer B raster routines on release. IK+ needs a running game for loading because its frame timer latch is unavailable on cold start.

- The offline Monkey Freeze scanner separates PRG launch checks from gameplay results, recognises OneLoad64 full-memory layouts and matches game saves and recovery copies by exact PRG fingerprint.

- Monkey Freeze waits for a stable BASIC prompt and retries a cleared first-line pointer once during PRG upload. It rechecks all readable program bytes before launch and reports the first failing address on a mismatch.

- Monkey Freeze uses the live 6510 trace to avoid repeated stack reads during gameplay in raster-sensitive games such as Airwolf. It still verifies the session token before accepting a freeze. The restore monitor warns if IRQ activity stops after initially resuming.

### Added

- Added an offline 50-game Monkey Freeze pilot for VICE with cartridge capture, verified image transfer, resume, restore, IRQ and NMI probes, optional cold starts from matching saves, and HTML and CSV results.

- Monkey Freeze 0.9L recognises Arkanoid’s rotating raster IRQs and CIA2 Timer B one-shots. It clears a pending timer interrupt on supported resumes, restores the timer latch and mask for verified saves, and checks for both IRQ and NMI activity afterward.

- Monkey Freeze 0.9K supports verified indirect raster IRQs and stopped CIA1 Timer A interrupts in custom handlers. New freeze previews use the cartridge NMI timestamp to avoid capturing a disrupted split screen.

- Monkey Freeze 0.9J supports $36 KERNAL snapshots and live transitions to and from $37. Restore preserves the captured BASIC bank selection, including interruptions during Airwolf’s screen copy.

- Monkey Freeze 0.9I can switch between validated KERNAL game modes, including Airwolf’s title screen and gameplay. Load checks both interrupt paths, restores saved vectors, raster settings and CIA masks, and suggests starting from a compatible save if live loading is blocked.

- Monkey Freeze 0.9H recognises compatible $37 KERNAL-dispatched IRQs, including rotating $0314 handlers and stopped CIA1 timer A with its interrupt enabled. Live restores and direct startup validate the saved raster sequence.

- Monkey Freeze 0.9G adds nine game slots, persistent slot names and Game Library browsing for PRG snapshots and recovery copies. Compatible saves support experimental direct startup, hardware profiles, restore history and optional inferred SID replay.

- Monkey Freeze 0.9F launches single-line SYS loaders directly, keeps a pre-freeze image for raster games and supports compatible $35 snapshots with verified raster IRQ sequences. Advanced mode shows Load before the compatibility check and explains blocked restores.

- Ultimate information now shows the configured cartridge alongside the last temporary cartridge launched by Monkey Commander for that device this session. Reboot and power off clear the temporary entry.

- Click a Monkey Freeze slot thumbnail to see the saved screenshot at a larger size. The viewer uses the original image when available and leaves the C64 paused.

- **Monkey Freeze** now uses a resizable right-hand panel with vertically stacked slot previews and controls. Collapse the panel during gameplay and it reopens on the next freeze. The toolbar and status bar retain the full width of Live View.

- **Monkey Freeze 0.9E** adds a compact game panel with larger previews and one-click Save and Load. Verified transfers resume automatically. Advanced keeps manual review, history, recovery files and hardware reports available.

- **Monkey Freeze 0.9D.1 and 0.9D.2** add a compatibility check and experimental restoration for matching single-load PRGs with a stable raster IRQ. Load verifies a recovery copy before replacing memory, checks the restored state and waits for Resume. Live View checks for renewed IRQ activity. Mounted disks remain capture-only.

- **Monkey Freeze 0.9C.2.1** rechecks existing and new game captures against RAM under I/O, separating probable RAM writes from unexplained register differences. Live View silences local playback during transparent freezes and restores the selected mute setting on release.

- **Monkey Freeze 0.9C.1 and 0.9C.2** add three capture-only game slots, timestamped files grouped by game identity, a Live View screenshot and a hardware readback report. The app checks the file and memory checksums and shows which readable VIC-II and CIA settings agree with the trace. Loading game captures remains disabled.

- Added **Monkey Freeze 0.9 Game** for experimental pause and resume of single-load PRGs and games started from a mounted disk. The loader keeps the freezer installed and waits for a live 6510 packet before resetting the C64. Live View reports IRQ and NMI vectors, banking, VIC-II, SID and CIA coverage, interrupt masks and packet gaps. Game saves are disabled.

### Fixed

- **Monkey Freeze 0.9B.1** now separates confirmed and inferred chip writes when the 6510 trace reports unreliable banking. Game and diagnostic panels show raster targets, per-chip coverage, interrupt masks and missing data. Inferred values are excluded from restoration.

- Restored VIC-II character ROM visibility while Monkey Freeze 0.8 waits for PC commands, including after a repeated freeze. Existing slot thumbnails are unchanged.

- Fixed repeated freezer interrupts creating multiple stack records in Monkey Freeze 0.8. The cartridge lets the physical switch settle and checks the interrupted wait loop and launch ID before returning to the original pause.

- Added **Monkey Freeze 0.8**. Snapshots now restore supported VIC-II, CIA and SID settings. Slot previews show the background colour, raster target and register coverage. The raster demo changes colour and plays a short tone. Existing 0.7 snapshots load without chip settings.

- Fixed garbled BASIC and raster text while Monkey Freeze 0.7 is paused. Save slots and automatic backups sample the current picture and use filtered thumbnail scaling. Existing snapshot files remain unchanged.

- Fixed narrow value columns in Freeze diagnostics. Readiness and the other summary tables now use the dialog width and stack labels above values in compact windows.

- Made click and hold on the virtual **C=** key send a standalone Commodore press for game prompts. Right-click selects the modifier for the next key.

- Kept SID visualiser buttons the same size on hover and press so the toolbar stays in place.

- Fixed Native SID timeouts on Windows by adding the Ultimate’s UDP source port 6510 to Live screen firewall setup. The timeout message now points to **Stream → Configure firewall…** for existing installations.

- Vintage monitors now draw the curved bezel over the video corners, including when CRT effects are off.

- C64 Ultimate connections now clear stale tabs and green indicators after repeated reachability failures. The sidebar shows Connected for active sessions.
- Restored Network and Wake over Wi-Fi captions in the connection editor. Narrow layouts place them above their buttons.

- Pages in the user guide now pass over the metal rings as they turn. The rings remain visible over the resting sheets.

### Added

- Added **Monkey Freeze 0.7** with three transparent save slots for BASIC and the independent raster test. Each snapshot records CPU state, memory banking, logical RAM, colour RAM and a Live View thumbnail when available. Loading makes a backup, verifies memory and leaves the CPU paused for inspection. Older saves and backups remain accessible from History and backups.

- Added **Monkey Freeze 0.6** with transparent pause and resume for a standalone raster test and BASIC. Live View shows the interrupted CPU registers, checks the launch identifier and stack frame before sending Resume, and offers optional VIC-II, SID and CIA write tracking. The 0.5 snapshot test remains selectable.

- Added **Monkey Freeze 0.5 · Snapshots** as a cartridge test. Restore a saved 0.4 or 0.5 counter snapshot from Live View, check its restored frame and resume after the PC and cartridge verify memory. Invalid files are rejected before transfer. Game restoration remains unsupported.

- Added **Monkey Freeze 0.4 · Memory & PC** as a controlled cartridge test. Live View detects a physical freeze, saves 64 KiB of logical RAM, colour RAM and CPU state to a verified `.mfreeze` file, and offers PC resume. The 0.2 and 0.3 tests remain selectable. Version 0.4 captures the counter only.

- Added Monkey Freeze 0.3 as a cartridge test. It checks all 8 KiB of mapped cartridge RAM and the underlying C64 window, captures CPU state on a physical freeze and verifies interrupt return to a controlled frame counter. The 0.2 mapping table remains available.

- Expanded Monkey Freeze 0.2 with three RAM window tests, two I/O window probes, underlying C64 RAM checks, bank and freezer retention markers, actual readbacks and red failures.

- Added **C64 → Monkey Freeze…**, an original, temporary 32 KiB diagnostic cartridge. It checks all four ROM bank markers and one cartridge RAM byte, then counts physical freezer activations. Launch requires a reset confirmation. This prototype does not create save states.

- Added optional continuous hardware tracking to Live View and a **Play with hardware tracking** action in Game Library. Tracked launches wait for debug activity. Freeze diagnostics exclude pages touched since tracking started and inferred VIC banks, and withhold workspace candidates after packet loss.

- Added **Readiness** and **Registers** to Freeze diagnostics. The passive analyser suggests an interrupt strategy, tracks VIC-II, SID and CIA bus writes and compares two scans to narrow workspace candidates without changing save support.

- Added live memory and interrupt mapping to Freeze diagnostics, with a CPU activity heatmap, interrupt and raster timing, stack and banking observations, and an expanded copyable report. Quiet pages are candidates for investigation only.

- Added **C64 → Freeze diagnostics** for a five-second passive 6510 scan. The copyable report distinguishes repeated KERNAL and custom interrupt patterns, shows trace gaps and peripheral activity, and leaves game-specific save and restore checks unchanged.

- Added SID Studio in Native SID music. A compact vintage monitor, three oscillator and envelope displays, stereo spectrum, meters, filter indicators and piano roll run together, with independent reactive lighting and fullscreen controls.

- Added a SID Piano Roll with grouped note bars, automatic pitch scaling, a vertical keyboard, shaded semitone rows, voice toggles, note labels and adjustable thickness. The original three-lane view remains available as Pitch Trace.

- Added a resizable Native SID panel with reconstructed oscillator traces, a 5–30 second piano roll, estimated ADSR envelopes, filter and routing indicators, and a live register inspector with change highlights.

- Added Native SID music in Live View. The Ultimate’s 6510 debug stream drives three colour-coded voice keyboards with pitch, gate, waveform, pulse width and ADSR. Video, stereo audio and Native SID now stream simultaneously. The three voices appear below the picture alongside stereo meters. Starting or stopping the debug feed leaves video, audio, recording and Instant Replay connected.

- Live View and Gaming Mode add a SID visualiser with a stereo spectrum, oscilloscope, VU meters, scrolling waterfall and independent audio-reactive lighting. Voices accepts live register snapshots through an opt-in local UDP listener.

- Live View adds Gaming Mode under Stream or Ctrl+F11. It preserves the C64 aspect ratio, selects Low Latency, hides the idle cursor and restores the previous window and latency settings on exit. Escape or XInput Start opens a controller-friendly menu with joystick assignments, linked game saves, replay, screenshots, monitor presets, sound, diagnostics and a compact optional HUD.

- Live View uses GPU compute for native VIC palette decoding, phosphor persistence and noise on supported OpenGL drivers, with automatic CPU fallback. The preview, recording and Instant Replay share packed frames. Performance diagnostics shows the active VIC decoder and GPU timing when available.

- Live View’s Stream menu adds Quality, Balanced and Low Latency profiles for the current window. Balanced and Low Latency reduce audio buffering, pick up newer video frames and raise input worker priority on Windows. Low Latency also simplifies preview-only CRT effects without changing recordings or monitor presets.

- Live View’s Stream menu now offers Performance diagnostics. The overlay shows incoming and preview FPS, frame interval, video processing time, CRT GPU time on supported systems, buffered audio, frame arrival jitter and separate counts for missing, incomplete and skipped frames.

- Live View shows recording and replay exports in a dedicated progress bar with the filename and percentage, including in full screen. Saves without a percentage show an animated indicator.

- Instant replay now applies Recording settings at export time, including 4K, picture effects and playback adjustments. Save clip and Alt+F3 use the same settings, GIFs follow the video choices, and the original replay buffer stays unchanged. Exports show progress and can be cancelled.

- Live View’s Instant replay timeline adds pause, scrubbing, frame stepping, slow motion and stereo playback at normal speed. Keep 30 seconds, one minute or three minutes and export selected clips as video or animated GIF while the live stream continues.

- Vintage monitors now animate power on and off and reflect the live picture’s colours on the bezel. Choose Degauss now or enable automatic degaussing on power-up. Optional transformer hum follows local playback volume and mute. These effects stay out of captures.

- Live View’s Vintage monitor mode adds six selectable cabinets, working picture and volume dials, a local power switch and LED, optional glass reflections and a clickable retro C64 keyboard. Cabinets can follow the matching picture preset and stay visible in full screen.

- User guide chapters render `==text==` as a yellow highlight. Prefix the text with one of nine coloured circles, such as `==🔴text==`, to change the ink colour. The guide hides the circle on screen and in print.

- Live View adds seven monitor presets and a saved Custom look. Colour temperature, colour bleed, horizontal softness, phosphor persistence and analogue noise also work in As displayed recordings.

- Live View’s Picture → Advanced CRT menu adds adjustable screen curvature, bloom, edge shading, beam spread and three phosphor masks (Aperture grille, Shadow mask and Slot mask) with a 1×–4× size control. Settings carry over to As displayed recordings and Live View backups.

- Test connections now shows Ethernet and Wi-Fi results beside Network and Wake over Wi-Fi in the C64 Ultimate connection editor. Hover over an offline result for the error.

- The user guide toolbar now has A−, A and A+ controls. Chapter text reflows for reading and printing, and the guide remembers your preferred size across restarts.

- Added a “Freeze a game” reference page to the user guide covering quick saves, Action Replay v5, linking a running game and the Freeze button colours.

- NAS connections opened in Monkey Commander now show a green dot in the sidebar and saved server list. Right-click a connected NAS to disconnect. Existing Windows mappings are preserved and open files are never forcibly closed.

- Connect to a server now has two recessed, fine-grain panels, connected server indicators and a draggable three-dot divider. The dialog remembers the split independently of the file panes. Double-click the divider to reset it.

- Drag the three-dot divider to resize the file panes or Quick View. Monkey Commander remembers the split. Double-click the divider to restore equal widths.
- Each saved connection has one sidebar shortcut below Drives. Click to connect or right-click a disconnected C64 Ultimate for Wake & Connect. A green dot marks connected sessions. Right-click to disconnect or open Live View on a connected Ultimate.
- Browse D64, D71 and D81 images and right-click a PRG to run it on C64 Ultimate. The disk mounts read-only in Drive A. F3 also offers Mount & Run for all three formats.
- Configuration → Firmware now checks Commodore for C64 Ultimate updates, shows release notes and offers daily checks, profile backups, ZIP downloads and verified SD transfers. Installation stays on the Ultimate.
- Open the offline Monkey Commander user guide from Help or the command finder. Its illustrated binder has turning pages, chapter tabs, search, a print view and editable Markdown chapters that reload on save.

### Changed

- Removed FREEZE from the vintage and cyberpunk virtual keyboards and widened MENU to fill the space. Game Library quick saves remain available from C64 → Freeze.
- Sidebar Connect and Wake & Connect now run in the background with a spinner on the shortcut. The connection window opens only when a login or setup needs attention.
- Moved the StPageFlip MIT license from the user guide contents to About → Credits, where the full notice expands inline.
- Configuration now lists saved profiles and recovery copies together with filters, a Compare button on each row and a menu for file actions.
- Redesigned About with a pixel monkey and the Live View sunset, tabs for the overview, changelog and credits, and a button to copy build information.
- Live View now groups controls under Stream, Capture, Media, Input, and Machine. Wider windows include screenshot, mute, and fullscreen buttons. A pixel-art sunset fills the display while waiting for C64 video, after stopping, or after four seconds without a frame.
- Live View dropdowns now use grouped headings, colored icons, shortcut badges, and checkmarks for selected settings. The C64 menu shares the pane layout and keeps Drives and Performance accessible in narrow windows.
- Grouped each pane’s C64 Ultimate dropdown into games and media, screen and menus, hardware, machine controls, and SID playback. The menu uses colored icons and adjusts row height for shorter windows.
- Right-click menus now share the main menu’s colored icons and shortcut badges. Longer menus group related actions under headings and keep deletion commands together at the bottom.
- Main menus group related commands under headings with colored icons and shortcut badges. Open the Command finder with Ctrl+P or from Tools to search by name or shortcut and filter by menu.
- The Changelog now opens on the installed release. Browse versions, search across release notes and filter by Added, Changed, Fixed or Security.
- The shortcut sidebar switches between a raised icon rail and a grouped list with drive usage and free space. The top chevrons save the same preference as Show labels in Sidebar settings.
- The main F1–F12 bar now uses raised keycaps with stacked labels, press feedback and indicators for enabled toggles.
- Resizable windows now share a six-dot grip in the lower-right corner.
- Classic and Modern C64 menu screens now sit in a recessed, fine-grain panel. Classic retains its original pixel colours.
- The Configuration window now uses separate recessed, fine-grain backgrounds for Categories and the settings table. The table has a deeper tint that stays visible before settings load and when filters return no matches.
- The Artwork & Data coverage results now sit in a recessed panel with a fine-grain background.
- The file list inside an Assembly64 release now uses the same recessed, fine-grain background as the results table.
- Assembly64 results now use a recessed, fine-grain background around the column headers and release list.
- Game Library search, genre and sort now share one row with the view and action icons. The Library Inspector game table now has a recessed, fine-grain background.
- The Game Library now shows a plus icon for Add games and a gear for Manage, each with a hover label.
- Cover Shelf and Library Inspector now use compact view icons with hover labels and a highlighted active view.
- Simplified the Game Library toolbar with a wider search field, a clear button, and Add games and Manage menus. Format priority remains in Library settings.
- The active pane's column headers and file rows now sit in a recessed area with a fine-grain background.
- The Game Library's Cover Shelf uses the same recessed background for its filter sidebar and cover grid.

## [0.13.0] — 2026-12-17

### Added

- **C64 → REU…** in the Ultimate FTP pane and Live View now configures REU and GeoRAM. Mode, capacity, preload path and offset, and Command Interface options come from the connected firmware. Apply creates a recovery profile and checks the temporary settings. GeoRAM warns about possible cartridge conflicts.
- Save raw `.reu` and `.georam` images to a Windows PC or SMB share. Load from either location or Ultimate storage, or clear the configured memory while the C64 keeps running. Both formats access the same storage when expansion is disabled.
- Loads, clears and restores back up the complete expansion before direct DMA and verify every byte through a fresh remote-menu export and FTP download. Transfer progress, cancellation, diagnostics, **Restore backup…** and **Saved backups…** help recover interrupted operations.
- Experimental Game Library checkpoints for supported PAL OneLoad64 v5 **Frogger** and **Wizball** rounds include the active REU (`.mcreu`) or GeoRAM (`.mcgeo`). Manual and quick saves, Resume, Load, import and export preserve the checkpoint format. Save cards show the mode and capacity. Loading requires matching cartridge-free settings and verifies the expansion before resuming.
- **Play** checks the SHA-256 of supported Frogger and Wizball CRTs before launching from RAM with an expansion active. Frogger also supports the original uncrunched PRG and uses BASIC `RUN` for the crunched PRG with GeoRAM.
- Added a cartridge-free PAL restore engine and opt-in hardware tests for both expansion modes. A test program checks the restored interrupt frame, expansion contents and first tick after rewind. Game profiles verify idle REU registers or identify a unique, stable GeoRAM page.

### Fixed

- Transfer recovery handles delayed remote-menu responses and retries interrupted HTTP and verification reads without repeating DMA writes. After a confirmed save and size check, FTP recovery reuses the temporary image. Diagnostics report the failed step, timing and cleanup status.
- Fixed a nested media lock during Frogger capture and verification. Native restore preserves the lower stack, and the GeoRAM launcher keeps the expansion window visible.
- Wizball capture verifies hidden RAM with both supported CPU port mappings, including `$22/$3D`. Restore accepts valid interrupt frames at stack pointers `$70–$77` and checks CIA2 timing. Returning from a live save leaves the GeoRAM window untouched.

## [0.12.0] — 2026-12-16

### Security

- Update `zip` to 9.9.0 and `sevenz-rust2` to 0.21.6 to address unsafe archive paths, symlink handling and ZIP AES authentication. The built-in ZIP reader now rejects inconsistent filenames, encoding flags, encryption flags and compression methods before writing file contents.
- Update locked versions of `serde_json`, `curve25519-dalek` and `p521` to address JSON parsing and cryptographic advisories.

### Added

- Action Replay now pauses screen-memory polling during large standard saves to reduce the risk of a truncated second file. A failed capture can be retried from the device 8 backup menu with an empty Drive A.
- Save, import and export two-part Action Replay Professional v5 checkpoints as one D64. Monkey Commander checks the disk allocation, both loaders and file lengths before restoring both parts automatically on PAL, leaving the game disk mounted.
- Click the Live View display after pressing Esc to recapture the C64 keyboard without opening the Keyboard menu.
- Live View clears virtual Shift Lock and its border icon after a successful C64 reset or reboot. It also detects released Shift on standard BASIC and Action Replay v5 startup screens after external resets.
- Virtual Shift Lock holds Left Shift on the C64 and shows a Live View border icon until unlocked, the keyboard is hidden, or input is released.
- Action Replay now identifies the v5 startup menu and Fastload BASIC, reports Shift during failed startup, and retries missed menu keys up to twice without repeating disk writes.
- Save states now separates capture controls from checkpoint history, with preview cards, game and device context, and a compact layout for the Library inspector.
- Action Replay backups queue unshifted F1, C and F in the C64 keyboard buffer so Shift Lock can stay engaged. The app checks that the backup menu closes after restart.
- Game Library detects a configured Action Replay and an open v5 freezer menu. Link a manually started PRG or disk game to its library version for named saves and virtual FREEZE without reloading the cartridge. Disk backups are experimental and require an empty Drive A.
- Redesigned **Artwork & data** with clickable coverage totals, searchable game rows, source match charts and a dedicated **Sources & cache** tab. **Library settings** now groups format priority and optional Action Replay setup in a dedicated window.
- Game Library settings now validate and remember an optional Action Replay Professional v5 CRT. Change or forget the cartridge without losing backups. Both library views offer **Play with Action Replay** for eligible PRGs, and the C64 menus and virtual FREEZE key show session readiness and cancellation.
- **C64 → Freeze** in the connected pane and Live View starts the same Game Library quick save as the blue FREEZE key. Choose Freeze again to cancel while waiting for the physical Action Replay switch. Standalone CRT export remains available in Save states.
- Game Library now launches compatible PAL BASIC PRGs with a user-selected Action Replay Professional v5 cartridge. Named and quick saves detect the physical freezer menu, automate standard disk backup and cleanup, and store standalone PRGs with optional Live View thumbnails. The virtual keyboard’s FREEZE key starts a guided quick save.
- Added opt-in Action Replay hardware tests for checking Frogger activity on the Ultimate, extracting a standard v5 backup from a D64 and testing a trusted backup through the PRG runner.
- Experimental PAL OneLoad64 Frogger save states for CRT and both PRG editions. Check compatibility from the Game Library, save or resume during play, and export standalone cartridges.
- Game Library save states for PAL OneLoad64 Wizball. Save named checkpoints, resume the newest one, manage individual slots and import or export Freeze to CRT files. Live View adds thumbnails, quick saves and optional F6 / F8 shortcuts.
- Both Game Library views now offer **Restore cover** to unlink local artwork and return to the matched image across versions and rescans. The original files and cached artwork are preserved.
- Library inspector shows Cover and Screenshot side by side with the active view highlighted. Both library views now label the file picker “Choose custom cover…” and show the new cover after selection.
- Redesigned the Library inspector with a responsive side panel, a fixed game header and tabs, a larger artwork preview, and separate profile and override rows that keep long names inside the panel.
- Redesigned the Cover shelf footer with a prominent game title and launch controls, separate version and profile rows, and artwork actions that move to their own row on smaller windows.
- Game Library’s Artwork Viewer enlarges covers and screenshots with F3 or a double-click in either view. Zoom, pan and browse the filtered list without changing the launch selection. Original provider images are cached for offline viewing.
- Game Library adds a coverage dashboard, local GameBase64 database and artwork imports, and Assembly64 searches with verified GameBase64 and CSDb links. Review ambiguous editions, adjust source priority and clear downloaded media independently of local files.
- Game Library matches titles to Libretro artwork and Wikidata metadata. Browse by genre, switch between covers and screenshots, read an optional Wikipedia synopsis and correct matches or edit details. The library caches viewed media and keeps local covers first.
- Game Library groups formats by title, separates soundtracks into Music and recognises identical local copies in the background. Choose preferred versions, compare locations across sources, correct groups with Manage and override a shared profile for a specific version. Existing catalogues are backed up before migration.
- Open **Game Library** from Tools or the C64 menu. Browse the Cover shelf or Library inspector, scan local and Ultimate SD folders, add Assembly64 files, group numbered disks and keep favourites, launch history, artwork and per-game profile links on the PC.
- **Configuration → Profiles** lists saved profiles and groups automatic recovery copies separately. Compare or manage profiles, check firmware versions, import JSON backups and open the storage folder or copy its path.
- The Settings Inspector in **C64 → Configuration…** groups settings by category and shows current and saved values side by side. Search or show only differences while keeping the selection count and Review button visible. Firmware and Flash tools have dedicated pages.
- Firmware compatibility checks run in the background when connecting an Ultimate. Monkey Commander detects newly reported settings, explains unavailable controls and keeps the previous firmware snapshot for comparison. Save a named pre-upgrade profile or review a migrated copy of a backup with unambiguous setting name changes.
- Open **C64 → Configuration…** from the connected FTP pane or Live screen to back up supported Ultimate settings as JSON, compare and selectively restore them, and manage named profiles with optional Live View preferences. A recovery profile is written before applying changes. Saving to flash, reloading and factory defaults have separate confirmations.
- Run PC64 P00 programs, play Amiga MOD music and mount G81 images from the file panes or Assembly64 on compatible Ultimate firmware. Assembly64 previews the embedded PRG load address and size.
- Reset drive A or B independently and switch an enabled, empty drive between 1541, 1571 and 1581 in the Live screen, connected C64 menu or device dialog. Monkey Commander checks the selected drive again before switching and verifies the reported type afterward.
- Added website guides for P00, MOD and G81 files, drive reset and drive type selection, linked from the feature tour and changelog.

### Fixed

- The Game Library favourite star uses the app’s drawn icon so it works with fonts missing star glyphs.
- The Profiles page keeps Compare and Manage fully visible as the window resizes. Long profile names show in full on hover.
- Configuration now finds valid Ultimate JSON backups in the profile folder after reopening, including custom filenames and uppercase extensions. The delete confirmation shows the file path.
- Removed the missing-character box beside the drive type. The submenu uses its built-in arrow.

## [0.11.0] — 2026-12-14

### Added

- **Interactive Ultimate Menu** opens from the FTP pane or Live screen on Ultimate firmware 3.15+. View the firmware menu in a resizable Classic or Modern window, navigate with keyboard or mouse, search visible rows, copy text and optionally bring the viewer forward when the menu opens.
- Click **Ultimate disconnected** in Assembly64 to connect to an Ultimate and resume the current search or release.
- On the virtual C64 keyboard, left and right Shift preview and type the corresponding PETSCII graphics. **C=** selects Commodore for the next key. Physical Alt still works.
- **Mount & Run** in Assembly64 and F3 D64 previews starts the first readable PRG or a selected directory entry on an Ultimate. The disk stays mounted read-only for subsequent loads.
- **HVSC song lengths** appear in F3 and Assembly64 SID previews. Matched files from the PC, Assembly64 and Ultimate FTP include per-subtune timing data during playback and song changes. The database is cached locally and refreshed with **Tools → Update HVSC song lengths**.
- **Tools → Assembly64…** searches the online catalogue by title or AQL, with source and type filters, paging and saved favourites. Preview release files, download to a folder or send programs, cartridges, music and read-only disk images directly to a connected Ultimate.
- **Live screen → Capture → Recording settings** remembers independent video and audio sources, Native through 4K resolution and optional original stereo WAV. **As displayed** follows palette, border and picture adjustments. **As heard** follows PC playback settings, including mute. Native video and original stereo remain the defaults.
- HD and 4K recordings preserve PAL or NTSC proportions and show encoding progress after capture stops. Both C64 menus disable video standard switching while recording.
- **Live screen → Audio** remembers PC volume, balance, mute, mono playback and left/right swap. These local controls leave original stereo recordings and replays unchanged.
- **Audio → Audio mixer** adds stereo meters, per-source volume, mute and panning, plus six mixer presets.
- **Audio** adds UltiSID filter curves, resonance, combined waveforms and digital sample levels, SID addressing, automatic SID configuration and read-only socket information. Hardware changes are checked against the device. A separate confirmation saves the entire Ultimate configuration to flash.
- **Live screen → Picture → Colour palette** offers Default, Pepto, Colodore, VICE, Grayscale and custom 16-colour VICE `.vpl` files. The viewer remembers the imported colours and uses them for screenshots.
- **Picture → Scanlines** adjusts scanline intensity independently of the CRT shader. Existing CRT settings retain their 23% intensity.
- **C64 → Video standard** shows the Ultimate’s current system mode and switches between supported PAL and NTSC modes without saving to flash.

### Fixed

- Assembly64 now shows a connection reminder when hovering over disabled Run, Play, Mount and Mount & Run controls.
- The Interactive Ultimate Menu now tracks the foreground submenu and individual confirmation buttons. Mouse clicks outside a popup no longer target the background selection. Double-click activation checks the selected item and popup text.
- Connecting through Assembly64 now opens the Ultimate FTP tab in the active pane so the main window shows the C64 controls and can disconnect from the device. Existing tabs stay open.
- Fixed filename and protection mode tracking for hexadecimal Ultimate upload IDs such as `temp001B`.
- **Drives** and the Ultimate dialog show the original filename for uploads matched to temporary firmware names in the current session. **Eject** uses the theme accent colour.
- The Live screen and FTP pane **Drives** menus now show **Eject** beside each mounted drive, including Assembly64 uploads without a full image path.

- **Previous subtune** and **Next subtune** now request the song number directly from the Ultimate for SID files with a readable header. The player reports the accepted selection, wraps at either end and explains when a file has just one tune.

### Changed

- Moved **Create disk set…** from Tools to the connected FTP pane’s purple **C64** dropdown and removed the duplicate **C64 Ultimate…** entry from Tools. File-specific right-click actions remain available.
- The website tour now previews Assembly64 and the Interactive Ultimate Menu, with a Classic and Modern appearance switch and quick-start guides for disk launches, SID playback and recording.
- **Live screen** and **Find duplicate media** now use the modern Windows Explorer folder picker used by Assembly64. Selecting a screenshot, recording, replay or scan folder opens in the background and can be cancelled without changing the destination.

- **Assembly64** now has a responsive search toolbar, named searches, rating and date filters, a release table and a separate file view with per-file controls, a runnable filter and an image or text preview pane.
- **Assembly64 → Download folder** opens the modern Windows folder picker in the background so the browser keeps responding while Windows loads folders. F5 uses the same picker when no destination is set.
- **Live screen** now keeps **Mute** and **Restart audio** exclusively under **Audio**. Removed both duplicate entries from **Stream**.

## [0.10.1] — 2026-12-14

### Changed

- Credited Monkey Tactics for Monkey Commander modifications and enhancements alongside Natterum’s original copyright notice in the MIT license, Windows installer, portable ZIP, About dialog and website notices.

## [0.10.0] — 2026-12-14

### Changed

- Updated the homepage with a C64 Ultimate feature overview and setup guides for Wi-Fi wake, gamepads, the 1351 mouse and writable disk copies.

- Added a draggable six-dot resize grip to the lower-right corner of the Live View status bar, matching the main window.

- Added matching outline icons to all eight Live View menus. Icons use the theme accent on hover and hide together in narrow windows.

- Added per-drive mount options for local and Ultimate images, including temporary writes, a folder browser and verified **Copy and mount** for writable local copies. Added drive enable and disable controls to the dialog and Drives menus.

- Added speedometer and drive icons to Performance and Drives in Live View and the C64 dropdown.

- Added **Performance** to Live View and the C64 menu with firmware-reported CPU speed presets, turbo control, badline timing, SuperCPU detection and a runtime CPU defaults button. Changes are checked against the device without saving to flash.

- Added **Drives** to Live View and the C64 menu. See mounted images, change write protection by remounting and check the last mode applied during this connection.
- Added **Read-only** and **Read/write** mount options. Monkey Commander remembers successful choices per Ultimate address and image path. Disk set mounts stay read-only.

- Added native Commodore 1351 mouse capture on Live View port 1 with saved sensitivity, drag support and release on Esc or focus loss. Port 2 stays available for a gamepad.

- Grouped Ultimate network and Wi-Fi wake actions into aligned rows, moved setup guidance to the header and separated Delete from the main connection actions.

- Replaced the Live View status bar swap button with a clickable port summary that highlights swapped mode and opens the Joystick panel.
- Added **Swap ports** and **Restore ports** to the Joystick panel. Changing the Ultimate’s hardware routing preserves saved PC assignments.
- Redesigned the Joystick menu with controller connection status, highlighted port assignments and live direction and fire indicators for each port. Joystick is now a top-level menu even in narrow windows.

- Live View remembers both joystick assignments across restarts and shows the Ultimate’s hardware joystick swap mode in the status bar and Joystick menu.
- The Live View Joystick menu now shows labeled **Port 1** and **Port 2** buttons beside each input. The active assignments have an accent fill and checkmark.
- Both Delete controls in **Connect to a server** ask for confirmation and identify the saved connection before removing it.

### Added

- Live View’s **Joystick** menu maps the keyboard and Windows XInput controllers to either C64 joystick port, with independent two-player controls, three fire buttons, live input status and automatic release when focus or a controller is lost.
- Added **Pause C64** and **Resume C64** to the FTP pane and Live screen C64 menus. Both act immediately and preserve SID playback controls.
- **Wake C64** is available beside **Power off C64** in the FTP pane and Live screen C64 menus when the session has a discovered Wi-Fi MAC address.
- Added **Wake C64** and **Wake and Connect** to Ultimate profiles. Discovery learns the Wi-Fi MAC address. Startup progress tracks both interfaces and automatic login uses the saved preference and fallback settings.
- **Find Ultimate devices** groups replies by device ID, matches Ethernet and Wi-Fi MAC addresses with Windows neighbors, and verifies addresses before filling the connection form. Unclassified addresses can be assigned manually.
- Ultimate profiles can save Ethernet and Wi-Fi addresses together, test device identity, and select a preferred connection with automatic fallback at login. Live video, audio, and firewall setup use Ethernet.

## [0.9.0] — 2026-12-12

- Fixed Ultimate discovery on Windows PCs with multiple network adapters by broadcasting on each IPv4 subnet.

- Find Ultimate devices on the local network from Connect to Server and select a result to fill the server address.

- Redesigned the C64 Ultimate media dialog with a prominent filename, individual drive panels, expandable peripheral status, and grouped power controls.

- Right-click a OneLoad64 Magic Desk or Hucky BIN in the connected Ultimate FTP pane to run the cartridge on that device.

- Run local OneLoad64 Magic Desk BINs from the same context-menu action as Hucky BINs. The website lists cartridge preview and launch operations.

- Right-click a local OneLoad64 Hucky BIN to run it on C64 Ultimate as a Magic Desk cartridge.

- Press F3 on a raw BIN file to inspect its bytes in the hex and PETSCII viewer.

- Right-click a standalone PRG on the PC or in a connected C64 Ultimate FTP pane and choose **Run on C64 Ultimate**.

- Press F3 on a compatible Tapecart (.tcrt) volume to view its PRG filenames, sizes, and load addresses.

- Create blank Tapecart volumes locally or on a connected C64 Ultimate, and use F5 to add or replace PRGs in compatible volumes.
- Browse OneLoad64 Tapecart volumes as folders and right-click a game to run it on a connected C64 Ultimate.
- Opening or extracting an encrypted ZIP or 7z prompts for its password, including when 7z filenames are encrypted.
- ZIP and 7z creation supports password encryption with AES-256 by default. ZIP also offers AES-128 and AES-192, and 7z can encrypt filenames.
- A dotted grip in the lower-right corner of the function-key bar lets you drag to resize the window.
- The homepage compares archive operations and encryption options for ZIP, 7z, tar.gz, and RAR, and lists supported operations for Commodore disk images and OneLoad64 Tapecart (.tcrt) volumes.
- The homepage explains how to start CRT cartridges from a PC folder or the C64 Ultimate’s storage using Run Cart.

## [0.8.0] — 2026-12-09

- Archive reading and writing use the native Windows calling convention on x86 as well as x64.

- The homepage feature tour now covers working inside archives and swapping C64 joystick ports. Quick start explains how to view and customize shortcuts.

- F4 opens a temporary copy of a ZIP, 7z, or tar.gz member in the configured external editor and prompts to save edits back. Shift+F4 opens UTF-8 text in the built-in editor, where Ctrl+S saves to the archive.

- F9 creates empty files inside ZIP, 7z, and tar.gz archives. When an externally opened copy is edited, Monkey Commander asks before saving the changed file back into its archive.

- On Windows, Enter or double-click on a file inside ZIP, 7z, RAR, or tar.gz opens a temporary copy in its associated application.

- F6 moves selected files and entire folders to another existing folder in the same ZIP, 7z, or tar.gz archive.

- Press F7 in a ZIP, 7z, or tar.gz archive to create an empty folder at the current location. Drop local files onto the new folder to copy them into it.

- F2 renames files and folders inside ZIP, 7z, and tar.gz archives. Drag local files or folders onto a supported archive or into its open pane to copy them.

- Press F8 inside ZIP, 7z, or tar.gz to permanently delete selected files and whole folders after confirmation.

- F5 can now merge whole local folders into existing ZIP, 7z, and tar.gz archives, preserving subfolders and empty directories.

- F5 copies selected local files into the ZIP, 7z, or tar.gz archive folder open in the opposite pane. The Create archive submenu now has an archive icon.

- Right-click selected files or folders and choose Create archive to pack them into ZIP, 7z, or tar.gz format.

- Right-click a 7z, RAR, or tar.gz archive and choose Extract to unpack it without opening it. Alt+F6 also supports these formats.

- Browse 7z, RAR, and gzip-compressed tar archives as folders and use F5 to extract selected files and subfolders.

- Right-click a file and choose Calculate SHA-256 HASH to copy its digest or compare it with a pasted published checksum. The verification dialog separates the file name and folder, displays the digest in larger monospace text, and marks the result with an icon and message.

- The C64 menu in the connected pane and Live View includes a joystick icon on the Swap joystick ports submenu showing the current assignment and showing full-width choices for Normal, Swapped, WASD Port 1, and WASD Port 2 on compatible devices.

- The hex viewer can switch between uppercase/graphics and lowercase/uppercase PETSCII for display, text search, and copying.

- Drag across hex or PETSCII rows to select bytes. Copy selections and search matches as hex or PETSCII, and inspect their offset, size, and PRG payload address. Go to, Find, and Font size share one toolbar.

- Ctrl+F in the hex viewer finds hex bytes or PETSCII text, highlights the current match, and cycles through matches in either direction. A slider adjusts the viewer font size.

- The hex viewer color-codes file offsets, hex bytes, and PETSCII. Ctrl+G jumps to a hexadecimal file offset or PRG memory address and highlights the byte in both columns.

- F3 detects readable text in otherwise unrecognized D64 members and opens binary members in the PETSCII hex viewer.

- F3 opens C64 PRG and USR files in a read-only hex viewer with 16 bytes per row, file offsets, and PETSCII characters. PRG previews also show the load address.

## [0.7.1] — 2026-12-07

- **Help → Check for updates** now checks the latest GitHub release inside Monkey Commander and offers to download, verify and open the Windows installer for your architecture. Monkey Commander shows when the download starts and closes once Windows Setup opens.

## [0.7.0] — 2026-12-07

- The Windows installer introduces Monkey Commander and credits the original Quokka File Manager before displaying the MIT license.

### Added

- **Capture → Start recording…** records the C64 picture and stereo sound to MP4 on Windows. Choose **Stop recording** to finish the file.
- **Capture → Keep last 30 seconds** buffers the live stream. Press **Alt+F3** to save a replay and a matching monitor-resolution PNG in the capture folder.
- The Live View keyboard has eight individually clickable function keys in four paired rows. Clicking F2, F4, F6 or F8 sends its shifted C64 key automatically.
- **Capture → Save lossless stereo WAV** saves the original 16-bit stereo samples at the C64's PAL or NTSC rate alongside recordings and 30-second replays.
- The C64 menu in Live View now matches the connected pane’s menu, including Freeze to CRT, SID playback controls, and Information.
- Alt+F7 searches connected FTP, FTPS and SFTP folders. FTP and FTPS searches reuse recent directory listings and fetch unvisited subfolders as needed.
- The C64 Ultimate information window shows the connection, drives, peripherals and firmware versions in a read-only layout.
- The website download section explains how to keep and verify the Windows installer when Edge flags it as an uncommon download.

### Fixed

- F11 fullscreen and fullscreen screenshots now follow the **Hide C64 border** setting.

## [0.6.0] — 2026-12-06

### Fixed

- Fixed red duplicate-widget warnings and conflicting file-row interactions when both panes are visible.

### Added

- The website’s Changelog page is generated from the same release notes as the app whenever the site is published.
- Help → Changelog shows the full release history inside Monkey Commander, starting with unreleased changes.
- Live View remembers the screenshot folder and Capture to folder setting between sessions.
- View → Thumbnail View (Ctrl+Shift+T) shows a grid of image previews with filenames underneath in the active tab. The grid adapts to the pane width and supports arrow-key navigation. The shortcut appears in F1 Help and can be reassigned in Settings.
- Help → About Monkey Commander has a custom monkey-face icon.
- F3 displays SID tune credits, subtunes, playback hardware and header details. Right-click a local or SMB SID file to play it on a connected Ultimate.
- Alt+F2 copies a Live View screenshot. Enable Capture → Capture to folder to also save every screenshot as a timestamped PNG in your chosen folder.
- Live screen → Capture → Screen shot renders the C64 picture at monitor scale and crops clipboard images and PNGs to the picture edges. Windowed captures preserve the C64 border setting, aspect ratio and picture effects.
- Live View accepts the PC backtick key for the C64 ← key beside 1. Shift + minus still works on US keyboards.
- Find Files (Alt+F7) sorts results by name, folder, type, size, or modification time while keeping the selected result. A third click restores discovery order. Go to file keeps the target in view.
- Create ZIP archive and Convert images offer the active or opposite folder as a destination and remember the pane choice for the session.

### Changed

- On Windows, View (F3) opens images, videos, and audio files with the default app for each file type. Ctrl+Q still previews supported images in the opposite pane.

- Windows Live View screenshots encode one lossless PNG for the clipboard and optional file. Bitmap paste remains available.

- Dragging files copies by default, including on the same drive or server. Hold Shift to move. Dragging over an overlapping application or the taskbar hands the files to Windows.
- Removed the unused Commodore monitor and keyboard photographs from the source tree. The firewall guide now uses an example LAN address and the default MSI installation folder.

## [0.5.0] — 2026-12-03

### Fixed

- Restored visible tracks and filled ranges for the Live screen brightness, contrast, and saturation sliders. Live screen menu commands now have icons, with separate checkmarks for active settings.
- Fixed delayed lockups after freezing or reloading PAL OneLoad64 Wizball. Capture mutes the SID while the game is paused. **Run Cart** also repairs the boot code of older local Monkey Commander Wizball checkpoints during upload.

### Added

- Added optional Windows Firewall setup to the MSI and **Live screen → Stream → Configure firewall** for installed and portable copies. Setup scopes video and stereo audio to the chosen Ultimate, program, adapter, and network profile.
- **Help → Check for updates** compares the running version with the current release on the download page.
- The website offers the locally built Windows x64 MSI and portable ZIP with SHA-256 checksums through Cloudflare.
- Linked a third-party notices page from the website footer, with credits and license texts for the upstream file manager, libraries, and bundled fonts.
- Added a website for commander.monkeytactics.com with Windows downloads, a feature tour, and C64 Ultimate setup instructions.
- The main window title shows the active tab’s full folder path and follows navigation and pane switches. At the drive list it shows **This PC**.
- The Cyberpunk keyboard has an aligned function-key column and a purple **MENU** button beside the space bar that presses the Ultimate’s menu button. The frame choices are now **Cyberpunk** and **No frame**. Existing 1084S selections switch to Cyberpunk.
- **F11** switches Live screen to an edge-to-edge view of the active C64 picture. Press it again to restore the previous frame and menus. Command feedback and stream messages now appear in a bottom status bar.
- **Live screen → Picture → Hide C64 border** enlarges the 320 × 200 active display in PAL and NTSC. The viewer remembers the setting with either monitor frame or with **No frame**.
- Live screen captures the PC keyboard automatically when its window gains focus. **Esc** releases it until you switch back to the viewer or enable **Keyboard → C64 keyboard**.
- The Cyberpunk Live screen now has a matching gunmetal keyboard case and illuminated key legends. The keys use the same C64 layout and PETSCII controls as the classic keyboard.
- Added a **Cyberpunk** monitor frame to **Live screen → Picture**, alongside **Commodore 1084S** and **No frame**. The new frame includes the clickable keyboard and works with the existing picture effects.
- Live screen now uses the main window’s menu bar above the picture. **Stream**, **Picture**, **Keyboard**, and **C64** contain the playback, display, input, and machine controls.
- **Live screen → PETSCII** sends C64 graphics characters from a clickable palette. Selecting Shift or Commodore on the pictured keyboard reveals the corresponding graphic on each key.
- **F3** opens a read-only directory for D64, D71 and D81 disk images in local folders and the Ultimate FTP pane. Disk labels and filenames display PETSCII graphics using an embedded monospace font.
- Press **F3** on a Commodore CRT file to inspect its cartridge header, hardware type and CHIP bank layout, including files in the Ultimate FTP pane.
- FTP and FTPS panes reuse recent directory listings when navigating back or between panes. Opening a listed folder skips the parent lookup, Refresh reads the server, and file changes invalidate affected listings.
- **Freeze to CRT…** in the connected C64 menu captures the running OneLoad64 version of Wizball into a standalone Magic Desk cartridge. Use **Run Cart** to resume the saved game.
- **Play SID** starts a tune directly from the connected Ultimate FTP pane. The C64 menu has icons for previous and next subtune, pause/resume, fast forward, and stop above **Information**. Controls are disabled until the connected device accepts a SID launch.
- Right-click a `.crt` file and choose **Run Cart** to start it on a connected C64 Ultimate from its FTP pane, a local folder, or an SMB share.
- Click the pictured keyboard in Live View to type on the C64. Click Shift, CTRL, or Commodore before the key to modify, or toggle Shift Lock for repeated shifted keys.
- Live View now frames the C64 picture in the updated Commodore 1084S artwork with a matching keyboard centered beneath it. Both images scale with the window and can be turned off together in **Picture controls**.
- Connected Ultimate FTP panes now have a C64 dropdown beside Refresh. Open Live View, press the Ultimate menu button, reset, reboot, power off, or choose Information to open the existing device window.
- The file panes stay available while **Live screen** is open. You can browse and copy files over FTP or reopen the C64 Ultimate controls while the picture and sound continue.
- Added **Picture controls** to **Live screen** with independent **Sharp bilinear** and **CRT shader** switches, plus brightness, contrast, and saturation. The viewer remembers the settings. **Reset picture** restores the original sharp image.
- **Live screen** opens in a separate, resizable window. Drag an edge or maximize the window to enlarge the C64 picture. The viewer keeps the PAL or NTSC proportions and leaves room for its controls.
- Added **Press menu button**, **Reset C64**, **Reboot C64**, and **Power off C64** to **Live screen**. Removed the **Back** button. The viewer’s **X** closes the preview, and **Stop stream** stops the picture and sound while leaving the viewer open.
- Added keyboard control to **Live screen**. You can type BASIC commands, edit with the cursor keys, and send C64 function keys while watching the preview. **Esc** returns the keyboard to Monkey Commander.
- **Live screen** now plays the Ultimate’s stereo sound through the PC’s default audio output. **Mute** silences the preview while the picture continues. The README includes Windows Firewall setup for both streams.
- **Live screen** in **Tools → C64 Ultimate…** displays the Ultimate’s PAL or NTSC video directly in Monkey Commander over Ethernet. Opening the viewer starts the stream. Stopping the preview or leaving the viewer stops it on the device.
- Added **Power off C64** and **Press menu button** to **Tools → C64 Ultimate…**. Power-off asks for confirmation. The menu button toggles the Ultimate menu on the C64.
- **File → Create blank D64…** creates a standard 35-track image in a local folder or the Ultimate’s FTP pane. Choose the filename, disk label, and two-character ID. The new image starts with 664 blocks free and is selected in the pane.
- Create an ordered disk set from images marked in an Ultimate FTP pane. **Previous disk** and **Next disk** in **Tools → C64 Ultimate…** switch the selected drive’s read-only image while the C64 program keeps running. The dialog checks the mounted image before switching and confirms the new disk position with the Ultimate.
- **Tools → C64 Ultimate…** now shows the software IEC drive, its partitions and last DOS status, printer emulation, and the configured cartridge. Expand **Device details** for the firmware version, FPGA version, C64 core version, firmware build, and REST API version.
- Added **Reset C64** and **Reboot C64** to **Tools → C64 Ultimate…**. Reset keeps the active cartridge configuration. Reboot reloads the saved cartridge configuration before restarting the C64.
- F5 adds PRG and SEQ files to an unmounted D64 in the Ultimate’s FTP pane. Monkey Commander checks the device’s mounted disks and verifies the updated image before discarding the backup.
- Enter opens a D64 directly in a connected Ultimate FTP pane. F5 extracts selected files and Backspace returns to the image in its server folder. The same controls work on FTPS connections.
- F5 copies PRG and SEQ files from the opposite pane into a local D64 with the Ultimate offline. The copy dialog supports adding multiple files and replacing matching disk entries.
- Enter opens a D64 disk image as a folder. F5 extracts the selected Commodore files with their original bytes, including PRG load addresses, without connecting to an Ultimate.
- Quick View (`Ctrl+Q`) reads Commodore 64 D64 disk directories directly from the image. Browse filenames, file types, and block counts in the opposite pane, even with the Ultimate switched off.
- Added C64 Ultimate connections to the Servers dialog. Run PRG and CRT files, play SID tunes, and mount disk images from Windows, SMB shares, or Ultimate storage. The device dialog shows drive status and supports ejection. Images stored on the Ultimate can be mounted read-write to retain saves.
- Integrated upstream 0.4.1 themes and settings transfer. Monkey Commander’s duplicate finder uses the selected accent, and settings exports include the duplicate folder name and saved SMB profiles. [Upstream 0.4.1](https://github.com/Natterum/quokka-file-manager/commit/9e6699fb3002de288a99572b8801c40fcc45e9da)
- Added DupeHarbor's duplicate photo and video finder under **Tools → Find duplicate photos and videos**. Scan a local folder or SMB share, compare exact matches, choose the copy to keep, and review a batch before archiving or recycling extras. The tool can restore the last archived batch for that folder.
- JPEG and PNG batch exports can keep the source photo's EXIF data, including the date taken and GPS location when present. Enable **Keep original EXIF (date taken and GPS location)** in the converter (Ctrl+Shift+E).
- The batch converter (Ctrl+Shift+E) accepts HEIC, HEIF, and HIF still photos from file selections and folders. JPEG and PNG exports preserve the photo's orientation and embedded ICC color profile. PNG keeps 10-bit source precision in a 16-bit image.
- The built-in viewer (F3) and Quick View (Ctrl+Q) can display HEIC, HEIF, HIF, and TIFF still photos from local folders, SMB shares, and ZIP archives.
- Connect to Server (Ctrl+K) supports SMB. Open a share or a folder inside it with your current Windows account or enter a username and password. You can save the connection and optionally store its password in Windows Credential Manager. Files opened from the share go directly to their associated Windows apps using the network path.
- Enter `\\nas4` in the address bar (Ctrl+L), the SMB dialog, or on the command line to list the server's file shares. Open a share, use Up to return to the list, or press F11 to show hidden shares. Server locations also work with breadcrumbs, history, and restored tabs.

### Changed

- **Help → About Monkey Commander** now describes live C64 Ultimate control and summarizes the main additions since the Quokka File Manager 0.4.0 fork.
- Redesigned **Help → About Monkey Commander** with an illustrated folder cover and a scrollable release-notes panel. The cover becomes a compact header in smaller windows.
- Fixed SID transport for tunes that ignore keyboard input. Pause/resume uses the Ultimate freezer in Freeze interface mode, and **Stop SID (reset C64)** performs a soft reset even while paused.
- File-pane right-click menus group the available C64 Ultimate commands between two dividers, using the same dark blue background and white lettering as the C64 button beside Refresh.
- Live View automatically reconnects audio after a packet timeout or playback failure. **Restart audio** reopens the current default output while the picture keeps playing and preserves the mute setting.
- Settings saves now keep a backup and preserve connection changes made by other open windows. Reopening **Find files** (`Alt+F7`) uses the active pane for the next search and keeps earlier results available.
- The duplicate finder now archives extra copies in `Duplicates` by default. **Settings → Search → Duplicate media** lets you choose another folder name. You can resize the review window, and its action controls stay visible while you scroll through matches.
- Fixed a Windows filename handling issue that could change the end of a filename when archiving or restoring a duplicate.
- Renamed the app to Monkey Commander and the Windows executable to `monkey-commander.exe`. The window, tray, and executable use the new logo. The MSI installer and WinGet manifests have their own Monkey Commander identities.
- On first use, Monkey Commander reads existing Quokka preferences and connection profiles if it has no settings of its own. Enter saved passwords again to store them under the new app name.
- Removed the upstream update checks, download, and installer launch. A Cloudflare-hosted service that verifies signed releases is planned.
- The x64 and x86 portable ZIPs include the MIT license alongside the executable, README, and changelog. Packaging uses an explicit file list to exclude stale files and can finish while the top-level x64 test executable is open.

### Security

- FTP, FTPS, and SFTP files opened in an external app each get a separate temporary folder. On Windows the file opens only after the transfer succeeds and Monkey Commander verifies its Internet zone marker (Mark of the Web).
- Downloads and ZIP extractions stage each local file before replacing its destination. A cancelled transfer, incomplete download, or corrupt ZIP entry leaves the previous file in place. On Windows, overwrites preserve existing file permissions.
- Remote listings and ZIP extraction validate filenames before using them as local paths. Destination checks reject symbolic links and junctions. Windows filename validation also covers additional reserved device names and measures length in UTF-16 units.
- Changing the server, account, or protocol in the connection dialog clears any password loaded for the previous connection.
- SMB server and share entries are protected against accidental rename, move, or deletion. Open a share to manage its contents.
- The Windows release workflow pins the WinGet publishing tool to a specific version, verifies its SHA-256 checksum, and exposes the publishing token only to the submission step.

The following entries describe releases of the upstream project.

## [0.4.1] — 2026-11-26

### Added

- Choose from 16 color presets in light and dark variants under **Settings → Appearance → Theme**.
- Export settings to a file and import them on another computer. Open tabs stay local, as do passwords stored in Windows Credential Manager.

### Fixed

- Retry settings reads when the file is busy, write changes through a temporary file, and recover from `settings.bak` when the main file is empty or missing. Saving from another window preserves newly added server connections.
- Open **Find files** with the folder from the active pane even when the previous search has results.

## [0.4.0] — 2026-11-24

### Added

- Dark theme: "Settings → Appearance → Theme" switches between light and dark. It is applied immediately to all application windows, including dialogs, menus, tooltips and notifications.
- Interface font: "Settings → Appearance → Font" offers the built-in Montserrat and Windows fonts (Segoe UI, Arial, Calibri, Verdana, Tahoma, Trebuchet MS, Georgia, Candara); only fonts installed on the system are listed.
- Corner rounding: "Settings → Appearance → Corner rounding" scales the rounding of buttons, fields, windows and lists from 100 % (as designed) down to 0 % (square corners), with a reset button.
- "Disconnect from …" in the context menu of a server or device tab.

### Changed

- Disconnecting from a server closes its tabs instead of leaving them pointing at a closed connection; a pane with nothing else keeps one tab and returns it to the last local folder from its history (or "This PC"). The server is also removed from the back/forward history.
- Closing the last tab of an SFTP/FTP server closes its connection — right away, or as soon as the operation queue no longer uses that server.
- The "About" window shows the changes of the installed version.
- The changelog is now in English.
- Built with Rust 1.100; all crates moved to edition 2024.
- Updated dependencies: eframe/egui 0.29 → 0.37 (the renderer is still OpenGL/glow), ureq 2 → 3 (update checks still use the Windows certificate store), notify 6 → 9, resvg 0.44 → 0.50, russh-sftp 3 → 4, windows-sys 0.59 → 0.61, plus compatible updates of the remaining crates.

## [0.3.1] — 2026-11-22

### Added

- Quick view (Ctrl+Q, "View → Quick view"): the other panel shows the file under the cursor and follows it as it moves. Photos are decoded in the background at screen size, recent ones are kept in memory, and neighbouring images are prepared in advance, so you can browse a folder with the arrow keys without waiting. Text files show their beginning; other files show an icon, type, size and date. Also works in single-panel mode.

### Fixed

- Arrow-key navigation no longer lags: the cursor is redrawn in the same frame rather than on the next input event, and no key presses are lost during fast auto-repeat.
- Dragging to other applications: marked files can be dragged by any part of the row, as in Explorer, not just by the icon or name. Handing the drag over to Windows also works at the very edge of the window, including when it is maximized.

## [0.3.0] — 2026-11-22

### Added

- "Show Windows menu" in the context menu of files, folders and empty space (Shift+F10): the full Explorer menu with all commands from Windows and installed programs — "Open with", "Send to", archivers, antivirus scans and so on. Holding Shift shows the extended commands.
- Drives in the sidebar: right-click offers "Open", "Open in new tab", "Add to favorites", "Eject" (for USB drives and optical drives), "Show Windows menu" and "Properties" (the Windows properties dialog). Local favorites also have "Properties" and the Windows menu.
- Drive tooltip on hover: a compact card with the volume label, used (red) and free (blue) space above a shared bar, and total capacity below it. While the cursor stays on the drive, the numbers refresh once a second. A thin fill bar is also shown on the drive button itself.
- Connecting and disconnecting devices (USB drives, memory cards, mounted images, network drives) is detected automatically: the drive list in the sidebar and in "This PC" updates, and an in-window notification offers to open the new device right away. Tabs on a disconnected drive switch to "This PC".
- Phones, cameras and players connected via MTP (without a drive letter) appear in the sidebar and in "This PC" as `mtp://Device name/…`: browsing folders, copying from and to the device, deleting, creating folders and renaming through the operation queue, and the storage's free space in the tooltip.
- Remappable keyboard shortcuts: "Settings → Keyboard shortcuts". Click a shortcut to record a new one, "+" adds another, right-click removes it. If a shortcut is already taken, the app names the command it belongs to and, after confirmation, moves it over, removing it from the previous command. Reset a single command or all of them at once. Menus, the F-key bar at the bottom and help (F1) show the current shortcuts. Arrows, Enter, Esc, Tab, Space and Ctrl+C / X / V cannot be remapped.

### Fixed

- Folder size calculation is no longer interrupted: a panel refresh caused by changes on disk (frequent in the home folder and on the system drive, which have many inaccessible folders) used to cancel the calculation and wipe the sizes already computed. Folders without read permission are skipped, and the size is shown as "≥ …" with a tooltip giving the number of skipped items.

## [0.2.0] — 2026-11-21

### Added

- SFTP, FTP and FTPS (explicit TLS) servers: "Tools → Connect to server…" (Ctrl+K) opens a server folder in a panel tab like any other. Saved connections, login by password or key file (with no password, keys from `~/.ssh` are used), confirmation of the server key fingerprint with an entry in `known_hosts`. Passwords can be remembered — they are stored in Windows Credential Manager, not in the settings file. Copying, moving and deleting go through the operation queue: download, upload and server-to-server transfers. For SFTP there is "SSH terminal" (Ctrl+Shift+P) in PuTTY or the built-in Windows `ssh.exe`.
- "Properties" in the context menu (Ctrl+Alt+Enter, "File → Properties"): the standard Windows properties dialog for a file, folder or drive; for several marked items, a single combined dialog, as in Explorer. "Folder properties" in the empty-space menu opens the properties of the current folder.
- Checking for and installing updates: once a day at startup and via "Help → Check for updates…", the app asks GitHub Releases for a new version and shows the list of changes. "Update and restart" downloads the package, verifies its SHA-256, installs it and restarts the program with the same tabs: an MSI installation is updated with the new MSI, a portable one by replacing the executable. A version can be skipped; checking can be turned off in "Settings → View and files → Updates".
- MSI installer for x64 and x86 (WiX): Program Files, a Start menu shortcut, in-place upgrade of the previous version into the same folder. GitHub releases include the MSI next to the ZIP, and CI prepares winget manifests and, if the `WINGET_TOKEN` secret is present, submits them to winget-pkgs.
- Batch image conversion (Ctrl+Shift+E, context menu, "File"): JPEG, PNG, WebP (lossy and lossless), AVIF, BMP, TIFF, GIF, ICO, TGA, QOI. Quality 1–100 for JPEG/WebP/AVIF, compression level for PNG. By default the result is saved next to the source file with `_conv` appended to the name (configurable in the dialog): `photo.png` → `photo_conv.webp`; running again on the same folder does not reconvert earlier results. Output can go to a separate folder, in which case the subfolder structure is preserved. Folders are processed recursively and files are converted in parallel through the operation queue. EXIF orientation is applied, transparency in JPEG is filled with white, and the modification date is preserved. The dialog estimates the resulting size from a sample of files and recalculates it when the format or quality changes. A corrupted file does not stop the batch.
- A separate modal window for column settings: reorder by dragging with an insertion marker, visibility checkboxes, "Apply", "Cancel" and reset to the default set. Added creation date, access date, extension and file attributes, with sorting by the new columns. The set, order and widths are saved separately for each panel; old settings are migrated automatically.
- ZIP as a folder: Enter opens the archive in the panel, with subfolder navigation and history, F3 shows contents, F5 extracts the selected files and folders through the queue. Read-only mode, CRC verification, and the existing destination file is kept on error or cancellation.
- Photo viewer via F3: PNG/JPEG/BMP/GIF/WebP/ICO, fit to window, zoom and scrolling, respecting image orientation. Background reading and decoding, including from ZIP.
- "Tools → Open PowerShell / Terminal" (Ctrl+Shift+P) in the current folder; inside a ZIP, in the archive's folder.
- Select and deselect by mask (Ctrl+S / Ctrl+Shift+S), multiple masks separated by `;`, invert the visible selection (Ctrl+Shift+I).
- Undo move: after F6, cut-and-paste or a drag-and-drop move, the "Undo" button in the notification and Ctrl+Z return files to where they were (also after a cancelled or interrupted move — whatever had already been moved). Nothing is overwritten: if the original location is already taken, the file is skipped.
- English interface language. The language is chosen in "Settings → View and files → Interface language" and applied immediately, without a restart; on first launch the Windows language is used (Russian on a Russian system, English otherwise). Default favorites that have not been renamed get names in the selected language.
- A menu bar at the top of the window: "File", "Edit", "View", "Go", "Tools", "Help". It contains all commands with their keyboard shortcuts; items unavailable in the current folder are disabled, and enabled modes (two panels, hidden files, queue, case sensitivity, regex, sorting) are checked.
- "About" window: opened by clicking the app logo or name, or from the "Help" menu. Program description, version and list of changes.
- Batch rename (Ctrl+M, context menu item, F2 with several items marked) with masks: `[N]`, `[E]` and their ranges (`[N2-5]`, `[N2,3]`, `[N-4-]`), counter `[C]` / `[C10+5:3]`, folder `[P]` / `[G]`, modification date and time `[Y-M-D]`, `[hms]`, size `[S]`, case `[U]` `[L]` `[F]` `[n]`. Plus find and replace (several replacements separated by `|`, or a regular expression with `$1`), case change, and a counter with start, step and number of digits. Live preview before renaming: conflicts (duplicate names, names already taken, invalid characters, reserved Windows names) are highlighted, and any file can be excluded with a checkbox. Swapping names (`a ↔ b`) is done safely, and on error everything is restored; Ctrl+Z or "Undo" in the notification reverts the rename. Mask history is saved.
- Tabs of both panels, the current tab and the active panel are saved and reopened on the next launch (can be turned off in "Settings → View and files"). A folder that no longer exists is replaced with the nearest existing one.
- Notification area (tray) icon: click shows the window, right-click opens a menu with open and exit commands.
- "Minimize to tray on close" setting: the window's close button hides the app to the tray while background operations continue; exit with F10 or "Exit" in the icon menu.
- "Allow multiple windows" setting. Off by default: launching again brings up the already open window, and a folder passed on the command line opens there in a new tab.
- Ctrl+C / Ctrl+X / Ctrl+V to copy, cut and paste files into the current folder via the Windows clipboard, including exchange with Explorer and context menu items. Text fields keep the usual behaviour of these shortcuts.
- File-open animation on double-click, Enter or via the menu: row highlight, icon pulse and a brief "Opening…" indicator.
- Background size calculation for selected folders (Alt+Enter) or all folders in the panel via the context menu, with cancellation. Sizes appear in the column and are used for sorting; inaccessible items and links are marked as an incomplete result. Refreshing the list resets the calculation.
- Drag and drop of files with the mouse (by icon or name): between panels, onto a folder in the list, out to Explorer and other programs, and back into the app from them. Ctrl copies, Shift moves; with no key, files are moved within a drive and copied between drives, as in Explorer. An indicator next to the cursor shows what will happen; Esc cancels.
- File search (Alt+F7): masks with exclusions, regular expressions on names, text search inside files (case, whole words, regex, "does not contain", UTF-16 and Windows-1251), depth, size and date filters, hidden files, names inside ZIP. Results appear as the search runs; go to file, view, edit and "Files to panel". Mask and text history is saved.
- F4 opens the file in an external editor. The program is set in "Settings → View and files" (`%f` is the file path); Notepad by default. The built-in editor moved to Shift+F4.
- Undo delete to Recycle Bin: the "Undo" button in the notification and Ctrl+Z return files to where they were.
- Operation queue: copying, moving, deleting, recycling, archiving and extracting run one after another in the background without blocking the interface. Queue panel (Ctrl+J or the button in the top bar): progress, cancel, pause, reordering, retrying failed tasks.
- Extracting ZIP archives (Alt+F6), including several at once and with Cyrillic names in CP866.
- Exit confirmation while the queue has unfinished operations.

### Changed

- Redesigned column settings: a list with colored icons and sample values, prominent visibility checkboxes, a separate live preview area, a counter of enabled columns and compact hints.
- The code is split into layers following clean architecture principles: the domain layer, core use cases and ports, infrastructure adapters, and the UI. The core does not depend on egui, Windows or `std::fs` and is tested against an in-memory file system.
- Folders are read in the background: large, network and slow folders no longer freeze the window — "Loading…" is shown while the list is being read. Navigating to an unreachable network folder waits no longer than 0.4 s for a response.
- Open folders refresh automatically on changes on disk, including those made by other programs. After an operation only tabs with affected folders are refreshed; hidden tabs are refreshed when they are shown.
- File icons are cached by type: a folder with thousands of files of the same type loads the icon once.
- The drive list is read with a single OS call, and free space for sidebar tooltips is read in the background rather than every frame.
- Archiving (Alt+F5) and extracting (Alt+F6) put the result in the other panel by default, like copying (F5). If the other panel shows "This PC", the current folder is used. The path can be changed in the dialog.

### Fixed

- Columns are no longer hidden when the panel is narrowed: only the "Name" column width changes, and horizontal scrolling is available when space runs out. Long headers are truncated with `...`, and the full title is shown on hover.
- The system theme no longer resets button styles at startup: the configured padding is kept for both the light and dark OS themes.
- Quick single clicks on different files no longer open a file or trigger navigation in search results: a double-click requires two consecutive clicks on the same item.
- Padding of text buttons and menu items increased to 32 px horizontally and 10 px vertically and unified, including dialogs and search. Button rows in dialogs are taller. Menu item text no longer shifts on hover.
- Smooth column resizing without losing small mouse movements and without hidden columns appearing while dragging. The left and right panels keep their widths independently; old settings are carried over to both panels.

## [0.1.0] — 2026-11-20

First release.

### Added

- Dual-panel interface with tabs and switching to a single panel (F12).
- "This PC" view with the list of drives and free space.
- Sidebar with profile folders and drives.
- Breadcrumbs and manual path entry, back/forward history.
- Sorting by name, date, size and type; filtering by name.
- Marking files with the keyboard and mouse.
- Background copying, moving and deleting with progress and cancellation.
- Viewer (text / hex) and built-in UTF-8 editor.
- Creating files and folders, renaming.
- F1–F12 bar and keyboard shortcut help.
- Vector icons by file type and the original application logo.
