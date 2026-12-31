# Hardware and firmware

Which version do I need? Start with the job you want to do. Reading a disk directory on your PC needs no C64. Copying it to an SD card needs a file service. Steering a game from the PC also needs remote input. These are independent tests.

This edition covers Monkey Commander on Windows and Linux with the Commodore 64 Ultimate. We checked web status and FTP listings on two C64 Ultimates with firmware **1.2.1**, C64 core **1.50** and REST API **0.1**. The version tables also draw on published firmware changes. Test results for individual games appear separately in **Freeze a game**.

## Identify your hardware

| What you have | Where to start |
|---|---|
| Windows or Linux PC | Inspect files, create D64s, check archives, build a local library and edit settings. Online catalogs need internet access. |
| Commodore 64 Ultimate | Use the C64 Ultimate profile. Follow chapter 01 for network and firewall setup. |
| Another Ultimate 64 model | Verify the model, REST commands and configuration groups it exposes. Features and version numbers can differ. |
| Original C64 with an Ultimate peripheral | Check the peripheral’s own manual. Remote file or drive access does not guarantee a C64 video stream or remote keyboard hardware. |
| Original C64 alone | Prepare compatible media on the PC. The original machine has no built-in Ultimate network services. |

Commodore lists the Breadbin and Slimline editions on its [Download Center](https://commodore.net/downloads/). Choose the exact product before downloading firmware. Use only the supplier’s package for that board. Do not install a package for another Ultimate product on the strength of a similar version number.

### Read the numbers

Open **C64 → Information → Firmware and versions**. Compare it with **System Information** on the physical machine. Record all displayed numbers when diagnosing two machines that behave differently.

- **Firmware** identifies the device software. This is the number to compare with release notes.
- **FPGA** identifies the programmable hardware image. The **C64 core** identifies the C64 implementation in it.
- **Build** distinguishes revisions. Some older releases omit this detail.
- **REST API** identifies the web interface. Two machines can both say 0.1 and still offer different commands.

## Commodore firmware by feature

| Release | What changes for you |
|---|---|
| 1.0 series | Early systems may display 3.14. Test web status and an FTP listing separately. |
| 1.1.0 | Adds support for a USB mouse connected to the Ultimate. This alone does not enable the PC pointer in Live View. |
| 1.2.0 | Adds network keyboard and joystick input, reading the menu remotely and wireless wake. |
| 1.2.1 | Adds mouse input over the network. Use this baseline for the complete set of remote controls in this guide. |

There is no blanket minimum firmware check at login. On older releases, a working FTP browser says little about newer controls. If your particular task works, record that result before considering an update.

**A setting changed meaning in 1.2.1.** On 1.2.0, disabling the software IEC drive hid it from the serial bus but still allowed the command interface to use it. On 1.2.1, **UCI Only** preserves that arrangement. **Disabled** now shuts the drive off completely. Review this choice when comparing an old settings file.

For these changes and the update sequence, see [Commodore’s firmware history through 1.2.1](https://downloads.commodore-international.com/documentation/changelog-1.2.1.txt).

### Why does the viewer say 3.15?

The separate Ultimate firmware line introduced HTTP control in 3.11 and network passwords in 3.12. The interactive viewer’s 3.15 label belongs to that line. On Commodore firmware use the table above. Neither sequence is an arithmetic conversion of the other.

Consult the [Ultimate REST reference](https://1541u-documentation.readthedocs.io/en/latest/api/api_calls.html) for individual commands. A menu read can report 404 when no readable menu is open. A 501 response to an input request can indicate that the product lacks the necessary hardware.

## Match a feature to its services

The connection profile uses **FTP File Service** and **Web Remote Control Service**. The rows below identify the part to check when one feature fails. Leave optional services off until a task needs them.

| Task | Requirement or useful test |
|---|---|
| Identify the C64 | HTTP, normally TCP 80. Test connections checks this route. |
| Browse and copy files | FTP, normally TCP 21 plus a negotiated data connection. Open a folder. |
| Search inside disks on an Ultimate | Connect the saved Ultimate profile. The app checks device identity and reads images over FTP. |
| Local Lynx extraction, Koala preview or VICE launch | No Ultimate services required for local files. VICE needs a separate PC installation. |
| Find Ultimate devices | Ultimate Ident Service responds on UDP 64. Web control helps match addresses. Manual entry bypasses discovery. |
| Interactive Ultimate Menu | Web control and menu support. No video stream or Telnet login needed. |
| Live View | Wired C64 address and incoming UDP from the C64. Check picture and stereo separately. |
| Wake | Configured Wi-Fi, standby power and a saved Wi-Fi MAC. The Ethernet port loses power in standby. |
| REU or GeoRAM export | FTP, Telnet Remote Menu Service on TCP 23, F1 layout, no password prompt and room in /Temp. |
| Expansion write or clear | Export prerequisites plus Ultimate DMA Service on TCP 64 for writing. |
| Native SID or CPU tracking | Wired stream, Debug Stream Mode set to 6510 Only and the UDP 6510 firewall rule. |

A number alone can be misleading. **UDP 64** is used for discovery. **TCP 64** carries DMA commands. Enabling one cannot repair a failure of the other.

### Stream connections

On the reference firmware, check incoming UDP from the C64’s wired address and the source ports below. The PC’s local receiving ports change. On Linux, use the desktop firewall controls. On Windows, use **Stream → Configure firewall…** for each C64. See [Allow Live View through the firewall](#chapter-01).

| C64 sends from | What should arrive |
|---|---|
| UDP 53248 | Video frames, nominally 50 per second on PAL or 60 on NTSC |
| UDP 54272 | Stereo audio packets, even during a quiet scene |
| UDP 6510 | Debug data for supported analysis and tracking tools |

**LAN multicast** in the Stream menu means the feed uses a group address. A router or access point can allow ordinary file transfers while filtering this traffic. For diagnosis, put the PC and C64 on the same trusted wired network. Keep the firewall enabled.

## Why hardware controls differ

Monkey Commander reads the configuration categories reported by the current machine. Compare **C64 → Configuration… → Refresh** on both machines before assuming a saved profile is defective.

| Missing control | Inspect this firmware setting or group |
|---|---|
| CPU dial | U64 Specific Settings, Turbo Control and CPU Speed |
| PAL or NTSC | U64 Specific Settings, System Mode |
| Port routing | U64 Specific Settings, Joystick Swapper |
| Mix or channel levels | Audio Mixer |
| Emulation filters | UltiSID Configuration |
| Chip routing | SID Addressing |
| Physical chip details | SID Sockets Configuration |

A control can also be busy. Stop recording before changing the video standard. An emulated drive must be enabled and empty before changing its type. Write down your settings before changing anything.

### Choose a drive

**Drive A** and **Drive B** are slots. **8** and **9** are bus addresses. **1541**, **1571** and **1581** are drive models. Read all three in **Information**. A loader asking for device 8 cannot find a disk at 9 merely because you put it in Drive A.

| Image family | Useful starting point |
|---|---|
| D64 or G64 | 1541, often device 8 |
| D71 or G71 | 1571 |
| D81 or G81 | 1581. G81 requires firmware support. |

**D64, D71 and D81** have directories the PC can inspect and extract. **G64, G71 and G81** go to the drive for mounting. A file appearing in the mount dialog confirms that Monkey Commander recognizes its extension. The firmware must still accept the data.

Use the drive model expected by the software, especially with custom loaders. The software IEC drive exposes files through its own device number. It cannot reproduce every disk layout or fast loader. Check for conflicting device numbers before changing the loader.

### PAL or NTSC?

Choose the standard the program expects before launching it. A demo timed to PAL may show broken raster effects or play too quickly at NTSC timing. If a game misbehaves, try normal CPU speed and the specified standard before adjusting display effects.

Changing the monitor surround, palette or scanlines changes how the picture looks on your PC. Switching the C64’s video standard changes the machine’s timing. Chapter 12 gives the expected stream dimensions and frame intervals.

## Match software to a save method

| Starting point | What to preserve |
|---|---|
| Game with its own disk save | Writable copy of the disk, including any dedicated save side. Eject after writes finish. |
| Compatible local single-load PRG | Monkey Freeze snapshot and version information. Make an early test save. |
| Mounted disk under Monkey Freeze | Capture for inspection only. Drive state is absent, so this capture cannot resume a game. |
| PAL OneLoad64 Wizball or Frogger | Exact supported release. Native checkpoints use CRT, or an expansion checkpoint when applicable. |
| PAL BASIC PRG with Action Replay Professional v5 | Compatible single-load program and the complete exported PRG or two-part D64. |
| GEOS RAM disk | A raw image of the expansion plus your working disks. A settings profile holds no RAM bytes. |

Read **Freeze a game** before a test load. A restore replaces running state. Hardware-tested and emulator-tested labels describe specific versions. Neither predicts every level, peripheral or modified loader.

### Expansion capacity

The transfer tools recognize powers of two from **128 KiB to 16 MiB**. Use a size offered by the connected device. For a 2 MiB expansion, allow at least 2 MiB free in the temporary volume and space on the PC for a full recovery image, even when loading a short file.

REU and GeoRAM expose the same storage in different ways. Save a full image before changing the mode. An active cartridge can occupy the address window that GeoRAM needs. Check the program’s requirements before blaming a failed transfer.

## Upgrade example for 1.2.1

This example applies to the official Commodore **1.2.1** package. Check the target release notes again for every later version.

| Version already installed | Image inside the 1.2.1 package |
|---|---|
| 1.0.x or 1.1.x | File ending in .ue2 |
| 1.2.0 | File ending in .cfw |
| 1.2.1 | Already at the example version |

Read the **installed** version before choosing an image. Renaming an extension does not convert a file. If a machine shows an unfamiliar label, check its model and the official instructions before proceeding.

1. **Before transfer**
   Save a pre-upgrade profile. Record networking and excluded settings separately. Back up disk data and expansion contents.
2. **At the C64**
   Follow the release instructions for the matched image. Transfer alone leaves the installed firmware unchanged.
3. **After restart**
   Read System Information, test HTTP and FTP, then compare previous settings. Test ordinary video and sound before enabling optional debug tools.

See **C64 Ultimate → Prepare a firmware update** for the PC steps. For the switch, startup menus and physical connectors, use the hardware manual for your edition on the [Commodore downloads page](https://commodore.net/downloads/).
