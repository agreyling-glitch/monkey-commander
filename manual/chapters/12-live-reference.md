# Live View reference

For the first connection, see [01 · Getting started](#chapter-01). For menu paths and basic operation, see [05 · Live View](#chapter-05). Use this chapter to interpret a reading, compare settings or predict what a capture will contain.

For the elapsed time shown in **Now playing**, see [Advance at a known song length](#chapter-04). That clock estimates playback since launch. Use **SID Studio** to inspect register activity on the connected C64.

## Read the stream diagnostics

Choose **Stream → Performance diagnostics**. Let the numbers settle for a few seconds with the window in front. The overlay updates about once a second. Toggle it again to hide it. Gaming Mode offers the same panel under **Performance**.

The top line shows the current latency profile and the rate of complete incoming frames. Use **Stream** to check the actual standard and input size. These figures are useful reference points for a steady picture.

| Input | Nominal frame spacing |
| --- | --- |
| PAL, 384 × 272 | 50 fps, about 20 ms |
| NTSC, 384 × 240 | 60 fps, about 16.7 ms |

A static BASIC screen still receives frames. For judging motion, use the same scrolling scene each time you compare settings.

### Arrival and display

**Frame interval** is 1,000 divided by the incoming frames per second. **Arrival jitter** measures how much the spacing between complete frames varies. The app smooths this measurement and starts a new sequence after a loss. A dash means there is no measurement yet.

**Preview** counts fresh frames the PC takes for display. **Preview submit** measures the average wait from completion of a frame on the PC until the app submits it for drawing. The time for a controller press to reach the C64 and the monitor’s own delay fall outside this figure.

**VIC decode** identifies the CPU or GPU used to convert the C64 video data into a picture. Live View selects this automatically. A CPU reading is normal when GPU decoding is unavailable.

**CRT shader · GPU** measures time spent drawing the live CRT effect. It reads **Off** when the effect is inactive or you are reviewing replay footage. Some graphics drivers can draw the picture without reporting timings. In that case you may see **GPU** without a time or a dash.

### The three frame counters

Read these as running counts for the receiver. Watch which numbers increase over the same short interval. One old orange count can outlast the problem that caused it.

| Counter | What happened |
| --- | --- |
| Missing frames | Frame numbers skipped ahead. An entire frame went unseen. |
| Incomplete frames | Some of a frame arrived, but the receiver moved on before it could finish it. |
| Preview skips | A newer complete frame replaced one still waiting for display. |

A PAL frame arrives in 68 packets and an NTSC frame in 60. One missing group of four lines can cost a whole picture. Recording and replay receive complete frames independently of the preview. An increase in preview skips alone does not mean those frames are missing from the movie.

### Choose the next adjustment

**Incoming rate falls and loss counts rise.** Pause a large transfer, connect the PC by cable if possible and observe again. Try one C64 at a time. Reducing CRT effects on the PC cannot replace missing video packets.

**Incoming rate stays steady while Preview falls.** Try a smaller window and **Media → Picture → Monitor presets → Modern LCD**. If preview skips settle, restore your usual resolution and add back one effect at a time. Check whether an export is still running.

**Both rates look good but controls feel late.** Compare Preview submit in **Quality** and **Balanced**. Try **Low Latency** with the same scene. Leave **Machine → Performance** alone for this test. That menu changes C64 processor timing.

## Latency and sound

Each incoming sound packet holds 192 stereo sample frames, roughly four milliseconds. **Audio buffer** shows the current PC playback queue in milliseconds. It can vary around the target. An empty or muted output can have very little queued sound.

| Stream latency | Target and tradeoff |
| --- | --- |
| Quality | 24 ms, six packets. Full effects and most room for uneven arrivals. |
| Balanced | 12 ms, three packets. Full effects and later frame pickup. |
| Low Latency | 8 ms, two packets. Later pickup and lighter live effects. |

**Quality** is the initial profile. Low Latency bypasses bloom, colour bleed, horizontal softness, phosphor persistence and analogue noise in the live preview. The saved settings stay intact. Use Quality or Balanced to judge the effects before exporting with **As displayed**.

### Dropouts or silence

If the audio buffer repeatedly drains, move up one step towards Quality. The receiver can reorder a few packets. An isolated lost sound packet can become a short silence. A long gap can cause playback to jump to the current audio.

After about two seconds without packets the feed can show **No audio packets**. Automatic retries continue while the stream runs. **Media → Audio → Restart audio** requests another audio feed without restarting video. Wait for a pending connection attempt to finish first.

**Meters move but the speakers are quiet.** Check the vintage monitor’s power switch, PC playback controls and default audio output device. During replay review, **Pause**, **¼×** and **½×** are silent. The meters still follow the live C64.

**Meters stay flat during a known sound.** Open **Media → Audio → Audio & SID settings…**. Check mute, volume and pan on the **Mixer** tab. Under **Routing & sockets**, verify the selected chip and address. If starting a tune changes your routing, check **Automatic SID configuration** there. Hardware mixer adjustments affect the incoming signal for every capture.

### PC playback settings

Volume runs from 0 to 100% and starts at 100%. Balance runs from L 100 through 0 to R 100. Centre preserves both channels. Full left silences the right, and full right silences the left.

**Mono playback** averages the channels before applying balance. In mono, swapping left and right has no audible effect. **Reset playback settings** centres the balance, restores full stereo volume and clears mute, channel swap and mono. Lower your speaker level first if needed.

## Picture controls at a glance

The following values are the starting settings for a fresh profile. Previously saved preferences and **Set as defaults** can change what a new C64 inherits. For a neutral comparison, choose **Media → Picture → Monitor presets → Modern LCD**.

| Control | Range and initial value |
| --- | --- |
| Brightness | −100 to 100, starts at 0 |
| Contrast | 0 to 200, starts at 100 |
| Saturation | 0 to 200, starts at 100 |
| Scanlines | 0 to 100%, starts at 0 |
| Sharp bilinear | Off |
| CRT shader | Off |

The initial picture uses the Default palette, visible C64 border and Cyberpunk frame. **No frame** removes the cabinet. **Hide C64 border** crops the video itself to 320 × 200. Restore the border if a score, sprite or demo effect goes missing.

When you first choose a vintage cabinet, the keyboard, glass reflections, power animation and screen glow are enabled. **Degauss on power-up** and **Transformer hum** start off. Turn off **Match picture on selection** to compare different cases under the same picture settings.

### Compare monitor presets

Vintage presets turn on sharp bilinear filtering and the CRT shader. Each uses a 1× mask. Here are practical starting points, with the preset’s palette and scanline strength.

| Preset | Starting look |
| --- | --- |
| Commodore 1702 | Pepto, 32%. Warm with moderate bleed. |
| Commodore 1084S | Colodore, 25%. Light filtering for text. |
| Commodore 1802 | Pepto, 29%. Gentler contrast than the 1702. |
| Sony Trinitron | Colodore, 36%. Cool, sharp with a vertical grille. |
| 1980s PAL television | Pepto, 38%. Warm, curved with strong colour bleed. |
| RF television | VICE, 30%. Softer with visible noise. |

**Save as Custom** holds one combination of palette choice, filtering, CRT effects, scanlines and colour adjustments. It leaves the physical video standard, cabinet and border choice alone. **Load custom palette…** has one separate set of imported colours. Keep the original palette files if you plan to switch between several.

### Advanced CRT and Analogue signal

The default mask is **Aperture grille**, 8% strength at 1×. Strength ranges from 0 to 100% and size from 1× to 4× in output pixels. Curvature, bloom, edge shading and beam spread each start at 0 and go up to 100%.

Colour temperature starts at 0. Move towards −100 to cool the image or +100 to warm it. Colour bleed, horizontal softness, phosphor persistence and analogue noise each start at 0 and go up to 100%.

**Text fringes or blurs.** Reduce colour bleed, then horizontal softness. Compare a monochrome screen using **Grayscale**. If stationary edges look clean but moving text trails, lower persistence. Use Balanced or Quality to see that change.

**Corners disappear or look too dark.** Restore the C64 border, then reduce curvature and edge shading. If bright characters spill into one another, reduce bloom. To soften dark scanlines only around bright details, increase beam spread.

**Scanlines vanish in a movie.** At one output row per source line there is no room between lines. Use **As displayed** at 720p or higher. To compare mask size, view the exported movie at 100% scale.

### Import a VICE palette

The `.vpl` file must contain exactly 16 colour rows in C64 colour order and fit within 64 KiB. Each row gives red, green and blue as separate one- or two-digit hexadecimal numbers. A fourth legacy dither value is accepted. Blank lines and comments beginning with `#` are ignored.

For example, `00 00 00` and `FF FF FF` are two separate rows for black and white. A web colour such as `#FFFFFF` reads as a comment. If the app rejects a palette, count the remaining rows and check for commas or extra columns.

## Read the SID displays

**Spectrum**, **Scope**, **Waterfall** and the level meters measure the stereo sound arriving from the Ultimate. They respond to any source included in its mixer, including drive sounds. For a cleaner view during music playback, try the hardware mixer’s **Music only** preset.

**Spectrum** covers roughly 40 Hz to 20 kHz on a logarithmic scale. It groups sound into 64 bands per channel. Teal is left and violet is right. **Waterfall** shows the stronger channel at each frequency, with the most recent sound at the top.

**Scope** shows 512 samples per channel, about 11 ms. Each trace uses its own rising zero crossing to steady the waveform. Use it to compare shapes. The two traces can start at different times. The level bars show smoothed RMS level in dBFS, with separate peak markers.

### Interpret Native SID

**Voices** tracks the primary SID’s register writes at $D400–$D418. A moving spectrum with blank voice readings can mean the debug stream is unavailable, another chip is playing or the program has yet to write the missing registers. Check **6510 Only** and the firewall rule for UDP source port 6510.

A missing debug packet makes all previously observed register values uncertain. Wait for the tune to write them again. If **No SID packets for 3 seconds** appears, confirm the stream settings and restart Native SID. The separate stereo feed can keep playing throughout.

**Waveforms** reconstructs the oscillator settings. Pulse width changes the proportion of each cycle spent high. SYNC and RING indicate active control bits. Combined waves, noise and **Envelopes** are estimates. The gate marks the start or release of a note. A released voice can still sound while its envelope decays.

**Filter** shows the raw cutoff, resonance, input routing and modes. LP, BP and HP mean low-pass, band-pass and high-pass. **V3 OFF** removes voice 3 from the direct output. Voice 3 can still reach the mix through the filter.

**Piano Roll** groups sustained pitch into note bars. **Pitch Trace** is better for vibrato or slides. Both share a history of 5, 10, 15, 20 or 30 seconds, initially 10. Thickness starts at 85% and ranges from 40 to 100%. Hiding a voice on the roll leaves its sound unchanged.

## Controller and command limits

On Linux, choose **Input → Joystick → Keyboard keys**, then select a port. Use arrows for movement and Space, Z and X for fire. For mouse input, select **1351 mouse** on port 1. Each C64 has two ports. Selecting the same source on the other port moves the assignment.

On Windows, **Input → Joystick** also recognises up to four XInput slots. Check **Live input** after reconnecting a controller, since Windows can assign it a different slot.

The D-pad takes priority over the left stick. Opposite directions cancel. The stick has separate thresholds for starting and stopping movement to reduce jitter near centre. Try the D-pad for a precise diagonal. **Start** is reserved for the Gaming Mode menu.

**1351 mouse** works on port 1. Sensitivity ranges from 1 to 10 and initially uses 5. Lower it for precise moves in GEOS. If the pointer stays on the PC, leave replay review, turn the virtual monitor on and click the C64 picture again.

### Quick Commands syntax

New macros start with **Return after last line** on and a 250 ms line delay. Each special command goes on its own line in braces. You can insert these using the editor.

| Text | Effect |
| --- | --- |
| `{HOME}` or `{CLEAR}` | Move home or clear the screen |
| `{RETURN}` | Press Return once |
| `{RUN/STOP}` or `{RESTORE}` | Press the named C64 key |
| `{F1}` through `{F8}` | Send a C64 function key |
| `{WAIT 1500}` | Wait 1.5 seconds |
| `{WAIT READY}` | Wait up to 60 seconds for the BASIC prompt and an empty input line |

The line delay and timed waits accept 0 through 60,000 milliseconds. The directory and load-and-run presets use **Wait for READY** before LIST and RUN. This requires access to C64 memory and the standard BASIC screen. An old READY. higher on the screen does not count. A BASIC error, a failed read or a timeout stops the remaining keystrokes.

Names can be up to 80 characters. Each shortcut belongs to one saved command. The app checks the whole script before sending, including the 80-character limit per input line. If a transfer stops halfway, inspect the C64 prompt before retrying. Earlier keystrokes may have run commands.

## Capture formats and space

**Linux.** Recordings and replay clips use Matroska (`.mkv`) with Motion JPEG video and uncompressed 16-bit stereo PCM. File size depends on the picture, resolution and duration. Record a short sample at your chosen settings to estimate the space you need.

**Windows.** MP4 recordings and clips use H.264 video and 48 kHz stereo AAC. The nominal video rate follows the source, 50 fps for PAL and 60 fps for NTSC. These video targets apply to Windows MP4 files.

| Output size | Video target |
| --- | --- |
| Native | 4 Mbit/s |
| 720p, 1280 × 720 | 9 Mbit/s |
| 1080p, 1920 × 1080 | 16 Mbit/s |
| 1440p, 2560 × 1440 | 32 Mbit/s |
| 4K, 3840 × 2160 | 60 Mbit/s |

**Native** keeps the source pixel grid. Scaled modes fit the picture into a 16:9 frame with PAL or NTSC proportions. Choose the border before pressing **Start recording…**. Native output dimensions are fixed at the start, even if you change the displayed crop later.

For a ten-minute 1080p MP4 recording on Windows, budget about 1.2 GB for video at the target rate, 1.8 GB of temporary space and extra room for sound and file overhead. A separate lossless WAV adds roughly 115 MB. Leave space for the temporary file and movie to coexist during encoding.

**Save lossless stereo WAV** stores 16-bit PCM at the original sample rate, 47,983 Hz for PAL or 47,940 Hz for NTSC. Very long recordings use RF64 once the ordinary WAV size limit is reached. Use an RF64-capable editor if a large file will not open.

### Which settings reach the file?

**Original C64 output** uses the default palette and full border. **As displayed** follows picture settings while recording. **Original stereo** keeps the incoming mix. **As heard** follows the PC controls in Live View, including mute. Neither source includes sounds from other apps.

**Alt+F2** renders the C64 picture using your monitor resolution. Window size and the movie resolution setting do not set the PNG dimensions. For a still at the same resolution as a replay movie, use the PNG saved alongside the clip.

### Replay length and memory

| Timeline choice | Rolling media limit |
| --- | --- |
| 30 s | 100 MiB |
| 1 min | 200 MiB |
| 3 min | 600 MiB |

These are limits per window. Reviewing or exporting a clip can keep older frames in memory as new ones arrive. The timer shows actual available footage. Lengthening the window only helps with future play. Changing the video standard clears the rolling history when the new frame size arrives.

**Save clip is grey.** Pause a buffered segment with both picture and audio. Set Mark in and Mark out on different frames in that order. Wait for any other replay export in that window to finish. Use **Go live** to leave the fixed review copy.

**The file shows a different moment.** Files beginning with `C64_Replay_` are the latest live footage saved with **Alt+F3**, even during review. Their PNG shows the last frame. Files beginning with `C64_Clip_` use the selected timeline range. Their movie preview PNG shows the first frame.
