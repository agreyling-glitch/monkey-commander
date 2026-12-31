Monkey Commander @VERSION@ for Linux x86-64

Getting started
---------------
Extract the archive into a location where you can keep the application.
Open a terminal in the extracted monkey-commander-v@VERSION@-linux-x86_64
folder and run this command as your normal desktop user.

    ./monkey-commander

Use a 64-bit x86 Linux desktop with glibc 2.35 or later, such as Linux
Mint 21.3 or Ubuntu 22.04. The application uses your desktop's graphics
drivers, ALSA (libasound.so.2) and OpenSSL 3 (libssl.so.3 and libcrypto.so.3).
Archive support requires libarchive.so.13. Use your distribution's package
manager for missing dependencies.

Choose Help → User guide for the bundled instructions. Leave Monkey Commander
running while reading the guide in your browser. Choose Help → Check for
updates… to compare this version with the latest release on the website.
Help → About → Copy build info includes the platform and architecture.
If Monkey Commander crashes, check ~/.config/Monkey Commander/crash.log.
If XDG_CONFIG_HOME is set, look in its Monkey Commander folder instead.

Optional desktop launcher
-------------------------
To add Monkey Commander to your application menu, run these commands from
the extracted folder. The desktop-file-install command is provided by
desktop-file-utils. Repeat these steps after moving or upgrading the app.

    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$data/applications"
    install -Dm644 assets/monkey-commander.svg "$data/icons/hicolor/scalable/apps/monkey-commander.svg"
    desktop-file-install --dir="$data/applications" --set-key=Exec \
      --set-value="\"$PWD/monkey-commander\"" installer/monkey-commander.desktop

File dialogs and Trash
----------------------
Use F5 to copy files and F6 to move them. Ctrl+C, Ctrl+X and Ctrl+V work
in text fields. To use desktop file actions such as Properties, open a
local folder and choose File → Open in file manager.

Open and folder dialogs use Zenity. Save dialogs use the desktop portal
to suggest an editable filename, then fall back to Zenity if needed.
For these features, install zenity, xdg-desktop-portal and the portal
backend for your desktop.

F8 or Delete moves local files and folders to Trash after confirmation.
If the location does not support Trash or GIO (libgio-2.0.so.0) is missing,
the item stays in place. Undo and Ctrl+Z require the GVfs Trash backend.
If the original name is in use, restore the item from your desktop's Trash.
Shift+Delete and Shift+F8 delete permanently. Deletion inside an archive
or on a remote connection is also permanent.

Network shares and saved logins
--------------------------------
Press Ctrl+K, choose SMB and enter a server such as \\server or a path such
as smb://server/photos. Enter a user name and password or leave both fields
blank for guest access. Use a new name when copying or moving files to a
share. Existing files on the share cannot be replaced by these transfers.

SMB requires a desktop session with /usr/bin/python3, python3-gi, the GVfs
SMB backend (gvfs-backends) and gvfs-fuse. Listing shares also requires
libsmbclient.so.0.

To reuse a password or SFTP key passphrase, select the corresponding
Remember option and save the connection. This requires libsecret-1.so.0
and a Secret Service provider such as GNOME Keyring. Unlock your keyring
if prompted. If the keyring is unavailable, enter your credentials manually
with saving turned off.

C64 Ultimate
------------
Press Ctrl+K, choose C64 Ultimate and select Find Ultimate devices. Check the
device ID and choose Use this device. Live View uses the wired Ethernet
connection. Each C64 opens its own viewer. Press F11 for full screen.
For video or audio problems, see Stream → Performance diagnostics.
In Input → Joystick, assign Keyboard keys to a port or use a 1351 mouse
on port 1. PC gamepads require Windows. Recordings and video clips use
MKV on Linux. In the SID Player, choose Quick controls for playback.
HVSC song lengths are cached in ~/.cache/Monkey Commander/HVSC or under
XDG_CACHE_HOME when set.

REU and GeoRAM
--------------
Choose C64 → REU… in the Ultimate FTP pane or Machine → C64 → REU… in Live
View. Save or load a raw .reu or .georam image in a local folder or on an
SMB share. For SMB, connect with Ctrl+K first and select the mounted folder
in the file dialog. Use a new filename to keep earlier copies.

The C64 keeps running. Wait until the software has stopped using expansion
memory. Export requires FTP and Telnet Remote Menu Service. Loading, clearing
and restoring also require Ultimate DMA Service. Each write backs up the full
memory first and verifies it afterwards.

Live video can slow FTP and DMA. In Live View, choose Stream → Stop stream
and wait for it to stop before transferring. Choose Stream → Start stream
afterwards.

Cancel transfer waits for the current DMA command. Memory may be partly
written and there is no automatic rollback. After a timeout or disconnect,
let any pending write finish and confirm memory is stable before restoring.

To recover, choose Load image… or Load GeoRAM image…, then Saved backups…
and select a full-size backup for the correct Ultimate and mode. The default
backup folder is ~/.config/Monkey Commander/REU backups. See C64 Ultimate →
Back up expansion memory in the user guide for service settings and recovery.

Feedback
--------
Choose Help → Feedback / Report a bug… to open the feedback form. Enter
@VERSION@ for Linux in the Version field. Remove passwords and private
details from your report and any attachments before sending.

See LICENSE and THIRD-PARTY-NOTICES.txt for licensing and attribution.
