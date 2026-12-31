# Hands-on projects

Use copies in a folder called `C64 Lab`. Projects 1–3 need no C64. Check the target before sending keys or launching a program.

## Find your way around

![Tools menu in the main window](../images/tools.jpg "1402 186 49 394 452 | 418 106 Open your library or search Assembly64. | 441 224 Manage C64 and file server profiles. | 430 344 Find a command by name. | 404 464 Change settings and shortcuts.")

The pictures use example folders. Some screenshots show the earlier name “Live screen” for Live View. In the interactive guide, click a picture to enlarge it. Match the numbers on the picture to the notes underneath.

**PC keys** appear in bold. **RETURN** means the key on the Commodore. In a captured Live View, the PC’s **Enter** sends RETURN. **Esc** releases capture. An arrow between menu names means choose them in order.

## 1 · Practice a batch rename

**Result** — Two practice files with numbered names, then a successful undo. You need a local folder and two ordinary text files. Leave your game collection untouched.

1. **Prepare the practice folder**
   Open `C64 Lab`. Press **F7**, create `Notes` and open it. Create `Intro.txt` and `Controls.txt` with **F9**. Add a line to each with **Shift+F4** and save.
2. **Select the pair**
   Use **Ctrl+S** in the file pane and enter `*.txt`. Check that only the two practice files are marked. Press **Ctrl+M**.
3. **Make a numbered sequence**
   Use `[P]_[C]` for the name and `[E]` for the extension. Set the start and step to 1, with three digits. The preview should show `Notes_001.txt` and `Notes_002.txt`.
4. **Apply and undo**
   Click **Rename**. Back in the pane, confirm both names, then use **Ctrl+Z** before doing any other file operation. Both original names should return.

If the preview shows the same name twice, check that the counter token is present. If a numbered file already exists, move to an empty practice folder. **F3** lets you check that the contents stayed with the correct file.

## 2 · Inspect a PRG without running it

**Result** — You know where the first payload byte belongs in C64 memory. Use a trusted PRG with a conventional BASIC load address. A PRG can contain machine code as well as BASIC.

1. **Read the header**
   Select the PRG and press **F3**. In the first row, look at the two bytes at offsets 0 and 1. If you see `01 08`, the address is `$0801`. The low byte comes first.
2. **Jump by address**
   Press **Ctrl+G**, select **C64 address**, and enter `0801` in hexadecimal. You should land on the third byte of the file. If the first pair was different, use that file’s actual load address.
3. **Check the offset**
   Change the jump mode to file offset and enter `0002`. The cursor should land on the same byte. Select several bytes and use **Ctrl+C** for the hex values or **Copy PETSCII** for characters.

Try a second address. For a PRG loaded at `$0801`, file offset `$0012` corresponds to `$0811`. Subtract two for the header before adding the load address. This calculation describes the initial load. A decompressor may move the program when it runs.

## 3 · Build and check a practice disk

**Result** — A standalone D64 with a program you can extract unchanged. Use a small PRG of your own and a regular local folder. Make sure no disk with the proposed name already exists.

1. **Prepare the image**
   Put the folder containing the PRG on the left. On the right, open `C64 Lab` and choose **File → Create blank disk… → D64**. Use filename `Lesson`, label `LESSON` and disk ID `01`. Choose **Create & verify**, then close the dialog.
2. **Check the blank**
   Press **F3** on the new image. Look for the label, ID and 664 free blocks. Close the preview and press **Enter** to open the image as a folder.
3. **Add the program**
   Return to the left pane with **Tab**. Select the PRG and press **F5**. Verify that the destination is the disk image. Copy the file. Look for the new entry on the right and fewer free blocks.
4. **Extract a copy**
   On the left create and open an empty `Round trip` folder. Activate the right pane, mark the disk entry and use **F5** to extract it to the left.
5. **Compare**
   Return to the original file in one pane and the extracted copy in the other. Right-click the original, choose **Calculate SHA-256 HASH** and **Copy hash**. Calculate the copy’s hash and paste the first value into **Published checksum**.

A match confirms that the program bytes survived both transfers. The disk’s PETSCII filename can differ. A mismatch calls for another look at the selected files. Comparing the whole D64 against the PRG will always compare different objects.

## 4 · Make a real save disk

**Result** — A short BASIC program survives ejecting and remounting a writable disk. This project writes to a new SD card image and uses the C64’s BASIC memory. Finish your current work first.

### Mount a fresh disk

1. **Check the drive**
   Open **C64 → Information**. Use an enabled 1541 drive on device 8. If a disk is already in use, save its work and wait for the drive to stop before ejecting.
2. **Create the disk**
   In a writable folder on the Ultimate’s SD card, use **File → Create blank D64…**. Name it `LabSave.d64` with label `LAB SAVE` and ID `02`. Keep it separate from Lesson.d64.
