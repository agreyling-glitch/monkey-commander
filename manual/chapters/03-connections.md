# Connections

For your first C64, follow **Getting started** to enable its services and check the firewall. Use this chapter to save connections, switch between machines and work with other servers and portable devices.

## Choose a connection

Activate the destination pane and press **Ctrl+T** if you want to keep the current folder open. Press **Ctrl+K** or choose **Tools → Connect to a server**. Choose **+ New** and check **Protocol**. A new connection from this dialog starts on **SFTP**.

| Choose | Use it for |
|---|---|
| C64 Ultimate | FTP files and C64 controls |
| SMB | Windows or NAS shares |
| SFTP | Files over SSH, port 22 |
| FTP | Plain FTP, port 21 |
| FTPS | Explicit TLS, port 21 |

The ports above are defaults. Use the values supplied by the server owner. Choose **C64 Ultimate** for a C64 even if you already know its FTP address. A plain FTP login gives you the files alone.

## Save and reuse a profile

Enter a recognizable **Name**, the server address and any sign-in details. A blank name displays the address. **Save** keeps the profile without signing in. **Connect** opens the server in the active pane.

For a one-time login, start with **+ New**, leave password saving off and connect without saving. If you edit a saved row or ask to remember a password, a successful **Connect** also saves your changes.

**Remember the password** or **Remember the passphrase** stores the secret in Windows Credential Manager. Use the password or passphrase field. Keep credentials out of server addresses. Changing the server or account can clear a previously filled password.

### Manage saved servers

Click a sidebar connection to log in. Wait for the spinner to finish before connecting the next one. A green dot shows a connected profile. In **Ctrl+K → Saved servers**, double-click a row to connect or hover over it for the action buttons.

Drag the divider to make room for long names. Monkey Commander remembers the width. Double-click the divider to reset the list to about a third of the dialog.

Saving the same protocol, account and address again can update an existing profile, even with a new name. For an Ultimate, the HTTP port and Wi-Fi address also count. If a connection already exists, select its row and edit it there.

**Delete** asks for confirmation. **Delete connection** removes the shortcut and its saved credential if no other profile needs it. Server files stay in place. To end a login without removing the profile, use **Disconnect**.

## Keep two C64s separate

Create a profile for each physical machine. For instance, name them **Studio** and **Den**. With **Ultimate Ident Service** enabled, use **Find Ultimate devices** and check the ID before choosing **Use this device**. A single profile can hold both addresses of one C64.

If discovery lists an address under **Choose interface**, label it **Ethernet** or **Wi-Fi** using the C64's network settings. Leave missing addresses blank or fill them manually. Check that an older wireless address hasn't been left in the Ethernet field.

**Test connections** checks the HTTP service. When both addresses respond, Monkey Commander compares the device IDs. If the IDs are missing or differ, use one verified address until you can confirm the pair. **Connect** also requires working FTP access.

### Pick the route

With both addresses present, **Preferred** starts on Ethernet and **Auto fallback** is on. If login fails, Monkey Commander tries the other interface. To test just one route, choose it and turn fallback off. Reconnect to switch routes after a dropped connection.

Live View always needs working Ethernet, even when browsing files over Wi-Fi.

Open Studio in one tab and Den in another. Click a C64 tab and use its **C64** button beside Refresh. You can also right-click a connected sidebar shortcut to reach that device's commands. When sending a local file, check the target name before you run or mount it.

---

## Copy files between C64 Ultimates

**Tutorial** — Keep two C64 Ultimates connected in one window. Copy a program from **Studio** to **Den**, then check that both copies contain the same bytes. The original stays on Studio.

![Monkey Commander reads COUNT.PRG from Studio over FTP and writes it to Den over a second FTP connection.](../images/pair-route.png)

| Machine and pane | File after copying |
|---|---|
| Studio · left | `/SD/COUNT.PRG` |
| Den · right | `/SD/Incoming/COUNT.PRG` |

Try this with any small file and a writable SD card or USB drive on Den. The file travels through the PC’s memory in small blocks. Keep the PC awake and both connections open. You can leave the file on the two C64s without saving a copy on the PC.

