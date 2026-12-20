//! Scaled recordings keep packed VIC data and PCM on disk until Stop.
//! Native recording stays streaming. Neither path queues expanded HD frames.
use super::{Packet, Picture, Playback};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
    mpsc,
};

pub(super) struct Buffer {
    pub file: File,
    pub progress: Arc<AtomicU8>,
}
use std::time::{Duration, Instant};

type Item = (Instant, Packet);
type Stream = Box<dyn Iterator<Item = Result<Item, String>>>;

pub(super) fn packets(
    rx: mpsc::Receiver<Item>,
    file: Option<Buffer>,
    start: Instant,
    native: [usize; 2],
) -> Result<Stream, String> {
    let Some(file) = file else {
        return Ok(Box::new(rx.into_iter().map(Ok)));
    };
    stage(rx, file, start, native).map_err(|e| format!("Recording buffer: {e}"))
}

fn stage(rx: mpsc::Receiver<Item>, buffer: Buffer, start: Instant, native: [usize; 2]) -> io::Result<Stream> {
    let Buffer { file, progress } = buffer;
    let mut writer = BufWriter::new(file);
    let frame_len = native[0] * native[1] / 2;
    let mut count = 0u64;
    let mut pictures = Vec::<Picture>::new();
    let mut playback = Vec::<Playback>::new();
    for (time, packet) in rx {
        writer.write_all(&(time.duration_since(start).as_nanos() as u64).to_le_bytes())?;
        match packet {
            Packet::Video(data, settings) => {
                if data.len() != frame_len {
                    return Err(io::Error::other("Video standard changed during recording"));
                }
                if pictures.last() != Some(&settings) {
                    pictures.push(settings);
                }
                writer.write_all(&[0])?;
                writer.write_all(&((pictures.len() - 1) as u32).to_le_bytes())?;
                writer.write_all(&data)?;
            }
            Packet::Audio(samples, settings) => {
                if playback.last() != Some(&settings) {
                    playback.push(settings);
                }
                writer.write_all(&[1])?;
                writer.write_all(&((playback.len() - 1) as u32).to_le_bytes())?;
                let mut bytes = [0u8; 768];
                for (dst, value) in bytes.chunks_exact_mut(2).zip(samples.iter().flatten()) {
                    dst.copy_from_slice(&value.to_le_bytes());
                }
                writer.write_all(&bytes)?;
            }
        }
        count += 1;
    }
    writer.rewind()?;
    let mut reader = BufReader::new(writer.into_inner().map_err(|e| e.into_error())?);
    let mut read = move || -> io::Result<Item> {
        let mut header = [0; 13];
        reader.read_exact(&mut header)?;
        let time = start + Duration::from_nanos(u64::from_le_bytes(header[..8].try_into().unwrap()));
        let n = u32::from_le_bytes(header[9..].try_into().unwrap()) as usize;
        let packet = if header[8] == 0 {
            let mut data: Arc<[u8]> = std::iter::repeat_n(0, frame_len).collect();
            reader.read_exact(Arc::get_mut(&mut data).unwrap())?;
            Packet::Video(data, pictures[n])
        } else {
            let mut bytes = [0; 768];
            reader.read_exact(&mut bytes)?;
            let mut samples = [[0; 2]; 192];
            for (value, src) in samples.iter_mut().flatten().zip(bytes.chunks_exact(2)) {
                *value = i16::from_le_bytes([src[0], src[1]]);
            }
            Packet::Audio(samples, playback[n])
        };
        Ok((time, packet))
    };
    Ok(Box::new((0..count).map(move |i| {
        progress.store((i * 100 / count) as u8, Ordering::Relaxed);
        read().map_err(|e| e.to_string())
    })))
}

#[test]
fn scaled_packets_keep_timestamps_and_changes_in_order() {
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    for i in 0..3 {
        let time = start + Duration::from_millis(i);
        tx.send((
            time,
            Packet::Video(
                vec![i as u8; 8].into(),
                Picture {
                    brightness: i as i32,
                    ..Default::default()
                },
            ),
        ))
        .unwrap();
        tx.send((
            time,
            Packet::Audio(
                [[123, -321]; 192],
                Playback {
                    muted: i == 1,
                    ..Default::default()
                },
            ),
        ))
        .unwrap();
    }
    drop(tx);
    let buffer = Buffer {
        file: tempfile::tempfile().unwrap(),
        progress: Default::default(),
    };
    let mut stream = packets(rx, Some(buffer), start, [4, 4]).unwrap();
    for i in 0..3 {
        let (t, Packet::Video(data, pic)) = stream.next().unwrap().unwrap() else {
            panic!()
        };
        assert_eq!(t, start + Duration::from_millis(i));
        assert_eq!(&*data, &[i as u8; 8]);
        assert_eq!(pic.brightness, i as i32);
        let (audio_time, Packet::Audio(mut samples, playback)) = stream.next().unwrap().unwrap() else {
            panic!()
        };
        assert_eq!(audio_time, t);
        playback.process(&mut samples);
        assert_eq!(samples[0], if i == 1 { [0, 0] } else { [123, -321] });
    }
    assert!(stream.next().is_none());
}
