//! Batch image conversion using the photo decoders and encoders. Files
//! are converted in parallel; one broken file does not stop
//! the batch. The rules (formats, target names) live in `monkey_commander_domain::imgconv`.

use monkey_commander_core::job::{Job, Reporter};
use monkey_commander_core::Waker;
use monkey_commander_domain::format::items_text;
use monkey_commander_domain::imgconv::{can_read, is_previous_result, target_path, ConvertOptions, ImageFormat, PngLevel};
use monkey_commander_domain::kind::is_heif_extension;
use monkey_commander_domain::{tr, trf};
use image::codecs::{avif, bmp, gif, ico, jpeg, png, qoi, tga, tiff, webp as iwebp};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Rgba, RgbaImage};
use std::fs;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, MutexGuard};
use std::thread;

mod exif;

pub(crate) struct ConversionImage {
    pub(crate) pixels: DynamicImage,
    pub(crate) icc: Vec<u8>,
    pub(crate) exif: Option<Vec<u8>>,
}

/// One file to convert: source and where the result goes.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    src: PathBuf,
    dst: PathBuf,
}

/// Images under `sources` (folders recursively) with their targets (in `dest`, or next
/// to each source without it), plus the
/// number of selected files that are not readable images. Stops early once `cancel` is
/// set: a whole drive can be selected, and its walk must not outlive the dialog.
fn collect(sources: &[PathBuf], dest: Option<&Path>, o: &ConvertOptions, cancel: &AtomicBool) -> (Vec<Item>, usize) {
    fn walk(dir: &Path, rel: &Path, dest: Option<&Path>, o: &ConvertOptions, cancel: &AtomicBool, out: &mut Vec<Item>) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                walk(&p, &rel.join(e.file_name()), dest, o, cancel, out);
            } else if can_read(&p) && !is_previous_result(&p, &o.suffix) {
                out.push(Item { dst: target_path(&p, rel, dest, o.format, &o.suffix), src: p });
            }
        }
    }
    let mut items = Vec::new();
    let mut unsupported = 0;
    for s in sources {
        if s.is_dir() {
            let rel = PathBuf::from(s.file_name().unwrap_or_default());
            walk(s, &rel, dest, o, cancel, &mut items);
        } else if can_read(s) {
            items.push(Item { dst: target_path(s, Path::new(""), dest, o.format, &o.suffix), src: s.clone() });
        } else {
            unsupported += 1;
        }
    }
    (items, unsupported)
}

fn image_err(e: image::ImageError) -> String {
    match e {
        image::ImageError::Unsupported(u) => trf!("формат не поддерживается ({u})", "unsupported format ({u})"),
        e => e.to_string(),
    }
}

fn is_heif(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| is_heif_extension(&e.to_ascii_lowercase()))
}

// Full-resolution HEIF can need several hundred MiB per photo. Share these slots
// across size estimates and conversion jobs, including the encode and its buffers.
const HEIF_WORKERS: usize = if cfg!(target_pointer_width = "32") { 1 } else { 2 };
static HEIF_SLOTS: [Mutex<()>; HEIF_WORKERS] = [const { Mutex::new(()) }; HEIF_WORKERS];

fn reserve_heif_worker(path: &Path, worker: usize) -> Option<MutexGuard<'static, ()>> {
    is_heif(path).then(|| HEIF_SLOTS[worker % HEIF_WORKERS].lock().unwrap_or_else(|err| err.into_inner()))
}

/// Decode the original at full resolution and bake its orientation into the pixels.
fn load(path: &Path, options: &ConvertOptions) -> Result<ConversionImage, String> {
    let keep_exif = options.keep_exif && options.format.supports_exif();
    if is_heif(path) {
        return crate::heif::load_for_conversion(path, options.format, keep_exif).map_err(image_err);
    }
    let reader = ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(image_err)?;
    let mut exif = match decoder.exif_metadata() {
        Ok(exif) => exif,
        Err(err) if keep_exif => return Err(image_err(err)),
        Err(_) => None,
    };
    // Some older WebP writers include the JPEG APP1 signature in their EXIF chunk.
    if let Some(packet) = &mut exif && packet.starts_with(b"Exif\0\0") {
        packet.drain(..6);
    }
    let orientation = exif.as_deref().and_then(Orientation::from_exif_chunk)
        .or_else(|| decoder.orientation().ok());
    if !keep_exif {
        exif = None;
    }
    let mut img = DynamicImage::from_decoder(decoder).map_err(image_err)?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(ConversionImage { pixels: img, icc: Vec::new(), exif })
}

