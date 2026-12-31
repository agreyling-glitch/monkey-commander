# Live View

Connect your C64 Ultimate with **Ctrl+K**. In its file pane, choose **C64 → Live View**. A separate window shows the C64 picture and plays stereo sound through the PC. You can keep browsing and copying files in the main window.

![Live View showing the C64 picture and controls](../images/live-screen.png "1164 0 29 812 524 | 435 108 Take a single frame. | 435 207 Record or choose recording settings. | 435 297 Arm replay before the moment you want.")

Click the picture to type. At a BASIC `READY.` prompt, try `print 2+2` and press **Enter**. You should see 4. Press **Esc** to release input. Use **F11** to fill the display, then **F11** again to bring back the menus.

Use **Live View reference** for exact settings, performance readings and recording sizes. To save progress you can play again, see **Freeze a game**.

## Start and stop the stream

**Stream** shows the PAL or NTSC picture size. If frames are missing or transfers are slow, look for **LAN multicast** in this menu. To try a direct connection again, choose **Stop stream**, wait for it to stop, then choose **Start stream**. Stopping ends video and audio and clears the replay buffer. The C64 keeps running.

![Pixel sunset over a mountain lake](../images/sunset.png)

The sunset appears before video starts, after it stops or after four seconds without a frame. Check the status bar.

