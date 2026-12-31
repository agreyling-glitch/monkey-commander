# Getting started

To connect by IP address, enable FTP and web control on the C64 Ultimate. To let Monkey Commander find it automatically, enable **Ultimate Ident Service** too. For **Live View**, connect the C64 by Ethernet.

![PC requests files and control over TCP. The C64 sends video and audio back over UDP.](../images/network.png)

You can start without a C64. For a first transfer between local folders, see [Try a copy](#chapter-02). To inspect a program without running it, see [Browse a Commodore Lynx archive](#chapter-02).

**Finding a command.** Press **Ctrl+P** to search by name or **F1** to check shortcuts. Hover over a dimmed action for its requirements. This guide covers Monkey Commander 0.19.0. Check **Help → About Monkey Commander** for your version and platform.

**On the website.** Choose **Windows installer** to install the app or **Portable ZIP** to run it from an extracted folder. On Linux, choose **Linux x86-64**, extract the archive and run `./monkey-commander` from the extracted folder. See `README-Linux.txt` for requirements. **User guide** offers the offline HTML and PDF editions.

## Check the firmware

Push the C64’s multi-function switch up briefly or press **Commodore + RESTORE**. Select **System Information** and read the firmware version. Opening the menu can pause a program.

**For the full set of remote controls, use 1.2.1 or later.** We verified FTP and web access on two C64 Ultimates running 1.2.1.

| C64 Ultimate feature | Minimum firmware |
|---|---|
| Files and basic controls | FTP and web services, no version check at login |
| Keyboard, joystick, interactive menu and Wi-Fi wake | 1.2.0 |
| Network 1351 mouse | 1.2.1 |

Older firmware can still offer file access. Check which services it provides. **REST API 0.1**, the FPGA version and the C64 core version are separate numbers. See [13 · Hardware and firmware](#chapter-13) for a table by product and feature.

Commodore calls its original 3.14 release **1.0**. The **3.15+** label you may see for the interactive menu refers to the separate Ultimate firmware series. Use the [Commodore downloads for your model](https://commodore.net/downloads/) and check the [firmware release notes](https://downloads.commodore-international.com/documentation/changelog-1.2.1.txt) before updating. See **C64 Ultimate → Prepare a firmware update** for backup steps.

---

## Get the C64’s IP address

1. **Connect the C64**
   Use the same trusted network as the PC. Ethernet supports every stream. Wi-Fi works for files and basic controls.
2. **Find the address**
   Open **Wired Network Setup**. Leave DHCP on if your router supplies addresses. Write down the IPv4 address. For wireless access, join your network under **Wi-Fi Network Setup** and note that address separately.
3. **Return to the main menu**
   Press **RUN/STOP** to go back. In the advanced menu the equivalent entries are **Ethernet Settings**, **WiFi settings** and **Network Settings**.

---

## Open Network Services & Timezone

On the C64 keyboard, use **W** and **S** to highlight **Network Services & Timezone**. Press **RETURN**.

![Native C64 Ultimate menu on firmware 1.2.1 with Network Services & Timezone highlighted](../images/c64u-menu.png "384 23 26 338 217 | 303 127 Open the highlighted row for Services. | 259 139 The next two rows show network settings. | 256 191 System Information lists the firmware.")

### Choose the services you need

Under **Services**, check the right column. All five are on in this example. Choose the ones you need.

![Native Services list with FTP File Service highlighted. The right column shows Enabled for all five services.](../images/c64u-services.png "384 31 0 322 64 | 263 15 Ident lets the PC find your C64. | 260 39 FTP lists folders and transfers files. | 279 47 Web control runs programs and reads status.")

**Manual connection.** Enable **FTP File Service** and **Web Remote Control Service** for file transfers and C64 controls.

**Automatic discovery.** For **Find Ultimate devices**, also enable **Ultimate Ident Service** on each C64.

### Save the settings

Use **W** or **S** to highlight a service. If it is off, press **RETURN**, select the option to enable it and confirm with **RETURN**. Check for **Enabled** on the right.

Press **RUN/STOP** to return to the main menu and again to exit. Press **Y** if asked to save. If you changed **Ultimate Ident Service**, save any work and restart the C64 before testing discovery.

**Telnet Remote Menu Service** supports REU and GeoRAM backups. Loading or clearing expansion memory also needs **Ultimate DMA Service**. See [Match a feature to its services](#chapter-13) in chapter 13.

**SID voices** use **Data Streams → Debug Stream Mode → 6510 Only**. Ident only finds the C64. See [Native SID music](#chapter-05) in chapter 05.

> [!WARNING]
> FTP and HTTP carry data without encryption. Use a trusted LAN. Keep the PC’s firewall on and leave router port forwarding off. Enable only the services you use.

## Connect from Windows or Linux

Start Monkey Commander. On Windows, use the installed shortcut or run `monkey-commander.exe` from the extracted ZIP. On Linux, run `./monkey-commander` from the extracted folder or use the optional desktop launcher.

Select the pane where the C64 should appear. Press **Ctrl+K** or choose **Tools → Connect to a server…**.

One address is enough to get started. Use the addresses you wrote down.

### Name each C64

Keep both network addresses of one C64 together. In this example Studio has two ways to connect and Den has one.

| Profile | Addresses for this machine |
|---|---|
| Studio | Ethernet 192.168.1.64 and Wi-Fi 192.168.1.84 |
| Den | Ethernet 192.168.1.65 only |

Give each profile a short name and its own colour. When you open the same folder on both machines, the tab names and colours tell you which is which.

The pictures use test servers on the PC. An address starting with `127.` leads back to the PC. Enter your C64’s Ethernet or Wi-Fi address instead.

![Studio and Den in the connection editor. The 127 addresses belong to the test PC. Use the addresses from your C64.](../images/connection-accent.jpg "1402 219 108 965 709 | 477 257 Save one entry per C64. | 1041 285 Choose C64 Ultimate for both services. | 730 340 Use the wired address for Live View. | 780 227 Pick a colour for this machine. | 770 594 Test web access before connecting.")

1. **Choose the protocol**
   Click **+ New**. Enter a name like **Studio**. Set **Protocol** to **C64 Ultimate**. Choose an **Accent colour** or leave **Auto** selected. Plain FTP gives you file access alone.
2. **Enter the C64’s address**
   Type the wired address under **Ethernet**, for example `192.168.1.64`. Omit `http://` and folder paths. Only put a wireless address in **Wi-Fi**. Leave Ethernet blank for a wireless-only C64.
3. **Check ports and sign-in**
   The defaults are **FTP port 21** and **HTTP port 80**. Leave **User** blank for anonymous FTP. If you set a network password on the Ultimate, enter it in **Device password**. This is separate from your Wi-Fi password.

### Find a device automatically

With **Ultimate Ident Service** enabled, click **Find Ultimate devices**. Match the device and address to the C64 menu, then choose **Use this device**. If asked, identify the interface as **Ethernet** or **Wi-Fi**. You can enter a missing address by hand.

With two addresses, **Preferred** chooses the first route for login. **Auto fallback** tries the other if needed. Live View uses Ethernet in either case.

> [!TIP]
> Give each physical C64 its own profile. For example, use **Studio** and **Den**. The two address fields in Studio both belong to Studio. Never put Den’s address in the second field.

## Check the connection in three steps

1. **Test the controls**
   Click **Test connections**. Look for **Online** on the interface you plan to use. This tests the web service. It also compares device IDs if both addresses answer.
2. **Check the files**
   Click **Save**, then **Connect**. Look for the profile name and green dot on the tab, a folder such as `SD` and a **C64** button beside Refresh. Opening a folder checks that FTP can transfer a listing.
3. **Confirm the machine**
   Choose **C64 → Information**. Under **Firmware and versions**, check the firmware against the C64’s own screen before you run a program or change a disk.

You’re ready to use files and controls. To connect a second machine and send a program to it, follow [Copy files between C64 Ultimates](#chapter-03) in chapter 03. You can do this before setting up Live View.

## Allow Live View through the firewall

The PC starts file and control connections. Live View also needs incoming video and sound from the C64.

**Linux.** Open **C64 → Live View** in the connected pane. If the status bar reports no video packets, check the Ethernet connection and your desktop’s firewall. With the firewall enabled, check incoming UDP from the C64’s wired address using the ports below. Use **Stream → Stop stream**, then **Start stream** to try again. The in-app firewall wizard is available on Windows.

### Allow Live View through Windows Firewall

Use **Configure firewall after installation** in the MSI or follow these steps for an installed or portable Windows copy.

1. **Open Live View**
   In the connected pane choose **C64 → Live View**. If you see **Configure firewall…** on the sunset screen, select it. You can also open **Stream → Configure firewall…** at any time.
2. **Check the address**
   Check the C64’s **wired IPv4 address** in the viewer and click **Review rules**. Changing the address here only changes which C64 the firewall rules cover. To change the device Live View connects to, edit the connection profile and reconnect.
3. **Review the rules**
   Check the program location, PC adapter, network profile and UDP source ports. Use **Back** to correct the address. If the details match your trusted network, click **Allow streams** and approve the Windows administrator prompt.
4. **Check the picture**
   Once Windows saves the rules for this C64, Live View restarts the stream automatically. If you stopped it earlier, click **Start stream** when ready. Look for a blinking cursor or a changing picture. A C64 resting at READY can be silent.

![Live View reviewing the network, program and UDP source ports before saving firewall rules](../images/live-firewall-review.png)

Repeat the firewall setup for each C64’s Ethernet address. Run it again after moving the executable, switching between portable and installed copies, changing networks or receiving a new wired IP address. A router DHCP reservation can keep each address stable.

### If someone else manages your firewall

Ask your administrator to check incoming UDP from the C64’s Ethernet address on the trusted network. On firmware 1.2.1, the C64 sends from these **remote source ports**.

| Stream from the C64 | UDP port |
|---|---|
| Video | 53248 |
| Stereo sound | 54272 |
| Native SID and CPU tracing | 6510 |

The PC picks local receiving ports each session. On Windows, scope the rules to this program, adapter, network profile and C64 address. Leave the **local** UDP port set to **Any**. The Windows helper creates all three rules in the **Monkey Commander Live screen** group. See [Windows firewall rule options](https://learn.microsoft.com/en-us/powershell/module/netsecurity/new-netfirewallrule).

If outbound traffic is restricted, the PC needs access to the Ultimate’s TCP 80 for web controls, TCP 21 for FTP commands and the data connections negotiated by FTP. Use your configured ports if different.

## Optional services

**Find Ultimate devices** sends a local broadcast to **Ultimate Ident Service** on UDP 64. Monkey Commander then checks identity over HTTP without a password. A device password can limit that second check. See [How Ultimate discovery works](https://1541u-documentation.readthedocs.io/en/master/howto/discovery.html) for the protocol and restart requirement.

**Wake over Wi-Fi** needs the C64’s Wi-Fi set up and **Wake On Wi-Fi** enabled. Save the Wi-Fi MAC through discovery while the machine is on. Wake uses outbound UDP 9 and 7. See **Connections → Wake a C64**.

**Native SID, Monkey Freeze tracking and Freeze diagnostics** need **Data Streams → Debug Stream Mode → 6510 Only** on the C64. Press **F2** in the Disk File Browser for advanced settings. CPU activity may reach other computers on the LAN. Ordinary picture and sound work without debugging.

**REU and GeoRAM** exports and verification use **Telnet Remote Menu Service** on TCP 23 plus FTP. Writing expansion memory also needs **Ultimate DMA Service** on TCP 64. These are separate from the interactive menu, which uses web control. Check **C64 Ultimate → Back up expansion memory** before enabling them.

## Try a read-only transfer

Open an empty local folder opposite the C64. Highlight a small file on the C64’s SD card or USB drive. Press **F5**, check the local destination, leave **Verify after copy** on and choose **Copy**. Open **Ctrl+J** and expand **File results** to check the copy. Press **F3** on the local file to inspect it. The original stays on the C64.

If the copy succeeds, try the BASIC disk project in [14 · Hands-on projects](#chapter-14). If it fails, turn to [09 · Troubleshooting](#chapter-09) and start with the first step that failed. The [Commodore user guide](https://downloads.commodore.net/documentation/C64U/c64cu-user-guide-1.2.pdf) also covers the network menus.