/// Pixels on a white background, for formats without transparency.
fn flatten(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return DynamicImage::ImageRgb8(img.into_rgb8());
    }
    let mut rgba = img.into_rgba8();
    for Rgba([r, g, b, a]) in rgba.pixels_mut() {
        let a16 = *a as u16;
        let mix = |c: u8| ((c as u16 * a16 + 255 * (255 - a16) + 127) / 255) as u8;
        (*r, *g, *b) = (mix(*r), mix(*g), mix(*b));
        *a = 255;
    }
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba).into_rgb8())
}

/// 8 bits per channel, RGBA if the source has alpha, otherwise RGB.
fn to_8bit(img: &DynamicImage) -> DynamicImage {
    if img.color().has_alpha() {
        DynamicImage::ImageRgba8(img.to_rgba8())
    } else {
        DynamicImage::ImageRgb8(img.to_rgb8())
    }
}

/// Keep 8 / 16-bit integer pixels as they are (PNG and TIFF store both); floats go to 16 bits.
fn to_int(img: DynamicImage) -> DynamicImage {
    match img {
        DynamicImage::ImageRgb32F(_) => DynamicImage::ImageRgb16(img.to_rgb16()),
        DynamicImage::ImageRgba32F(_) => DynamicImage::ImageRgba16(img.to_rgba16()),
        other => other,
    }
}

/// Encode `img` as `o.format` into `w`.
fn encode<W: Write + Seek>(image: ConversionImage, o: &ConvertOptions, w: &mut W) -> Result<(), String> {
    let ConversionImage { pixels: img, icc, mut exif } = image;
    if let Some(packet) = &mut exif {
        if o.format == ImageFormat::Jpeg && packet.len() > (u16::MAX as usize - 2 - 6) {
            // JPEG APP1 includes its two-byte length and six-byte Exif signature.
            return Err(tr!("Данные EXIF слишком велики для JPEG. Выберите PNG или отключите сохранение EXIF.",
                "The original EXIF is too large for JPEG. Choose PNG or turn off EXIF preservation.").into());
        }
        exif::update_for_pixels(packet, img.width(), img.height()).ok_or_else(||
            tr!("Не удалось сохранить повреждённые данные EXIF", "Cannot preserve malformed EXIF metadata").to_string())?;
    }
    let q = o.quality();
    let r = match o.format {
        ImageFormat::Jpeg => {
            let mut encoder = jpeg::JpegEncoder::new_with_quality(&mut *w, q);
            encoder.set_icc_profile(icc).map_err(|e| e.to_string())?;
            if let Some(packet) = exif {
                encoder.set_exif_metadata(packet).map_err(|e| e.to_string())?;
            }
            flatten(img).write_with_encoder(encoder)
        }
        ImageFormat::Png => {
            let level = match o.png {
                PngLevel::Fast => png::CompressionType::Fast,
                PngLevel::Default => png::CompressionType::Default,
                PngLevel::Best => png::CompressionType::Best,
            };
            let mut encoder = png::PngEncoder::new_with_quality(&mut *w, level, png::FilterType::Adaptive);
            encoder.set_icc_profile(icc).map_err(|e| e.to_string())?;
            if let Some(packet) = exif {
                encoder.set_exif_metadata(packet).map_err(|e| e.to_string())?;
            }
            to_int(img).write_with_encoder(encoder)
        }
        ImageFormat::Webp if o.lossless => to_8bit(&img).write_with_encoder(iwebp::WebPEncoder::new_lossless(&mut *w)),
        ImageFormat::Webp => {
            let rgba = img.to_rgba8();
            let (wd, ht) = rgba.dimensions();
            let encoded = ::webp::Encoder::from_rgba(&rgba, wd, ht).encode_simple(false, q as f32)
                .map_err(|e| trf!("ошибка WebP: {:?}", "WebP error: {:?}", e))?;
            return w.write_all(&encoded).map_err(|e| e.to_string());
        }
        ImageFormat::Avif => to_8bit(&img).write_with_encoder(avif::AvifEncoder::new_with_speed_quality(&mut *w, 6, q)),
        ImageFormat::Bmp => to_8bit(&img).write_with_encoder(bmp::BmpEncoder::new(&mut *w)),
        ImageFormat::Tiff => to_int(img).write_with_encoder(tiff::TiffEncoder::new(&mut *w)),
        ImageFormat::Tga => to_8bit(&img).write_with_encoder(tga::TgaEncoder::new(&mut *w)),
        ImageFormat::Qoi => to_8bit(&img).write_with_encoder(qoi::QoiEncoder::new(&mut *w)),
        ImageFormat::Ico => {
            let img = if img.width() > 256 || img.height() > 256 { img.thumbnail(256, 256) } else { img };
            DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(ico::IcoEncoder::new(&mut *w))
        }
        ImageFormat::Gif => {
            let rgba: RgbaImage = img.to_rgba8();
            let mut enc = gif::GifEncoder::new_with_speed(&mut *w, 10);
            enc.encode_frame(image::Frame::new(rgba))
        }
    };
    r.map_err(image_err)
}

