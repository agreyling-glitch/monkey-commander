<p align="center">
  <img src="assets/monkey-commander.svg" width="120" alt="Monkey Commander logo">
</p>

<h1 align="center">Monkey Commander</h1>

<p align="center">
  <b>A dual-pane file manager for Windows and Linux with live video and stereo audio from your C64 Ultimate, plus tools for Commodore disk images.</b>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#keyboard-shortcuts">Keyboard shortcuts</a>
</p>

Connect one C64 Ultimate in each pane and press **F5** to copy files between them. Open a separate Live View window for each machine. Press **F3** to inspect a D64, D71 or D81 directory, **Enter** to browse it or **F5** on a member to extract it. You can also add PRG and SEQ files to D64 images. Local disk images work even when the Ultimate is off.

Built with Rust and [egui/eframe](https://github.com/emilk/egui), Monkey Commander supports tabs, F1–F12 shortcuts, and background file operations.

The Windows executable is `monkey-commander.exe`. For changes since the fork, see the [Monkey Commander enhancement history](CHANGELOG.md).

## Features

- **Offline user guide** — choose **Help → User guide** for 15 illustrated chapters. Start with the C64 network menus in chapter 01, copy between two Ultimates in chapter 03 or try a hands-on project in chapter 14. [Edit the Markdown chapters](manual/README.md) and see saved changes in the open guide.
- **First connection** — on the C64, open **Network Services & Timezone**. Enable **FTP File Service** and **Web Remote Control Service** for a manual connection. **Find Ultimate devices** also needs **Ultimate Ident Service**. Use **Ctrl+K → + New → C64 Ultimate** on the PC. Give each machine its own profile. Set **Accent colour** to **Auto**, choose a preset or mix a custom colour. The sidebar, tab, path and C64 button identify the machine. On Linux Mint with X11, each Live View taskbar icon has a chip badge in the same colour. The file manager keeps the plain monkey icon. Hover over its name for connection details or press **Ctrl+L** to copy or edit the FTP address.

### New in 0.19.0 on Linux

- Open **C64 → REU…** in the Ultimate FTP pane or **Machine → C64 → REU…** in Live View. [Save and load REU or GeoRAM images](#reu-and-georam) on your PC or a mounted SMB share. The load menu’s **Saved backups…** option lets you restore an earlier recovery image.
- Monkey Commander backs up the full expansion before writing and verifies every byte afterwards. Cancelling waits for the current DMA command to finish. If the transfer stops partway through, use the recovery image to restore the original data.
- Live View retries a direct connection if the Ultimate cannot resolve your PC’s address. On Linux Mint with X11, look for the connection’s colour on the Live View taskbar icon.

### Windows installer fix in 0.18.1

If Windows could not uninstall Monkey Commander because the optional Live screen firewall rules were missing, install 0.18.1 or later over your existing copy. You can then uninstall it from Windows Settings. You can leave the firewall rules disabled.

### New in 0.18.0

- Run Monkey Commander on Linux x86-64 with Wayland or X11. Use the desktop Trash, save connection passwords in your keyring and open SMB shares with **Ctrl+K**.
- Open a separate Live View for each Ultimate. Check latency and audio underruns in **Stream → Performance diagnostics**.
- Find wired and Wi-Fi addresses together in **Find Ultimate devices**. Use **Wait for READY** in Quick Commands to wait for the BASIC prompt.
- Choose **Help → Feedback / Report a bug…** to send feedback from either platform.

### More features

- [Safe Mode and device locks](manual/chapters/02-file-management.md#safe-mode) limit changes. Check the destination and verification options before a transfer. Press **Ctrl+J** to inspect individual results.
- [Back up selected folders](manual/chapters/04-c64-ultimate.md#back-up-selected-folders) to the PC. Test a restore in a fresh folder before replacing files on the Ultimate.
- [Search inside disk images](manual/chapters/02-file-management.md#find-a-file-inside-a-disk-image) on the PC or connected Ultimates. Check disks read-only and edit a separate working copy of a standard D64.
- [Browse a Lynx archive](manual/chapters/02-file-management.md#browse-a-commodore-lynx-archive) on the PC with **F3**. Mark entries with **Insert** and use **F5** to review and verify extraction.
- [Queue SID files](manual/chapters/04-c64-ultimate.md#play-a-sid-collection) for each connected C64. [Play a local D64 or PRG in VICE](manual/chapters/06-game-library.md#play-a-local-game-in-vice) from Game Library.

### Browsing
- 🪟 **Two panes with tabs** — or one pane, switch with F12.
- 🧭 **Easy navigation** — clickable path bar, back and forward, quick links to Desktop, Downloads, Pictures and your drives in the sidebar.
- 🔍 **Search** — filter the current folder by name (`Ctrl+F`) or find files anywhere, even by the text inside them (`Alt+F7`).
- 📊 **Columns you choose** — name, date, size, type and more; sort by clicking a column.
- 💾 **Remembers your tabs** — everything reopens the next time you start Monkey Commander.

### Looking at files
- ⚡ **Quick view** (`Ctrl+Q`) — preview the selected file in the other pane. Use the arrow keys to browse pictures, text files, or Commodore 64 disk images. Select a `.d64` to see its disk name, ID, directory entries, file types, and block counts. Local images work with the Ultimate switched off.
- 👁️ **View** (F3) opens images, videos, and audio files in the default Windows app for each file type. F3 opens text in the built-in viewer. Ctrl+Q previews supported images in the opposite pane, including HEIC and TIFF photos on SMB shares and inside ZIP archives.
- 📝 **Edit** — F4 opens your editor (Notepad by default), Shift+F4 a simple built-in one.

### Working with files
- **Find duplicate photos and videos** — open the folder or SMB share you want to check, then choose **Tools → Find duplicate photos and videos**. Select photos, videos, or both and scan the folder and its subfolders. Files with the same size and SHA-256 hash appear together, even when their names differ.
  The suggested keeper is the first path alphabetically whose filename lacks a standalone `Copy` marker. If every name has the marker, the first path wins. You can choose a different keeper in each group. Drag an edge or corner to resize the review window. The move, recycle, review, and undo controls stay visible while you scroll.
  By default, **Move to archive** puts extra copies in a `Duplicates` folder inside the folder you scanned. Change its name under **Settings → Search → Duplicate media → Duplicate folder name**. **Undo last move** can restore an earlier batch after you change the name and skips occupied paths. To share new move journals with the standalone DupeHarbor app, choose its original folder name, `DupeHarbor Duplicates`. On Linux, the scan skips Trash. To send extras there, select **Move to Trash**, click **Review copies…** and confirm. Restore those copies through your desktop Trash. On Windows, use the Recycle Bin where supported.
- 📁 **Copy, move, delete** — use F5, F6 and F8 on both platforms. Windows also supports copying files between programs with `Ctrl+C` and `Ctrl+V`. Big jobs run in the background, and you can pause or cancel them.
- ↩️ **Undo** (`Ctrl+Z`) — bring back deleted files, undo a move or a rename.
- 🏷️ **Rename many files at once** (`Ctrl+M`) — see the new names before anything changes. [More below](#batch-rename-ctrlm).
- 🖼️ **Convert pictures** — select photos or a folder, press `Ctrl+Shift+E`, and choose an output format. iPhone photos (`.heic`, `.heif`, `.hif`) export upright. Copies are saved beside the originals by default, such as `IMG_1234_conv.jpg`.
  For JPEG or PNG, select **Keep original EXIF (date taken and GPS location)** to include the capture date, camera details, and any recorded coordinates. The checkbox defaults to off. **Keep file modification date** controls the output file's timestamp.
- 🗜️ **Archive browsing** — open ZIP, 7z, RAR, and tar.gz (or tgz) files like folders. Select files or folders and press **F5** to extract them. To add local files or whole folder trees, open a ZIP, 7z, or tar.gz in the opposite pane, select the files or folders, and press **F5**. Right-click selected files or folders and choose **Create archive** to create a ZIP, 7z, or tar.gz.
- **Tapecart volumes** — choose **File → Create Tapecart volume…** in a local folder or on the connected Ultimate. Open the volume in one pane, select PRGs in the other and press **F5**. Use program names of up to 16 printable ASCII characters before the extension. Right-click a game inside the volume and choose **Run on Ultimate**.
- **Create a blank C64 disk** — open a local folder or a folder in the Ultimate’s FTP pane and choose **File → Create blank D64…**. Enter the image filename, a disk label of up to 16 PETSCII characters, and a two-character disk ID. The new 35-track image starts with **664 blocks free**. Monkey Commander selects it in the pane, ready to browse or mount. Local creation works offline.
- **F3 disk directory** — select a D64, D71 or D81 in a local folder or the Ultimate FTP pane and press **F3**. The viewer shows disk name, ID, DOS type, track count, file types and sizes in blocks, lock and unclosed flags, and free blocks when available. Printable PETSCII uses the C64 uppercase/graphics set. Control bytes appear as hex, such as `[0D]`.
- **Commodore 64 disk images** — highlight a `.d64` in a local folder or the Ultimate’s connected FTP pane and press **Enter** to browse it. Press **F5** inside the image to extract selected files to the opposite pane. **Backspace** returns to the disk image in its containing folder. To add files, open the destination D64, press **Tab**, select one or more `.prg` or `.seq` files in the other pane, and press **F5**. For an image on the Ultimate, connect using **Ctrl+K → Ultimate** and leave the image unmounted. Local images work with the Ultimate switched off.
- 📏 **Folder sizes** (`Alt+Enter`) — see how much space each folder takes. [More below](#folder-sizes).
- 🎯 **Select by pattern** — for example, all `*.jpg` files at once (`Ctrl+S`).

### Desktop integration on Windows and Linux
- 🖱️ **The usual Windows menu and Properties** — every command you know from Explorer is one click away.
- 💽 **Drives and devices** — Windows lists removable drives and supported phones. On Linux, open a mounted drive by its folder path. Use **File → Open in file manager** for desktop actions such as Properties.
- 🌐 **Servers** (`Ctrl+K`) — on Windows, choose **SMB** and enter `\\nas4` to browse the server’s published file shares. Double-click a share to open it, or enter `\\nas4\photos` to open it directly. Enter a username and password to use another account, or leave both blank to use your Windows account. The dialog also supports SFTP, FTP and FTPS.
- **Saved logins** — in **Ctrl+K**, select **Remember the password** or, for an SFTP key, **Remember the passphrase** and choose **Save**. The profile can reuse the credential from Windows Credential Manager or the Linux desktop keyring. Clear the checkbox and save again to remove it if no other profile uses it.
- 📌 **Tray icon** — right-click the Windows tray icon and choose a connected Ultimate for the same commands as the blue C64 dropdown. Click Performance, Drives, Swap joystick ports or Video standard to load that machine’s current choices. **Tray shortcuts** includes the native menu browser, lighting presets, audio presets and **Game Library → Recently played…**.
- **Mount & Run** on a D64 in Assembly64 starts the first readable PRG. In the F3 disk preview or Assembly64 preview, select a PRG and click **Mount & Run**, double-click its row, or right-click and choose **Run on Ultimate**. This replaces the disk in the selected drive, mounts the image read-only, and resets the C64 to start the program. The disk remains mounted for further loads. Use device 8 (usually Drive A) for programs that expect it. The Assembly64 mount icon still mounts without starting a program.
- **Tools → Assembly64…** searches the online catalogue. Click **Ultimate disconnected** to connect and resume the current release. When you close Assembly64, the active pane shows the Ultimate FTP tab with the C64 controls. Your previous folder stays open in its own tab. Enter a title, leave the search blank for recent releases, or use AQL such as **year:1987 category:games**. The source and type menus refresh from Assembly64 each time you open the browser. Choose a source to see its available categories. Set the minimum rating, time range and sort order if needed, then press **Search**. Give a query a name and click **Save search** to reuse it. Select a release to browse its files, then use **Back** to return to the results. **Runnable** filters the list to supported media. **F7** toggles a saved favourite. **F3** previews image files, disk directories, SID information, text or a hex sample. **F5** downloads the selected file to the displayed folder without overwriting existing files. Files are limited to 32 MiB.
- With an Ultimate connected, choose the device and press **Enter** on a file to run a PRG, P00, CRT or supported OneLoad64 BIN, play a SID or Amiga MOD, or mount a D64, D71, D81, G64, G71 or firmware-supported G81 read-only in drive A or B. These actions send the file from memory. The browser uses the [Assembly64 API](https://hackerswithstyle.se/leet/v3/api-docs) over HTTPS with the documented default client ID. Set **MONKEY_COMMANDER_ASSEMBLY64_CLIENT_ID** to use an assigned ID.
- **C64 Ultimate** — press `Ctrl+K`, choose **Ultimate**, enter the device hostname or IP, and connect. Enable the Ultimate’s **Web Remote Control Service** and **FTP File Service**. Right-click a PRG, P00, CRT, SID, MOD or supported disk image in a local folder, on an SMB share, or in the Ultimate’s FTP pane and choose **C64 Ultimate…**. Run a program, play a tune, or mount a disk in an enabled drive. To keep game saves, use F5 to copy the image to the Ultimate, select the device copy, and enable **Save disk writes to the image on the Ultimate** before mounting it. The **C64 ▾ → Drives** menu in the connected FTP pane shows mounted disks and lets you eject them.
- **C64 ▾ → Information** also shows the software IEC drive’s device number, partitions, and last DOS status, along with printer emulation and the cartridge configured for startup. Expand **Device details** for the firmware, FPGA, C64 core, build, and REST API versions. **Refresh status** reads the latest values from the selected Ultimate.
- To start a cartridge, right-click its `.crt` file and choose **Run Cart**. In an Ultimate FTP pane, the cartridge runs on that device. For a local or SMB file with several Ultimates connected, choose the device from the **Run Cart** submenu. Starting a cartridge replaces the program currently running on the C64.
- Right-click a game in the shelf or inspector, press **Shift+F10** or use **•••** for [game actions](manual/chapters/06-game-library.md#use-the-game-menu). Choose a C64 for one launch, set a default, switch editions, reconnect a moved game or review a removal. Adjust the cover size and badges in **Manage → Library settings… → Cover shelf**.
- Right-click a game and choose **Versions & copies → Manage versions…** to see which Ultimate holds each SD copy. **Game details…** lets you compare cover thumbnails and preview an edition before saving it. The [illustrated guide](manual/chapters/06-game-library.md#compare-versions-and-locations) shows both workflows.
- Use **Game Library → Manage → Library Sources…** to preview a collection upgrade, add a folder, remove catalogue entries or restore a backup. The [OneLoad64 migration tutorial](manual/chapters/06-game-library.md#replace-oneload64-v5-with-v6) explains how to keep history and saved games when folder layouts change.
- After deleting games on your PC, use **Library Sources → [Find missing files…](manual/chapters/06-game-library.md#find-missing-files)** to review missing versions and remove selected entries together. Incomplete disk sets and unavailable folders stay in the library.
- Open **C64 ▾ → Game Library → Saved Games** for Monkey Freeze, Action Replay and native saves. Use **Advanced** for capture tools or **Other PRG or mounted disk…**. [Using Monkey Freeze in Game Library](docs/monkey-freeze-library.md) covers controls and recovery.
- Select a compatible local PRG in **Version**, leave **Launch with Monkey Freeze** checked for the default freezer launch and press **Play**. Confirm the selected file to launch the temporary freezer cartridge. **Start & play** and **Restore & play** reset the machine and discard unsaved progress. Open **Library settings → Monkey Freeze** for confirmation and automatic resume preferences. Choose a single-load PRG or a mounted disk. Restore is experimental for eligible PRGs. Mounted disks support capture only. For the earlier [test cartridges](docs/monkey-freeze-feasibility.md), open **Game Library → Manage → Library settings… → Developer tools**, enable the tools and choose **Test cartridges…**.
- **Developer tools → Freeze diagnostics…** opens Live View for the selected Ultimate. Choose **Scan 5 seconds** during gameplay with **Data Streams → Debug Stream Mode → 6510 Only**. The Ultimate may multicast CPU activity, so use a trusted network. The analyser shares an active Native SID feed or starts a temporary debug feed. It keeps summary counts, observed vector addresses and the latest writes at tracked register addresses in memory. **Memory** shows CPU reads and writes by 256-byte page. Hover or select a page for counts. **Interrupts** shows interrupt spacing, stack usage and matched returns. **Banking** shows observed bus activity. Quiet pages may still be used by the VIC or accessed later. **Copy report** includes all tabs. Closing the dialog cancels a scan in progress.
- With Developer tools enabled, right-click **Play** or **Mount & run** in Game Library and choose **Play with hardware tracking**. This opens Live View and waits for a 6510 packet before launching the game. Alternatively choose **Start tracking** in Freeze diagnostics before starting a game manually. Use a trusted network. Tracking shares the debug stream with Native SID. Close the diagnostics window to play, then reopen it and run a scan. **Stop tracking** or close Live View to end tracking. Starting tracking clears the previous report.
- Continuous tracking keeps the latest register observations and a record of which pages the CPU touched, including during loading. **Registers** and **Copy report** include this history when tracking is active. The analyser excludes all touched pages and inferred graphics banks. Loading may leave no candidates. A packet gap clears stale register observations and blocks candidates until a fresh tracking session. No RAM dump is saved.
- In **Readiness**, review the suggested interrupt strategy and provisional memory ranges. Keep the same game running, move to a different scene and press **Validate** for a second five-second scan. A matching strategy and repeating IRQ sequence allow comparison of pages quiet in both scans. The analyser excludes entire VIC banks suggested by writes to $DD00. Initial bank settings and future graphics access may be unknown. Without continuous tracking, **Registers** shows the latest scan’s last value, write count and changes at canonical VIC-II, SID and CIA addresses since the last packet gap. These addresses may refer to RAM. **Scan 5 seconds** starts a fresh comparison. Neither action installs a capture routine or enables unsupported saves.
- A repeated hardware IRQ to $FF48 followed by the standard $0314 dispatch to $EA31 is a KERNAL candidate. A custom or changing target requires separate investigation. Missing packets invalidate the result. A short trace cannot prove which memory is safe to borrow, identify every I/O mapping, or guarantee that a save can be restored. The analyser does not pause, reset or patch the C64, and it never enables an unsupported save.
- **Game Library → Saved Games → Advanced → Freeze active session** starts a quick save for the active Game Library session. For Action Replay, press the physical freezer when prompted. For supported PAL **Wizball** and **Frogger** rounds, see [Native save states](#native-save-states-for-wizball-and-frogger) for the difference between a standalone CRT and a checkpoint with expansion memory.
- To restart the C64, open **C64 ▾**, choose **Reset C64** or **Reboot C64**, and confirm. Both stop the running program. **Reset C64** keeps the active cartridge. **Reboot C64** reloads the saved cartridge configuration, which is useful after running a temporary CRT.
- **Wake C64** — enable **Wake On Wi-Fi** on the Ultimate and leave it connected to power. While it is online, open **Ctrl+K → Ultimate → Find Ultimate devices**, select **Use this device**, and **Save** the profile. The Wi-Fi MAC is saved even if you prefer Ethernet. Repeat discovery after editing an address.
- Click the C64 in the **Connections** sidebar. With a saved Wi-Fi MAC, Monkey Commander checks the configured addresses and tries to wake the C64 if neither responds. It logs in automatically once the machine answers. Right-click and choose **Connect** to skip wake.
- In the Connections window, **Wake C64** keeps the dialog open and **Wake and Connect** logs in automatically. Wake attempts last up to 30 seconds. After sending a wake packet, Monkey Commander allows up to seven seconds for the second interface to start before applying your connection preferences. **Cancel** stops further attempts.
- In **C64 ▾**, choose **C64 Ultimate Menu** to open the Ultimate menu on the C64. Press it again to return to the C64 screen. To shut down the machine, choose **Power off C64** and confirm the selected device.
- **Live View → Media → Audio → SID visualiser** opens a panel under the C64 picture. **Spectrum** shows 64 frequency bands for the left (teal) and right (violet) channels. **Scope** shows about 11 ms of each channel with separate rising-edge triggers. **Waterfall** shows the stronger channel at each frequency, with recent sound at the top. The VU-style bars show RMS levels in dBFS with peak markers. These views follow the live stereo mix before PC volume, mute and monitor hum, even during replay. **Lights** adds stereo-reactive lighting around the screen. Toggle it separately under **Audio** to keep the lighting without the panel. Gaming Mode offers both switches under **Audio**.
- **Live View → Media → Audio → Native SID music → SID Studio** shows the live monitor, three reconstructed oscillators, estimated ADSR envelopes, stereo spectrum, meters, filter indicators and scrolling piano roll together. The selected vintage cabinet appears without its virtual keyboard. Studio uses a 1084S if no cabinet is selected and has its own **Lights** switch. Use **Full screen** or F11 for more space. Smaller windows keep the video and meters at the top and scroll the other displays below. **Exit Studio** returns to Voices with all streams running. **Stop Native SID** ends just the register feed.
- **Native SID music → Voices** has seven views. Drag the panel’s top edge to resize it. **Overview** shows the three keyboards. **Waveforms** previews oscillator shapes from the registers, including pulse width and approximate noise and combined waves. SYNC and RING indicate enabled control bits. Use **Scope** for measured stereo sound. **Piano Roll** groups sustained pitches into coloured note bars on a shared keyboard, keeping separate gate attacks distinct. Use V1–V3 to show or hide voices and **Thickness** to adjust the bars. The pitch range follows the visible notes. Hover a bar for its voice, note and duration. **Pitch Trace** retains the original three lanes for vibrato and slides. Both views share the 5, 10, 15, 20 or 30 second history setting. **Envelopes** estimates ADSR progress from gate changes using nominal times (milliseconds for attack, decay and release, 0–15 for sustain). Horizontal segments use compressed timing so short attacks stay visible. **Filter** shows raw cutoff, resonance, volume, input routing and filter modes. V3 OFF silences the direct voice 3 path, which can still feed the filter. **Registers** flashes changed bytes. Hover a cell for its function.
- **SID visualiser → Voices → Listen** accepts register snapshots from a local player or bridge. Send one 25- or 32-byte binary UDP packet per snapshot to `127.0.0.1:11003`, starting at SID register offset zero ($D400). Send updates at least a few times per second. Each row shows one voice’s gate indicator, oscillator frequency, waveform and pitch position. Pulse width is shown for pulse waves when space allows. Readings expire after one second without data. Leaving Voices closes the listener. The Ultimate’s [standard audio stream](https://1541u-documentation.readthedocs.io/en/latest/data_streams.html) supplies stereo samples, so it cannot provide separate register values.
- **Live View → Media → Audio → Native SID music** (or **Voices → Native SID**) shows the three SID voices below live video while stereo audio continues. Set **Data Streams → Debug Stream Mode** to **6510 Only** on the Ultimate. Use a trusted LAN because the Ultimate may multicast CPU bus activity. The app keeps only the primary SID registers ($D400–$D418). Each keyboard tracks oscillator pitch. The coloured dot indicates gate, and ADSR shows the four hexadecimal envelope settings. Dashes indicate values that have yet to be written since connecting or losing a packet. Choose **Stop Native SID** or close the panel to stop only the debug feed. You can switch between audio plots and return to **Voices** without reconnecting. During Instant Replay, the voice readings still follow the live machine. Recordings and replay exports contain video and audio only.
- **Live View → Joystick** — choose a source for each C64 port. Both start off on first use. Live View saves each assignment automatically across sessions, including **Off**. On Linux, choose **Keyboard keys** and assign **Port 2** for most games. PC gamepads require Windows. On Windows, click **Port 2** beside **XInput 1**. A highlighted button with a checkmark shows the active assignment. To disconnect a port, click its button in the **Off** row. Use an Xbox or other Windows XInput controller’s D-pad or left stick to move and A, B, X for fire 1, 2, 3. Choose **Keyboard keys** to use the arrows and Space, Z, X instead. Each source controls one port at a time. On Windows you can use two controllers or a keyboard and controller together.
- **Live View → Joystick → 1351 mouse → Port 1** — use a PC mouse with firmware that accepts native mouse events (C64 Ultimate 1.2.1). In GEOS select the **COMM 1351** driver and use normal hardware port routing. Port 2 remains available for keyboard control or a Windows gamepad. Click inside the C64 picture to capture the pointer. The first click stays local. Move, click or drag using the mouse, then press **Esc** to release. Click the picture to recapture. The port assignment and sensitivity are saved. The firmware detaches the mouse with `release_all`, which also clears keys and joysticks held by other REST clients. Avoid simultaneous remote input sessions.
- The Joystick menu shows controller availability and lights up directions and fire buttons for each port as you play. **Esc** releases keyboard and joystick capture. Choose **Resume input** or refocus Live View to resume. Losing focus, changing assignments, disconnecting a controller or stopping the stream releases held controls. The status bar shows both PC assignments and highlights **Swapped** in amber when the Ultimate’s hardware ports are reversed. Click the summary to open the Joystick panel, then choose **Swap ports** to switch the hardware ports. **Restore ports** returns them to normal. Both actions preserve your saved PC assignments. For special modes, use **C64 → Swap joystick ports**.
- **Pause C64** and **Resume C64** in either **C64** menu stop and restart the CPU immediately. Hardware timers keep running, so timing-sensitive software may behave differently after resuming. The live stream stays open.
- After connecting with a discovered Wi-Fi MAC, choose **C64 → Wake C64** from the FTP pane or Live screen to wake that device without opening another connection. In a connected Ultimate FTP pane, use the **C64 ▾** button beside **Refresh**. **Live View** opens the viewer, **C64 Ultimate Menu** presses the menu button on the device, and **Information** opens the full C64 Ultimate window. Reset, reboot, and power off each ask for confirmation.
- **HVSC song lengths** are downloaded from [HVSC](https://hvsc.c64.org/download/C64Music/DOCUMENTS/Songlengths.md5) on the first SID preview or launch. Monkey Commander matches the complete file locally, so no music or filenames go to HVSC. Windows uses `%LOCALAPPDATA%\Monkey Commander\HVSC`. Linux uses `~/.cache/Monkey Commander/HVSC` or the corresponding folder under `XDG_CACHE_HOME`. Use **Tools → Update HVSC song lengths** to refresh it, then reopen the preview or reload the SID. The last working database remains available offline.
- **F3** and **Assembly64 → Preview** show each matched subtune's duration. For playback, Monkey Commander sends the SID and its timing data together, including when switching songs. The Ultimate accepts whole seconds, so fractional durations round up. For matched Ultimate FTP files, the app reads the SID and sends it back with the timings without writing a sidecar to your drive. Unknown files, unavailable data and files over 1 MiB keep normal firmware playback, typically 5:00 per subtune.
- Press **F3** on a SID file to inspect its credits, subtunes, SID chip model, video standard, and addresses. To play music, right-click a `.sid` file in a local folder, SMB share, or connected Ultimate FTP pane and choose **Play SID**. If several Ultimates are connected, choose the destination from the submenu. Open **C64 ▾ → Pause / resume SID** to freeze playback and open the Ultimate menu. Choose it again to close the menu and continue the tune. This uses the Ultimate’s **User Interface Settings → Interface Type → Freeze** setting. In **Overlay on HDMI** mode, Pause uses the player's Space shortcut, which requires a keyboard-responsive tune. **Stop SID (reset C64)** ends either a playing or paused tune with a soft reset. Previous and Next request a specific subtune from the Ultimate and wrap between the first and last songs. The counter follows selections made in Monkey Commander. Changes made on the physical keyboard do not sync back. If the SID header is unavailable, Previous and Next use the player’s keyboard shortcuts. Fast forward also uses a keyboard shortcut. The controls become available after Monkey Commander starts a SID on that connection. [Ultimate SID player keys](https://github.com/GideonZ/1541u-documentation/blob/master/faq.rst#how-do-i-use-the-built-in-sid-the-ultimate-c64-sid-player)
- **Live screen** — connect the Ultimate’s Ethernet port to your network. In **Ctrl+K → Ultimate**, enter the wired IPv4 address under **Ethernet**. You can also enter a **Wi-Fi** address. **Find Ultimate devices** opens a separate window with Ethernet and Wi-Fi addresses for each C64. On Windows and Linux, discovery checks local network entries and can look up the C64’s hostname to find a missing wired address. It verifies the device ID and adapter MAC without sending a password. Choose **Use this device** to fill in the connection details. If discovery cannot verify the interface, choose **Ethernet** or **Wi-Fi** beside the address. **Test connections** checks the HTTP interfaces and compares device IDs when both respond. **Preferred** selects the interface for FTP and device controls. **Auto fallback** tries the other interface at login if the preferred one fails. Reconnect to switch after a dropped connection. Live video, audio, and firewall setup always use Ethernet. Existing single addresses appear under Ethernet, so move any wireless address to Wi-Fi. Choose **C64 ▾ → Live View** in the connected FTP pane to watch the C64 and hear its stereo sound through your PC’s default audio output. **Audio → Mute** silences playback while the picture continues. If the Ultimate cannot resolve the PC’s address for direct video or audio, Linux sends one ping to the Ultimate’s Ethernet address and retries once without reconnecting FTP. If resolution fails again, the viewer uses **LAN multicast**. Windows keeps its existing multicast fallback. **Stream → Stop stream** stops the picture and sound and leaves the viewer open. Choose **Stream → Start stream** to resume, or click the viewer’s **X** to stop both feeds and close the viewer. [Windows Firewall setup](#live-screen-firewall-setup-on-windows)
- **Live screen** opens in its own window and dismisses the device dialog. Click either file pane to browse or use **F5** to copy files, including over FTP, while video and audio continue. You can reopen and close **C64 ▾ → Information** during playback. Drag an edge or use the title bar’s **Maximize** button to enlarge the picture. The picture scales to the area beneath the menu bar. Open **Stream** to see the incoming PAL or NTSC dimensions.
- In **Live screen → Picture**, choose **Cyberpunk** for the monitor and clickable keyboard, or **No frame** to give the picture the full viewing area. The viewer remembers your choice. Click the purple **MENU** button to the right of the space bar to open or close the Ultimate menu.
- Click the pictured keys to type while the stream is running. Click **Shift**, **CTRL**, or **Commodore** before another key to send a combination. **Shift Lock** stays selected until clicked again or focus leaves the viewer.
- Open **Keyboard** and click a symbol in the **PETSCII** palette to type graphics such as ♥, ♠ and ▌. The palette stays open for repeated clicks and works with the monitor frame hidden. On the virtual keyboard, click **left Shift** for left PETSCII graphics or **right Shift** for right graphics, then click the desired key. Click or hold **C=** to press Commodore directly at a game prompt. Right-click **C=** to apply it to the next virtual key. For example, **right Shift → S** types ♥ in the C64 uppercase/graphics character set. At the BASIC prompt, **Switch character set (Shift + C=)** toggles between uppercase/graphics and lowercase/uppercase.
- Open **Live screen → Capture → Recording settings** before starting a recording. The PC remembers your choices. **Original C64 output**, **Original stereo** and **Native** are the defaults.
  - **As displayed** follows the live palette, brightness, contrast, saturation, sharp bilinear filter, scanlines, CRT mask and border setting. The video excludes the monitor artwork, keyboard and menus. Native video uses the source dimensions, or 320 × 200 if you start with the border hidden in **As displayed**. Choose 720p or higher for visible scanlines and CRT effects.
  - **As heard** follows PC volume, balance, mono, channel swap and mute as you record. Muting playback records silence in this mode. **Save lossless stereo WAV** always keeps the original 16-bit stereo mix in a separate file. Instant replay buffers native video and original stereo. Movie settings are applied when you export.
  - **720p**, **1080p**, **1440p** and **4K** fit the picture into a 16:9 frame with black bars to preserve PAL or NTSC proportions. Allow about 180 MB per minute of temporary space in the recording folder in addition to the movie and optional WAV. Native video encodes as it arrives.
- Choose **Capture → Start recording…** and **Stop recording** to record an MP4 on Windows or an MKV on Linux. PAL/NTSC switching is disabled during capture. For scaled video, encoding starts after you stop. You can keep watching while the status bar shows progress. Wait for saving to finish before starting another recording.
- Select **Picture → Hide C64 border** to enlarge the 320 × 200 game or text area. Select it again to see graphics that games and demos draw in the border.
- **Capture → Instant replay** starts a rolling buffer when live video and audio are available. Choose a capture folder if prompted. The timeline starts at 30 seconds. Choose **1 min** or **3 min** for a longer history (up to 100 MiB per 30 seconds, plus retained clips). **Hide** keeps buffering. **Capture → Replay timeline** brings the controls back. Turn off **Instant replay** to release the buffer.
- Click **Pause** or drag the timeline to review a fixed snapshot. The C64 and any live recording keep running. Host keyboard, mouse and joystick input to the C64 pause during review. Click **−1** or **+1** to step by frame. **Play** uses recorded sound at 1× and stays silent at ½× and ¼×. **Go live** returns to the current picture and sound.
- Set **Mark in** and **Mark out** to highlight the frames to keep. **Save clip** exports an MP4 on Windows or an MKV on Linux, alongside a first-frame PNG. **Alt+F3** saves the latest 30 seconds of live footage with a last-frame PNG. **GIF** saves the selection as a silent loop sampled at 12.5 fps. All exports use the original playback speed.
- Set **Capture → Recording settings** before exporting a replay. Choose Native through 4K for the video, PNG and GIF. **As displayed** uses the current palette, border, filters and CRT settings. **As heard** uses the current playback controls for the movie, including mute. The optional WAV keeps the original stereo. These choices are fixed when you start saving. Change them and export again from the same timeline without rebuffering. Large GIFs and 4K effects can take time. Use **Cancel** beside the progress indicator to discard an unfinished export.
- Press **F11** in **Live screen** or choose **Picture → Full screen** to fill the display with the active C64 picture or your selected vintage cabinet. **F11** returns to your previous window and picture settings. In the windowed viewer, the bottom status bar shows command results, stream health, and keyboard capture.
- **Media → Audio** controls PC playback volume, balance, mute, mono and channel swap. These preferences survive a restart. **Reset playback settings** restores full volume, centred stereo and sound. Local controls affect recordings only when you choose **As heard**.
- Open **Media → Audio → Audio & SID settings…** to adjust the C64 Ultimate. All three tabs show the incoming stereo levels before PC playback controls.
  - **Mixer** adjusts volume, pan and mute per source. **Stereo SID** separates the two SIDs, **Mono SID** centres them and **Music only** mutes drive and tape sounds. **Real SID only** requires a working physical chip. **UltiSID only** selects emulation. **Default** restores mixer defaults.
  - **UltiSID** lets you compare and tune the two emulated chips side by side.
  - **Routing & sockets** shows SID addresses and read-only socket information. With automatic SID configuration enabled, the player can override your chip selection, addresses and panning for each tune.
- Device edits apply immediately and affect recordings. **Refresh** reads the current settings. **Save all settings to flash…** asks you to confirm saving the **entire Ultimate configuration**, including changes outside Audio. See the [Ultimate configuration API](https://1541u-documentation.readthedocs.io/en/latest/api/api_calls.html#configuration).
- **Media → Picture → Vintage monitor** offers six illustrated cabinets inspired by the Commodore 1702, 1084S, 1802, Sony Trinitron, a woodgrain PAL TV and an RF TV. Choosing a cabinet applies its picture preset unless you turn off **Match picture on selection** first. You can always change **Monitor presets** separately. Toggle glass reflections and the clickable C64 keyboard independently. F11 keeps the cabinet by default. Turn off **Keep cabinet in full screen** for video alone.
- In **Vintage monitor**, **Power animation** makes the picture collapse to a glowing line and expand again when you click the cabinet’s **POWER** switch. **Screen glow** casts the picture’s colours onto the bezel. Both start enabled. With video playing, choose **Degauss now** for a brief wobble and colour shift, or enable **Degauss on power-up** to trigger it when you switch the cabinet back on. **Transformer hum** adds a quiet 50 Hz (PAL) or 60 Hz (NTSC) hum while Live View receives audio. It follows PC playback volume and mute. The animation, degaussing, glow and hum stay out of recordings and screenshots.
- Drag a cabinet dial up or right to increase brightness, contrast or PC volume. Drag down or left to decrease it. Double-click to reset a dial. The **POWER** switch blanks the local display and mutes playback. The C64, stream, keyboard and recordings continue running. **As heard** follows local mute. Cabinet artwork and reflections stay out of captures.
- **Picture → Monitor presets** offers visual approximations of the Commodore 1702, 1084S, 1802, Sony Trinitron, a 1980s PAL television and an RF television. **Modern LCD** restores a clean pixel image. Presets change the palette and picture effects, leaving the cabinet, border and actual C64 video standard alone. Choose **Save as Custom** to store one personal look before switching presets. **Custom** recalls it.
- **Picture → Analogue signal** adjusts colour temperature (cool to warm), horizontal colour bleed, softness, phosphor persistence and noise. Try a scrolling game to see persistence or RF television to see noise. The last two effects update on incoming frames. Changing a slider enables **CRT shader**. Switch it off to bypass all five controls. **As displayed** recordings include these effects. Original C64 output stays unfiltered for recordings and replay exports.
- **Picture → Advanced CRT** lets you choose continuous RGB stripes (Aperture grille), staggered round dots (Shadow mask) or tall phosphor bars with dark gaps (Slot mask). **Mask size** scales the pattern from 1× to 4× in output pixels, independently of the window size. Try 2× and 40% **Mask strength** on a bright screen to compare patterns. **Curvature** bends the picture and can clip the corners. **Bloom** spreads light to neighbouring pixels. **Edge shading** darkens the corners. Raise **Scanlines** in the Picture menu to see **Beam spread** soften the dark gaps in bright areas. Changing an effect turns on **CRT shader**. Toggle it off to compare without losing settings, or choose **Reset CRT** to restore the original grille. These effects also apply to **As displayed** recordings.
- Open the **Picture** menu to adjust **Brightness**, **Contrast**, and **Saturation**. **Sharp bilinear** softens pixel edges when scaling between whole-number sizes. **CRT shader** adds a subtle phosphor pattern. Adjust **Scanlines** independently from 0% to 100%. Picture controls work on the last frame after stopping the stream.
- Choose **Picture → Colour palette** for Default, Pepto, Colodore, VICE or Grayscale. **Load custom palette…** imports a 16-colour VICE `.vpl` file. The PC remembers the colours even if you move the file. **Reset picture** restores the default palette and turns off effects. Your imported palette remains available under **Custom**. Screenshots use the displayed colours. Choose **Original C64 output** to keep the default palette in recordings and replay exports.
- **C64 → Video standard** switches the Ultimate between PAL and NTSC when supported. This changes machine timing and may interrupt a running game. Monkey Commander does not save the change to flash.
- **Tray shortcuts → Ultimate Menu → Read current menu…** reads the visible firmware menu without opening it. **Browse on device** opens it if needed and may pause the C64. Hovering sends no input. Choose **Select only** to move the cursor or **Activate (Return)** to enter an item. A new Windows popup shows the resulting screen. **Navigation** offers Back, arrows and F1–F8. Use **Interactive viewer…** for prompts, text entry or unclear selections.
- Dismissing a Windows popup leaves the firmware menu as it was. Choose **Ultimate Menu → Close device menu** to return to the C64. Tray lighting and mixer changes are temporary and never save to flash.
- Open **Interactive Ultimate Menu** from the connected FTP pane’s **C64** button or the Live screen’s **C64** menu. The resizable viewer reads the [firmware menu](https://1541u-documentation.readthedocs.io/en/latest/api/api_calls.html) over REST on firmware 3.15+ and works without video streaming. It follows the actual device menu. **Open menu** may pause your C64. **Close menu** returns to the C64. Closing the viewer window alone leaves the device as it is.
  - Choose **Classic** for bitmap lettering and firmware colours or **Modern** for the app theme. Resize the window to scale the grid. Enable **Auto-show** and leave the viewer open or minimized to bring it forward when the device menu opens.
  - Use cursor keys, Return, Backspace, F1–F8 or their on-screen buttons. Esc sends RUN/STOP. Click a row to move the cursor, double-click to activate, scroll to step through rows and right-click to go back. In a confirmation dialog, click a button to highlight it, then press Return or double-click that same button to confirm. The firmware provides a grid of characters. If the highlight is ambiguous or the list scrolls during selection, use the arrow keys and Return.
  - **Ctrl+F** highlights matching rows on the current screen. Press Enter to finish editing the search. **Copy screen** or **Ctrl+C** copies the visible menu as text when the search field is inactive.
- From **Live screen**, choose **C64 → C64 Ultimate Menu** to open or close the menu on the Ultimate. **Reset C64**, **Reboot C64**, and **Power off C64** each ask for confirmation.
- Focus the **Live screen** window to type on the C64 with your PC keyboard. At the BASIC prompt, try `print 2+2` and press **Enter**. The default C64 character set displays unshifted letters as capitals. **Esc** releases the keyboard and leaves the preview open. To resume typing, switch away and back or choose **Keyboard → C64 keyboard**.
  - **Enter** sends RETURN, **Backspace** or **Delete** sends DEL, and **Insert** sends INST. Use the arrow keys to move the cursor, **Home** for HOME, and **Shift+Home** for CLR.
  - **F1–F8** send the C64 function keys. **F9** sends RUN/STOP and **F12** sends RESTORE. For C64 key combinations, hold **Ctrl** for CTRL or **Alt** for the Commodore key while pressing the other key.
- **Live View → Performance** or **C64 → Performance** — choose a CPU speed supported by the connected Ultimate. **1×** disables turbo. Faster presets select **Manual**. Register modes allow software to change the effective speed. Leave **Badline timing** enabled for timing-sensitive software. **SuperCPU detection** exposes the detection register. **Restore CPU defaults** resets only the displayed performance settings. Changes apply immediately and Monkey Commander does not save them to flash. Narrow windows use the C64 submenu.
- **P00 and MOD files** — Choose **Run on C64 Ultimate** for a PC64 P00 program. Monkey Commander checks the wrapper and sends the embedded PRG with its original load address. The source stays unchanged. Choose **Play MOD** for an Amiga module. Playback requires firmware with MOD support.
- **C64 → Lighting…** opens from Live View or the connected Ultimate FTP pane. Adjust case LEDs and keyboard lighting separately. **Link zones** copies compatible edits. Choose **Fixed Color** to use the colour swatches. Effects, patterns, tints, brightness limits and SID sources come from the connected firmware.
- **Apply** sends pending edits. **Live preview** applies edits automatically and leaves them active when the window closes. **Lights off**, **Restore lights** and **Defaults** follow the same rule. **Refresh** discards pending edits. **Save to flash…** asks before saving all current device settings, including changes outside Lighting.
- **Save preset** stores the displayed settings on this PC. Right-click **Play** or **Mount & run** in Game Library and choose **Lighting** to assign a preset to that title. The preset applies after launch and stays active until changed. Choose **Leave unchanged** to remove the link. Mounting a disk alone leaves lighting alone.
- **C64 → Configuration…** — open the same window from the C64 menu in the Ultimate FTP pane or from the Live screen. Use **Backup → Save JSON…** to save the current device settings, firmware, model, date and optional description. Turn off **Include Live View preferences** for a device-only file. PC preferences cover picture, palette, playback, controller assignments and recording options. Capture folders and connection credentials stay on the PC.
- **Firmware changes** — Monkey Commander reads the configuration categories in the background on connection and again on **Refresh**. Performance, joystick swap, video standard and audio controls use the settings reported by the device. A disabled control explains what is unavailable. New categories can contribute switches, bounded numbers and enumerated choices. Unrecognized free text and sensitive categories are excluded.
- **Before upgrading** — use **C64 → Configuration… → Firmware → Save pre-upgrade profile** to take a fresh, named copy. Monkey Commander also keeps the latest successful scan and one previous firmware snapshot under the app’s **Firmware history** folder. It matches devices by unique ID when available, otherwise by model and HTTP address. A changed address without an ID starts a separate history. The automatic snapshot reflects the last scan, so settings changed since then may be absent.
- **After upgrading** — reconnect and open **C64 → Configuration… → Firmware → Compare previous settings**. Look for new settings, missing entries and changed values. **Review a migrated copy** matches compatible names within a category when only capitalization, spacing, hyphens or underscores differ. Check the proposed changes before applying them. Ambiguous and incompatible settings stay unselected. Import the copy as a profile to keep it. No settings are sent automatically.
- **Profiles** — enter a name such as *GEOS* and click **Save current as profile**. Double-click a profile name or choose **Compare** to inspect its settings. Choose **Manage** to duplicate, rename, export or delete it. Use **Open JSON…** followed by **Import as profile** to keep a backup in the library. Expand **Recovery copies** to review automatic backups. Under **Profile storage**, choose **Open folder** or **Copy path**. Profiles and automatic recovery copies live in `%APPDATA%\Monkey Commander\Ultimate profiles`.
- **Selective restore** — compare **Current** and **Saved**, then tick settings or whole categories. Search within a sidebar category or turn on **Differences only** to narrow the list. The **Review** count includes selections hidden by filters. Click **Review** to check your choices before applying them. Unsupported values and settings without a known writable range or list are skipped. Eject mounted disks before changing drive settings. If the device has changed, refresh and review again. Monkey Commander saves a recovery profile before writing and checks the selected values afterward. A failed write may have applied some settings. Refresh and compare the recovery profile to undo them.
- **Flash tools** — **Save to flash** persists the entire current device configuration. **Reload from flash** discards unsaved changes. **Factory defaults** resets the current configuration in memory. These device-wide operations can affect settings outside the backup, including network access. Backups cover supported categories only and exclude network settings, credentials and SID sockets. They cannot recover excluded settings or a previous flash image.
- **Drive type and reset** — Open **Live screen → Drives** or the connected FTP pane’s **C64 ▾ → Drives**. Wait for disk activity to stop. **Reset drive** resets the selected drive independently of the C64. To change the type, enable the drive and eject any disk, then open **Type** and choose **1541**, **1571** or **1581**. Switching reloads the drive ROM and replaces any temporary ROM. G81 mounting depends on firmware support.
- **Disk write protection** — right-click a disk image in the Ultimate FTP pane and choose **C64 Ultimate…**. Choose **Read-only**, **Read/write** or **Temporary** on the desired drive. Temporary mode accepts writes in memory and discards them on eject or remount. New images default to read-only. After a successful mount, the choice is remembered for this Ultimate address, HTTP port and image path. Read/write saves changes directly to that file, so use a working copy for GEOS.
- **Live View → Drives** or **C64 → Drives** — wait for disk activity to finish before choosing **Remount read-only** or **Remount read/write**. Remounting reopens the same image and can discard unsaved in-memory changes. In narrow windows use the C64 submenu. The padlock shows the last mode applied on this connection. Firmware omits the current mode, so a disk mounted elsewhere may show **Protection unknown**. External changes to the same path cannot be detected. Enable a disabled drive or eject its disk before disabling it.
- **Local disk images** — right-click an image on your PC, open **C64 Ultimate…** and choose **Read/write**. Edit the destination or use **Browse** to choose a folder. **Copy and mount** creates missing folders under an existing volume, verifies the uploaded image and mounts the copy. The default folder is `/SD/Monkey Commander/Disks`. Existing files are never replaced. To keep using an earlier copy, select that image in the Ultimate FTP pane. Read-only and temporary mounts send the image directly without creating a permanent copy.
- **Multi-disk games** — connect using **Ctrl+K → Ultimate**, then mark two or more disk images in its FTP pane. Choose **C64 ▾ → Create disk set…**, or right-click a marked image and choose **Create disk set…**. Arrange the images with **Move up** and **Move down**, choose an empty drive, and click **Mount first disk**. When the game asks for another disk, use **Next disk** or **Previous disk** in **C64 ▾ → Information**. The C64 keeps running while the drive changes images. Disk sets use read-only mounts and stay available for that Ultimate connection after you close the dialog.
- ⌨️ **Your own shortcuts** — change any keyboard shortcut in Settings.
- **Color themes** — open **Settings → Appearance → Theme** to choose from 16 palettes, each available in light and dark variants.
- **Transfer settings** — use **Export…** in Settings on one computer and **Import…** on the other. This transfers favorites, shortcuts, appearance, saved server profiles, and your duplicate folder name. The receiving computer keeps its open tabs. Settings and exports omit remembered passwords and SFTP key passphrases. Enter them again unless a matching local profile can reuse a credential already saved there.

### REU and GeoRAM

Choose the file that fits what you want to recover.

| Goal | File | Where to restore |
| --- | --- | --- |
| Recover expansion memory while software continues running | Raw `.reu` or `.georam` | **C64 → REU…** then **Load image…**, **Load GeoRAM image…** or **Restore backup…** |
| Resume a supported cartridge-free PAL Wizball or Frogger round with its expansion | `.mcreu` or `.mcgeo` | **Game Library → Saved Games…** with the same mode and capacity |
| Reapply device settings | Recovery profile | **C64 → Configuration… → Profiles** |

REU and GeoRAM share storage. Switching modes does not give you a second copy of the data. A raw backup omits the CPU state and controller registers. Restoring it cannot undo a game reset or recover a running GEOS session.

On Windows or Linux, choose **C64 → REU…** in the connected Ultimate FTP pane or **Machine → C64 → REU…** in Live View. Select **Disabled**, **REU** or **GeoRAM** and choose a memory size. The window shows the modes, sizes and offsets reported by your firmware. Missing or read-only settings cannot be edited.

- Enable **Preload** to configure a startup image. Enter an absolute Ultimate path such as `/SD/GEOS.reu` or choose **Browse…** to select a `.reu` file on the Ultimate over FTP. Select the preload offset. This sets up preloading without requesting an immediate image transfer.
- **Command Interface** lets programs on the C64 send commands to the Ultimate. Enable it only if your software requires it.
- Save your work before changing modes or memory size. **Apply** lets you review temporary changes, saves a recovery profile and checks the settings reported by the device afterward. The profile contains settings only and cannot recover expansion RAM contents.
- **Refresh** discards pending edits and reads the device again. After applying changes, use **Save to flash…** to persist **all current Ultimate settings**, including changes made outside the REU window.

The **REU and GeoRAM** window uses the current device settings for transfers. Pending edits disable transfers until you apply or discard them. With expansion disabled, both formats access the same storage.

Save and load raw images in local folders or on SMB shares. To use a share on Linux, connect with **Ctrl+K → SMB** first, select the mounted folder in the file dialog and keep it connected until the transfer finishes. Use a new filename to retain older copies. Check the destination before confirming any replacement.

If a configured cartridge such as Action Replay may take priority over GeoRAM, the window warns you when selecting GeoRAM and before applying settings, loading, clearing or restoring. A configured cartridge name does not establish which cartridge is running. Confirm that the current software can safely give up the memory before writing. Transfers leave the cartridge and mode alone. The app checks the expansion and cartridge settings again after the backup and stops before DMA if they changed.

#### Save a live REU image

Open **C64 → REU… → Save image…** and choose a `.reu` file on your PC or an SMB share. On C64 Ultimate firmware 1.2.1, the export uses the separate **Telnet Remote Menu Service** and FTP. It requires the F1 action menu layout, a remote browser that opens without a password prompt, and enough free space in `/Temp` for the configured REU size. Use these services only on a trusted network.

The C64 keeps running. Wait for GEOS or your game to finish writing to the REU before saving. If it changes memory during export, the image can contain data from different moments. The file contains expansion memory only. It cannot resume a game by itself. Export also works with the REU disabled and leaves it disabled.

Monkey Commander checks the byte count reported by the firmware, the temporary file size and the download length before publishing the local file. It removes the temporary image after success. If an export stops or cleanup fails, check the reported `/Temp` path before retrying.

#### Save a GeoRAM image

Choose **C64 → REU… → Save GeoRAM image…** to save a raw, headerless `.georam` file on the PC or an SMB share. This is available in **GeoRAM** and **Disabled** modes. The firmware names the temporary file `.reu` even for GeoRAM. Monkey Commander uses the same remote menu and FTP services described above, checks the configured byte count and saves the bytes in their original order. The transfer supports progress and cancellation.

With expansion disabled, both save options capture the same backing memory. Saving never enables GeoRAM, replaces a cartridge, selects a bank or resets the C64. A selected cartridge such as Action Replay may take priority over GeoRAM. A successful export alone cannot confirm which memory is visible to C64 software. Wait for GEOS or your game to finish writing before saving. The image contains no bank registers or CPU state. GeoRAM mode supports saving, loading and clearing memory.

#### Load and verify a live REU image

Open **C64 → REU… → Load image…** and choose **PC or SMB share…** or **Ultimate storage…**. Select a nonempty `.reu` file no larger than the configured REU. Loading requires **Ultimate DMA Service** on TCP port 64 and the live export services described above.

**Only load when the running software can safely accept new memory.** The C64 keeps running during the transfer. Replacing memory that GEOS uses for a RAM disk or a game uses for data can corrupt the session. Close those files or finish using the RAM disk first.

Check the target, filename and byte count, then choose **Back up, load and verify**. Monkey Commander saves a complete recovery image in the [REU backups folder](#cancel-a-transfer-or-recover-expansion-memory) before writing. DMA starts at address `$000000` and leaves the bytes beyond the image untouched. A fresh export over FTP checks every byte, including the unchanged portion. The preload offset applies only to startup. Loading leaves REU mode and settings alone, including when disabled.

A failed or interrupted write can leave a partial image. If verification fails, check for concurrent REU activity. Once the memory is idle, choose **Restore backup…** or find the reported file under **Load image… → Saved backups…**.

#### Load and verify a GeoRAM image

In **C64 → REU…**, choose **Load GeoRAM image…** in GeoRAM mode or **Load image…** with expansion disabled. Select **PC or SMB share…** or **Ultimate storage…** and choose a raw `.georam` file. In REU mode the loader accepts only `.reu` files. Loading never changes the selected cartridge or expansion mode.

Check that the C64 software is idle and can safely lose the existing expansion contents. A running game or GEOS RAM disk can be corrupted by a load. Choose **Back up, load and verify**. Monkey Commander saves the entire original image as `.georam` in the [REU backups folder](#cancel-a-transfer-or-recover-expansion-memory), then sends the selected file over the Ultimate DMA Service starting at offset zero. The file must be nonempty and fit the configured capacity. A fresh GeoRAM export through the remote menu and FTP verifies every byte, including the unchanged tail after a short image.

The C64 keeps running. Loading with expansion disabled writes the same backing memory and leaves it disabled. Verification checks the stored bytes and cannot confirm that the current cartridge exposes them to C64 software. Use **Restore backup…** to recover after an interrupted load.

#### Clear REU memory

Choose **C64 → REU… → Clear memory…**. Check the selected Ultimate and byte count, then choose **Back up, clear and verify**. This requires the same services as loading an image. The C64 keeps running, so clear only when the current software no longer needs the REU. Clearing an active GEOS RAM disk can destroy unsaved data.

Monkey Commander saves a full recovery image in the [REU backups folder](#cancel-a-transfer-or-recover-expansion-memory) with a filename starting with `Before-clear-`. It writes zeroes over the configured capacity via direct DMA and checks every byte through a fresh remote-menu export and FTP download. This leaves the memory cleared and preserves the device settings. To restore the original contents, use **Load image… → Saved backups…** and select the reported backup.

#### Clear GeoRAM memory

In **C64 → REU…**, choose **Clear GeoRAM…** in GeoRAM mode. With expansion disabled, choose **Clear memory…** and select **GeoRAM (.georam)** for the recovery image. REU and GeoRAM share the same storage. Clearing affects both formats regardless of which backup format you choose.

Wait until the running software no longer needs the data. Clearing a GEOS RAM disk in use can destroy unsaved work. Check the device and byte count, then choose **Back up, clear and verify**. Monkey Commander saves a complete `.georam` backup in the [REU backups folder](#cancel-a-transfer-or-recover-expansion-memory), writes zeroes across the configured capacity via direct DMA and checks every byte through a fresh GeoRAM export. The C64 keeps running and the cartridge and expansion settings stay unchanged.

Memory stays cleared after a successful operation. Choose **Restore backup…** when you want to recover the original bytes, or load the saved `.georam` file later.

#### How REU and GeoRAM verification handles interruptions

After a load, clear or restore, Monkey Commander closes the DMA connection before reading the memory back. The remote menu reader waits for the expected screen, filename cursor, echoed digits and save confirmation across network delays. Each menu response has a five-second deadline. A submitted firmware save has up to 60 seconds to finish.

**Verification retries never repeat the DMA write.** The C64 keeps running throughout. Before submitting a firmware save, verification can retry a dropped remote-menu connection twice with a fresh session and filename.

For exports, backups and verification, Monkey Commander reads the device identity, firmware version, category list and complete expansion and cartridge settings. It skips unrelated settings. A missing or changed device ID stops the transfer. A temporary HTTP connection failure can trigger two more read attempts with short, cancellable delays.

After the firmware confirms a save and FTP confirms its size, recovery reuses the same image in `/Temp`. Each attempt rechecks the device, mapping, FTP session, file type, size and available modification time. A temporary download failure restarts the download from the beginning. Monkey Commander checks the file again before publishing the local copy. For verification it compares every byte before removing the temporary image. If recovery fails, keep the backup and check the reported `/Temp` path.

Cancellation, a conflicting menu, an overwrite prompt, changed expansion settings or a byte mismatch stops verification. If a firmware save cannot be confirmed, check the reported file in `/Temp`. A failed verification can leave memory changed. Keep the backup and check whether running software is using the memory before deciding to restore.

Expand **Transfer diagnostics** in the REU and GeoRAM window to review failed HTTP endpoints, timing, temporary filenames, recovery attempts, cleanup results and remote-menu response details. Diagnostics stay in the window for the current transfer and omit raw terminal screens.

#### Cancel a transfer or recover expansion memory

For loads, clears and restores, the window tracks three steps — backup, DMA write and full verification. File reads, FTP downloads and DMA writes show bytes and a percentage for that step. A full DMA progress bar means the bytes were sent. Wait for the separate verification result before relying on the contents.

Live video can slow FTP and DMA transfers. In Live View, choose **Stream → Stop stream** and wait for it to stop before transferring. Choose **Stream → Start stream** when the transfer finishes.

Choose **Cancel transfer** to stop. If a file picker is open, close it too. The app waits for the current command and any temporary file cleanup. Cancelling before a save is published leaves an existing destination intact. If cleanup cannot be confirmed, check the reported file in `/Temp` on the Ultimate.

On Linux, cancellation waits for the current DMA command before stopping. Earlier commands may already have changed memory. Cancelling verification can leave a complete but unchecked write. The C64 keeps running, so Monkey Commander never rolls back automatically.

After a timeout or disconnect, the memory contents are uncertain. Keep the backup, let any pending write finish and confirm that memory is stable before restoring.

Once expansion memory is idle, choose **Restore backup…**. Check the device and backup, then choose **Back up, restore and verify**. The current contents are saved before restoration. The original remains available after **Refresh** or a failed restore. The shortcut requires the same capacity and a compatible mode.

To browse earlier recovery images, choose **Load image…** or **Load GeoRAM image…**, then **Saved backups…**. Select a compatible full-size image. Check that you selected the right device’s backup before choosing **Back up, restore and verify**. A raw image has no device identifier. For a shorter file, use **PC or SMB share…** instead.

The review shows the actual backup folder. Windows uses `%APPDATA%\Monkey Commander\REU backups`. Linux uses `~/.config/Monkey Commander/REU backups` by default, or `$XDG_CONFIG_HOME/Monkey Commander/REU backups` if you set a different configuration folder.

### Game Library

Open **Tools → Game Library…** or **C64 → Game Library…**. The first visit opens **Cover shelf**. **Library inspector** shows a compact list and details for the selected game. Both views use the same collection and remember your view choice.

On first opening an older catalogue, Monkey Commander saves the original as `%APPDATA%\Monkey Commander\game-library.before-versions.json`. To roll back, close the app and copy that backup over `game-library.json`. This discards library edits made since the backup. Game files stay in their original locations.

- Each title has one shelf entry. Choose **Version** to switch formats or releases. **Preferred** remembers that version and location. **Format priority** sets the first choice for titles without a preference. The default order is CRT, PRG/P00, D-series disks, G-series disks, then supported BIN files. Multi-disk versions keep their disk selector.
- **Music** lists SID and MOD titles, including standalone music. **Soundtrack** switches to a linked music file. Use **Play soundtrack** to start playback and **Game** to return to the playable version.
- Matching ignores case and common packaging tags. Unrelated games can share a name. Open **Manage…** to rename a title, split the selected location or disk set, or search for a title to merge into. These corrections affect catalogue entries only.
- Matching local formats within a title are checked in the background using SHA-256. Identical versions share a locations selector. **Manage… → Check copies across sources…** also reads connected SD files and downloads Assembly64 media for the selected title. Unavailable files stay separate. Hash results are session-only.
- **Library inspector** includes Overview, Versions, Music and Configuration. Favourites, artwork and play history are shared. **Profile** sets the title default. **Override** selects a different saved profile for the chosen version or location. Previously linked profiles are kept as overrides.

- **Add folder…** scans a local folder and its subfolders. **Scan SD folder** scans the active Ultimate FTP pane’s SD folder when it matches the selected device, otherwise it scans /SD. Scan again to add new games. **Remove** only removes the catalogue entry. Scanning that folder again can add it back.
- In **Assembly64**, select a supported file and choose **Add to Game Library**. Launching fetches that file on demand. Offline browsing uses the local catalogue.
- Place a matching image such as `Arkanoid.jpg` next to `Arkanoid.d64`, use `cover.png` for a folder or choose **Choose custom cover…** for a specific game. PNG, JPEG and WebP are supported. The catalogue and cached thumbnails live under `%APPDATA%\Monkey Commander` in `game-library.json` and `Game covers`.
- Choose a connected Ultimate and use **Play** for programs, cartridges and music. **Mount & run** mounts a D64 read-only in drive A and starts its first readable PRG, resetting the C64. **Mount in A** only mounts a disk. Filenames such as `Game (Disk 1 of 2).d64` and `Game (Disk 2 of 2).d64` share a disk selector.
- Choose a saved profile to link it to the game. **Review…** opens Configuration. Select the desired changes and confirm them there before playing. Launching uses the device’s current settings. The library never writes profiles to flash or automatically restores settings when you finish playing.

#### Artwork and metadata

On first opening Game Library, Monkey Commander downloads public Commodore 64 indexes in the background. It matches titles locally and shares each match across the game’s versions. The catalogue, local paths and file hashes are not uploaded. The image provider receives the public image names you view. Existing local artwork has priority.

- **Artwork & data** opens the searchable coverage dashboard. **Sources & cache** shows provider counts, preferences and download controls. Use **Refresh indexes** to update both catalogues, **Retry missing images** after a connection problem, or **Use cached artwork and data only** to browse offline. Already running requests can finish. Artwork and data are cached in `%APPDATA%\Monkey Commander\Game metadata`.
- **Cover shelf** loads visible artwork on demand. Use **All genres** to filter titles with known genres. **Library inspector → Overview** shows available year, genre, publisher, developer and description. Select **Cover** or **Screenshot** beside the preview. The highlighted choice shows which view is active. Some titles or regions have no image. **Read synopsis · Wikipedia** fetches and caches an English introduction when a linked article is available.
- **Details…** lets you search by another name, choose a regional image and select a metadata record independently. You can enter your own details for unmatched games. **Save details** stores corrections in the catalogue. **Reset** followed by **Save details** returns to automatic matching. Use **Choose custom cover…** to link a local image.
- **Restore cover** appears beside or below **Choose custom cover…** when a local image is linked. It restores the matched artwork for all versions of the game and keeps that choice across rescans. The local file stays on disk. If there’s no match, the library uses its usual placeholder.

#### Action Replay save states

**Already playing with a manually loaded Action Replay?** Connect with FTP access and select the matching PRG or disk version in Game Library. Open **Saved Games → Advanced** (or **Link save…** when the freezer is open) and choose **Link running game**. This links the selected version for the session without loading a local CRT or restarting the game. Choose **Unlink game** before changing games outside Monkey Commander.

The library checks the configured cartridge and screen automatically. A configured cartridge can be overridden by another program. If detection is inconclusive, use the physical freezer and leave the Action Replay Professional v5 menu open. Only the full freezer menu allows automated backup. Follow steps 3–6 below. Use PAL and leave Drive A empty (1541, device 8). Monkey Commander will not eject an existing disk for you.

Disk saves are experimental. The backup omits drive state and disk contents. A game may require its original disk later, and multi-load games may fail to resume.

**Play with Action Replay** is an experimental option for PAL single-load BASIC PRGs that load at `$0801` and end below `$A000`. The crunched OneLoad64 Frogger PRG was tested with Action Replay Professional v5 on C64 Ultimate firmware 1.2.1. Other games may use incompatible loaders. Cartridge games, multi-load games and disk images are outside this mode.

1. Connect to the Ultimate with FTP access. Leave **Drive A** empty, configured as a 1541 on device 8.
2. Open **Game Library → Library settings → Advanced settings → Choose cartridge…** and select your own Action Replay Professional v5 CRT. Monkey Commander verifies and remembers the file. Change or remove it here without deleting the cartridge or your saves. Select a compatible PRG and open **Saved Games → Advanced** to use Action Replay. Remote programs are checked on launch. **Play with Action Replay** replaces the running program. Clear **Launch with Monkey Freeze** for a regular launch.
3. Open **Saved Games → Advanced**, enter a checkpoint name and click **Save state**. Keep Live View streaming to include a thumbnail. **Game Library → Saved Games → Advanced → Freeze active session**, **Capture → Quick save** and optional F6 use the same workflow.
4. When prompted, trigger the **physical cartridge freezer** on the C64 within 90 seconds. Firmware 1.2.1 provides no remote freezer input. If the Action Replay menu is already open, leave it there. Click **Cancel wait** to cancel before detection.
5. Leave the controls alone while Monkey Commander selects the standard disk backup, verifies and saves the checkpoint, removes its temporary D64 and requests **Restart program**. This can take several minutes. If a write or verification fails, check the reported `/Temp` disk before ejecting it.
6. Choose **Resume**, **Load** or **Quick load** to restore a checkpoint. A single-part backup runs without the cartridge and **Export…** saves it as a standalone PRG. To capture again with Action Replay, launch a new session with the cartridge. The library keeps backups per game version.

##### Two-part Action Replay checkpoints

When Action Replay Professional v5 splits a backup into `MCSAVE` and `1MCSAVE`, Monkey Commander keeps both files together in one D64. Look for **Action Replay · D64 (2 parts)** under **Saved checkpoints**.

- **Export…** saves the complete D64. Keep both files together. Neither PRG can restore the game on its own.
- To import a checkpoint, select the matching game version in **Game Library** and open **Saved Games → Advanced → Import two-part D64…**. Choose a trusted 35-track D64 containing only `MCSAVE` and `1MCSAVE`. Monkey Commander checks the disk allocation, both loaders and file lengths before accepting the backup.
- To restore on **PAL**, choose **Resume**, **Load** or **Quick load**. Monkey Commander resets the C64 and loads both parts automatically. Leave the original game disk mounted if later levels need it. You don't need to mount the checkpoint D64.

#### Native save states for Wizball and Frogger

The Game Library offers save states for **PAL OneLoad64 Wizball** (CRT) and **PAL OneLoad64 Frogger** (CRT, crunched PRG and uncrunched PRG). Frogger is experimental. The standalone CRT workflow has been tested in VICE with the OneLoad64 v5 releases.

For **Wizball** with REU or GeoRAM enabled, start at idle cartridge-free PAL BASIC with REU preload and the command interface disabled. Choose the original OneLoad64 v5 PAL CRT and click **Play**. Monkey Commander verifies the CRT by SHA-256 and starts the game directly in RAM, skipping the cartridge intro. Other Wizball CRT editions are rejected in these modes. Start a round before saving. Capture supports both known Wizball memory mappings and checks the interrupt frame and timer settings during gameplay. If the stack pointer is outside the supported range, let the game advance and try again.

During a cartridge-free **Wizball** or **Frogger** round, **Save state** and **Quick save** automatically include the enabled expansion. REU saves use `.mcreu` and GeoRAM saves use `.mcgeo`. With the expansion disabled, both games save standalone CRTs. Existing CRT saves omit expansion memory and loading one can hide the GeoRAM window. Action Replay PRG and two-part D64 saves do not include expansion memory. Expansion checkpoints for [Wizball](ARCHITECTURE.md#native-wizball-expansion-checkpoints) and [Frogger](ARCHITECTURE.md#frogger-expansion-checkpoints) are experimental and were tested on a PAL C64 Ultimate running firmware 1.2.1 with 128 KiB in each mode, both OneLoad64 v5 CRTs and both Frogger PRG editions.

Use the matching expansion type and size, with preload and the command interface disabled. The remote menu and FTP are required for capture. Loading also requires DMA. Saving briefly holds the game at an interrupt until the memory export finishes. GeoRAM capture stops if the visible page changes or cannot be identified uniquely. No cartridge or expansion settings are changed.

1. Connect the Ultimate and select a supported game and version in the Game Library. For Frogger with REU or GeoRAM, start from idle cartridge-free PAL BASIC or a supported Frogger round. **Play** checks the SHA-256 of the original OneLoad64 v5 CRT or uncrunched PRG before loading it into RAM. The CRT needs no companion PRG. Other Frogger CRTs are rejected while an expansion is active. Choose Fast or Slow when prompted. The crunched PRG uses BASIC `RUN` with GeoRAM and the firmware runner with REU. Keep Live View streaming if you want a thumbnail of the frame just before capture.
2. Open **Saved Games → Advanced** for the selected version. For Frogger, choose a speed and start a round. Use **Check compatibility** to inspect the running game without writing to C64 memory. Saving repeats these checks. Enter a name and click **Save state** while the game is running with the Ultimate menu closed. An empty name uses the current date and time. Each capture creates a separate checkpoint.
3. **Resume** loads the newest checkpoint for the selected version. To choose another, click **Load** beside it. Confirm the device before continuing. Loading replaces the current program and loses any unsaved progress. The Ultimate must already be in PAL mode.
4. **Import save…** accepts trusted CRT, `.mcreu` and `.mcgeo` files for the selected game. **Export…** keeps the original format. Only CRT files can be started with **Run Cart**. **Rename** changes the displayed name. **Delete…** removes the library copy and thumbnail after confirmation. Original imported files are kept.

**Loading an expansion save replaces the entire expansion.** Start from idle cartridge-free PAL BASIC or a supported round of the same game. Loading resets a recognised round to BASIC. The Library saves a raw backup in the [REU backups folder](#cancel-a-transfer-or-recover-expansion-memory) before DMA and checks a fresh export before returning control to the game. **Cancel transfer** stops at a safe boundary. It cannot undo a reset or bytes already sent. If interrupted, use **Saved backups…** in the expansion image load menu and select the reported backup file. The final machine handoff cannot be cancelled.

**Standalone CRTs.** Right-click an exported CRT and choose **Run Cart** to resume. The cartridge contains the CPU interrupt frame, RAM, colour RAM and supported display and timer settings. Run Cart updates older local Wizball loaders during upload without changing the file. Wizball capture mutes the SID until play resumes. SID envelopes can sound different after loading.

**Wizball timing.** Use Live View video to watch the game after loading. Repeated memory reads from external diagnostic tools may disturb Wizball’s interrupt timing. If the game stalls, return to cartridge-free PAL BASIC and load the same checkpoint again with memory polling stopped. Keep the original checkpoint and recovery image.

After launching, saving or resuming a supported game through the library, open **Live View → Capture** on the same Ultimate. **Quick save** creates a new checkpoint. Select **Quick load** twice within five seconds to restore the latest quick save. Enable **Use F6 / F8 for save states** in this menu to use F6 for quick save and F8 twice for quick load. The shortcuts are off by default to preserve normal C64 function keys.

Saves live under `%APPDATA%\Monkey Commander\Game saves\<game>`, grouped by the original game path or Assembly64 release and file ID. Moving the game changes that association. Use **Import save…** to associate an existing save with the new location. An existing standalone freeze also needs to be imported once before it appears in the library. A missing preview does not prevent loading.

#### Artwork Viewer

Double-click a cover in either library view, press **F3** for the selected game, or choose **Enlarge · F3**. Switch between **Cover** and **Screenshot**. Use the mouse wheel to zoom around the pointer and drag to pan. Double-click the enlarged image or select **Fit** to reset. **←** and **→** follow the current filters and sort order without changing the game selected for launch. Press **Esc** to close.

New downloads keep the original PNG alongside the smaller shelf image. Older cached thumbnails may need one download on first enlargement. In offline mode the viewer can show a cached preview. Large images are scaled to the graphics device’s texture limit or 4096 pixels on the longest side, whichever is smaller.

#### Finding missing artwork and details

Open **Artwork & data → Coverage**. Filter by **Missing artwork**, **Missing details** or **Review**. Counts describe matches across grouped games, including images available to download. A title can match several sources. Music is excluded.

- **Import GameBase64…** reads an extracted folder containing a GameBase64 `.mdb` and its images. You can also choose a folder of title-named covers with a Screenshots subfolder. Each successful import replaces the local index. Keep the original images in place. Reimport after moving them. Unique titles and known GameBase64 IDs match automatically. Review duplicate editions before choosing one.
- **Match…** or **Match sources…** opens a single game's matches. Searching sends the displayed search term to Assembly64. **Verify…** checks the release ID and title at [GameBase64](https://gb64.com/) or [CSDb](https://csdb.dk/webservice/). Check the edition, then select **Use this match**. CSDb groups are credited separately from the original publisher. **Automatic matching** clears the game’s source links. Edits saved through **Details…** remain in place.
- Local covers and manual choices take priority. By default GameBase64 supplies credits and box art ahead of Wikidata and Libretro. Screenshots fill gaps after covers. The preference checkboxes change these priorities. **Clear cache…** removes downloaded images and synopses after confirmation. It keeps indexes, original files and saved matches.

Other sources include [Libretro C64 thumbnails](https://github.com/libretro-thumbnails/Commodore_-_64), [Libretro naming data](https://github.com/libretro/libretro-database), [Wikidata](https://www.wikidata.org/) and optional [Wikipedia](https://en.wikipedia.org/) extracts by Wikipedia contributors under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The year and credits describe the matched work and can differ from a specific C64 edition.

## Installation

**Linux x86-64** requires glibc 2.35 or later. Download the [Linux archive and checksum](https://commander.monkeytactics.com/#linux) into the same directory. Run `sha256sum -c monkey-commander-linux-x86_64.tar.gz.sha256` there. After a successful check, extract the archive, open the extracted folder and run `./monkey-commander`. Read `README-Linux.txt` for desktop dependencies and launcher setup.

Download the Windows x64 MSI or extract the portable ZIP from the [Monkey Commander website](https://commander.monkeytactics.com/#download). Choose **Help → Check for updates** to check the latest GitHub release. If a newer version is available, you can download and open its verified Windows installer directly from Monkey Commander. The app closes when Setup opens. Running setup from a portable copy installs the application separately.

### Live screen firewall setup on Windows

If the Ultimate accepts the stream request but no video packets arrive within four seconds, Live View checks Windows Firewall for a matching video rule. The check makes no changes. If a rule already matches, check the Ultimate’s Ethernet connection and click **Restart stream** on the sunset screen.

Choose **Configure firewall…** on the sunset screen if offered, or open it from **Stream**. Check the Ultimate’s wired IPv4 address in Live View and click **Review rules**. Check the adapter, profile, program and UDP source ports. Choose **Allow streams** and approve the Windows administrator prompt. Live View restarts the active stream automatically once Windows saves the rules for this C64. If you stopped the stream, choose **Start stream** when ready.

You can also select **Configure firewall after installation** in the MSI. Run setup again if you move the executable or change networks. Uninstalling the MSI removes the setup-created rules for its installed executable.

For manual setup, use the following PowerShell instructions.

On firmware 1.2.1 the Ultimate sends video from UDP port **53248**, stereo audio from **54272** and Native SID debug data from **6510**. If you configured the firewall before Native SID was added, run **Stream → Configure firewall…** again for the executable you use. Monkey Commander chooses its **local** receiving ports each time you open the preview. Use the C64’s ports as **remote ports** in Windows Firewall.

Keyboard control uses Monkey Commander’s outgoing HTTP connection to the Ultimate’s **Web Remote Control Service**.

1. Open **PowerShell as Administrator** on the PC running Monkey Commander. Identify the network adapter that reaches the Ultimate and its active profile.

   ```powershell
   Get-NetConnectionProfile | Format-Table InterfaceAlias, NetworkCategory
   ```

2. Replace the example IP address with your Ultimate’s wired IPv4 address. Set the adapter alias and profile from step 1. Windows Firewall calls the `DomainAuthenticated` profile `Domain`. The example uses the default x64 MSI installation folder. For a portable or custom installation, set `$appPath` to the executable you launch.

   ```powershell
   $ultimateIP = '192.168.1.64'
   $adapter = 'Ethernet'
   $profileName = 'Public'
   $appPath = (Resolve-Path -LiteralPath (Join-Path $env:ProgramFiles 'Monkey Commander\monkey-commander.exe')).Path
   $streams = [ordered]@{ VIC = 53248; Audio = 54272; NativeSID = 6510 }
   $ruleNames = foreach ($kind in $streams.Keys) {
       $name = "MonkeyCommander-Ultimate-$kind-$ultimateIP-$adapter"
       $scope = @{
           Name = $name
           Program = $appPath
           Direction = 'Inbound'
           Action = 'Allow'
           Enabled = 'True'
           Protocol = 'UDP'
           RemoteAddress = $ultimateIP
           RemotePort = $streams[$kind]
           InterfaceAlias = $adapter
           Profile = $profileName
           EdgeTraversalPolicy = 'Block'
           ErrorAction = 'Stop'
       }
       if (Get-NetFirewallRule -Name $name -ErrorAction SilentlyContinue) {
           Set-NetFirewallRule @scope | Out-Null
       } else {
           New-NetFirewallRule @scope -DisplayName "Monkey Commander - C64 Ultimate $kind ($ultimateIP)" | Out-Null
       }
       $name
   }
   ```

3. Verify the active rules, then open **Live screen**. Play a SID tune or a game that makes sound. An idle BASIC prompt is normally silent. The viewer automatically retries if audio packets stop arriving or the playback device stops responding. To switch to the current Windows default output or recover sound immediately, choose **Audio → Restart audio**. The picture keeps playing. If **No audio packets** persists, check the audio rule’s executable, adapter, profile, and remote port.

   ```powershell
   $liveRules = Get-NetFirewallRule -PolicyStore ActiveStore -Name $ruleNames
   $liveRules | Format-Table DisplayName, Enabled, Direction, Action, Profile
   $liveRules | Get-NetFirewallPortFilter | Format-Table Protocol, LocalPort, RemotePort
   $liveRules | Get-NetFirewallApplicationFilter | Format-Table Program
   ```

To remove these rules, run `Remove-NetFirewallRule -Name $ruleNames` in the same elevated PowerShell session. [Microsoft’s firewall rule reference](https://learn.microsoft.com/en-us/powershell/module/netsecurity/new-netfirewallrule)

## Build and run

Requires stable Rust with edition 2024 support. Linux builds also require the ALSA development headers for audio playback (`libasound2-dev` on Debian and Ubuntu).

Before every build, run the tests for all workspace crates. Build only in `--release` mode and only after the tests pass; do not build if tests fail. Place the finished executable only in the `release/` folder at the project root.

Build in PowerShell (Windows):

```powershell
cargo test --workspace
if ($LASTEXITCODE -ne 0) { throw 'Tests failed; build stopped.' }

cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }

New-Item -ItemType Directory -Path release -Force | Out-Null
Copy-Item -LiteralPath target/release/monkey-commander.exe -Destination release/monkey-commander.exe -Force
```

For an x86-64 build on Linux Mint 21.3, install stable Rust and the packages below. The archive tests and the app use `libarchive.so.13`. On Ubuntu 24.04, substitute `libarchive13t64` for `libarchive13`.

Packaging needs Python 3.11 or later for `tomllib` and `hashlib.file_digest`. Mint 21.3 was tested with a separate Python 3.12 interpreter. If it’s outside your `PATH`, set `MCPYTHON` to its full path. Leave the system Python in place for desktop services.

```bash
sudo apt install build-essential python3 ubuntu-keyring pkg-config libasound2-dev libssl-dev libwayland-dev libxkbcommon-dev libx11-dev libegl-dev libarchive13 zenity
cargo test --workspace --locked -- --test-threads=1 &&
  python3 scripts/build_linux.py &&
  "${MCPYTHON:-python3.12}" scripts/package_linux.py
```

Run the build script as your normal user. It downloads Ubuntu 22.04 libraries through APT into a temporary directory and links the executable against glibc 2.35. The host libraries stay in place. The script checks the linker inputs and rejects newer glibc references, including optional ones, before copying the executable to `release/monkey-commander`.

From the Mint desktop, run `./release/monkey-commander` in a terminal. Before distributing the archive, also check the extracted executable with `ldd -r ./monkey-commander` and launch it. Check both outputs for missing libraries, unresolved symbols and version warnings.

Linux Trash uses the GIO runtime (`libgio-2.0.so.0`). No GIO development package is needed to build. **Undo** for trashed items requires the GVfs Trash backend in your desktop session.

Saving logins on Linux requires `libsecret-1.so.0` and a desktop Secret Service provider such as GNOME Keyring. Unlock the keyring if prompted. If it is unavailable, enter the password or passphrase manually with saving off. Monkey Commander has no plain-text fallback.

**SMB on Linux** needs a desktop session with `/usr/bin/python3`, `python3-gi`, the GVfs SMB backend (`gvfs-backends`) and `gvfs-fuse`. Listing shares also needs `libsmbclient.so.0`. In **Ctrl+K**, choose **SMB** and enter `\\nas4`. Sign in with a user name, `DOMAIN\user` or `user@domain` and a password, or leave both fields blank for guest access. Choose **Connect**, filter the list, select **Show hidden shares** if needed and click a share name.

A saved server opens the list again. To skip the list or connect when browsing is unavailable, enter `\\nas4\photos\Trips` or `smb://nas4/photos`. You can save this path too. **Ctrl+L** can fill in the dialog from an SMB address. **Backspace** at the share root returns to **This PC**. Use **Tools → Disconnect from server** or right-click a saved connection and choose **Disconnect**. Shares already mounted by other apps stay mounted.

Each C64 Ultimate opens Live View in its own process. The title bar shows the saved C64 name and address, or just the address if the connection has no name. Reopening the same C64 reuses its viewer. You can close and reopen one viewer while another keeps streaming. Exiting Monkey Commander closes the viewers.

On Wayland in VirtualBox with VMSVGA, the file manager and each Live View use Mesa software rendering to prevent the windows from turning black. This can lower the frame rate, especially with two viewers and CRT effects. Native Linux desktops keep their usual graphics driver. For troubleshooting, launch with `LIBGL_ALWAYS_SOFTWARE=1` to force software rendering or `LIBGL_ALWAYS_SOFTWARE=0` to try the default driver, which can bring back black windows on VirtualBox. These overrides apply to that launch and its viewers.

On Linux in VirtualBox, Live View requests a 1,024-frame audio buffer for its own output stream to reduce dropouts. If the device rejects that size, Live View retries with the device default. This leaves desktop audio settings unchanged.

The [Linux Live View benchmark](docs/linux-live-view-benchmark.md) compares two C64s in VirtualBox and explains how to repeat the tests with simulated devices.

Linux Save dialogs use the desktop portal to suggest an editable filename for new files. If the portal is unavailable, Monkey Commander falls back to Zenity, which may leave the name blank. Open and folder dialogs use Zenity. If a dialog is missing, install `zenity` with your distribution's package manager. For suggested names, install `xdg-desktop-portal` and the portal backend for your desktop.

The SSH key picker starts in the current key's folder or `~/.ssh` when available. For custom icons, choose an ICO, PNG, JPEG, SVG, BMP, GIF or WebP image. For VICE, select the local `x64sc` or `x64` executable.

In Live View, choose **Capture → Capture to folder**, select a folder, then click the camera to save a timestamped PNG there. If folder capture is off, starting a recording prompts you for a destination.

Choose **Help → User guide** to open the bundled guide in your default browser. Leave Monkey Commander running while reading it. On Linux the app tries the desktop portal through `gdbus` first, then falls back to the normal browser launcher.

To add Monkey Commander to Ubuntu's application menu and show its logo in the dock, install the launcher and icon for your user. Run these commands from the project root and keep the executable at the indicated path.

```bash
data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm644 assets/monkey-commander.svg "$data/icons/hicolor/scalable/apps/monkey-commander.svg"
desktop-file-install --dir="$data/applications" --set-key=Exec \
  --set-value="\"$PWD/release/monkey-commander\"" installer/monkey-commander.desktop
```

On a Wayland desktop, Live View redraws independently of the file manager. Start Monkey Commander normally and press F11 in Live View to enter or leave full screen. If you used the earlier Ubuntu test launcher that forced XWayland, reinstall the launcher with the commands above to use native Wayland.

Run the finished executable at `release/monkey-commander.exe` (`release/monkey-commander` on Linux/macOS). Cargo uses `target/` for build artifacts; distribute and run the finished build from `release/`. Windows release builds do not open a console window.

Benchmark with a folder containing 50,000 files (ignored by default):

```bash
cargo test -p monkey-commander-infra --release --test big_folder -- --ignored --nocapture
```

### Dependencies

| Crate | Used in | Purpose |
|-------|---------|---------|
| `eframe` | `monkey-commander` | Window and UI (egui) |
| `chrono` | domain, infra, UI | Modification date formatting |
| `regex` | domain, infra | File filtering and search |
| `fs2` | infra | Total and free disk space |
| `notify` | infra | Watching open folders for changes |
| `flate2`, `crc32fast` | infra | ZIP compression and checksums |
| `image`, `webp` | infra | Image conversion (`webp` builds libwebp for lossy WebP) |
| `heic-rs` | infra | Built-in HEIC and HEIF still-photo decoding |
| `sha2`, `serde_json` | infra | Duplicate content verification and DupeHarbor move journals |
| `kamadak-exif` | UI | Capture date and camera details in duplicate photo previews |
| `image` | infra, UI | Icon decoding |
| `windows-sys` | infra (Windows) | SMB connections, clipboard, drag and drop, Recycle Bin, shell icons |
| `resvg` | infra, UI | Rasterizing the SVG logo into a window icon |
| `russh`, `russh-sftp`, `tokio` | infra | SFTP client |
| `suppaftp`, `native-tls` | infra | FTP and FTPS client |

### Platforms

The primary platform is **Windows**, using Segoe UI / Consolas fonts, drives `C:`–`Z:`, and profile folders from `%USERPROFILE%`. The app also builds on Linux/macOS: the root is `/`, fonts come from DejaVu (when available) or egui's bundled fonts, and external file opening uses `xdg-open` / `open`.

## Keyboard shortcuts

### Function keys

| Key | Action |
|-----|--------|
| F1 | Help |
| F2 | Rename |
| F3 | View file |
| F4 | Edit in external editor |
| Shift+F4 | Built-in editor |
| F5 | Copy to the other pane, add PRG or SEQ files to a local or unmounted Ultimate D64, or extract from a D64 or ZIP |
| F6 | Move to the other pane |
| F7 | New folder |
| F8 | Delete |
| F9 | New file |
| F10 | Exit |
| F11 | Show/hide hidden files |
| F12 | Toggle one/two panes |
| Ctrl+Q | Quick view of the file under the cursor in the other pane |

### Navigation and selection

| Key | Action |
|-----|--------|
| `↑` `↓` `PgUp` `PgDn` `Home` `End` | Move the cursor |
| `Enter` | Open folder/file |
| `Backspace`, `Alt+↑` | Parent folder |
| `Alt+←` / `Alt+→` | Back/forward |
| `Tab` | Switch active pane |
| `Space` | Select/deselect item |
| `Insert` | Select/deselect and move down |
| `Ctrl+A` | Select all |
| `Ctrl+S` / `Ctrl+Shift+S` | Select/deselect by mask |
| `Ctrl+Shift+I` | Invert selection of visible items |
| `Ctrl+Shift+P` | Open terminal in current folder (SSH terminal on an SFTP server) |
| `Ctrl+K` | Connect to a server (SMB, SFTP, FTP, FTPS) |
| `Ctrl+C` | Copy files to clipboard (Windows) |
| `Ctrl+X` | Cut files (Windows) |
| `Ctrl+V` | Paste files into current folder (Windows) |
| `Esc` | Clear selection |
| `Delete` | Delete |
| `Ctrl+F` | Search (filter by name) |
| `Alt+F7` | Search files in folder and subfolders |
| `Ctrl+M` | Batch rename |
| `Ctrl+R` | Refresh |
| `Ctrl+T` / `Ctrl+W` | New/close tab |
| `Ctrl+L` | Enter path |
| `Ctrl+Alt+Enter` | Windows Properties |

### Mouse

- `Ctrl+click` / `Shift+click`: select an item/range.
- Double-click: open.
- Right-click: context menu (View, Edit, Rename, Copy, Move, Delete, New folder, New file and, on Windows, Properties).
- **New** in the Windows context menu opens the system list of file types, as in File Explorer: Word, Excel, and other registered types. Windows creates a file in the current folder using the installed program's template and an available name; press F2 to rename it.

### Dialogs

- Viewer: `F3` / `Esc` / `F10` to close.
- Images: Fit, `100%`, `−` / `+`; zoomed images can be scrolled. GIFs display their first frame. Limits: files up to 64 MB, decoded images up to 256 MB and 16384 pixels per side. Images larger than 4096 pixels are downscaled for viewing, as indicated in the title.
- Editor: `Ctrl+S` or `F2` to save, `Esc` / `F10` to close.
- Batch rename: `Enter` to rename, `Esc` to close; token buttons insert `[N]`, `[C]`, etc. at the cursor.
- File search: `Enter` in a field to start, `Esc` to stop/close; in results, `↑` `↓` to select, `Enter` to go to the file, `F3` to view, and `F4` to edit.

### File search (Alt+F7)

Similar to Total Commander's file search: searches the current folder (or selected folders, or all drives from This PC) and subfolders, showing results as they are found.

- **File name**: masks separated by `;` or spaces, such as `*.txt;*.doc`. A mask without `*` or `?` matches part of a name (`report` = `*report*`). Quote names containing spaces. Add exclusions after `|`: `*.log | temp* node_modules\ .git\` (a trailing `\` marks a folder that search will not enter). The `.*` button switches from masks to regular expressions; `Aa` enables case-sensitive matching.
- **Containing text**: streaming search within files of any size, with case sensitivity, whole words, regular expressions (`^`/`$` mark line boundaries), “Does not contain”, and optional UTF-16 LE and Windows-1251 decoding. Results show the line containing the match.
- **Depth** (current folder only through all levels), files only/folders only, hidden and system items, and names inside ZIP archives.
- **Advanced**: size (less than/equal to/greater than, B through GB) and modification date (within the last N minutes through years, or a date range).
- Result actions: Go to file, viewer, external editor, Open, Copy path, and **Files to pane**, which opens results in a tab with names relative to the search folder. All function keys work there; `..` returns to the folder.
- Mask and text history persists between launches; pressing Alt+F7 again restores the last search and its results.

### Batch rename (Ctrl+M)

Works on selected files and folders (or the file under the cursor). F2 with multiple selected items opens the same dialog. The new name combines a **name mask** and an **extension mask**:

| Token | Substitution |
|-------|--------------|
| `[N]` | Name without extension; `[N2]`: second character, `[N2-5]`: characters 2–5, `[N2,3]`: 3 characters starting at 2, `[N3-]`: character 3 to the end, `[N-4-]`: last 4 characters |
| `[E]` | Extension, with the same range syntax |
| `[P]`, `[G]` | Containing folder name / its parent folder name |
| `[C]` | Counter; start, step, and digit count are set in dialog fields or in the mask: `[C10+5:3]` → 010, 015, 020… |
| `[Y]` `[M]` `[D]` `[h]` `[m]` `[s]` | Modification date and time in any combination: `[Y-M-D]`, `[hms]` |
| `[S]` | Size in bytes |
| `[U]` `[L]` `[F]` `[n]` | Following text in UPPERCASE, lowercase, Title Case, or unchanged |
| `[[]`, `[]]` | Literal square brackets |

Next, **search and replace** is applied (multiple replacements separated by `|`: find `IMG_|DSC`, replace with `Photo_|Shot_`; or a regular expression with `$1`, `$2`), followed by **case conversion** of the entire name. Example: the mask `[P]_[C]` with 3 digits renames `DSC0042.jpg` in the `Vacation` folder to `Vacation_001.jpg`.

The Before → After list updates live. Conflicts (duplicate names, existing destinations, invalid characters, `CON`, `NUL`, etc.) are highlighted in red and disable Rename until resolved. Click a row to exclude a file. Name swaps (`a.txt ↔ b.txt`) use temporary names; if something fails, all files regain their original names. **Ctrl+Z** or Undo in the notification reverses the rename. Masks are saved in field history.

## Folder sizes

Select a folder or multiple folders and press **Alt+Enter**, or choose **Calculate folder sizes** from the context menu. **Sizes of all folders** calculates every folder visible in the current pane. Calculation runs in the background and can be stopped with **Cancel size calculation**.

In the Size column, `…` means queued or calculating, and `≥` indicates a partial result because some items are inaccessible or links. The tooltip shows the exact byte count and number of skipped items. Nested and hidden files are included; symbolic links and Windows reparse points are not followed. Size is the sum of file lengths, not disk space used. Results are independent for each tab, participate in size sorting, and are reset when refreshing the list or navigating to another folder.

## File operation behavior

- **F5 into a D64** uses the source extension to choose the Commodore file type. The filename before the extension must fit the 16-byte PETSCII disk name. For example, `demo.prg` becomes `DEMO` of type PRG. File contents are copied byte for byte, including PRG load addresses. Matching names are skipped unless you choose **Overwrite matching files in the disk image**. Monkey Commander saves the batch together using the standard 35-track allocation map, including on supported extended images.
- **Writing to an Ultimate D64** requires an Ultimate connection with both the web and FTP services enabled. If the image is mounted, eject it using **C64 ▾ → Drives → Eject** before pressing **F5**. Monkey Commander checks drive status again before replacing the image and verifies the saved bytes over FTP. If a connection failure interrupts the replacement and leaves a backup, the operation queue shows its path.
- **F5 inside a D64** copies closed PRG, SEQ, USR, and REL files. PRGs retain their load addresses, and REL files export their raw record data. Exported names use the corresponding file extension. Duplicate names get a numbered suffix. Unclosed files and files with unreadable sector chains remain visible in the directory.
- **F5 inside ZIP, 7z, RAR, and tar.gz archives** extracts selected items while preserving subfolder structure. Existing files are skipped or replaced according to the checkbox. ZIP CRC is checked; cancellation or corrupt data does not replace an existing destination file. Unsafe ZIP names are hidden, and extraction through links/junctions is prohibited.
- **F8** or **Delete** moves local items to the Windows Recycle Bin or Linux desktop Trash where supported. Use **Undo** in the notification or **Ctrl+Z** to restore them. If Linux cannot move an item to Trash, it stays in place. If Undo is unavailable, cannot identify the exact item or finds its original name in use, open Trash in your file manager. Undo never overwrites an existing file on Linux.
- **Shift+F8** or **Shift+Delete** deletes permanently. Deletion is also permanent inside archives, on remote connections and on operating systems other than Windows and Linux. Windows clears the read-only attribute before deleting a read-only file.
- **Copying into the same folder** creates a copy with a `- Copy`, `- Copy (2)`, etc. suffix.
- **Multiple sources with a nonexistent destination**: the destination folder is created automatically.
- **Existing files** are skipped by default; the “Overwrite existing files” checkbox enables overwriting. The final message reports how many files were skipped. For **F5** and **F6** to an SMB share on Linux, use a new name. These transfers cannot replace existing files on the share. Deleting a file on the share is permanent once you confirm.
- **Move** first tries `rename`; for another volume or a merge into an existing folder, it copies and then deletes the source. Undo in the notification or Ctrl+Z moves items back (files merged into an existing folder and overwritten files cannot be restored).
- Copying or moving a folder into itself is blocked.
- On Linux, use **F5** to copy files and **F6** to move them. Text fields support **Ctrl+C**, **Ctrl+X** and **Ctrl+V**.
- On Windows, Ctrl+C / Ctrl+X places selected files and folders on the Windows system clipboard; Ctrl+V pastes them into the current folder. Exchange with File Explorer is supported. Cutting moves files only when pasted. Name collisions open a replacement settings dialog; without replacement, existing files are skipped. In text fields, these shortcuts operate on text.
- Files larger than 8 MB are copied in 1 MB chunks, allowing cancellation partway through a file (the incomplete file is removed).

## Project structure

A workspace of four crates separated according to clean architecture principles:

```text
crates/domain/   Data and rules: Entry, sorting, filtering, OpSpec, paths; no I/O
crates/core/     Use cases: tabs (Panel), background listing, operation queue; FileSystem / FileOps / Watcher ports
crates/infra/    Adapters: std::fs, notify, file operations, ZIP, search, clipboard, and Windows icons
src/            egui interface and application composition
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for details, including background folder loading.

## License

Monkey Commander is derived from [Quokka File Manager](https://github.com/Natterum/quokka-file-manager). The [MIT license](LICENSE) credits Natterum for the original software and Monkey Tactics for the Monkey Commander modifications and enhancements.
