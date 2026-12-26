# Troubleshooting

Start with the first check that fails. File browsing, device control and live video use different connections. You can usually narrow down the cause without restarting the C64.

| What to check | What a pass tells you |
|---|---|
| **Ctrl+K → Test connections** | The C64’s web service answers. |
| **Connect** and open a folder | FTP login and a directory transfer work. |
| **C64 → Information** | You can read machine status. |
| A changing Live View picture | Incoming video reaches the PC. |

## No C64 in the results

Check **Network Services & Timezone → Ultimate Ident Service**. If you just enabled it, save your work and restart the C64. **Find Ultimate devices** sends a broadcast to UDP 64. A VPN, guest network or separate subnet can block it.

To connect without discovery, check **Wired Network Setup** or **Wi-Fi Network Setup** on the C64. Enter the address under the matching interface in **Ctrl+K**.

An empty address or `0.0.0.0` means you still need a working network connection. Check the cable or Wi-Fi connection and DHCP. If both machines can reach the internet but cannot see each other, check whether the access point isolates clients.

## Test connections says Offline

![C64 Ultimate Services with Web Remote Control Service highlighted and Enabled at right](../images/c64u-web.png "384 31 0 322 64 | 268 47 Test connections checks this service.")

Hover over the status for the HTTP error. Confirm the address and **HTTP port**. Enable **Web Remote Control Service** on the C64, save the change and exit its menu. Check the device password if you see a permission error.

For a simple read-only check, enter `http://192.168.1.64/v1/info` in a browser on the same PC, substituting your C64’s wired address. A response with the product and firmware confirms the web service. A password-protected device can return **403 Forbidden** to the browser. Retest with the password in Monkey Commander.

**Cannot pair addresses** means two responding interfaces didn’t supply matching IDs. Start with the single address shown on the intended C64. Verify the second interface before adding it back. Never guess which machine owns a saved address.

## Online, but Connect fails

**Online** tests HTTP. Check **FTP File Service**, FTP port 21 and the sign-in fields separately. The C64’s FTP client is for outgoing connections. A blank user means anonymous. Use the C64’s device password if configured. If the login works but a listing stalls, check whether the network allows FTP data connections.

If you can see files but there’s no **C64** button, check **Protocol**. Create a **C64 Ultimate** profile if you connected as plain FTP. Open the C64’s own tab. A local folder in the same pane has no C64 button.

For a NAS or other server, check the protocol, port and credentials in **Connections**. For SMB, open a share before copying. For SFTP, verify any changed server key with its owner.

## The connection dropped

Check **Ctrl+J** and the destination folder before retrying a transfer. A partial file may already exist. Press **Ctrl+R** for a fresh listing. If you were moving files, check the originals too. Compare a local copy before deleting anything.

Check the address again after a router or C64 restart. Reconnect to use **Auto fallback**. If the wired address changed, update the profile and repeat Live View firewall setup. Run discovery again to restore Wake.

### The machine won’t wake

Check standby power, the C64’s Wi-Fi connection and **Wake On Wi-Fi**. Ethernet can be your preferred route once the machine starts. The wireless MAC is still needed to wake it.

With the C64 on, use **Find Ultimate devices → Use this device** and look for the Wi-Fi MAC. Save the profile again. If the network blocks wake broadcasts, switch the C64 on locally. Ordinary **Connect** only attempts login.

## Live View shows a sunset

The sunset is a waiting screen. Read the message at the bottom. If a stream stopped, choose **Stream → Start stream**. If the picture is black inside a vintage monitor, check the monitor’s **POWER** switch too.

1. **Check the route**
   Plug in Ethernet on the C64. Confirm the wired address under **Ethernet** in the profile, even if Wi-Fi file browsing works. Reconnect after correcting it.
2. **Check the rules**
   Run **Stream → Configure firewall…** for this executable and this C64’s wired IP. Verify the adapter and network profile. Restart the stream. See **Getting started** for the three UDP source ports.
3. **Compare the feeds**
   Sound with no picture points to video, UDP 53248. Video without audio packets points to UDP 54272. If **LAN multicast** is shown, the local network must pass multicast traffic.

If one of two C64s works, check the second profile’s IP and firewall rules separately. Each Live View window belongs to a specific machine.

## The picture stutters

Open **Stream → Performance diagnostics**. Increasing incomplete frames suggest lost or late data. Try a wired connection for the PC and pause other large transfers. If only preview skips increase, reduce PC rendering work by turning off **CRT shader**.

