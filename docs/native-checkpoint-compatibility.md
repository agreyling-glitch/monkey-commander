# Phase 4G native checkpoint compatibility

**Phase 4H follow-up.** The PAL OneLoad64 v5 crunched Frogger PRG passed physical round trips with 128 KiB REU and 128 KiB GeoRAM on C64 Ultimate firmware 1.2.1. The [hardware test](../crates/infra/src/ultimate/freeze/frogger_hardware.rs) captured fast mode, reset to BASIC, erased a code signature and changed the first and last expansion bytes. In both runs it confirmed activity after restore, compared the workspace and lower stack and verified the entire expansion. The GeoRAM window uniquely identified bank 0, page 0. Other selections were tested separately with the counter and in VICE. This covers neither arbitrary games nor GEOS.

The remainder of this report records the original Phase 4G investigation, before the lock fix and physical round trips.

## Evidence and scope

The physical C64 Ultimate reported firmware 1.2.1, PAL, Action Replay Professional v5.0, expansion disabled, 128 KiB configured and preload off. The live checks were read-only. Drive A still held the temporary image from the prior session. The cartridge settings exposed expansion mode, capacity and preload options but no current GeoRAM page or bank. The earlier Phase 4F hardware run verified the counter at bank 5, page 3. No real game or GEOS checkpoint was restored on hardware during this investigation.

The active experiments used local software in VICE 3.9 x64sc, PAL, with disposable copies of the GEOS boot disk. VICE rejected 128 KiB GeoRAM. The tagged expansion tests used 512 KiB, with each 256-byte page initialized to its little-endian 16-bit page index repeated 128 times. The figures below describe these runs, not universal properties of the software.

| Program | Observation | Compatibility decision |
| --- | --- | --- |
| OneLoad64 v5 Frogger, crunched PRG | After selecting fast speed, all three code CRCs, the 768-byte workspace CRC and KERNAL vectors matched. CPU port low bits were 6, raster IRQ disabled and CIA controls matched. With either expansion, the assembled capture trap reached its wait loop, restored the IRQ vector and returned to `$EA31`. After replacing the workspace the game heartbeat and jiffy clock moved. Neither tagged image changed through the sampled gameplay. | Good PAL KERNAL candidate. These tests exercised the trap directly in VICE, bypassing the host lock. They did not test a full restore. The current GeoRAM file validator accepts only the counter. |
| OneLoad64 v5 Wizball CRT | With 128 KiB REU, advancing past the intro in VICE exposed RAM NMI `$7C66` and IRQ `$7C78`, CPU port `$35`, raster IRQ enabled and CIA2 controls `01 01`. The intro itself used different vectors. | The KERNAL IRQ entry and return assumptions fail. Preserve the existing raster handler, split table and NMI guard. A cartridge-free restore needs a separate return path and timing tests. |
| GEOS plain boot D64 | The desktop appeared with each expansion. RAM IRQ was `$FAA2`, NMI `$FB24`, raster IRQ enabled and CIA1 controls `80 00`. CPU port readings included `$30` and `$35`. The REU snapshot differed at 35,327 of 524,288 bytes. GeoRAM differed at zero bytes. | The current profile fails. Seeing a desktop does not establish GeoRAM driver support. Test a known GeoRAM driver and a disposable RAM disk before claiming support. Treat boot as destructive to REU contents. |

The desktop was sampled at idle. No drive CPU state, pending disk operations, open documents or RAM-disk consistency were restored. A GEOS experiment should start with closed documents, a disposable disk and a verified backup. Check drive identity and disk content, quiesce I/O, establish a safe interrupt boundary and workspace, then verify a known RAM-disk file and a subsequent disk operation after resume. Do not install the current trap into unknown GEOS memory.

## Frogger session lock (fixed in Phase 4H)

Both `capture_expansion` and `restore_expansion` in [reu_checkpoint.rs](../crates/infra/src/ultimate/freeze/reu_checkpoint.rs) hold the client media mutex. Frogger identification and the final resume check call [check_frogger](../crates/infra/src/ultimate/freeze/kernal.rs), which takes the same [non-reentrant mutex](../crates/infra/src/ultimate.rs) again. Capture can hang before the trap is installed. Verification can hang after restoration. The counter does not take these branches.

Keep the public locking wrapper and add a helper for callers that already hold the guard. Test both paths with a bounded timeout and prove that concurrent mounts stay blocked. Before a physical round trip, also verify that the Frogger profile tolerates the 32 borrowed bytes at the bottom of the stack. The cooperative counter explicitly hands these back. A moving heartbeat cannot prove stack integrity.

## Identifying GeoRAM without changing it

The [GeoRAM register description](https://www.c64-wiki.com/wiki/GeoRAM) specifies write-only selectors. A 6510 probe in VICE selected six pages and copied the entire visible window. These reads were executed by the emulated CPU, not debugger peeks.

| Bank | Page | Bytes read at `$DFFE $DFFF` | Unique window match |
| ---: | ---: | --- | --- |
| 0 | 0 | FF FF | 0 / 0 |
| 5 | 3 | 80 00 | 5 / 3 |
| 7 | 63 | 29 2D | 7 / 63 |
| 31 | 63 | 05 2A | 31 / 63 |
| 1 | 0 | FF AA | 1 / 0 |
| 0 | 63 | FF FF | 0 / 63 |

For a supported program, park execution, copy `$DE00–$DEFF` from the 6510 with I/O visible **before writing either selector**, and obtain a complete expansion export during that same pause. Confirm the frame, mapping and window are still stable. Compare all 256 bytes at every aligned offset.

- Exactly one match at byte offset `o` identifies the effective bank `o >> 14` and page `(o >> 8) & 63`. This identifies the mapped page, not any ignored high bits originally written. Reject offsets outside the verified addressable range.
- Zero matches indicate inconsistent evidence. Abort and release the program.
- More than one match is ambiguous. Only a separately validated program-specific selector record can resolve it. Never choose the first match or write a marker into live memory. A second read of identical data cannot distinguish duplicates.

After a verified expansion restore, select the saved bank and page and compare the entire window again before resuming. Readback alone cannot prove which duplicate was selected. Preserve the file's profile and mode guards.

Offline checks found 512 unique aligned pages in each of the Phase 4F original, checkpoint, advanced and resumed 128 KiB images. The known page at `$014300` matched only bank 5, page 3 in each. Duplicating that page in memory produced two candidates. An all-zero image produced 512. This tests the matching rule against actual exports, without assuming that all real images have unique pages.
