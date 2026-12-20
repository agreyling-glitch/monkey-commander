use super::{Packet, mpsc};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::Instant;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{GUID, PCWSTR, Result};

struct Runtime;
impl Runtime {
    fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn video_type(codec: GUID, size: [usize; 2], fps: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &codec)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((size[0] as u64) << 32) | size[1] as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        if codec == MFVideoFormat_H264 {
            let bitrate = match size[1] {
                2160 => 60_000_000, 1440 => 32_000_000, 1080 => 16_000_000, 720 => 9_000_000, _ => 4_000_000,
            };
            t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        }
        Ok(t)
    }
}

fn audio_type(codec: GUID) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &codec)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if codec == MFAudioFormat_PCM {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
        } else {
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
        }
        Ok(t)
    }
}

fn open(path: &Path, size: [usize; 2], fps: u32) -> Result<(IMFSinkWriter, u32, u32)> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let url = PCWSTR(wide.as_ptr());
        let file = MFCreateFile(
            MF_ACCESSMODE_READWRITE,
            MF_OPENMODE_FAIL_IF_EXIST,
            MF_FILEFLAGS_NONE,
            url,
        )?;
        let result = (|| {
            let writer = MFCreateSinkWriterFromURL(url, &file, None)?;
            let video = writer.AddStream(&video_type(MFVideoFormat_H264, size, fps)?)?;
            let audio = writer.AddStream(&audio_type(MFAudioFormat_AAC)?)?;
            writer.SetInputMediaType(video, &video_type(MFVideoFormat_RGB32, size, fps)?, None)?;
            writer.SetInputMediaType(audio, &audio_type(MFAudioFormat_PCM)?, None)?;
            writer.BeginWriting()?;
            Ok((writer, video, audio))
        })();
        drop(file);
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }
}

fn write(writer: &IMFSinkWriter, track: u32, bytes: &[u8], time: i64, duration: i64) -> Result<()> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut ptr = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        writer.WriteSample(track, &sample)
    }
}

pub(super) fn record(
    path: &Path,
    format: super::Format,
    rate: u32,
    start: Instant,
    rx: mpsc::Receiver<(Instant, Packet)>,
    ready: mpsc::Sender<std::result::Result<(), String>>,
    wav: &mut Option<super::wav::StereoWav>,
    spool: Option<super::spool::Buffer>,
) -> std::result::Result<(), String> {
    let fps = if format.native[1] == 240 { 60 } else { 50 };
    let setup =
        Runtime::start().and_then(|runtime| open(path, format.output, fps).map(|writer| (runtime, writer)));
    let _ = ready.send(setup.as_ref().map(|_| ()).map_err(|e| e.to_string()));
    let (_runtime, (writer, video, audio)) = setup.map_err(|e| e.to_string())?;
    let mut audio_bytes = Vec::new();
    let mut pixels = Vec::new();
    let mut history = super::PhosphorHistory::default();
    let mut previous: Option<(std::sync::Arc<[u8]>, super::Picture)> = None;
    let mut phase = 0;
    let mut audio_end = 0;
    const SECOND: i64 = 10_000_000;
    let result = (|| {
        for item in super::spool::packets(rx, spool, start, format.native)? {
            let (time, packet) = item?;
            let elapsed = (time.duration_since(start).as_nanos() / 100) as i64;
            let (track, time, duration, data) = match packet {
                Packet::Video(frame, picture) => {
                    // A stationary VIC picture can span hundreds of identical video frames.
                    let current = (frame, picture);
                    if previous.as_ref().is_some_and(|(_, last)|
                        last.palette != picture.palette || last.hide_border != picture.hide_border
                        || last.effects.signal.persistence != picture.effects.signal.persistence
                        || last.effects.signal.noise != picture.effects.signal.noise) {
                        history = Default::default();
                    }
                    if history.decaying || (picture.crt && picture.effects.signal.noise > 0)
                        || previous.as_ref() != Some(&current)
                    {
                        super::render::render_frame::<true>(format, &current.0, picture, &mut pixels, &mut history)?;
                        previous = Some(current);
                    }
                    (video, elapsed, SECOND / i64::from(fps), &pixels)
                }
                Packet::Audio(mut samples, playback) => {
                    if let Some(wav) = wav { wav.push(&samples).map_err(|e| e.to_string())?; }
                    playback.process(&mut samples);
                    audio_bytes.clear();
                    // Convert the Ultimate's PAL/NTSC sample clock to AAC's 48 kHz clock.
                    for [left, right] in samples {
                        phase += 48_000;
                        while phase >= rate {
                            audio_bytes.extend_from_slice(&left.to_le_bytes());
                            audio_bytes.extend_from_slice(&right.to_le_bytes());
                            phase -= rate;
                        }
                    }
                    let duration = (audio_bytes.len() / 4) as i64 * SECOND / 48_000;
                    let arrival = (elapsed - duration).max(0);
                    if audio_end == 0 || arrival > audio_end + SECOND / 50 {
                        audio_end = arrival;
                    }
                    let time = audio_end;
                    audio_end += duration;
                    (audio, time, duration, &audio_bytes)
                }
            };
            write(&writer, track, data, time, duration).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    let finalized = unsafe { writer.Finalize() }.map_err(|e| e.to_string());
    result.and(finalized)
}