> [!NOTE]
> The transfer screenshots use two test servers. Addresses beginning with `127.` lead back to the PC. Use the addresses shown on your own C64s.

### 1 · Save one profile per C64

Enable **FTP File Service** and **Web Remote Control Service** on both C64s. See [Choose the services you need](#chapter-01) in chapter 01. This exercise uses manual addresses. Ethernet and Wi-Fi both work. You can skip the Live View firewall rules.

Press **Ctrl+K** and choose **+ New**. Select **C64 Ultimate** under **Protocol**. Name it `Studio` and enter the first machine’s address under **Ethernet** or **Wi-Fi**. Enter its **Device password** if set.

Choose **Test connections** and look for **Online**. This checks web access. Click **Save**. Opening a folder in the next step checks FTP.

Choose **+ New** again. Repeat with the second C64’s address and the name `Den`. Save and close the dialog. If you already have two saved profiles, check the names and addresses before continuing.

![Studio and Den in Saved servers with Studio’s Ethernet and Wi-Fi addresses together on the right](../images/connect-ultimate.jpg "1402 247 211 909 211 | 489 275 Each C64 gets its own row. | 744 347 Both addresses here belong to Studio.")

### 2 · Open one C64 in each pane

If only one pane shows, press **F12**. Close any **Quick view** preview with **Ctrl+Q**. To see profile names, click **Expand sidebar** at the top left.

Click in the left pane. Choose **Studio** under **Connections** and wait for its folders to appear. Open **SD**. Press **Tab** to activate the right pane, then click **Den** in the sidebar.

![Studio is connected and its SD folder is open. Den is ready to connect.](../images/pair-profile.jpg "1402 4 173 372 154 | 157 218 Studio’s green dot shows a connection. | 152 278 Select Den with the right pane active.")

Open **SD** on Den. Both profiles should now say **Connected**. Look for a **C64** button beside Refresh in each pane.

![Two SD tabs with Studio’s program on the left and Den’s Incoming folder on the right](../images/pair-connected.jpg "1402 221 51 1179 313 | 367 87 Studio’s SD card holds the original. | 957 87 Den’s SD card will receive the copy. | 1181 258 Open Incoming on Den.")

**Both tabs say SD.** Press **Tab** and watch the highlighted profile in the sidebar change. Read the address in the window title for each pane. If both point to Studio, activate the right pane and select Den again.

### 3 · Prepare the two folders

On **Den**, press **F7** to create `Incoming`, or use an existing empty folder. Double-click to open it. Check that the path bar ends in **SD → Incoming**. Highlighting a folder leaves you in its parent.

On **Studio**, click `COUNT.PRG` once. If other files are marked, press **Esc** to clear the marks and select just the program.

![Studio active with COUNT.PRG selected on its SD card](../images/pair-source.jpg "1402 4 62 803 309 | 155 218 Studio is the active machine. | 531 314 The highlighted file will be copied.")

### 4 · Check the address and copy

Press **F5** with Studio active. Read the filename at the top of the dialog. In **Destination folder**, check the address after `@` against Den’s address. Then check the entire folder path.

![The Copy dialog for COUNT.PRG points to Den’s Incoming folder with overwrite off](../images/pair-copy.jpg "1402 411 329 580 264 | 715 369 Check the name of the original. | 812 440 Den’s address ends in .65 in this example. | 655 486 Leave Overwrite existing files off. | 923 503 Choose Copy to start.")

Keep the full destination supplied by the other pane. If the machine or folder is wrong, choose **Cancel**, open the correct folder on Den and return to Studio before pressing **F5** again.

Choose **Copy**. With **Overwrite existing files** off, Monkey Commander skips existing files and can add new files to matching folders. Use **Ctrl+J** to follow the job in the **Operation queue**.

Use **F5** for files on the Ultimates. The Windows file clipboard commands **Ctrl+C** and **Ctrl+V** work with local files. You’ll use the clipboard for checksum text in step 6.

> [!WARNING]
> **F6 Move** can remove the originals after copying them across the network. Deleting files on an Ultimate is permanent. Use **F5 Copy** for this exercise.

### 5 · Check the new file on Den

Wait for **Copied: 1 item**. If Den’s listing looks stale, activate it and press **Ctrl+R**. Compare the name and size with Studio. In this example, both files are 59 bytes long.

![Den’s Incoming folder now contains a 59-byte copy of COUNT.PRG](../images/pair-result.jpg "1402 816 57 583 224 | 1185 122 Confirm the open folder on Den. | 960 230 Look for the new program. | 1166 230 Compare its size with the original.")

If the queue reports a skipped file, you may be looking at an older copy. Try an empty folder.

### 6 · Verify the contents with SHA-256

Equal sizes can hide different contents. A checksum comparison reads every byte of each file.

1. **Read the original on Studio**
   Right-click the file on the left. Under **Details**, choose **Calculate SHA-256 HASH**. Wait for the result. Click **Copy hash**, then **Close**.
2. **Read the copy on Den**
   Right-click the file on the right and use the same command. Check the address and folder beneath the filename. Leave the new **Calculated hash** in place.
3. **Compare the two**
   Click **Published checksum** and press **Ctrl+V** to paste Studio’s hash. Look for the green **Checksums match** message.

![Verify SHA-256 checksum shows the copy in Den’s Incoming folder and a green Checksums match result](../images/pair-match.jpg "1402 342 228 718 466 | 703 356 Den’s copy is open here. | 972 447 Den’s calculated hash. | 972 522 Studio’s hash pasted from the clipboard. | 591 583 Both files returned the same hash.")

If you see **Checksums do not match**, keep the original. Check the two paths, make sure the source has stopped changing and repeat the copy into a new empty folder. Verify again before using the file.

### Copy in reverse or add another C64

**Den to Studio.** Open the receiving folder on Studio first. Select the source on Den and press **F5**. The active pane supplies the files. This time the destination must show Studio’s address.

**Several files or a whole game.** Use **Space** to mark files or **Insert** to mark and advance. For a multi-disk game, select the folder containing all sides. **F5** copies its subfolders too. Finish any saves and eject writable disk images before copying them.

**A third Ultimate.** Open a new tab with **Ctrl+T** and add the next machine with **Ctrl+K**. Bring the two tabs you want to the front, one in each pane. Repeat the copy for each destination.

### Recover an interrupted transfer

| What you see | What to check |
|---|---|
| Online, but no folders | Check FTP. Try opening a folder on each C64. |
| Den refuses the write | Check free space and write protection. Try **F7**. |
| The job stopped | Reconnect and refresh both panes. Look for a partial file. |
| A retry skips a file | **Retry** reuses the original settings. Use **F5** to copy into a fresh folder. |

When you finish, check **Ctrl+J**. Once all jobs have ended, right-click **Den** in the sidebar and choose **Disconnect**. You can keep working on Studio.

---

## Wake a C64

1. **Set up while the C64 is on**
   Enable **Wake On Wi-Fi** on the Ultimate. In **Ctrl+K**, run **Find Ultimate devices** and choose **Use this device**. Check for a Wi-Fi MAC address under **Wake over Wi-Fi**. Save the profile.
2. **Leave power connected**
   To start the sleeping C64, right-click its sidebar shortcut and choose **Wake & Connect**. If you see **Set up Wake & Connect**, repeat discovery while it is online.

In the connection dialog, **Wake C64** leaves the dialog open. **Wake and Connect** logs in once the device responds. Allow up to 30 seconds for wake attempts or choose **Cancel**. A normal **Connect** leaves a sleeping machine asleep. Run discovery again after editing an address.

## Open a Windows share

Choose **SMB** and enter a server such as `\\nas4` to list its shares. Open a share before creating or copying files. **F11** reveals hidden shares. **Backspace** at a share's root returns to the list.

To go straight to a folder, enter `\\nas4\photos` or a path below it. You can also type this path in **Ctrl+L**. Windows apps open files directly on the share, so saving in another program can change the shared copy.

Leave both credentials blank to use your current Windows account. For a different account, enter a name such as `DOMAIN\user` and its password. If Windows reports another active account for the server, use that account or finish your work and disconnect the existing session first.

## Use SFTP and SSH

Choose **SFTP** and enter the host, port and **User**. You can also paste `sftp://alex@example.org:2222` into **Server**. Only the server and account part is used there. For a specific folder, use **Ctrl+L** in the pane and enter `sftp://alex@example.org:2222/home/alex`.

Supply a password or select **Key file** and browse to your private key. Enter its passphrase if needed. With no key selected, the app tries available `id_ed25519`, `id_ecdsa` and `id_rsa` keys under `%USERPROFILE%\.ssh` before trying the password.

On first connection, compare the displayed server key fingerprint with the one supplied by the server owner. Select **Trust and connect** only after it matches. Accepted keys go into `%USERPROFILE%\.ssh\known_hosts`. Check unexpected key changes with the owner.

### Open a remote shell

Press **Ctrl+Shift+P** in an SFTP folder to start an SSH terminal there. If the directory is unavailable, the shell can start in the account’s home folder. The terminal button on a saved SFTP row always starts at home.

Monkey Commander looks for PuTTY first, then Windows OpenSSH Client (`ssh.exe`). The terminal handles its own sign-in and may ask for credentials again. PuTTY receives a saved `.ppk` key path. OpenSSH receives other key paths. If the command fails to start, check that one of these clients is installed.

## Use FTP and FTPS

Choose the protocol supported by the server. Enter the hostname, port, user and password. A blank user selects `anonymous` if the server allows it. **FTPS** uses explicit TLS, usually on port 21. For a certificate error, check the hostname against the certificate and confirm the port with the server owner.

FTP and FTPS reuse recent folder listings. If another program has added or renamed files, press **Ctrl+R** for a fresh listing.

## Search a server

In an FTP, FTPS or SFTP folder, use **Alt+F7**. Start with a name such as `*.d64` and limit the depth on a slow connection. For a content search, Monkey Commander reads file data across the network. **In ZIP** downloads each inspected ZIP to a temporary file to check member names.

## Transfer between locations

Open the two folders side by side. For example, open a NAS game collection on the left and the Ultimate's USB folder on the right. Mark files on the left, press **F5** and check the destination before choosing **Copy**. Reverse the panes' roles to back up a disk.

You can also copy between two server connections. See [Copy files between C64 Ultimates](#chapter-03) for the illustrated steps. A move with **F6** can copy across the network and then remove the originals. For a first transfer, use **F5** and compare the copies before removing anything.

> [!TIP]
> To send files from a ZIP to the Ultimate, open the local ZIP in the other pane and use **F5** on the entries you want. You can keep the ZIP on your PC.

## Edit a server file

**Enter** on an ordinary FTP, FTPS or SFTP file downloads a temporary copy for its Windows application. Saving that copy leaves the server file unchanged. For a permanent local copy or an external edit, download with **F5**, edit locally, then copy back and confirm replacement.

For UTF-8 text up to 4 MiB, use **Shift+F4** in the server pane. **Ctrl+S** writes back to the server. For clipboard exchange with Explorer, multi-rename, image conversion or archive creation, copy files to a local folder first.

## Connect a phone or camera

Connect the device, unlock it and allow file transfer if prompted. Windows devices that use MTP appear under **This PC** and in the sidebar without a drive letter. Open the device and its storage to reach folders.

Use **F5** to copy in either direction. Depending on the device, you can create folders, rename items and delete files. Deletions here and on FTP, FTPS or SFTP are permanent. Wait for the queue before unplugging.

If **Find files** is unavailable on the device, copy the folder to your PC first. If storage disappears during a transfer, unlock and reconnect the device, then refresh **This PC** with **Ctrl+R** and compare the two folders before retrying.

## End a session

Check **Ctrl+J** for unfinished jobs. Right-click a connected sidebar shortcut and choose **Disconnect**. For FTP, FTPS or SFTP you can also right-click the server tab or use **Tools → Disconnect from server** while browsing it.

Disconnecting removes that server from both panes’ tabs and navigation histories. If a pane would be left empty, it returns to the last local folder or **This PC**. The saved profile stays available for the next login.

Closing the last FTP, FTPS or SFTP tab releases its connection once queued operations finish. If a C64 or NAS goes offline, reconnect and check both folders before retrying an interrupted transfer.