enum Outcome {
    Converted,
    Skipped,
}

/// Convert one file. The result is written next to the target under a temporary name
/// and renamed at the end, so a failure never leaves a half-written file and the
/// source can be its own target (re-compressing JPEGs in place).
fn convert_one(item: &Item, o: &ConvertOptions) -> Result<Outcome, String> {
    crate::safety::check_file(&item.dst, o.overwrite)?;
    if item.dst.exists() && !o.overwrite {
        return Ok(Outcome::Skipped);
    }
    let img = load(&item.src, o)?;
    let dir = item.dst.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Two inputs with the same stem may map to one output in a parallel batch.
    let mut builder = tempfile::Builder::new();
    builder.prefix(".monkey-commander-convert-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut staging = builder.tempfile_in(dir).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(staging.as_file_mut());
    encode(img, o, &mut writer)?;
    let file = writer.into_inner().map_err(|e| e.error().to_string())?;
    if o.keep_time && let Ok(t) = fs::metadata(&item.src).and_then(|m| m.modified()) {
        let _ = file.set_modified(t);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let temp = staging.into_temp_path();
    let result = if o.overwrite { temp.persist(&item.dst) } else { temp.persist_noclobber(&item.dst) };
    match result {
        Ok(()) => Ok(Outcome::Converted),
        Err(e) if !o.overwrite && e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(Outcome::Skipped),
        Err(e) => Err(e.error.to_string()),
    }
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// Run the whole batch, reporting progress in files.
fn run(sources: &[PathBuf], dest: Option<&Path>, o: &ConvertOptions, rep: &mut Reporter) -> Result<String, String> {
    let (items, unsupported) = collect(sources, dest, o, &rep.cancel);
    if rep.cancel.load(Ordering::Relaxed) {
        return Err(tr!("Отменено", "Cancelled").into());
    }
    if items.is_empty() {
        return Err(tr!("Среди выбранного нет изображений, которые можно прочитать", "No readable images among the selected items").into());
    }
    rep.total = items.len() as u64;
    rep.tick(true);

    let mut workers = thread::available_parallelism().map_or(2, |n| n.get()).min(items.len());
    if items.iter().any(|item| is_heif(&item.src)) {
        workers = workers.min(HEIF_WORKERS);
    }
    let next = AtomicUsize::new(0);
    let cancel = rep.cancel.clone();
    let (tx, rx) = mpsc::channel::<(usize, Result<Outcome, String>)>();
    let (mut converted, mut skipped) = (0usize, 0usize);
    let mut errors: Vec<String> = Vec::new();
    thread::scope(|s| {
        for i in 0..workers {
            let tx = tx.clone();
            let (items, next, cancel) = (&items, &next, &cancel);
            // AVIF encoding (rav1e) wants more stack than the 2 MB default
            let spawned = thread::Builder::new().name(format!("monkey-commander-img-{i}")).stack_size(16 * 1024 * 1024).spawn_scoped(s, move || loop {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let k = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(k) else { break };
                let _slot = reserve_heif_worker(&item.src, i);
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let r = std::panic::catch_unwind(|| convert_one(item, o))
                    .unwrap_or_else(|e| Err(monkey_commander_core::job::panic_text(&e)));
                if tx.send((k, r)).is_err() {
                    break;
                }
            });
            if let Err(e) = spawned {
                errors.push(e.to_string());
            }
        }
        drop(tx);
        for (k, r) in rx {
            rep.done += 1;
            rep.current = name_of(&items[k].src);
            match r {
                Ok(Outcome::Converted) => converted += 1,
                Ok(Outcome::Skipped) => skipped += 1,
                Err(e) => errors.push(format!("{}: {e}", name_of(&items[k].src))),
            }
            rep.tick(false);
        }
    });
    rep.skipped = skipped;
    rep.tick(true);

    if cancel.load(Ordering::Relaxed) {
        return Err(trf!("Отменено. Сконвертировано: {}", "Cancelled. Converted: {}", items_text(converted as u64)));
    }
    let mut s = trf!("Сконвертировано: {}", "Converted: {}", items_text(converted as u64));
    if skipped > 0 {
        s.push_str(&trf!(", пропущено существующих: {skipped}", ", existing skipped: {skipped}"));
    }
    if unsupported > 0 {
        s.push_str(&trf!(", не изображения: {unsupported}", ", not images: {unsupported}"));
    }
    if errors.is_empty() {
        Ok(s)
    } else {
        let more = if errors.len() > 1 { trf!(" (и ещё {})", " (and {} more)", errors.len() - 1) } else { String::new() };
        Err(trf!("{s}. Ошибок: {}. {}{more}", "{s}. Errors: {}. {}{more}", errors.len(), errors[0]))
    }
}

pub fn start_convert(sources: Vec<PathBuf>, dest: Option<PathBuf>, options: ConvertOptions, waker: Waker) -> Job {
    let title = trf!("Конвертация в {}", "Converting to {}", options.describe());
    Job::spawn(title, false, waker, move |rep| run(&sources, dest.as_deref(), &options, rep))
}

/// Expected size of the results, from converting a few sample files in memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// Images that will be converted.
    pub files: usize,
    /// Their total size now.
    pub input_bytes: u64,
    /// Expected total size after conversion.
    pub output_bytes: u64,
    /// How many files the estimate is based on.
    pub sampled: usize,
}

/// Files sampled for [`estimate`]: enough to smooth out one odd picture, few enough
/// to answer in about a second even for AVIF.
const SAMPLES: usize = 4;

/// Measure the encoded size without retaining an entire second copy of a photo in memory.
/// Some encoders seek back to fill in headers, so track the length separately from the cursor.
#[derive(Default)]
struct EncodedSize {
    position: u64,
    length: u64,
}

impl Write for EncodedSize {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !bytes.is_empty() {
            self.position = self.position.checked_add(bytes.len() as u64).ok_or(io::ErrorKind::FileTooLarge)?;
            self.length = self.length.max(self.position);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for EncodedSize {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
        }.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

/// Estimate the size of the results: convert up to [`SAMPLES`] files spread over the
/// selection in memory and scale their size ratio to all the images. `files == 0` if
/// there are no images; `None` if cancelled or no sample could be converted.
pub fn estimate(sources: &[PathBuf], o: &ConvertOptions, cancel: &AtomicBool) -> Option<Estimate> {
    let (items, _) = collect(sources, None, o, cancel);
    let sizes: Vec<u64> = items.iter().map(|i| fs::metadata(&i.src).map_or(0, |m| m.len())).collect();
    let input_bytes: u64 = sizes.iter().sum();
    if items.is_empty() {
        return (!cancel.load(Ordering::Relaxed)).then_some(Estimate { files: 0, input_bytes: 0, output_bytes: 0, sampled: 0 });
    }
    let n = items.len().min(SAMPLES);
    let picks: Vec<usize> = (0..n).map(|k| k * items.len() / n).collect();
    let (mut sample_in, mut sample_out, mut sampled) = (0u64, 0u64, 0usize);
    let results: Vec<Option<(u64, u64)>> = thread::scope(|s| {
        let handles: Vec<_> = picks
            .iter()
            .enumerate()
            .map(|(worker, &k)| {
                let (item, size) = (&items[k], sizes[k]);
                thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(s, move || {
                    let _slot = reserve_heif_worker(&item.src, worker);
                    if cancel.load(Ordering::Relaxed) || size == 0 {
                        return None;
                    }
                    let img = load(&item.src, o).ok()?;
                    let mut buf = EncodedSize::default();
                    encode(img, o, &mut buf).ok()?;
                    Some((size, buf.length))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.ok().and_then(|h| h.join().ok().flatten())).collect()
    });
    for (i, o) in results.into_iter().flatten() {
        sample_in += i;
        sample_out += o;
        sampled += 1;
    }
    if cancel.load(Ordering::Relaxed) || sampled == 0 || sample_in == 0 {
        return None;
    }
    let output_bytes = (input_bytes as f64 * sample_out as f64 / sample_in as f64).round() as u64;
    Some(Estimate { files: items.len(), input_bytes, output_bytes, sampled })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monkey-commander-imgconv-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample(path: &Path, alpha: bool) {
        if alpha {
            let img = RgbaImage::from_fn(40, 30, |x, y| Rgba([x as u8 * 6, y as u8 * 8, 128, if x < 20 { 0 } else { 255 }]));
            img.save(path).unwrap();
        } else {
            RgbImage::from_fn(40, 30, |x, y| Rgb([x as u8 * 6, y as u8 * 8, 64])).save(path).unwrap();
        }
    }

    fn run_sync(sources: Vec<PathBuf>, dest: impl Into<Option<PathBuf>>, o: ConvertOptions) -> Result<String, String> {
        let mut job = start_convert(sources, dest.into(), o, Waker::noop());
        for _ in 0..3000 {
            job.poll();
            if let Some(r) = job.finished.take() {
                return r;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("conversion did not finish");
    }

    #[test]
    fn converts_to_every_format_and_reads_back() {
        let d = tmpdir("all");
        let src = d.join("pic.png");
        sample(&src, true);
        for f in ImageFormat::ALL {
            for lossless in [false, true] {
                if lossless && f != ImageFormat::Webp {
                    continue;
                }
                let out = d.join(format!("out-{}-{lossless}", f.ext()));
                let o = ConvertOptions { format: f, quality: 70, lossless, ..Default::default() };
                let r = run_sync(vec![src.clone()], out.clone(), o);
                assert!(r.is_ok(), "{f:?}: {r:?}");
                let target = out.join(format!("pic_conv.{}", f.ext()));
                assert!(target.is_file(), "{f:?}");
                // AVIF decoding needs dav1d, which is not built in
                if f != ImageFormat::Avif {
                    let back = image::open(&target).unwrap_or_else(|e| panic!("{f:?}: {e}"));
                    assert_eq!((back.width(), back.height()), (40, 30), "{f:?}");
                }
            }
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn heif_batch_estimates_and_converts_selected_files_and_folders() {
        let temp = tempfile::tempdir().unwrap();
        let direct = temp.path().join("landscape.HEIC");
        let album = temp.path().join("album");
        fs::create_dir_all(album.join("phone")).unwrap();
        let landscape = include_bytes!("../tests/fixtures/apple/colors.heic");
        let portrait = include_bytes!("../tests/fixtures/apple/rotated-grid.heic");
        fs::write(&direct, landscape).unwrap();
        fs::write(album.join("portrait.heif"), portrait).unwrap();
        fs::write(album.join("phone/grid.HiF"), portrait).unwrap();
        let sources = vec![direct, album];

        for (format, output_type) in [
            (ImageFormat::Jpeg, image::ImageFormat::Jpeg),
            (ImageFormat::Png, image::ImageFormat::Png),
        ] {
            let options = ConvertOptions { format, ..Default::default() };
            let predicted = estimate(&sources, &options, &AtomicBool::new(false)).unwrap();
            assert_eq!((predicted.files, predicted.sampled), (3, 3));
            assert_eq!(predicted.input_bytes, (landscape.len() + 2 * portrait.len()) as u64);
            let dest = temp.path().join(format.ext());
            run_sync(sources.clone(), dest.clone(), options).unwrap();
            let mut total_bytes = 0;
            for (stem, dimensions, red_at, blue_at) in [
                ("landscape_conv", (64, 32), (10, 10), (50, 10)),
                ("album/portrait_conv", (64, 128), (32, 16), (32, 112)),
                ("album/phone/grid_conv", (64, 128), (32, 16), (32, 112)),
            ] {
                let path = dest.join(stem).with_extension(format.ext());
                let bytes = fs::read(&path).unwrap();
                total_bytes += bytes.len() as u64;
                assert_eq!(image::guess_format(&bytes).unwrap(), output_type);
                let decoded = image::load_from_memory(&bytes).unwrap();
                if format == ImageFormat::Png && dimensions == (64, 128) {
                    assert!(matches!(decoded.color(), image::ColorType::Rgb16 | image::ColorType::Rgba16));
                    let pixels = decoded.to_rgb16();
                    assert!(pixels.as_raw().iter().any(|&channel| channel % 257 != 0),
                        "10-bit source was reduced to 8-bit values before encoding");
                }
                let image = decoded.to_rgb8();
                assert_eq!(image.dimensions(), dimensions);
                let red = image.get_pixel(red_at.0, red_at.1);
                let blue = image.get_pixel(blue_at.0, blue_at.1);
                assert!(red[0] > 180 && red[2] < 80 && blue[0] < 80 && blue[2] > 180, "{}", path.display());
            }
            assert_eq!(predicted.output_bytes, total_bytes);
        }
    }

    #[test]
    fn keep_exif_preserves_heif_capture_and_gps_in_jpeg_and_png() {
        // Original synthetic capture: 2024:06:15 12:34:56.789 +05:45, 1°02′03″ N,
        // 4°05′06″ W, a private MakerNote, and orientation 6 in both EXIF and HEIF.
        const SOURCE: &[u8] = include_bytes!("../tests/fixtures/apple/capture-metadata.heic");
        // Pillow generated this independent TIFF payload by updating only orientation
        // and the four dimension values after the 64x32 image was rotated to 32x64.
        const UPRIGHT: &[u8] = include_bytes!("../tests/fixtures/apple/capture-metadata-upright.exif");

        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("capture.HEIC");
        fs::write(&source, SOURCE).unwrap();
        assert!(!ConvertOptions::default().keep_exif);
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            for keep_exif in [true, false] {
                let dest = temp.path().join(format!("{}-{keep_exif}", format.ext()));
                let options = ConvertOptions { format, keep_exif, ..Default::default() };
                let predicted = estimate(std::slice::from_ref(&source), &options, &AtomicBool::new(false)).unwrap();
                run_sync(vec![source.clone()], dest.clone(), options).unwrap();
                let output = dest.join("capture_conv").with_extension(format.ext());
                assert_eq!(fs::metadata(&output).unwrap().len(), predicted.output_bytes);
                let mut reader = ImageReader::open(&output).unwrap().into_decoder().unwrap();
                assert_eq!(reader.dimensions(), (32, 64));
                assert_eq!(reader.exif_metadata().unwrap().as_deref(), keep_exif.then_some(UPRIGHT));
                let profile = reader.icc_profile().unwrap().unwrap();
                assert_eq!(profile.len(), 588);
                assert!(SOURCE.windows(profile.len()).any(|p| p == profile));
                let upright = DynamicImage::from_decoder(reader).unwrap().into_rgb8();
                assert!(upright.get_pixel(16, 12)[0] > 180 && upright.get_pixel(16, 48)[2] > 180);

                if keep_exif {
                    let round_trip_format = if format == ImageFormat::Jpeg { ImageFormat::Png } else { ImageFormat::Jpeg };
                    let options = ConvertOptions { format: round_trip_format, keep_exif: true, ..Default::default() };
                    run_sync(vec![output], dest.clone(), options).unwrap();
                    let round_trip = dest.join("capture_conv_conv").with_extension(round_trip_format.ext());
                    let mut reader = ImageReader::open(round_trip).unwrap().into_decoder().unwrap();
                    assert_eq!(reader.dimensions(), (32, 64));
                    assert_eq!(reader.exif_metadata().unwrap().as_deref(), Some(UPRIGHT));
                }
            }
        }
        assert_eq!(fs::read(source).unwrap(), SOURCE);
    }

    #[test]
    fn keep_exif_handles_exif_only_rotation_and_explicit_container_identity() {
        let original = include_bytes!("../tests/fixtures/apple/capture-metadata.heic");
        let temp = tempfile::tempdir().unwrap();
        for container_identity in [false, true] {
            let mut data = original.to_vec();
            if container_identity {
                let irot = data.windows(4).position(|tag| tag == b"irot").unwrap();
                data[irot + 4] = 0; // Explicit container rotation of zero supersedes EXIF 6.
            } else {
                let ipma = data.windows(4).position(|tag| tag == b"ipma").unwrap();
                // The last association of this fixture's primary image is irot (property 6).
                assert_eq!(data[ipma + 20], 0x86);
                data[ipma + 20] = 0; // Remove the association while preserving all file offsets.
            }
            let source = temp.path().join(format!("capture-{container_identity}.heic"));
            fs::write(&source, data).unwrap();
            for keep_exif in [false, true] {
                let dest = temp.path().join(format!("out-{keep_exif}"));
                let options = ConvertOptions { format: ImageFormat::Png, keep_exif, ..Default::default() };
                run_sync(vec![source.clone()], dest.clone(), options).unwrap();
                let output = dest.join(format!("capture-{container_identity}_conv.png"));
                let mut reader = ImageReader::open(&output).unwrap().into_decoder().unwrap();
                assert_eq!(reader.orientation().unwrap(), image::metadata::Orientation::NoTransforms);
                let pixels = DynamicImage::from_decoder(reader).unwrap().into_rgb8();
                let (dimensions, red_at, blue_at) = if container_identity {
                    ((64, 32), (12, 16), (48, 16))
                } else {
                    ((32, 64), (16, 12), (16, 48))
                };
                assert_eq!(pixels.dimensions(), dimensions);
                assert!(pixels.get_pixel(red_at.0, red_at.1)[0] > 180 && pixels.get_pixel(blue_at.0, blue_at.1)[2] > 180);
            }
        }
    }

    #[test]
    fn keep_exif_allows_photos_without_exif_and_reports_oversized_jpeg_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("bare.hif");
        fs::write(&source, include_bytes!("../tests/fixtures/apple/colors.heic")).unwrap();
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            let options = ConvertOptions { format, keep_exif: true, ..Default::default() };
            run_sync(vec![source.clone()], None, options).unwrap();
            let out = temp.path().join("bare_conv").with_extension(format.ext());
            let mut reader = ImageReader::open(out).unwrap().into_decoder().unwrap();
            assert!(reader.exif_metadata().unwrap().is_none());
        }

        let large = temp.path().join("large.png");
        let mut exif = include_bytes!("../tests/fixtures/apple/capture-metadata-upright.exif").to_vec();
        exif.resize(70_000, 0);
        let mut png = png::PngEncoder::new(fs::File::create(&large).unwrap());
        png.set_exif_metadata(exif).unwrap();
        DynamicImage::new_rgb8(32, 64).write_with_encoder(png).unwrap();
        let existing = temp.path().join("large_conv.jpg");
        fs::write(&existing, b"original contents").unwrap();
        let options = ConvertOptions { format: ImageFormat::Jpeg, keep_exif: true, overwrite: true, ..Default::default() };
        assert!(run_sync(vec![large], None, options).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"original contents");
    }

    #[test]
    fn heif_sources_with_the_same_stem_publish_one_complete_file() {
        let temp = tempfile::tempdir().unwrap();
        let sources = [temp.path().join("IMG_0001.heic"), temp.path().join("IMG_0001.hif")];
        let original = include_bytes!("../tests/fixtures/apple/colors.heic");
        for source in &sources {
            fs::write(source, original).unwrap();
        }
        let out = temp.path().join("out");
        let dst = out.join("IMG_0001_conv.png");
        let options = ConvertOptions { format: ImageFormat::Png, ..Default::default() };
        let start = std::sync::Barrier::new(sources.len());
        let outcomes = thread::scope(|scope| {
            let (start, dst, options) = (&start, &dst, &options);
            let jobs = sources.each_ref().map(|src| scope.spawn(move || {
                start.wait();
                convert_one(&Item { src: src.clone(), dst: dst.clone() }, options).unwrap()
            }));
            jobs.map(|job| job.join().unwrap())
        });
        assert_eq!(outcomes.iter().filter(|o| matches!(o, Outcome::Converted)).count(), 1);
        assert_eq!(outcomes.iter().filter(|o| matches!(o, Outcome::Skipped)).count(), 1);
        let output = image::open(&dst).unwrap().to_rgb8();
        assert_eq!(output.dimensions(), (64, 32));
        assert!(output.get_pixel(10, 10)[0] > 180 && output.get_pixel(50, 10)[2] > 180);
        assert_eq!(fs::read_dir(out).unwrap().count(), 1);
        for source in sources {
            assert_eq!(fs::read(source).unwrap(), original.as_slice());
        }
    }

    #[test]
    fn corrupt_heif_reports_the_source_and_other_photos_still_convert() {
        let temp = tempfile::tempdir().unwrap();
        let good = temp.path().join("good.heic");
        let broken = temp.path().join("broken.heif");
        fs::write(&good, include_bytes!("../tests/fixtures/apple/colors.heic")).unwrap();
        fs::write(&broken, b"incomplete HEIF").unwrap();
        let options = ConvertOptions { format: ImageFormat::Png, ..Default::default() };
        let error = run_sync(vec![broken, good], None, options).unwrap_err();
        assert!(error.contains("broken.heif"), "{error}");
        assert!(temp.path().join("good_conv.png").is_file());
        assert!(!temp.path().join("broken_conv.png").exists());
    }

    #[test]
    fn jpeg_gets_white_background_and_quality_changes_size() {
        let d = tmpdir("jpeg");
        let src = d.join("a.png");
        sample(&src, true);
        let size = |q: u8, dir: &str| {
            let out = d.join(dir);
            run_sync(vec![src.clone()], out.clone(), ConvertOptions { format: ImageFormat::Jpeg, quality: q, ..Default::default() }).unwrap();
            fs::metadata(out.join("a_conv.jpg")).unwrap().len()
        };
        assert!(size(10, "low") < size(95, "high"));
        let px = image::open(d.join("high/a_conv.jpg")).unwrap().to_rgb8().get_pixel(2, 2).0;
        assert!(px.iter().all(|&c| c > 240), "transparent area should be white: {px:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_keep_structure_existing_skipped_broken_reported() {
        let d = tmpdir("tree");
        let root = d.join("photos");
        fs::create_dir_all(root.join("2024")).unwrap();
        sample(&root.join("a.png"), false);
        sample(&root.join("2024/b.bmp"), false);
        fs::write(root.join("notes.txt"), "x").unwrap();
        fs::write(root.join("broken.jpg"), "not a jpeg").unwrap();
        let out = d.join("out");
        fs::create_dir_all(out.join("photos")).unwrap();
        fs::write(out.join("photos/a_conv.webp"), "keep me").unwrap();

        let r = run_sync(vec![root.clone()], out.clone(), ConvertOptions::default());
        let err = r.unwrap_err();
        assert!(err.contains("broken.jpg"), "{err}");
        assert!(out.join("photos/2024/b_conv.webp").is_file());
        assert_eq!(fs::read_to_string(out.join("photos/a_conv.webp")).unwrap(), "keep me");
        assert!(!out.join("photos/notes_conv.webp").exists());
        // no temporary files left behind
        assert!(!fs::read_dir(out.join("photos")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".monkey-commander-convert-")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn in_place_recompress_with_overwrite() {
        let d = tmpdir("inplace");
        let src = d.join("x.jpg");
        RgbImage::from_fn(200, 200, |x, y| Rgb([(x ^ y) as u8, x as u8, y as u8])).save(&src).unwrap();
        let before = fs::metadata(&src).unwrap().len();
        let o = ConvertOptions { format: ImageFormat::Jpeg, quality: 5, overwrite: true, suffix: String::new(), ..Default::default() };
        run_sync(vec![src.clone()], d.clone(), o).unwrap();
        assert!(fs::metadata(&src).unwrap().len() < before);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn estimate_scales_sample_ratio() {
        let d = tmpdir("estimate");
        for i in 0..6 {
            RgbImage::from_fn(120, 90, |x, y| Rgb([(x * y) as u8, x as u8 ^ i, y as u8])).save(d.join(format!("{i}.bmp"))).unwrap();
        }
        let cancel = AtomicBool::new(false);
        let low = estimate(&[d.clone()], &ConvertOptions { format: ImageFormat::Jpeg, quality: 10, ..Default::default() }, &cancel).unwrap();
        let high = estimate(&[d.clone()], &ConvertOptions { format: ImageFormat::Jpeg, quality: 95, ..Default::default() }, &cancel).unwrap();
        assert_eq!((low.files, low.sampled), (6, 4));
        assert!(low.output_bytes < high.output_bytes && high.output_bytes < low.input_bytes);
        cancel.store(true, Ordering::Relaxed);
        assert!(estimate(&[d.clone()], &ConvertOptions::default(), &cancel).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    /// Manual check against real files: `MONKEY_COMMANDER_EST_DIR=<folder> cargo test -p monkey-commander-infra estimate_vs_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn estimate_vs_real() {
        let dir = PathBuf::from(std::env::var("MONKEY_COMMANDER_EST_DIR").unwrap());
        let o = ConvertOptions::default();
        let files: Vec<PathBuf> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file() && can_read(p)).collect();
        let e = estimate(&files, &o, &AtomicBool::new(false)).unwrap();
        let out = tmpdir("est-real");
        run_sync(files, out.clone(), o).unwrap();
        fn total(p: &Path) -> u64 {
            fs::read_dir(p).unwrap().flatten().map(|e| if e.path().is_dir() { total(&e.path()) } else { e.metadata().unwrap().len() }).sum()
        }
        println!("estimate {:?}, real {}", e, total(&out));
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn collect_stops_when_cancelled() {
        let d = tmpdir("cancel");
        sample(&d.join("a.png"), false);
        let cancel = AtomicBool::new(true);
        assert!(collect(&[d.clone()], None, &ConvertOptions::default(), &cancel).0.is_empty());
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(collect(&[d.clone()], None, &ConvertOptions::default(), &cancel).0.len(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn next_to_sources_by_default_and_rerun_skips_results() {
        let d = tmpdir("beside");
        fs::create_dir_all(d.join("sub")).unwrap();
        sample(&d.join("a.png"), false);
        sample(&d.join("sub/b.png"), false);
        let o = ConvertOptions { format: ImageFormat::Jpeg, ..Default::default() };
        run_sync(vec![d.clone()], None, o.clone()).unwrap();
        assert!(d.join("a_conv.jpg").is_file());
        assert!(d.join("sub/b_conv.jpg").is_file());
        // the second run sees a_conv.jpg in the tree but does not make a_conv_conv.jpg
        let o = ConvertOptions { overwrite: true, ..o };
        assert_eq!(collect(&[d.clone()], None, &o, &AtomicBool::new(false)).0.len(), 2);
        run_sync(vec![d.clone()], None, o).unwrap();
        assert!(!d.join("a_conv_conv.jpg").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn nothing_readable_is_an_error() {
        let d = tmpdir("none");
        let f = d.join("a.txt");
        fs::write(&f, "x").unwrap();
        assert!(run_sync(vec![f], d.clone(), ConvertOptions::default()).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
