# Glossary

Use this glossary for the Commodore, Linux and Windows terms used throughout the guide. The number after each definition takes you to a chapter where you can try the feature or check its requirements.

## Numbers and symbols

**$** — A dollar sign in front of an address means hexadecimal. In LOAD"$",8 the quoted dollar sign requests a disk directory and replaces the BASIC listing in memory. [05](#chapter-05)

**1351** — A proportional Commodore mouse. Live View can send pointer movements to port 1 for compatible programs such as GEOS. [05](#chapter-05)

**1541, 1571, 1581** — Floppy drive models. Start with 1541 for D64, 1571 for D71 and 1581 for D81. The model and device number are separate choices. [13](#chapter-13)

**6510** — The C64’s CPU. In the stream settings, 6510 Only selects CPU bus activity for analysis. The reference firmware also uses UDP source port 6510 for it. [12](#chapter-12)

**6581 and 8580** — Two SID chip families. Tunes may rely on a particular filter response or sample playback behavior. [05](#chapter-05)

## A–B

**Action Replay** — A freezer cartridge. The Professional v5 workflow can turn suitable PAL programs into recoverable files. [10](#chapter-10)

**ADSR** — Attack, decay, sustain and release. These shape the volume of one SID voice from the start of a note to its fade. [12](#chapter-12)

**AQL** — Assembly64’s search language. A query can combine title, year, source and category. [07](#chapter-07)

**Archive** — A container such as a ZIP. Open it to browse and extract a member. Copy the entire archive to keep its structure. [02](#chapter-02)

**Assembly64** — An online catalog of releases. A release can contain several files. You can preview one before downloading or running it. [07](#chapter-07)

**Auto fallback** — The alternate connection route tried at login if the preferred interface fails. Live View still uses Ethernet. [03](#chapter-03)

**Auto-advance** — An optional SID player timer that starts the next queued file at a known song length. [Advance at a known song length](#chapter-04).

**Backup** — A dated copy of selected Ultimate files or settings on the PC. A restore can be tested in a folder first. [Back up selected folders](#chapter-04).

**Badline** — A video line on which the VIC-II takes extra memory cycles. Keeping the normal timing helps programs that rely on exact screen positions. [04](#chapter-04)

**Bank** — A block of memory that hardware can switch into an address range. Different cartridge banks can appear at the same address at different times. [04](#chapter-04)

**BASIC** — The language available at the READY. prompt. A line with a number goes into the program. A command without one usually runs immediately. [14](#chapter-14)

**BIN** — Raw binary data. Direct cartridge launch requires a recognized OneLoad64 loader and bank layout. [04](#chapter-04)

**Block** — A disk allocation unit. A normal 1541 file sector holds up to 254 data bytes after its two link bytes. A fresh standard D64 offers 664 free blocks. [04](#chapter-04)

**Border** — The area around the normal C64 display. Hiding it can also hide graphics drawn there by a demo. [05](#chapter-05)

## C

**C=** — The Commodore key. Live View maps Alt combinations to it. Shift with C= normally changes the character set. [05](#chapter-05)

**Capture** — Depending on context, directing PC input to the C64 or recording output. Esc releases input. Stop recording finishes a movie. [05](#chapter-05)

**Cartridge** — Hardware or a virtual image mapped into the C64’s address space. It may supply a game, loader or freezer. [04](#chapter-04)

**Checkpoint** — A saved state for a supported game and version. A native checkpoint can include expansion memory under specific conditions. [10](#chapter-10)

**Checksum** — A value calculated from file contents. Compare the SHA-256 of the original and copy to check a transfer. [02](#chapter-02)

**CHIP** — A packet in a CRT image describing a bank of data, its type and where the cartridge presents it in memory. [02](#chapter-02)

**CIA** — Complex Interface Adapter. The C64 uses these chips for timers and input/output, including the keyboard and joystick ports. Timer state can matter during a restore. [10](#chapter-10)

**Command Interface, UCI** — A route for software on the C64 to issue commands to the Ultimate. Check compatibility before enabling it alongside a cartridge. [04](#chapter-04)

**Core** — The C64 implementation running in programmable hardware. Its version is separate from the device firmware. [13](#chapter-13)

**CPU** — Central processing unit. Turbo can speed up CPU work while display timing still follows the selected video standard. [04](#chapter-04)

**CRT** — A file ending in .crt is a cartridge image. In Picture settings, CRT refers to a cathode-ray tube display effect. [12](#chapter-12)

**Crunched** — Compressed into a program that unpacks itself. A crunched PRG and its uncompressed counterpart can need different save handling. [10](#chapter-10)

**CSDb** — The Commodore 64 Scene Database. One of the release sources you can select in Assembly64. [07](#chapter-07)

## D–E

**D64, D71, D81** — Files containing logical floppy sectors. Open one in a pane for its directory or mount it in an emulated drive. [04](#chapter-04)

**Debug stream** — A feed of machine activity used for tracking, register analysis and diagnostics. It can expose running program activity to the LAN. [13](#chapter-13)

**Device number** — The address software uses on the serial bus. In LOAD"COUNT",8 the final 8 selects a device. [14](#chapter-14)

**DHCP** — The service that gives machines their network addresses automatically. A router reservation helps keep an address stable. [01](#chapter-01)

**Disk ID** — A short identifier stored on a formatted floppy. The disk label and its filename on the PC are separate names. [04](#chapter-04)

**Disk set** — An ordered list of image paths for one machine and drive. Changing sides keeps the program running. [04](#chapter-04)

**DMA** — Direct memory access. The Ultimate DMA service can write expansion contents. Enable it only for tasks that need it. [13](#chapter-13)

**DOS status** — The drive’s report of its last operation. It can explain a disk error even when the C64 displayed little information. [04](#chapter-04)

**Drive A and B** — Two emulated drive positions. Check which device number and model each position has before mounting a disk. [04](#chapter-04)

**Emulation** — Reproducing the behavior of hardware. For example, a disk image supplies data to an emulated 1541 drive. [13](#chapter-13)

**Ethernet** — A wired network link. The C64 needs this link to send Live View picture and sound. [01](#chapter-01)

**EXIF** — Metadata in an image. It can include the camera, date and location. Check the preservation option before converting photos. [02](#chapter-02)

## F–G

**File offset** — A byte position measured from the start of a file, beginning at zero. A PRG’s first two bytes give its load address. [14](#chapter-14)

**Firmware** — Device software supplied for the board. Check the installed release before choosing an update package. [13](#chapter-13)

**Flash** — Nonvolatile device storage. Save to flash makes the whole current configuration survive a restart. [04](#chapter-04)

**FPGA** — Field-programmable gate array. The programmable chip in which the Ultimate implements much of the computer’s hardware. [13](#chapter-13)

**Frame** — One picture in a stream. An incomplete frame arrived in part. A preview skip concerns what the PC showed. [12](#chapter-12)

**Freezer** — A cartridge facility that interrupts a running program so its state can be examined or saved. The PC full-screen key and the physical freezer act differently. [10](#chapter-10)

**FTP and FTPS** — File Transfer Protocol and its TLS-protected variant. Use the dedicated C64 Ultimate connection type to get the device controls. [03](#chapter-03)

**G64, G71, G81** — Track-oriented images intended for a compatible drive. Use Mount rather than the PC directory browser. G81 support depends on firmware. [13](#chapter-13)

**GEOS** — A graphical operating system for Commodore computers. A 1351 mouse driver and a RAM disk are useful for some setups. [05](#chapter-05)

**GeoRAM** — Banked expansion memory accessed through a small window. The Ultimate shares its expansion storage between GeoRAM and REU modes. [04](#chapter-04)

**GPU** — Graphics processing unit. Live View can use it for video processing and display effects. [12](#chapter-12)

## H–K

**Hexadecimal** — Base 16. The digits are 0–9 and A–F. Two hex digits express one byte. $FF is decimal 255. [14](#chapter-14)

**HTTP and HTTPS** — The web protocol and its encrypted form. The Ultimate’s normal HTTP controls use port 80 on a trusted network. [01](#chapter-01)

**HVSC** — High Voltage SID Collection. Its timing data lets Monkey Commander display durations for recognized subtunes. [04](#chapter-04)

**IEC bus** — The Commodore serial connection used by drives and printers. Each active device needs a distinct number. [13](#chapter-13)

**Image** — A file representing storage or hardware, such as a floppy or cartridge. A screen image is simply a picture. [04](#chapter-04)

**Instant replay** — The rolling recording retained in memory. Arm it before play and export the part you want to keep. [05](#chapter-05)

**IP address** — A network location. One C64 can have separate wired and wireless addresses under the same profile. [03](#chapter-03)

**Jitter** — Variation in the time between arriving packets. A larger buffer can make sound steadier at the cost of delay. [12](#chapter-12)

**KERNAL** — Commodore’s name for the system routines that handle tasks such as keyboard, screen and file input and output. [14](#chapter-14)

**KiB, MiB and GiB** — Binary size units. One KiB is 1,024 bytes. One MiB is 1,024 KiB. One GiB is 1,024 MiB. [12](#chapter-12)

**Koala** — A C64 multicolour picture format. The viewer can display its pixels at double width or fit them to a 4:3 screen. [View Koala pictures](#chapter-02).

## L–N

**LAN** — Local area network. Keep device control and debug streams on a trusted network. [01](#chapter-01)

**Latency** — The delay between an event and seeing or hearing the result. The audio buffer is only one part of it. [12](#chapter-12)

**LNX, Lynx** — A Commodore archive containing files such as PRG programs and SEQ notes. Open the local archive to preview and mark entries for extraction. [Browse a Commodore Lynx archive](#chapter-02).

**Load address** — Where a PRG begins loading in C64 memory. A typical BASIC V2 program starts at $0801. [14](#chapter-14)

**MAC address** — An identifier for one network interface. Wireless wake uses the Wi-Fi MAC even if the C64 normally connects by cable. [03](#chapter-03)

**Macro** — A stored sequence of text, keys and waits. Quick Commands sends these to the active C64 as keystrokes. [05](#chapter-05)

**Mask** — In file search, a pattern such as *.prg. In Multi-rename, a template for the new name. In display settings, a simulated CRT screen pattern. [02](#chapter-02)

**MOD** — A tracker music module containing samples and patterns. Playback requires support on the Ultimate. [04](#chapter-04)

**Mount** — Insert a disk image into an emulated drive. Mount & Run also starts software and can reset the machine. [04](#chapter-04)

**Multicast** — A network transmission addressed to a group of receivers. Switches or wireless access points may filter it. [09](#chapter-09)

**Native SID** — Live View’s analysis of SID register writes from the debug feed. It can display individual voices alongside the audio mix. [12](#chapter-12)

**NTSC** — A video timing standard. Expect around 60 frames per second in the NTSC stream. Check software compatibility before switching. [13](#chapter-13)

## O–R

**OneLoad64** — A collection of single-load editions. One game can have PRG, CRT and BIN versions with different launch and save options. [06](#chapter-06)

**Operation queue** — The list of transfers and their results. Press **Ctrl+J** to check an individual file. [Follow the queue](#chapter-02).

**P00** — A PC64 container for a PRG. The wrapper carries extra information including a Commodore filename. [04](#chapter-04)

**PAL** — A video timing standard with about 50 frames per second. Some game checkpoint routines require PAL. [13](#chapter-13)

**Pane** — One file list in the main window. The active pane usually supplies the files and the opposite pane supplies the destination. [02](#chapter-02)

**PETSCII** — Commodore’s character encoding. The same key can produce different letters or symbols depending on the character set and modifiers. [05](#chapter-05)

**Portable library** — A package for moving selected catalogue data and included files to another PC. [Take your library to another PC](#chapter-06).

**Port** — A physical or logical connection. Joystick port 2 selects a controller input. TCP port 21 identifies a network service. [01](#chapter-01)

**PRG** — A Commodore program file with a two-byte load address followed by data. Some programs need more files on a mounted disk. [04](#chapter-04)

**Profile** — A saved group of settings. A connection identifies a server. A C64 configuration stores hardware choices. A Live View profile remembers PC display and controls. [11](#chapter-11)

**Quick save** — A shortcut to a save method. Monkey Freeze and linked checkpoints use different keys and storage. [10](#chapter-10)

**RAM** — Random access memory. A running program and its data live here. Save important work before resetting or powering off. [10](#chapter-10)

**Raster** — The progression of a video frame one line at a time. Precise timing lets a program change colors and graphics during a frame. [13](#chapter-13)

**REL** — A relative file made of fixed-length records. Keep the disk image if you need the original record indexes. [04](#chapter-04)

**Release** — One published edition in a catalog. It can include multiple files, manuals or disk sides. [07](#chapter-07)

**REST API** — A set of web requests for reading and controlling a device. The version of the API differs from the firmware version. [13](#chapter-13)

**Restore** — Copy selected files from a backup to a PC or Ultimate. Review the destination and any replacements first. [Restore selected files](#chapter-04).

**RESTORE** — A physical C64 key. In Live View, F12 sends RESTORE when the keyboard is captured. A settings restore is a separate operation. [08](#chapter-08)

**REU** — RAM Expansion Unit. It transfers blocks between expansion and C64 memory. A raw REU file contains memory bytes only. [04](#chapter-04)

**ROM** — Read-only memory. A drive ROM contains the drive’s system code. Switching drive type can replace a temporary ROM. [04](#chapter-04)

**RUN/STOP** — The C64 break key. It can interrupt a BASIC program or back out of a firmware menu. Esc in Live View releases PC input. [08](#chapter-08)

## S

**Safe Mode** — Rules applied by Monkey Commander to limit operations. A separate device lock can protect one Ultimate. [Safe Mode](#chapter-02).

**SD card** — Removable storage in the Ultimate, normally shown as /SD. Keep a second copy of irreplaceable files. [01](#chapter-01)

**SEQ** — A sequential Commodore data file. You can add suitable SEQ files to a standalone D64. [04](#chapter-04)

**SFTP** — SSH File Transfer Protocol. It uses an SSH server and is distinct from FTP and FTPS. [03](#chapter-03)

**SHA-256** — A checksum used to compare two sets of bytes. A match can confirm a copy but cannot establish whether the program is trustworthy. [Check a download or copy](#chapter-02).

**SID** — Sound Interface Device, the C64 sound chip. A .sid file contains music data and playback information. [05](#chapter-05)

**SID queue** — The ordered files and subtunes for one playback device. [Play a SID collection](#chapter-04).

**Slot** — A named position for a saved game. Save history can retain older versions after you replace the current one. [10](#chapter-10)

**SMB** — The protocol commonly used for Windows shared folders and network storage. [03](#chapter-03)

**Snapshot** — A record of machine state at a moment in play. What can be restored depends on the capture method and game. [10](#chapter-10)

**Software IEC** — A file-oriented drive provided by firmware. Programs using custom floppy loaders may need an emulated drive with an image instead. [13](#chapter-13)

**SSH** — Secure Shell. An SSH terminal runs commands on the remote server. Check its host key before connecting. [03](#chapter-03)

**Stereo mix** — The combined left and right audio sent by the C64. The PC can adjust playback after reception. [12](#chapter-12)

**Subtune** — An individual piece inside a SID file. One file may contain separate title, level and ending music. [04](#chapter-04)

## T–Z

**Tapecart** — A program collection stored in a .tcrt image. Copy compatible PRGs into the volume and browse its directory. [04](#chapter-04)

**TCP** — A connection-oriented network protocol used by services including FTP and HTTP. [01](#chapter-01)

**Telnet** — A text-based remote session. Expansion exports use the remote menu service. Telnet traffic is unencrypted. [13](#chapter-13)

**Temporary** — A mount mode in which changes survive during use but disappear when the image is ejected or remounted. [04](#chapter-04)

**UDP** — A protocol that sends independent packets. A lost video packet can leave part of a frame missing. [12](#chapter-12)

**UltiSID** — An emulated SID chip inside the Ultimate. Its settings influence the actual sound mix sent by the machine. [05](#chapter-05)

**USR** — A Commodore file type whose contents are defined by the program that uses it. [02](#chapter-02)

**VIC-II** — The C64’s video chip. Its timing affects the screen and the CPU time available to programs. [12](#chapter-12)

**VICE** — A Commodore emulator installed separately on the PC. Use Game Library to launch a temporary copy of a local D64 or PRG. Emulator results and hardware tests are recorded separately. [Play a local game in VICE](#chapter-06).

**Volume** — A storage area such as an SD card or USB drive. In audio settings the same word means output level. [03](#chapter-03)

**WASD** — The W, A, S and D keys. The Ultimate menu uses them for navigation. Joystick routing can also assign movement to them. [04](#chapter-04)

**XInput** — The Windows controller interface used for supported gamepads. Slot numbers can change when controllers reconnect. On Linux, choose **Keyboard keys** to use a joystick port. [05](#chapter-05)

**ZIP** — A compressed archive that can store many folders and files. Open it in a pane to select just the items you need. [02](#chapter-02)
