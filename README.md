<p align="center">
  <img src="assets/monkey-commander.svg" width="120" alt="Monkey Commander logo">
</p>

<h1 align="center">Monkey Commander</h1>

<p align="center">
  <b>A dual-pane Windows file manager with live video and stereo audio from your C64 Ultimate, plus tools for Commodore disk images.</b>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#keyboard-shortcuts">Keyboard shortcuts</a>
</p>

Keep Live screen open while you copy files between your PC and the Ultimate over FTP. Press **F3** to inspect a D64, D71, or D81 directory, or open a D64 like a folder to extract files and add PRG or SEQ files. Local disk images work even when the Ultimate is off.

Built with Rust and [egui/eframe](https://github.com/emilk/egui), Monkey Commander supports tabs, F1–F12 shortcuts, and background file operations.

The Windows executable is `monkey-commander.exe`. For changes since the fork, see the [Monkey Commander enhancement history](CHANGELOG.md).

## Features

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
  **Move to archive** puts extra copies in a `Duplicates` folder inside the folder you scanned. Change its name under **Settings → Search → Duplicate media → Duplicate folder name**. **Undo last move** can restore an earlier batch after you change the name and skips occupied paths. To share new move journals with the standalone DupeHarbor app, choose its original folder name, `DupeHarbor Duplicates`. You can also send copies to the Windows Recycle Bin where supported and restore them through the Recycle Bin.
- 📁 **Copy, move, delete** — with F5, F6, F8, `Ctrl+C` / `Ctrl+V` or drag and drop, also to and from other programs. Big jobs run in the background, and you can pause or cancel them.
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

### Fits into Windows
- 🖱️ **The usual Windows menu and Properties** — every command you know from Explorer is one click away.
- 💽 **Drives and devices** — free space at a glance; USB sticks, memory cards and phones show up as soon as you plug them in.
- 🌐 **Servers** (`Ctrl+K`) — on Windows, choose **SMB** and enter `\\nas4` to browse the server’s published file shares. Double-click a share to open it, or enter `\\nas4\photos` to open it directly. Enter a username and password to use another account, or leave both blank to use your Windows account. The dialog also supports SFTP, FTP and FTPS.
- 📌 **Tray icon** — keep Monkey Commander running in the background.
- **C64 Ultimate** — press `Ctrl+K`, choose **Ultimate**, enter the device hostname or IP, and connect. Enable the Ultimate’s **Web Remote Control Service** and **FTP File Service**. Right-click a PRG, CRT, SID, or supported disk image in a local folder, on an SMB share, or in the Ultimate’s FTP pane and choose **C64 Ultimate…**. Run a program, play a tune, or mount a disk in an enabled drive. To keep game saves, use F5 to copy the image to the Ultimate, select the device copy, and enable **Save disk writes to the image on the Ultimate** before mounting it. **Tools → C64 Ultimate…** shows mounted disks and lets you eject them.
- **Tools → C64 Ultimate…** also shows the software IEC drive’s device number, partitions, and last DOS status, along with printer emulation and the cartridge configured for startup. Expand **Device details** for the firmware, FPGA, C64 core, build, and REST API versions. **Refresh status** reads the latest values from the selected Ultimate.
- To start a cartridge, right-click its `.crt` file and choose **Run Cart**. In an Ultimate FTP pane, the cartridge runs on that device. For a local or SMB file with several Ultimates connected, choose the device from the **Run Cart** submenu. Starting a cartridge replaces the program currently running on the C64.
- **C64 ▾ → Freeze to CRT…** is a prototype for the PAL OneLoad64 version of **Wizball** on C64 Ultimate firmware 1.2.1. Choose a local filename while the game is running. The game pauses briefly during capture, then continues. Right-click the saved file and choose **Run Cart** to return to that point. The cartridge contains the CPU interrupt frame, RAM, colour RAM, and the display and timer settings used by this game. Capture mutes the SID until play resumes. Run Cart also updates the loader of older local Wizball checkpoints during upload, preserving the file on disk. SID envelopes can sound different immediately after loading. Other game cartridges need separate support.
- To restart the C64, open **Tools → C64 Ultimate…**, choose **Reset C64** or **Reboot C64**, and confirm. Both stop the running program. **Reset C64** keeps the active cartridge. **Reboot C64** reloads the saved cartridge configuration, which is useful after running a temporary CRT.
- In **Tools → C64 Ultimate…**, choose **Press menu button** to open the Ultimate menu on the C64. Press it again to return to the C64 screen. To shut down the machine, choose **Power off C64** and confirm the selected device.
- In a connected Ultimate FTP pane, use the purple **C64 ▾** button beside **Refresh**. **Live View** opens the viewer, **C64 Ultimate Menu** presses the menu button on the device, and **Information** opens the full C64 Ultimate window. Reset, reboot, and power off each ask for confirmation.
- Press **F3** on a SID file to inspect its credits, subtunes, SID chip model, video standard, and addresses. To play music, right-click a `.sid` file in a local folder, SMB share, or connected Ultimate FTP pane and choose **Play SID**. If several Ultimates are connected, choose the destination from the submenu. Open **C64 ▾ → Pause / resume SID** to freeze playback and open the Ultimate menu. Choose it again to close the menu and continue the tune. This uses the Ultimate’s **User Interface Settings → Interface Type → Freeze** setting. In **Overlay on HDMI** mode, Pause uses the player's Space shortcut, which requires a keyboard-responsive tune. **Stop SID (reset C64)** ends either a playing or paused tune with a soft reset. Previous/next subtune and fast forward use the player’s keyboard shortcuts. The controls become available after Monkey Commander starts a SID on that connection. [Ultimate SID player keys](https://github.com/GideonZ/1541u-documentation/blob/master/faq.rst#how-do-i-use-the-built-in-sid-the-ultimate-c64-sid-player)
- **Live screen** — connect the Ultimate’s Ethernet port to your network, then connect to its wired IPv4 address using **Ctrl+K → Ultimate**. Open **Tools → C64 Ultimate…**, select the device, and choose **Live screen** to watch the C64 and hear its stereo sound through your PC’s default audio output. **Stream → Mute** silences playback while the picture continues. If the Ultimate cannot resolve the PC’s Ethernet address for video, the viewer uses **LAN multicast**. **Stream → Stop stream** stops the picture and sound and leaves the viewer open. Choose **Stream → Start stream** to resume, or click the viewer’s **X** to stop both feeds and close the viewer. [Windows Firewall setup](#live-screen-firewall-setup-on-windows)
- **Live screen** opens in its own window and dismisses the device dialog. Click either file pane to browse or use **F5** to copy files, including over FTP, while video and audio continue. You can reopen and close **Tools → C64 Ultimate…** during playback. Drag an edge or use the title bar’s **Maximize** button to enlarge the picture. The picture scales to the area beneath the menu bar. Open **Stream** to see the incoming PAL or NTSC dimensions.
- In **Live screen → Picture**, choose **Cyberpunk** for the monitor and clickable keyboard, or **No frame** to give the picture the full viewing area. The viewer remembers your choice. Click the purple **MENU** button to the right of the space bar to open or close the Ultimate menu.
- Click the pictured keys to type while the stream is running. Click **Shift**, **CTRL**, or **Commodore** before another key to send a combination. **Shift Lock** stays selected until clicked again or focus leaves the viewer.
- Open **Keyboard** and click a symbol in the **PETSCII** palette to type graphics such as ♥, ♠ and ▌. The palette stays open for repeated clicks and works with the monitor frame hidden. On the pictured keyboard, click **Shift** or **Commodore** to reveal the available graphics, then click a key. For example, **Shift → S** types ♥ in the C64 uppercase/graphics character set. At the BASIC prompt, **Switch character set (Shift + C=)** toggles between uppercase/graphics and lowercase/uppercase.
- Select **Picture → Hide C64 border** to enlarge the 320 × 200 game or text area. Select it again to see graphics that games and demos draw in the border.
- Press **F11** in **Live screen** or choose **Picture → Full screen** to fill the display with the active C64 picture. **F11** returns to your previous window and picture settings. In the windowed viewer, the bottom status bar shows command results, stream health, and keyboard capture.
- Open the **Picture** menu to adjust **Brightness**, **Contrast**, and **Saturation**. **Sharp bilinear** softens pixel edges when scaling between whole-number sizes. **CRT shader** adds scanlines and a subtle phosphor pattern. You can switch either effect on or off, including on the last frame after stopping the stream. Changes are saved on the PC. **Reset picture** turns both effects off and restores neutral colors.
- From **Live screen**, choose **C64 → Press menu button** to open or close the menu on the Ultimate. **Reset C64**, **Reboot C64**, and **Power off C64** each ask for confirmation.
- Focus the **Live screen** window to type on the C64 with your PC keyboard. At the BASIC prompt, try `print 2+2` and press **Enter**. The default C64 character set displays unshifted letters as capitals. **Esc** releases the keyboard and leaves the preview open. To resume typing, switch away and back or choose **Keyboard → C64 keyboard**.
  - **Enter** sends RETURN, **Backspace** or **Delete** sends DEL, and **Insert** sends INST. Use the arrow keys to move the cursor, **Home** for HOME, and **Shift+Home** for CLR.
  - **F1–F8** send the C64 function keys. **F9** sends RUN/STOP and **F12** sends RESTORE. For C64 key combinations, hold **Ctrl** for CTRL or **Alt** for the Commodore key while pressing the other key.
- **Multi-disk games** — connect using **Ctrl+K → Ultimate**, then mark two or more disk images in its FTP pane. Choose **Tools → Create disk set…**, or right-click a marked image and choose **Create disk set…**. Arrange the images with **Move up** and **Move down**, choose an empty drive, and click **Mount first disk**. When the game asks for another disk, use **Next disk** or **Previous disk** in **Tools → C64 Ultimate…**. The C64 keeps running while the drive changes images. Disk sets use read-only mounts and stay available for that Ultimate connection after you close the dialog.
- ⌨️ **Your own shortcuts** — change any keyboard shortcut in Settings.
- **Color themes** — open **Settings → Appearance → Theme** to choose from 16 palettes, each available in light and dark variants.
- **Transfer settings** — use **Export…** in Settings on one computer and **Import…** on the other. This transfers favorites, shortcuts, appearance, saved server profiles, and your duplicate folder name. The receiving computer keeps its open tabs. Enter saved passwords again on the new computer.

## Installation

To test Monkey Commander on Windows, run `release/monkey-commander.exe` from this checkout after completing the build below.

Download the Windows x64 MSI or extract the portable ZIP from the [Monkey Commander website](https://commander.monkeytactics.com/#download). Choose **Help → Check for updates** to check the latest GitHub release. If a newer version is available, you can download and open its verified Windows installer directly from Monkey Commander. The app closes when Setup opens. Running setup from a portable copy installs the application separately.

### Live screen firewall setup on Windows

Select **Configure firewall after installation** in the MSI, or open **Live screen → Stream → Configure firewall…** at any time, including in the portable version. Confirm the Ultimate's wired IPv4 address, review the adapter and network profile, and approve the Windows administrator prompt. Then start or restart the stream. Run setup again if you move the executable or change networks. Uninstalling the MSI removes the setup-created rules for its installed executable.

For manual setup, use the following PowerShell instructions.

Live screen receives two inbound UDP streams from the Ultimate. On firmware 1.2.1, the device sends video from port **53248** and stereo audio from port **54272**. Monkey Commander chooses its **local** receiving ports each time you open the preview. Use the C64’s ports as **remote ports** in Windows Firewall.

Keyboard control uses Monkey Commander’s outgoing HTTP connection to the Ultimate’s **Web Remote Control Service**. The two inbound rules below cover the picture and sound.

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
   $streams = [ordered]@{ VIC = 53248; Audio = 54272 }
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

3. Verify the active rules, then open **Live screen**. Play a SID tune or a game that makes sound. An idle BASIC prompt is normally silent. The viewer automatically retries if audio packets stop arriving or the playback device stops responding. To switch to the current Windows default output or recover sound immediately, choose **Stream → Restart audio**. The picture keeps playing. If **No audio packets** persists, check the audio rule’s executable, adapter, profile, and remote port.

   ```powershell
   $liveRules = Get-NetFirewallRule -PolicyStore ActiveStore -Name $ruleNames
   $liveRules | Format-Table DisplayName, Enabled, Direction, Action, Profile
   $liveRules | Get-NetFirewallPortFilter | Format-Table Protocol, LocalPort, RemotePort
   $liveRules | Get-NetFirewallApplicationFilter | Format-Table Program
   ```

To remove these two rules, run `Remove-NetFirewallRule -Name $ruleNames` in the same elevated PowerShell session. [Microsoft’s firewall rule reference](https://learn.microsoft.com/en-us/powershell/module/netsecurity/new-netfirewallrule)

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
| `Ctrl+K` | Connect to a server (SMB on Windows, SFTP, FTP, FTPS) |
| `Ctrl+C` | Copy files to clipboard |
| `Ctrl+X` | Cut files |
| `Ctrl+V` | Paste into current folder |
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
- Right-click: context menu (View, Edit, Rename, Copy, Move, Delete, New folder, New file, Properties).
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
- **Writing to an Ultimate D64** requires an Ultimate connection with both the web and FTP services enabled. If the image is mounted, eject it using **Tools → C64 Ultimate…** before pressing **F5**. Monkey Commander checks drive status again before replacing the image and verifies the saved bytes over FTP. If a connection failure interrupts the replacement and leaves a backup, the operation queue shows its path.
- **F5 inside a D64** copies closed PRG, SEQ, USR, and REL files. PRGs retain their load addresses, and REL files export their raw record data. Exported names use the corresponding file extension. Duplicate names get a numbered suffix. Unclosed files and files with unreadable sector chains remain visible in the directory.
- **F5 inside ZIP, 7z, RAR, and tar.gz archives** extracts selected items while preserving subfolder structure. Existing files are skipped or replaced according to the checkbox. ZIP CRC is checked; cancellation or corrupt data does not replace an existing destination file. Unsafe ZIP names are hidden, and extraction through links/junctions is prohibited.
- **Delete** (F8, Delete) moves files to the Windows Recycle Bin; Undo in the notification or Ctrl+Z restores them. **Shift+F8 / Shift+Delete** deletes permanently (deletion is always permanent on other operating systems). Read-only files are deleted after clearing their attribute.
- **Copying into the same folder** creates a copy with a `- Copy`, `- Copy (2)`, etc. suffix.
- **Multiple sources with a nonexistent destination**: the destination folder is created automatically.
- **Existing files** are skipped by default; the “Overwrite existing files” checkbox enables overwriting. The final message reports how many files were skipped.
- **Move** first tries `rename`; for another volume or a merge into an existing folder, it copies and then deletes the source. Undo in the notification or Ctrl+Z moves items back (files merged into an existing folder and overwritten files cannot be restored).
- Copying or moving a folder into itself is blocked.
- Ctrl+C / Ctrl+X places selected files and folders on the Windows system clipboard; Ctrl+V pastes them into the current folder. Exchange with File Explorer is supported. Cutting moves files only when pasted. Name collisions open a replacement settings dialog; without replacement, existing files are skipped. In text fields, these shortcuts operate on text.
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

Monkey Commander is derived from [Quokka File Manager](https://github.com/Natterum/quokka-file-manager). The original copyright notice is included in the [MIT license](LICENSE).