3. **Mount without launching**
   Right-click the new D64, choose **C64 Ultimate…**, select the correct drive and **Read/write**, then **Mount disk**. Check the image shown in **Drives**.

### Type a program

Open Live View and click the picture. At the BASIC `READY.` prompt, type `LIST` and press **Enter**. Save any existing program and start with an empty session. Type these lines, pressing **Enter** after each.

```
10 PRINT "MONKEY COMMANDER"
20 FOR I=1 TO 3
30 PRINT I
40 NEXT I
RUN
```

You should see the title and the numbers 1, 2 and 3 on separate lines. If you made a mistake, type the corrected line with its number and press **Enter**. Check it with `LIST`.

If you use **Quick Commands → Paste from clipboard**, paste the program and RUN only. Check the preview and enable **Return after last line**. Keep the next command separate so you can check the result first.

### Save and prove it

At the next prompt, enter the following command once. It writes the program to the blank disk.

```
SAVE"COUNT",8
```

Wait for `READY.` and for disk activity to stop. Release the PC keyboard with **Esc**. Eject the image in **Drives**. Refresh the SD folder, select `LabSave.d64` and press **F3**. Check for a closed PRG called `COUNT` before continuing.

**If COUNT is absent, keep the listing in memory.** Check the drive number, path and write mode. A protected disk rejects the write. A temporary disk loses its changes on eject. Use another blank writable disk for a retry.

Mount that same SD image **Read-only**. Return to BASIC and type `LOAD"COUNT",8`. Wait for `READY.` before entering `RUN`. The same output should appear. Eject the disk when finished. Your program now lives on the SD card even after you turn off the C64.