On Linux, if the Ultimate rejects direct video or audio because it can’t resolve the PC’s address, Live View sends one ping to the Ultimate’s Ethernet address and retries the direct connection once. If the same error returns, Live View tries **LAN multicast**. You can leave FTP connected. If no video packets arrive, check the wired address and [Allow Live View through the firewall](#chapter-01).

On Windows, if the Ultimate accepts the stream request but no video packets arrive within four seconds, Live View checks for a matching firewall rule. If one already exists, check Ethernet and click **Restart stream**. If you see **Configure firewall…**, review the C64’s wired address and the rules in the viewer.

**Dismiss** hides the connection help for this stream. Use **Show help** in the status bar to bring it back. See [Allow Live View through Windows Firewall](#chapter-01) for the full walkthrough.

After Windows saves the rules for this C64, Live View restarts the active stream automatically. The confirmation disappears when the first complete frame arrives. If no video packets arrive, connection help takes its place.

![Live View confirming firewall setup while the stream restarts](../images/live-firewall-restart.png)

Native SID resumes if it was running. Live View skips the restart during recording, replay buffering or game tracking. A stopped stream stays stopped until you click **Start stream**.

## Watch two C64s at once

Connect each Ultimate over Ethernet. In each connected pane, choose **C64 → Live View**. Each window shows the machine name and address in its title. Choosing Live View again for the same machine brings its window forward.

On Linux Mint with X11, look for the small chip badge on each Live View taskbar icon. Its colour matches the C64’s connection. The file manager keeps the plain monkey icon. Other desktops may show the launcher icon for all windows.

To give each C64 a distinct colour, press **Ctrl+K**, select the saved connection, choose an **Accent colour** and click **Save**. On Mint with X11, the matching open viewer’s badge changes immediately.

Click the window you want to control. Keyboard and joystick input follow focus. Both streams keep playing, so use **Media → Audio → Mute** to silence either machine. Recording, screenshots and stream controls apply to that window. Closing one leaves the other running.

### Settings for each C64

Live View automatically remembers each C64’s monitor and picture effects, palette, border, audio playback, PC joystick assignments and normal window size. On Windows and X11 it also saves the window position. On native Wayland the desktop controls placement. It uses the Ultimate hardware ID when available and falls back to the Ethernet address and HTTP port. Your existing settings become the defaults for new machines.

Choose **Stream → Live View settings…** in the window you want to change.

- Click another C64’s name to copy its picture, sound and joystick assignments once. Each window keeps its own size and placement.
- **Reset to defaults** restores the shared picture, sound and joystick defaults for this C64.
- **Set as defaults** uses this C64’s settings for new machines and future resets. Other saved machines keep their settings.

Recording quality, capture folders, Quick Commands and drawer height remain shared. These preferences are stored on the PC.

To compare two machines side by side, resize each window before maximizing it. Copy the same picture settings to both, then mute one. If you plan to record the muted machine, select **Original stereo** first.

## Type on the C64

Open **Input → Keyboard** to check the **C64 keyboard** switch. Click it to capture or release the keys. After **Esc**, click the display or refocus the window to resume typing. Unshifted letters appear as capitals in the default C64 character set.

| PC key | C64 action |
| --- | --- |
| Enter | RETURN |
| Backspace or Delete | DEL |
| Insert | INST |
| Home or Shift+Home | HOME or CLR |
| Arrow keys | Move the cursor |
| Ctrl or Alt with a key | CTRL or Commodore |
| F1–F8 | Function keys |
| F9 | RUN/STOP |
| F12 | RESTORE |
| Hold F9 and tap F12 | RUN/STOP + RESTORE |

### Click keys and PETSCII symbols

Use **Media → Picture → Cyberpunk** or show the C64 keyboard with a vintage monitor. Click **Shift** or **CTRL**, then another key. **Shift Lock** stays on until clicked again or focus changes. Click or hold **C=** to press Commodore by itself. Right-click it for the next key combination.

The cursor keys form an inverted T. Left and Up include Shift automatically. The on-screen **MENU** key opens or closes the Ultimate menu.

At BASIC, try **right Shift → S** for a heart in the uppercase/graphics character set. The two Shift keys select the left and right graphic legends. **Input → Keyboard → Switch character set (Shift + C=)** toggles character sets.

For repeated symbols, release held keys and Shift Lock, then open **Input → Keyboard**. Hover over a PETSCII symbol for its key combination and hexadecimal code. Click to type it. This palette also works with the frame hidden.

## Set up a joystick

Open **Input → Joystick** or click the port summary on the bottom bar. Both ports start off. For a first game, click **Port 2** on the **Keyboard keys** row. A checkmark shows the assignment. Test the directions and fire buttons under **Live input**.

On Windows you can choose **XInput 1** for a connected gamepad. Linux supports keyboard joystick controls and the 1351 mouse. Physical PC gamepads require Windows.

| Input source | Movement and fire 1, 2, 3 |
| --- | --- |
| Windows XInput controller | D-pad or left stick and A, B, X |
| Keyboard keys | Arrows and Space, Z, X |

Each source controls one port at a time. On Windows, assign a second pad or the keyboard to the other port for two players. Windows remembers controllers by XInput slot. Select the port in the **Off** row to disconnect it or return those keys to typing.

**Esc** releases input. Choose **Resume input** or refocus Live View. Changing assignments, leaving the window or disconnecting a pad releases held controls.

### When the game expects the other port

**Input → Joystick → Swap ports** changes routing on the Ultimate. The PC assignments stay in place. Look for **Swapped** in amber. Use **Restore ports** to return to normal. The joystick icon beside the camera provides the same shortcut when there’s space.

For special hardware modes, open **Machine → C64 → Swap joystick ports**. Check these settings if the indicators light up but the game ignores your controls.

### Use a 1351 mouse

With compatible firmware such as C64 Ultimate 1.2.1, choose **Input → Joystick → 1351 mouse → Port 1**. Use normal port routing. In GEOS, select the **COMM 1351** driver. You can still assign **Keyboard keys** to port 2.

Click the picture once to capture the pointer. That first click stays on the PC. Move, click or drag, then press **Esc** to release. Adjust **Mouse sensitivity** in the same menu.

Avoid simultaneous remote input clients. Detaching the mouse can also release keys and joysticks held by another client.

## Quick Commands

Click the **keyboard icon** at the far left of the bottom bar or choose **Input → Quick Commands…**. Drag the drawer’s top edge to resize it. The height is remembered across Live View windows and restarts. Small windows limit the height and offer **Commands** and **Macro editor** tabs.

You can also open Quick Commands from the C64 menu, a connected sidebar shortcut or the Windows tray. These open the drawer in that machine’s Live View, or a separate window if Live View is closed.

> [!WARNING]
> Check the machine name and current screen first. Commands arrive as keystrokes. Return to BASIC before sending BASIC commands. Save important work before loading another program, displaying a disk directory or sending `NEW`.

Search by name or command text. Use **Up** and **Down** or click a command name to inspect or edit it. The **play icon** at the right sends the saved command immediately. **Send to C64** sends the editor text without saving it.

**Load and run first program** loads from a disk mounted as device 8. It waits for the C64 to return to the BASIC prompt before typing RUN. **Display disk directory** waits for the same prompt before typing LIST.

To check a D64, D71 or D81 without replacing your BASIC listing, inspect the image with **F3** in the file manager. **Display disk directory** loads the directory from device 8 into BASIC memory. **Clear screen** keeps the program. **New BASIC program** erases it.

### Paste and check a listing

**Paste from clipboard** opens a plain-text preview. Check every line before sending. Each line break presses Return. To leave the last command at the prompt, remove any trailing line break and clear **Return after last line**.

Text is limited to 64 KiB and 80 characters per input line. Unsupported characters stop the whole paste before it starts. Replace smart quotes with straight quotes if necessary.

### Build a macro

Choose **+ New macro** or the copy icon to duplicate an existing command. Give it a unique name. For a simple test at BASIC, enable **Return after last line**, clear **Plain text only** and enter these three lines.

```
PRINT "READY"
{WAIT 1500}
PRINT "GO"
```

Choose **Insert key or wait → Wait for READY** to add `{WAIT READY}` on its own line after a command such as LOAD. Monkey Commander checks the BASIC prompt and cursor on the selected C64. If BASIC reports an error, the prompt cannot be read or 60 seconds pass, the macro stops. Check the C64 screen before trying again.

**Insert key or wait** also adds RUN/STOP, RESTORE, HOME, CLEAR and F1–F8. Give each key or wait its own line. Timed waits use milliseconds, up to 60,000. **Line delay** spaces out steps. **Plain text only** disables special commands.

Click the star to pin a favorite. Assign an unused **Alt+1** through **Alt+9** shortcut to run it in the focused Live View. Choose **Save** to share it across machines. To remove a saved macro, click the trash icon and confirm.

While the drawer is open, typing stays in the editor. Press **Esc** or click the keyboard icon to hide it. Your draft stays available while Live View remains open. Hiding the drawer lets a macro continue. **Stop sending** cancels the remaining steps. It cannot undo keys already sent.

## Machine controls and disk changes

**Machine → C64** offers device information, the Ultimate menu and interactive viewer, configuration, lighting, expansion memory, SID playback and power controls. **Drives** handles mounted media and **Performance** adjusts the C64 processor. See **C64 Ultimate** for the individual operations.

**Pause C64** stops the CPU while hardware timers continue. **Resume C64** restarts it. Save work before changing the video standard, resetting, rebooting or powering off.

When a game requests another disk, wait for drive activity to finish. Use the active set’s controls on the bottom bar or select a side under **Machine → Drives**. **Alt+Left** and **Alt+Right** step backward and forward in the first active set, with drive A first. Close Quick Commands before using these keys.

## Tune the stream

Under **Stream**, choose **Quality** for full picture effects with a 24 ms audio buffer target. **Balanced** picks up the latest frame just before display and aims for 12 ms. **Low Latency** uses lighter live CRT effects and aims for 8 ms. Try Balanced or Quality if sound breaks up.

**Performance diagnostics** separates incoming video from PC display work. If missing or incomplete frames climb, check Ethernet and arrival jitter. If only preview skips rise, try switching off the CRT shader. Compare frame intervals, audio buffering, VIC decoding and GPU timing as you adjust settings.

In **Stream → Performance diagnostics**, **Audio buffer** shows the sound waiting in Monkey Commander. **Est. output latency** shows the audio driver's estimate from the time it requests audio until playback. It excludes the software queue and cannot measure the full delay from a key press to the speakers. A dash means the reading is unavailable.

**Audio underruns** counts each time playback runs out of queued sound and each underrun the driver reports. A pause in the music alone does not count. The counter belongs to this C64 and resets when you start a new stream. If it keeps rising, try **Balanced** or **Quality**.

## Gaming Mode

Choose **Stream → Gaming Mode** or press **Ctrl+F11** while streaming. Live View fills the screen, selects Low Latency and hides the timeline. Press **Esc** to open the game menu. On Windows you can also press **Start** on a connected controller. The C64 continues running.

With the cabinet hidden, regular **F11** fills the display edge to edge. Choose Gaming Mode if circles look stretched. It keeps the picture’s proportions. **Esc** first closes an open replay timeline, so press it again for the game menu.

Use Up and Down to move, **Enter** to select and **Esc** to go back. On a Windows controller, use the D-pad, **A** and **B**. Choose **Resume** to play. **Exit Gaming Mode** or **Ctrl+F11** restores the previous window and latency settings.

Use **Joysticks** to reassign sources. Here **Swap ports** exchanges the two PC assignments. **Display** changes the preset, surround and CRT effect. **Audio** controls volume, mute, visualiser and lights. **Performance → Gaming HUD** shows frame rate, audio buffering, ports, recording and replay status.

The game menu also offers screenshots, instant replay and quick saves for linked checkpoints. For the different save methods and freezer keys, see **Freeze a game**.

## Choose the picture

Open **Media → Picture**. **No frame** gives video the most space. **Hide C64 border** enlarges the 320 × 200 play area. Turn it back off for demos or games that draw beyond it. **Sharp bilinear** smooths edges at fractional scales.

**Colour palette** offers Default, Pepto, Colodore, VICE and Grayscale. **Load custom palette…** imports a 16-colour VICE `.vpl` file. The PC keeps the colours even if you move the file. Adjust brightness, contrast, saturation and scanlines. **Reset picture** keeps the imported palette available under **Custom**.

### Vintage monitors

Choose **Vintage monitor** for a 1702, 1084S, 1802, Trinitron, woodgrain PAL TV or RF TV. Clear **Match picture on selection** first to keep your picture settings. Toggle glass reflections, the keyboard and **Keep cabinet in full screen** separately.

Drag a dial up or right to increase brightness, contrast or PC volume. Drag down or left to decrease it. Double-click to reset. **POWER** blanks the local monitor and mutes playback. The C64, stream, input and recording continue. **As heard** records the mute.

Try **Power animation**, **Screen glow** or **Degauss now**. **Degauss on power-up** repeats the brief wobble when you turn the monitor back on. **Transformer hum** adds a quiet PAL or NTSC hum. Cabinet artwork, reflections, animation and hum stay out of captures.

### Save a look and shape the signal

Use **Monitor presets** to change colour and effects independently of the cabinet and C64 timing. Try **Modern LCD** for clean pixels. Use **Save as Custom** to keep one personal preset and **Custom** to recall it.

Under **Advanced CRT**, compare **Aperture grille** stripes, **Shadow mask** dots and **Slot mask** bars. Try 2× mask size and 40% strength. Curvature bends corners, bloom spreads highlights and edge shading darkens corners. Raise scanlines to see **Beam spread** soften bright areas.

**Analogue signal** adjusts warmth, colour bleed, horizontal softness, phosphor persistence and noise. Watch a scrolling scene to judge persistence. Changing these effects enables **CRT shader**. Toggle it off for comparison or use **Reset CRT** and **Reset signal** to reset each group.

## Balance the sound

Under **Media → Audio**, adjust the PC volume or balance, mute playback, swap channels or mix to mono. **Reset playback settings** restores full, centred stereo. If the audio feed fails, try **Restart audio** when available.

### Change the Ultimate mix

Open **Media → Audio → Audio & SID settings…**. The left and right meters on all three tabs show the incoming mix before PC playback controls. **Refresh** reads the current settings from the C64. Click any screenshot below to enlarge it.

> [!WARNING]
> Changes apply immediately on the C64 and affect recordings. To keep them after a restart, choose **Save all settings to flash…**. Confirm only if you want to save the **entire Ultimate configuration**, including changes outside Audio.

### Mixer

![Mixer tab with six presets, a master volume slider and separate volume, pan and mute controls for the two UltiSIDs and both sockets](../images/live-sid-mixer.png)

Use **Master** for overall volume. Adjust each source with its sliders and click the speaker to mute or unmute it. Choose **Sampler, drives & tape** to see the other channels.

### Mixer presets

| Preset | What it changes |
| --- | --- |
| **Stereo SID** | Pans the two SIDs left and right. |
| **Mono SID** | Centres both SIDs. |
| **Music only** | Mutes the drives and tape. |
| **Real SID only** | Uses the sockets. Requires a working physical SID. |
| **UltiSID only** | Uses the emulated chips. |
| **Default** | Restores the mixer defaults. |

### UltiSID

![UltiSID tab comparing the filter curve, resonance, combined waveforms and digital sample level for both emulated chips](../images/live-sid-ultisid.png)

Each column controls one emulated chip. Choose a value in that chip’s column to change its sound. Click a **SID address** such as **$D400** to open **Routing & sockets**.

### Routing & sockets

![Routing and sockets tab with automatic SID configuration enabled, four base addresses and read-only chip detection](../images/live-sid-routing.png)

Choose a **Base address** for each source. The **Chip** column shows which chips the C64 detects. Open **Split & mirror settings** for address ranges or **Socket details** for read-only information.

With **Automatic SID configuration** enabled, the player can override chip selection, addresses and pan for each tune. Click **Auto SID on** in Mixer or UltiSID to jump to this setting.

## Watch the music

Play a SID file on the Ultimate, then open **Media → Audio → SID visualiser**. Drag the top edge to resize the panel. **Spectrum** shows 64 bands per channel. **Scope** graphs the actual stereo signal. **Waterfall** traces frequency over time, newest at the top. The meters show average power and peak markers.

These readings follow the live mix before PC volume, mute and hum, even during replay. **Lights** makes the screen surround respond to the music. **Audio-reactive lighting** works with the panel hidden. For physical LEDs use **Machine → C64 → Lighting…**.

### Now playing

Click **Now playing** on the Live View status bar to show the current SID, estimated time and next file for this machine. Click it again to hide the drawer. **Open SID queue** brings the player forward. File and subtune changes open a playback review there.

In **Tools → SID player → Live View**, choose **SID Studio** to open the register display or **Hardware mixer** to inspect the device mix. The player shares the open Live View stream. Closing the drawer leaves the stream and playback running.

If the next tune starts while the drawer is closed, check [Advance at a known song length](#chapter-04). Switch off **Auto-advance** before starting a game on that C64.

### Native SID music

**Voices** follows the 6510 processor as it writes to the primary SID registers at `$D400–$D418`. **Ultimate Ident Service** only helps find the C64. The register values come from the debug stream.

On the C64, open **Disk File Browser** and press **F2** (**SHIFT + F1**). Scroll down to **Data Streams** and press **RETURN**. Set **Debug Stream Mode** to **6510 Only**. Exit and save if you made a change. Use a trusted network because the stream may multicast CPU activity.

![The C64 Ultimate’s Data Streams menu shows Debug Stream Mode set to 6510 Only.](../images/c64u-debug.png)

In Live View choose **Media → Audio → Native SID music** or **Voices → Native SID**. Play a tune on the C64. The picture and stereo sound can work even if the firewall blocks the separate debug stream from UDP port 6510.

Under **Voices**, **Overview** shows three keyboards, gate indicators and envelope settings. Dashes mean a value has yet to be observed since connection or packet loss. **Waveforms** reconstructs the oscillators. **Envelopes** estimates attack, decay, sustain and release from gate changes.

**Piano Roll** groups pitches into note bars. Select V1–V3, change **Thickness** or hover for pitch and duration. **Pitch Trace** shows slides and vibrato in separate lanes. Choose 5–30 seconds of history. **Filter** shows cutoff, resonance, volume and routing. **Registers** flashes changed bytes. Hover for a register’s function.

### SID Studio

![SID Studio showing the monitor, voice displays and piano roll](../images/sid-studio.png "1086 0 61 1086 900 | 633 111 Reconstructed oscillator shapes | 1013 202 Estimated volume envelopes | 690 352 Spectrum of the actual sound | 639 553 Piano roll with one color per voice")

With Native SID active, click **SID Studio** to see the monitor, voice displays, spectrum, meters, filter and piano roll together. Studio has its own **Lights** switch. Press **F11** for full screen or scroll down in a small window.

**Exit Studio** returns to Voices with the feeds running. **Stop Native SID** ends the register display while video and stereo sound continue. Replays and recordings contain picture and sound only.

### Connect a local SID player

With Native SID off, select **SID visualiser → Voices → Listen**. A local player or bridge can send one 25- or 32-byte binary UDP snapshot beginning at register zero ($D400) to `127.0.0.1:11003`. Values expire after a second without updates. Choose **Disconnect** or leave Voices to close the listener.

## Take a screenshot

Click the camera, choose **Capture → Screen shot** or press **Alt+F2**. Paste the picture into another app. For a timestamped PNG as well, enable **Capture → Capture to folder** and choose a folder before taking the shot. Toggle this option off and on to change folders.

Screenshots use the displayed picture, including its colours. To capture a particular replay frame, pause the timeline and step to that frame first. Read the status bar for the clipboard result and file location.

To include the entire app window, menus or cabinet, use your desktop’s screenshot tool, such as Snipping Tool on Windows.

## Record a movie

Wait for both video and audio. Open **Capture → Recording settings** before recording. The same options apply when you export a replay.

- **Original C64 output** keeps the unfiltered picture. **As displayed** follows the current palette, border and effects. Menus, keyboard and cabinet stay out of the video.
- **Original stereo** keeps the incoming mix. **As heard** follows playback controls including mute. **Save lossless stereo WAV** adds a separate original 16-bit stereo file.
- **Native** records at source size, or 320 × 200 for As displayed with the border hidden at the start. Choose 720p, 1080p, 1440p or 4K to show more CRT detail. Black bars preserve the picture’s proportions.

Choose **Capture → Start recording…** and pick a folder if prompted. Look for the red recording indicator. Choose **Stop recording** when finished. Linux saves an MKV and Windows saves an MP4. See [Capture formats and space](#chapter-12) before making a long recording. PAL/NTSC switching stays locked during capture.

Native video encodes as it arrives. Scaled output needs about 180 MB per minute of temporary space in addition to the movie and optional WAV. Encoding starts after Stop. Keep watching while it finishes and wait for the saved path before starting another recording.

## Save an instant replay

Wait for live video and audio. Before the action starts, enable **Capture → Instant replay** and choose a folder if prompted. The rolling buffer starts at **30 s**. Choose **1 min** or **3 min** for longer history. Allow up to 100 MiB per 30 seconds plus any clip under review.

Press **Alt+F3** to save the latest 30 seconds of live footage with a last-frame PNG. Video replays use MKV on Linux and MP4 on Windows. **Hide** keeps buffering. **Capture → Replay timeline** brings back the controls. Turning off Instant replay discards the buffer.

### Trim a clip

1. **Find the moment**
   Click **Pause** or drag the timeline. You’re reviewing a fixed copy. The C64 and live recording keep running while PC input to the game is suspended.
2. **Choose the frames**
   Step with **−1** or **+1**. **Play** uses sound at 1×. Half and quarter speed are silent. Set **Mark in** at the start and **Mark out** at the end.
3. **Export**
   **Save clip** writes a video and a first-frame PNG. Choose **GIF** on either platform for a silent loop at 12.5 frames per second. Exports play at original speed.

Replay keeps the original video and stereo. Recording settings and current effects are fixed when export starts. Change them and export again from the same timeline. **Cancel** discards an unfinished export. **Go live** returns to the current picture and sound. Click the picture to resume input.
