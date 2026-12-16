# Monkey Commander architecture

Monkey Commander is a dual-pane Windows file manager written in Rust. The main window and the C64 Live screen run in the same process. A pane can browse a local folder, a remote server, or the contents of a supported image. The C64 Ultimate's firmware handles machine commands and produces the live video and audio. Monkey Commander can inspect and edit a local D64 with the device switched off.

## Rust workspace

The root package builds the desktop executable. Three library crates separate file-manager rules, application state, and I/O. The workspace manifest records the dependency boundaries. [Cargo.toml](Cargo.toml)

| Package | Responsibilities | Workspace dependencies |
| --- | --- | --- |
| [monkey-commander-domain](crates/domain/src/lib.rs) | Directory entries, path conventions, sorting and selection, PETSCII conversion, and file-operation descriptions (`OpSpec`). | None |
| [monkey-commander-core](crates/core/src/lib.rs) | Tab state (`Panel`), directory loading, folder-size jobs, and the operation queue. Defines the `FileSystem`, `FileOps`, and `Watcher` interfaces. | Domain |
| [monkey-commander-infra](crates/infra/src/lib.rs) | Implements those interfaces and provides Windows shell integration, network clients, archive and disk-image I/O, and Ultimate streaming. | Core and domain |
| [monkey-commander](src/main.rs) | Starts eframe, loads settings, and connects the egui interface to the production adapters. Uses the glow/OpenGL renderer. | All three libraries |

## Panes and background directory loading

`MonkeyCommanderApp` owns two `Side` values. Each side holds a list of tabs and an active tab index. Each tab is a core `Panel` with its own location, navigation history, cursor, marks, and sort order. Keyboard shortcuts and menus dispatch file-manager actions against the active pane. [Application state](src/app.rs) · [Panel](crates/core/src/panel.rs)

When a tab changes directory, it starts a listing worker. The worker calls the filesystem adapter, sorts the entries, sends the result through a channel, and wakes the UI for repaint. Navigating again cancels the old request so a late network response cannot replace the new folder. A watched folder can refresh while its previous rows remain visible. Inactive tabs can defer a refresh until they become visible. [Listing worker](crates/core/src/listing.rs) · [Core interfaces](crates/core/src/ports.rs)

The production filesystem adapter dispatches listings by path. This lets the same panel display native folders, ZIP members, and D64 entries. FTP and FTPS reuse a control connection for listings and small commands and open separate connections for file transfers. Navigation can reuse a recent FTP listing. Refresh requests a new one. [Filesystem adapter](crates/infra/src/stdfs.rs) · [Archive paths](crates/infra/src/archive.rs) · [FTP client](crates/infra/src/ftp.rs)

## Background file operations

An F5 copy illustrates how work moves from the UI to storage.

1. The UI resolves the selected sources and destination into an `OpSpec` and puts it in the core `Queue`. The queue starts one pending operation at a time by calling `FileOps::start`. Pending operations can be reordered and failed operations retried. [Operation descriptions](crates/domain/src/ops.rs) · [Queue](crates/core/src/queue.rs)
2. The production adapter starts a worker and returns a `Job`. The worker uses a `Reporter` to send progress and completion messages and checks a shared cancellation flag. The UI polls the job while the worker copies data. [File operations](crates/infra/src/fsops.rs) · [Job and reporter](crates/core/src/job.rs)
3. On completion, the UI uses `OpSpec::touched_dirs` to refresh affected folders. Storage-specific code handles partial writes. For example, a download to a local file can stage the bytes before replacing its destination, and a D64 import checks that its source image is still current before publishing the edit. [Transfer adapter](crates/infra/src/xfer.rs) · [Staged writes](crates/infra/src/safe_write.rs) · [Disk import](crates/infra/src/disk_import.rs)

## C64 Ultimate integration

An **Ultimate** connection profile identifies both the FTP filesystem and the firmware's HTTP control service. FTP handles pane browsing and file transfers. The blocking `UltimateClient` handles device information, drive and peripheral status, machine commands, media launches, and stream control. The UI sends device requests on workers and polls their replies. The target connection matters: a file selected on that Ultimate's FTP pane can be addressed by its device path, while a local program or cartridge is uploaded for launch. [Connection UI](src/app/remote.rs) · [Device dialog and media dispatch](src/app/ultimate.rs) · [Firmware client](crates/infra/src/ultimate.rs)

A disk set associates an ordered list of device image paths with a client and drive. Next and Previous use the last confirmed mount and check the drive's actual image before swapping, so an external disk change invalidates the old position. SID playback has its own controls. Both C64 menus and the virtual FREEZE key use the Game Library quick-save workflow for native Wizball and Frogger checkpoints or an active Action Replay session. [Disk-set state](src/app/ultimate/disk_set.rs) · [Drive checks](crates/infra/src/ultimate/disk_set.rs) · [Freeze implementation](crates/infra/src/ultimate/freeze.rs)