For other devices and filenames, see the C64-Wiki references for [SAVE](https://www.c64-wiki.com/wiki/SAVE) and [LOAD](https://www.c64-wiki.com/wiki/LOAD).

## 5 · Change sides without restarting

**Result** — A game continues from one side to the next. Use a two-sided game you own that loads from 1541 device 8. This exercise replaces the current program. Disk sets mount read-only, so choose a game that needs no disk writes.

1. **Put both sides together**
   Transfer your copies to a single folder on the Ultimate. Use clear names such as `Voyage - side 1.d64` and `Voyage - side 2.d64`.
2. **Build the set**
   Right-click the first image and choose **Create disk set…**. Check both sides and their order. If the names did not match automatically, mark both images and create the set manually. Save it for Drive A.
3. **Start once**
   In **Disk sets…**, select disk 1. Choose **Mount & run…**, select the loader and confirm **Reset & run**. To load manually, choose **Start set** instead and follow the game’s instructions. Check for disk 1 of 2 in Live View.
4. **Wait for the prompt**
   When the drive is idle and the game asks for side 2, click **Next disk**. Confirm disk 2 of 2, then press the key requested by the game.

If the prompt stays, check the drive, edition and actual filename in **Drives**. A game might ask for the back of disk 1 before disk 2. Pick the exact side from the position button. Using **Reset & run** again would restart the game.

## 6 · Compare two C64s side by side

**Result** — Two live pictures with independent settings. This test only needs ordinary video. Leave both machines running their existing programs.

For help connecting both machines, follow steps 1 and 2 of [Copy files between C64 Ultimates](#chapter-03) in chapter 03. The rest of that tutorial shows how to give each machine a copy of the same program.

1. **Identify the pair**
   Open separate Studio and Den profiles in different panes. Check the stored wired addresses. Use each pane’s **C64 → Information** and note the two firmware versions and video standards.
2. **Open the viewers**
   Open **C64 → Live View** on Studio and then Den. Arrange the windows side by side. Release input with **Esc** after changing focus. Mute Den under **Media → Audio**.
3. **Compare the feeds**
   Enable **Stream → Performance diagnostics** in each. Watch a moving scene for about 30 seconds. Note the starting and ending values of Missing frames, Incomplete frames and Preview skips.
4. **Change one thing**
   On the window with the most preview skips, record the current CRT setting and switch the shader off. Observe for another 30 seconds. Compare the increases in counters over equal periods.

If preview skips fall while network losses stay low, the PC’s display workload was a factor. If both streams lose incoming frames together, try one stream alone and check the shared network path. Compare PAL against its own expected rate and NTSC against its own.

**Finish** by restoring the shader, sound and diagnostics choices you changed. Close just Den’s viewer. Studio should continue. See **Live View reference** for interpreting each measure.

## 7 · Build a shelf for a particular edition

**Result** — A title opens on the file you chose, even if several editions are available. You can finish this exercise without running it.

1. **Add your folder**
   Choose **Tools → Game Library… → + → Add folder…**. Select a small folder of extracted games. Search for one title you own in two formats.
2. **Verify the copies**
   Select the title. Inspect **Versions** and **Overview → Location**. A cartridge and a PRG can share a cover while starting differently. If the editions were grouped incorrectly, follow **Game Library → Correct a grouping**.
3. **Keep the right version**
   Choose your preferred file and location and click **Preferred**. For Monkey Freeze choose an eligible local single-load PRG and check the compatibility label. You can keep the CRT as an alternative.
4. **Verify the preference**
   Select another title, then return. Read the version, profile and target C64 before using **Play**. Clear the preference by clicking **Preferred** again if you chose the wrong edition.

### Find a release again

In **Tools → Assembly64…**, reset the filters. Try `year:1987 category:games`. Name the search `1987 games` and save it. Open a release and use **F7** to mark a favourite. Choose a file and press **F3** to inspect it. Avoid **Enter** on a runnable file during inspection.

Run the saved search again and compare it with **Favourites**. The first asks for the current results, the second locates a specific release. Neither action makes a durable offline copy of its files.

## 8 · Rehearse a save before a long game

**Result** — A tested recovery point for one exact game version. Use an expendable session. Starting and restoring in this exercise can reset the C64.

1. **Check the launch**
   Prepare wired Live View and **6510 Only** debug streaming. In Game Library, select a compatible local PRG. Enable **Launch with Monkey Freeze**, press **Play** and confirm the machine.
2. **Make an early save**
   Wait for active tracking and a stable scene. Choose an empty slot. Follow the prompt using the physical freezer or **F11 on a USB keyboard connected to the Ultimate**. Wait for verification.
3. **Make a visible change**
   Check the slot’s picture and time, then move your character. Pick a change you are willing to lose. Stop if the save is unverified or limited to live restore.
4. **Test the return**
   Choose **Load** beside the verified slot. Review the timestamp and confirm the reset. Compare position, controls and sound with the earlier scene. Export a separate snapshot through **Save history** for long-term storage.

If the snapshot requires a live load, follow **Freeze a game → Live restore with backup** instead. A screen image proves what was displayed. Only a successful load tests whether the game can continue.

## 9 · Keep ten seconds of a longer replay

**Result** — A short video with its original soundtrack and a matching preview. Look for an MKV on Linux or an MP4 on Windows. This exercise needs a moving picture and incoming sound. Use your own material.

1. **Prepare**
   Select **Original C64 output** and **Original stereo** in Recording settings. Turn on **Capture → Instant replay**, choose the folder and allow more than ten seconds to accumulate.
2. **Find the end**
   Open **Replay timeline** and pause. Step to the last frame you want. Note its time. The machine continues running while you review.
3. **Set the range**
   Move back about ten seconds and click **Mark in**. Return to the end frame and click **Mark out**. Use 1× playback to check the sound.
4. **Save the selection**
   Choose **Save clip**. Wait for export to finish. Look for a `C64_Clip_` movie and PNG. Play the file and check the start, finish and audio.

Use **Go live** to catch up. Turn off Instant replay when you no longer need the buffer. **Alt+F3** saves the latest 30 seconds of live footage, so it gives a different result from the marked range.

## 10 · Compare profiles before an upgrade

**Result** — A usable settings backup with a record of what it leaves out. You can finish the comparison without modifying hardware or installing firmware.

1. **Make the reference copy**
   Open **C64 → Configuration…**. Refresh. Save a named profile with the machine name and firmware version, then save a JSON backup outside the program folder.
2. **Record exclusions**
   Note the drive assignments, wired and wireless setup and any settings excluded in Device details. Keep passwords separately. Back up disks and expansion memory if needed.
3. **Reopen the backup**
   Use **Restore** to read the JSON into the comparison view. Confirm the model, time and version. Turn on **Differences only**. With no intervening changes, the list may be empty.
4. **Finish without writing**
   Close the comparison without applying it. After a later update, run the comparison again. Check missing values, changed names and defaults before choosing individual settings.

The profile answers “How was this C64 configured?” The file copy answers “Where is my program?” An expansion image or a tested game save answers a different recovery question. Keep each item you need.

## 11 · Extract a program and its notes

Use a local Lynx archive containing a PRG and a SEQ. This exercise needs no C64. It leaves the archive and any earlier copies intact.

1. **Prepare two panes**
   Open a new `C64 Lab` subfolder on the right. On the left, open the .lnx with **Enter**.
2. **Read the notes**
   Highlight the SEQ and press **F3**. Switch between **Text** and **Hex**. Press **Insert** to mark the notes and **F3** to return.
3. **Add the program**
   Move to the PRG and press **Insert**. Check that two entries are marked. Press **F5** and review the proposed names.
4. **Verify both copies**
   Check the destination, choose **Copy & verify**, then **Show in panes**. Look for both saved files. No program starts.
5. **Try a name conflict**
   Review the same entries again. **Keep both** suggests numbered filenames. Switch to **Skip existing**. If both names exist, there is nothing left to copy. Go back without starting another transfer.

If you can see names but cannot preview or extract, see [A Lynx archive will not open or extract](#chapter-09).
