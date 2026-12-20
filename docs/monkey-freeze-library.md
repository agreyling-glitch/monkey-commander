# Monkey Freeze in Game Library

The joystick selector beside **Play** shows the saved hardware setting. **Auto** learns the current Normal or Swapped setting on launch. Click the selector to change it for all versions of the game.

Click a saved-game thumbnail and choose **Use as cover** to copy its screenshot to the library’s Saved game covers folder. The cover survives replacing or deleting the save. **Restore cover** switches back to downloaded artwork.

Open **Saved Games** on the Game Library toolbar (the archive icon on narrow windows) to browse all three save formats. Choose **Saved games** to filter the library, or select a title and click **Saved Games** next to its previews. This opens **All versions** for that title. Use the version filter to narrow both saves and save history. **Continue** reviews the latest eligible save across versions. **Play** and **Launch with Monkey Freeze** still use your selected version.

If a PRG is unavailable, a unique library title match can still show its snapshot. Ambiguous matches remain available through the toolbar under **Unlinked**. A filename match never substitutes another program for a live load. A compatible standalone snapshot can start without the original PRG. You can browse offline. Connect an Ultimate to continue playing.

Use **Manage → Library settings… → Advanced settings** to configure Action Replay. Open **Saved Games → Advanced** for capture and import controls for the selected version, compatibility reports with Developer tools enabled, or **Other PRG or mounted disk…**.

In the save list, use the arrow keys or D-pad to select, Space or X to preview a screenshot, Enter or A to review a load, and Escape or B to go back.

## Developer tools

Open **Game Library → Manage (gear) → Library settings…** and scroll to **Developer tools**. The switch starts off and saves automatically. Regular Monkey Freeze play, automatic tracking, checked restores and the pause controls work with it off.

- **Freeze diagnostics…** opens Live View for a scan or continuous hardware tracking. You can also right-click a game's launch button and select **Play with hardware tracking**.
- **Test cartridges…** opens the 0.2–0.8 RAM, CPU, snapshot, BASIC and raster tests. Reset requires confirmation and discards unsaved C64 progress.
- **Compatibility reports…** opens the saves browser with expandable compatibility history and readback reports. You can review these offline.

## Start a game

Select a compatible local PRG in **Version**. **Launch with Monkey Freeze** is checked by default. Clear it for a regular launch. The library remembers this choice for the exact PRG contents, including after a rename. If the checkbox is disabled, hover over it for the reason. For OneLoad64, try the crunched PRG.

Press **Play**, check the game and filename, then choose **Start & play**. Click the cover or save image to enlarge it. **Advanced options** includes the path, folder shortcut and technical information. When restoring a save, this is also where you can opt into inferred SID writes.

The review uses Enter or A to confirm, Escape or B to go back, Space or X to enlarge the image and F2 or Y to toggle advanced options.

## Launch and restore preferences

Open **Manage → Library settings… → Monkey Freeze**. Settings apply to new sessions. Turn off remembering launch preferences to keep checkbox changes in the current session only. The library keeps your previous per-version choices for when you turn remembering back on.

Automatic resume after saving and after live restoration can be set independently. Use the settings cog in Live View to adjust resume behaviour for this session and optionally include inferred SID writes. Click the tracking status for compatibility, hardware details and paused CPU registers. Choose **Manage saves → Save history** to browse previous versions. A live load always verifies a backup before writing. If you disable retention, the temporary copy is removed after successful memory restoration. Keep retention enabled to recover from a later gameplay crash.

Reset confirmation is on by default. Turning it off lets Play, Continue, Load or Quick load reset the machine without another prompt. File and compatibility checks still apply. Keep confirmation enabled to review a save or adjust SID options before starting.

The compatibility label shows green for your hardware verification, blue for VICE verification, orange for experimental, grey for untested and red for unsupported. VICE checks activity during specific test runs. It cannot guarantee gameplay, audio or every point in a game. Use **My Ultimate restore test** to record Works or Failed. Clear returns to the bundled assessment.