Try **Balanced** or **Quality** if sound breaks up in **Low Latency**. Compare one change at a time. Leave Gaming Mode before comparing your usual settings. Use [12 · Live View reference](#chapter-12) to interpret the counters.

## No sound or no SID voices

Test with a program known to produce sound. Under **Media → Audio**, check Mute, volume, balance and **Restart audio** when offered. Check the Windows output device. If the meters move, check PC playback and monitor power before changing the C64’s mixer.

If the meters stay flat with audio arriving, inspect **Audio mixer…**. A real SID preset needs a working physical chip. Check the selected sources and routing. Hardware mixer changes also affect recordings.

If stereo works but the voices stay blank, turn on [Native SID music](#chapter-05). Check **Data Streams → Debug Stream Mode → 6510 Only** and the firewall rule for UDP source port 6510. **Ultimate Ident Service** affects discovery alone.

Play a tune that writes to the primary SID. Dashes can mean the program hasn’t written that register since tracking began. If Monkey Freeze also waits for data, run firewall setup again to include the debug stream.

## Keys, controllers or mouse go astray

Press **Esc** to release input in ordinary Live View. In Gaming Mode it opens the game menu. In Quick Commands it closes the drawer. Select the correct window, return to live playback and click the picture to recapture.

If typing moves a joystick, check **Input → Joystick** for a keyboard assignment. Check the port indicators while moving the stick. A game that ignores input may expect port 2 or have the hardware ports swapped. See **Live View** before changing both assignments.

For a 1351 mouse, use firmware 1.2.1 or later and the matching mouse driver in the C64 software. The first click captures the pointer. Press **Esc** to get it back.

### The C64 seems paused

Closing the interactive viewer or a tray popup can leave the device menu open. Choose **Close menu** in the viewer or **Close device menu** in the tray. For an intentional CPU pause, choose **Resume C64**. If a freezer is active, follow its **Resume** instructions first.

## Disk problems

**No disk swaps available.** Check the drive letter, mounted path and active set. If the current disk belongs to a saved set, open **Disk sets…** and choose **Use mounted disk**. Avoid **Mount & Run** mid-game. It starts the program again.

**My save disappeared.** A temporary mount loses changes on eject or remount. A writable PC image creates a separate copy on the Ultimate. Reopen that copy. Check the drive number, write mode and free space before saving again.

**Can’t add a PRG.** Wait for activity to stop, eject the disk and open a standalone D64 in the other pane. Use **F5**. For a protected or unusual image, preserve it and create a blank D64 for your files.

## A save or recording is unavailable

**Play is disabled.** Check the target C64 and the selected version’s path. Reconnect a share or Ultimate that holds the file. Check that a library entry from Assembly64 has an available release file. A catalog entry can outlive its source.

**A saved game will not load.** Check the save method, exact game version, PAL requirements and expansion configuration. Some mounted-disk captures are for inspection only. Preserve all companion files and review **Freeze a game** before resetting or replacing a slot.

**Recording or replay is unavailable.** Wait for both live video and audio, finish any export and check the capture folder and free space. Choose **Original stereo** if you want the incoming sound while monitoring on mute. Enable Instant replay before the moment you want to save.

## An expansion transfer failed

Leave the current program idle. Check **Transfer diagnostics**. Keep the recovery image and note any path shown under `/Temp`. Check FTP, Telnet Remote Menu, free space and the DMA service for writes. A Telnet password prompt or another menu session can prevent verification.

A verification failure can leave changed memory. Check the target, mode and capacity before **Restore backup…**. A settings profile cannot recover the bytes. See **C64 Ultimate → Back up expansion memory**.

## Find help and recover the guide

Press **F1** in the main window for shortcuts. **Ctrl+P** searches commands. For a problem report, note the app version in **Help → About Monkey Commander**, C64 firmware, steps, exact message and affected file type. Remove credentials and private addresses from screenshots or copied reports.

Open **Help → User guide** again after restarting Monkey Commander. Keep the app open while reading. Click an image to enlarge it. Use **A−**, **A** and **A+** for text size or the printer button for paper or PDF.

In the app, **Edit chapter** opens an editable Markdown file. Save as UTF-8 to refresh. In installed and portable builds, back up `%APPDATA%\Monkey Commander\manual` before editing. To restore one bundled chapter, close the app, move that chapter outside the folder and reopen the guide after starting the app again.

The standalone HTML and PDF are reading copies. The HTML has search, zoom and print controls. Open the guide from Help for editing and saved text size. To recover other preferences, see [11 · Settings reference](#chapter-11).
