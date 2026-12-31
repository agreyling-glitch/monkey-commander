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

Feedback
--------
Choose Help → Feedback / Report a bug… to open the feedback form. Enter
@VERSION@ for Linux in the Version field. Remove passwords and private
details from your report and any attachments before sending.

See LICENSE and THIRD-PARTY-NOTICES.txt for licensing and attribution.