A reset discards unsaved C64 progress. Use a trusted network because 6510 tracking can multicast CPU activity. Keep Live View open during transfers.

## Pause and play

The resizable Live View panel shows the current game, available library details, session time and tracking health. Browse occupied slots while playing. Click a thumbnail to enlarge it, select a save name to inspect it or use the pencil to rename it. The panel highlights the last loaded save and offers the next empty slot. Expand the quick save and recovery sections when available.

Select **Save** while playing to prepare a save. **Cancel** clears it. Press the physical freezer button or F11 on the Ultimate’s USB keyboard to capture after the pause is verified and the slot is rechecked. Collapsing the panel keeps a compact status strip visible. The panel reopens when you freeze.

**Load** and **Quick load** (F9) normally restart the C64 directly from a snapshot, even during play. When the C64 has keyboard input, F9 remains RUN/STOP. Click **Quick load** directly or press Escape to release keyboard input before using F9. You do not need to press the freezer button. This discards unsaved progress without making a backup.

Press the physical freezer button or F11 on a USB keyboard attached to the Ultimate. Live View mutes during the pause. Choose **Side panel** for vertical slots, **Overlay** for larger cards. Click the tracking status for diagnostics or the settings cog for restore preferences. Click a screenshot to enlarge it.

| While paused | Action |
| --- | --- |
| 1–9, arrows or D-pad | Select a slot |
| Enter or A | Load an occupied slot or save to an empty one |
| X / Y | Save / load the selected slot |
| F5 / F9 | Quick save / load the latest quick save |
| Escape or B | Resume after dismissing any open preview or confirmation |

Windows controller shortcuts use XInput. Quick saves use separate history from numbered slots, including Slot 9. The game automatically resumes after verification by default. **Manage saves** keeps the game paused. **Resume & exit to library** leaves the C64 running and stops the link after resume.

## Continue or recover

Choose **Continue playing** in the sidebar for the newest eligible save per game, sorted newest first. Search by title or slot name, filter by genre or change the sort order. Click a screenshot to enlarge it. Use the arrow keys or D-pad to move, Enter or A to continue, Space or X to preview and controller Y for saves. The three-dot menu opens saved games or save history. The library remembers your last category. In **Saved Games**, choose **Load…** or use **Load** in Live View. Check the preview and timestamp before choosing **Load & play**. **Don’t ask again this session** skips later restart prompts for Monkey Freeze loads until Live View closes. To restore prompts sooner, select **Settings cog → Confirm before restarting to load**. Snapshot checks still apply.

To protect the current game, enable **Settings cog → Live restore with backup** in Live View. The setting stays with the current link when you close settings. Choose a save for the exact running version and press the physical freezer button or USB F11 if the game is running. Review the pause and choose **Load & resume** (or **Load game** with automatic resume disabled). Enable **Review verified plan before loading** to check the comparison and approve the transfer separately. A live restore verifies a backup before replacing the pause.

## Save history

Open **Saved Games → Save history** to browse current and previous versions of slots with history, including live backups. Click a preview to enlarge it. **Load…** starts from the chosen snapshot. **Copy to slot** or **Make current quick save** creates a new current version. Use **Unlinked** in the all-games view for missing PRGs.

Under **Manage → Library settings… → Advanced settings → Monkey Freeze · Save history**, choose how many previous versions to keep per slot (0–20, default 3). New sessions apply the limit after the next verified save in that slot. Imports and copies also apply the limit. Quick saves have their own limit. With **Keep live restore backups** enabled, a successful live restore keeps the same number of backups per slot, with at least one. Each storage folder keeps its own history. Opening the browser never trims files.

To remove older versions now, filter **Save history**, choose **Clear save history…** and review the list before confirming. This permanently removes the listed older snapshots and live backups. It preserves the latest numbered and quick saves in each folder, unrecognized files, and native and Action Replay checkpoints. Export anything you want to keep first.

Files live under `Monkey Freeze/Games` in the enabled capture folder, or in your home folder by default. The library also searches the original home location. Slot names and hardware ratings are local profile data and stay separate from exported snapshots.