## Live screen

The Ultimate dialog owns the Live screen and presents it in a separate egui viewport. Its stream session runs independently of the file-operation queue, so the user can switch to the main window and copy files over FTP during playback. Stopping the stream leaves the viewport open. Closing the viewer ends the session. [Live viewport](src/app/ultimate/live_window.rs) · [Session lifecycle](crates/infra/src/ultimate/live.rs)

| Path | How it works |
| --- | --- |
| Video | The session binds a UDP receiver and asks the firmware over HTTP to send VIC video to it. It can retry using LAN multicast if the firmware cannot resolve the unicast destination. The receiver assembles packets into complete frames, converts VIC color indices to RGB, and supplies the latest frame for rendering. [Video receiver](crates/infra/src/ultimate/video.rs) |
| Picture | The viewer applies cropping, scaling, color controls, optional sharp bilinear filtering and CRT effects when drawing the frame. The Cyberpunk monitor and clickable keyboard are viewer artwork. Full screen can show just the active C64 picture. [Picture renderer](src/app/ultimate/live_screen/picture.rs) · [Fragment shader](src/app/ultimate/live_screen/picture.frag) |
| Audio | A separate UDP receiver buffers stereo samples. Native playback feeds the PC's default audio output through CPAL. The viewer can mute or restart audio while video continues. [Audio receiver](crates/infra/src/ultimate/audio.rs) · [Playback](crates/infra/src/ultimate/playback.rs) |
| Keyboard | The viewer maps physical keys, pictured keys, and PETSCII palette choices to C64 input. An ordered worker sends events through the firmware API. Releasing capture clears the viewer's held inputs. [Keyboard mapping](src/app/ultimate/keyboard.rs) · [Input worker](crates/infra/src/ultimate/keyboard.rs) |

Windows Firewall setup is optional in the MSI and available from **Live screen → Stream → Configure firewall**. The helper scopes inbound UDP to the executable, selected Ultimate IPv4 address, adapter, and network profile. On firmware 1.2.1 the Ultimate sends video from port 53248 and audio from port 54272. The PC chooses its receiving ports when the session starts. [Firewall helper](src/live_firewall.rs) · [Firewall rules](installer/live-firewall.ps1)

## Disk images and cartridge inspection

| User operation | Supported formats and implementation |
| --- | --- |
| View a directory | F3 reads D64, D71, and D81 images from a local folder or the Ultimate's FTP pane. The viewer bounds the read by format and passes the bytes to the directory parser. The display includes PETSCII names, file types, block counts, and free blocks when available. Ctrl+Q provides an in-pane D64 preview. [F3 viewer](src/app/preview/disk.rs) · [Format selection](crates/infra/src/d64/directory_view.rs) · [Quick View](src/app/quickview.rs) |
| Browse and extract | Enter opens a D64 as a virtual directory. F5 copies selected extractable entries to the opposite pane. A directory slot identifies an entry even when two names match. The reader follows the file's sector chain to obtain its payload. [D64 reader](crates/infra/src/d64.rs) · [Virtual filesystem](crates/infra/src/archive.rs) |
| Create or edit | A blank D64 uses the requested label and ID and starts with 35 tracks and 664 free blocks. F5 into an open D64 accepts PRG and SEQ files. The writer updates the directory, sector chains, and block allocation map together. [Blank image creation](crates/infra/src/d64/blank.rs) · [D64 writer](crates/infra/src/d64/writer.rs) |
| Inspect a cartridge | F3 parses a CRT header and its CHIP packets to show cartridge hardware and bank layout. Launching that cartridge on the C64 is a separate firmware command. [CRT viewer](src/app/preview/crt.rs) |

**Writing a D64 on the Ultimate** needs both FTP and HTTP. The import worker checks that the image is unmounted, downloads a snapshot, and prepares the edit locally. It stages the edited image on the device, verifies its bytes, and rechecks the original and mount state before replacement. It retains a backup during the rename and verifies the final file. If recovery would overwrite a competing file, it reports the backup location. Local imports use a checked, staged replacement on the PC. [Local import](crates/infra/src/disk_import.rs) · [Ultimate FTP import and recovery](crates/infra/src/disk_import/ultimate_ftp.rs)

## Testing

Run the workspace suite from the repository root. Windows integration tests share shell state, so the release script runs them serially. [Local release script](.github/scripts/build-windows.ps1)

```powershell
cargo test --workspace --locked -- --test-threads=1
```

Core tests exercise panels and the queue with in-memory filesystem and operation adapters. Infrastructure tests cover disk parsing and writing, temporary files, loopback servers, and packet handling. Tests that exercise a physical Ultimate are opt-in and marked `#[ignore]`. Read the setup and device effects for the specific test before running it. [Core test adapters](crates/core/src/fake.rs) · [Infrastructure integration tests](crates/infra/tests)
