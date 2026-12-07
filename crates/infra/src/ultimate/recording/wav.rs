//! Native-rate stereo PCM sidecar. Reserve space for RF64 sizes so long
//! recordings can cross RIFF's 4 GiB limit without interrupting capture.
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub(super) struct StereoWav {
    output: BufWriter<NamedTempFile>,
    path: PathBuf,
    bytes: u64,
    rate: u32,
}

impl StereoWav {
    pub(super) fn new(movie: &Path, rate: u32) -> io::Result<Self> {
        let path = movie.with_extension("wav");
        if path.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", path.display()),
            ));
        }
        let mut output = BufWriter::new(NamedTempFile::new_in(
            movie.parent().unwrap_or(Path::new(".")),
        )?);
        output.write_all(&[0; 80])?;
        Ok(Self {
            output,
            path,
            bytes: 0,
            rate,
        })
    }

    pub(super) fn push(&mut self, samples: &[[i16; 2]; 192]) -> io::Result<()> {
        let mut packet = [0; 768];
        for (dst, sample) in packet.chunks_exact_mut(2).zip(samples.iter().flatten()) {
            dst.copy_from_slice(&sample.to_le_bytes());
        }
        self.output.write_all(&packet)?;
        self.bytes += packet.len() as u64;
        Ok(())
    }

    pub(super) fn finish(mut self) -> io::Result<()> {
        self.output.seek(SeekFrom::Start(0))?;
        self.output.write_all(&header(self.bytes, self.rate))?;
        self.output.into_inner()?.persist_noclobber(self.path)?;
        Ok(())
    }
}

fn header(bytes: u64, rate: u32) -> [u8; 80] {
    let riff_size = bytes + 72;
    let large = riff_size > u64::from(u32::MAX);
    let mut h = [0; 80];
    h[..4].copy_from_slice(if large { b"RF64" } else { b"RIFF" });
    h[4..8].copy_from_slice(&(if large { u32::MAX } else { riff_size as u32 }).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(if large { b"ds64" } else { b"JUNK" });
    h[16..20].copy_from_slice(&28u32.to_le_bytes());
    if large {
        h[20..28].copy_from_slice(&riff_size.to_le_bytes());
        h[28..36].copy_from_slice(&bytes.to_le_bytes());
        h[36..44].copy_from_slice(&(bytes / 4).to_le_bytes());
    }
    h[48..52].copy_from_slice(b"fmt ");
    h[52..56].copy_from_slice(&16u32.to_le_bytes());
    h[56..58].copy_from_slice(&1u16.to_le_bytes());
    h[58..60].copy_from_slice(&2u16.to_le_bytes());
    h[60..64].copy_from_slice(&rate.to_le_bytes());
    h[64..68].copy_from_slice(&(rate * 4).to_le_bytes());
    h[68..70].copy_from_slice(&4u16.to_le_bytes());
    h[70..72].copy_from_slice(&16u16.to_le_bytes());
    h[72..76].copy_from_slice(b"data");
    h[76..80].copy_from_slice(&(if large { u32::MAX } else { bytes as u32 }).to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::header;
    use crate::ultimate::recording::Recording;
    use crate::ultimate::video::VideoFrame;

    #[test]
    fn long_recordings_use_rf64_sample_counts() {
        let bytes = 1u64 << 32;
        let h = header(bytes, 47_983);
        assert_eq!(&h[..4], b"RF64");
        assert_eq!(&h[12..16], b"ds64");
        assert_eq!(&h[20..28], &(bytes + 72).to_le_bytes());
        assert_eq!(&h[28..36], &bytes.to_le_bytes());
        assert_eq!(&h[36..44], &(bytes / 4).to_le_bytes());
    }

    #[test]
    fn recording_preserves_original_samples_at_each_hardware_rate() {
        for (height, rate) in [(272, 47983u32), (240, 47940)] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(if cfg!(windows) {
                "capture.mp4"
            } else {
                "capture.mkv"
            });
            let recording = Recording::start(&path, [384, height], true).unwrap();
            let samples = std::array::from_fn(|i| [i16::MIN + i as i16, i16::MAX - i as i16]);
            recording.input.video(&VideoFrame {
                width: 384,
                height,
                rgb: vec![32; 384 * height * 3],
            });
            for _ in 0..8 {
                recording.input.audio(&samples);
            }
            recording.finish().unwrap();
            let wav = std::fs::read(path.with_extension("wav")).unwrap();
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[60..64], &rate.to_le_bytes());
            assert_eq!(&wav[70..72], &16u16.to_le_bytes());
            let pcm: Vec<_> = samples
                .iter()
                .flatten()
                .flat_map(|s| s.to_le_bytes())
                .collect();
            assert_eq!(&wav[80..], pcm.repeat(8));
        }
    }
}
