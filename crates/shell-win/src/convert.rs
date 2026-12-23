//! File conversions for the radial converter: images through the Windows
//! Imaging Component (PNG, JPG, BMP, TIFF, ICO, and PDF built from JPEG
//! pages), audio and video through `Windows.Media.Transcoding`.
//!
//! Everything here blocks; [`spawn`] runs a job on its own thread and posts
//! the [`Outcome`] back to a window.

use crate::icons::IconPixels;
use lunar_core::convert::{jpeg_pdf, output_path, png_ico, Category, Target};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::{Interface, GUID, HSTRING, PCWSTR};
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::Foundation::{GENERIC_READ, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_ContainerFormatTiff, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA,
    IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal,
    WICBitmapTransformFlipVertical, WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180,
    WICBitmapTransformRotate270, WICBitmapTransformRotate90, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{PROPBAG2, PROPVARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IStream, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STATFLAG_NONAME,
    STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_R4, VT_UI2};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Icon sizes written to ICO files.
const ICO_SIZES: [u32; 5] = [16, 32, 48, 64, 256];

/// Result of a conversion job.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub target: Option<Target>,
    /// Files written.
    pub outputs: Vec<PathBuf>,
    /// Sources that could not be converted, with the reason.
    pub failed: Vec<(PathBuf, String)>,
}

/// Converts `sources` to `target` on a new thread and posts `message` to
/// `hwnd` with a `Box<Outcome>` in `lparam` when done.
pub fn spawn(hwnd: HWND, message: u32, sources: Vec<PathBuf>, target: Target, jpeg_quality: f32) {
    let raw = hwnd.0 as isize;
    let spawned = std::thread::Builder::new().name("lunar-convert".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let outcome = convert(&sources, target, jpeg_quality);
        let ptr = Box::into_raw(Box::new(outcome));
        let posted = unsafe { PostMessageW(Some(HWND(raw as *mut _)), message, WPARAM(0), LPARAM(ptr as isize)) };
        if posted.is_err() {
            // SAFETY: the message was not queued, so nobody else owns `ptr`.
            drop(unsafe { Box::from_raw(ptr) });
        }
    });
    if let Err(e) = spawned {
        log::error!("converter thread: {e}");
    }
}

/// Converts `sources` to `target`, next to each source. Blocks; COM must be
/// initialized on the calling thread.
pub fn convert(sources: &[PathBuf], target: Target, jpeg_quality: f32) -> Outcome {
    let mut out = Outcome { target: Some(target), ..Default::default() };
    let exists = |p: &Path| p.exists();
    if target.combines() {
        let Some(first) = sources.first() else { return out };
        let dest = output_path(first, target, exists);
        match images_to_pdf(sources, &dest, jpeg_quality) {
            Ok(()) => out.outputs.push(dest),
            Err(e) => out.failed.push((first.clone(), e)),
        }
        return out;
    }
    for source in sources {
        let dest = output_path(source, target, exists);
        let result = match target.category() {
            Category::Image => convert_image(source, &dest, target, jpeg_quality),
            Category::Audio | Category::Video => transcode(source, &dest, target).map_err(|e| e.message()),
        };
        match result {
            Ok(()) => {
                log::info!("converted {} -> {}", source.display(), dest.display());
                out.outputs.push(dest);
            }
            Err(e) => {
                log::warn!("convert {}: {e}", source.display());
                out.failed.push((source.clone(), e));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ images

/// A decoded image: straight BGRA, top-down.
struct Pixels {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

fn factory() -> windows::core::Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// EXIF orientation of the first frame, as a WIC transform.
fn orientation(frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let read = || -> Option<u16> {
        let reader = unsafe { frame.GetMetadataQueryReader() }.ok()?;
        for query in ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"] {
            let mut value = PROPVARIANT::default();
            let name = HSTRING::from(query);
            if unsafe { reader.GetMetadataByName(PCWSTR(name.as_ptr()), &mut value) }.is_ok() {
                // SAFETY: plain union read, checked against the tag.
                let inner = unsafe { &value.Anonymous.Anonymous };
                if inner.vt == VT_UI2 {
                    return Some(unsafe { inner.Anonymous.uiVal });
                }
            }
        }
        None
    };
    let flip = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
    match read().unwrap_or(1) {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => flip(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
        6 => WICBitmapTransformRotate90,
        7 => flip(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Decodes the first frame of an image, upright, as straight BGRA.
fn decode(wic: &IWICImagingFactory, path: &Path) -> Result<Pixels, String> {
    let name = HSTRING::from(path.as_os_str());
    let source = (|| -> windows::core::Result<IWICBitmapSource> {
        let decoder = unsafe {
            wic.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?
        };
        let frame = unsafe { decoder.GetFrame(0)? };
        let transform = orientation(&frame);
        let mut source: IWICBitmapSource = frame.cast()?;
        if transform != WICBitmapTransformRotate0 {
            let rotator = unsafe { wic.CreateBitmapFlipRotator()? };
            unsafe { rotator.Initialize(&source, transform)? };
            source = rotator.cast()?;
        }
        let converter = unsafe { wic.CreateFormatConverter()? };
        unsafe {
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?
        };
        converter.cast()
    })()
    .map_err(|e| format!("cannot read image: {}", e.message()))?;
    let (mut width, mut height) = (0, 0);
    unsafe { source.GetSize(&mut width, &mut height) }.map_err(|e| e.message())?;
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    unsafe { source.CopyPixels(std::ptr::null(), width * 4, &mut bgra) }.map_err(|e| e.message())?;
    Ok(Pixels { width, height, bgra })
}

/// The picture at `path`, upright, scaled down to at most `size` pixels on its
/// longer side, as premultiplied BGRA. Only the small copy is kept in memory.
/// COM must be initialized on the calling thread.
pub(crate) fn scaled_picture(path: &Path, size: u32) -> Result<IconPixels, String> {
    let name = HSTRING::from(path.as_os_str());
    let read = || -> windows::core::Result<IconPixels> {
        unsafe {
            let wic = factory()?;
            let decoder = wic.CreateDecoderFromFilename(
                PCWSTR(name.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let k = (size as f32 / w.max(h).max(1) as f32).min(1.0);
            let side = |v: u32| ((v as f32 * k).round() as u32).max(1);
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&frame, side(w), side(h), WICBitmapInterpolationModeFant)?;
            // Kept in memory: turning it would otherwise decode the file again.
            let small = wic.CreateBitmapFromSource(&scaler, WICBitmapCacheOnLoad)?;
            let rotator = wic.CreateBitmapFlipRotator()?;
            rotator.Initialize(&small, orientation(&frame))?;
            let converter = wic.CreateFormatConverter()?;
            converter.Initialize(
                &rotator,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let (mut width, mut height) = (0, 0);
            converter.GetSize(&mut width, &mut height)?;
            let mut bgra = vec![0u8; width as usize * height as usize * 4];
            converter.CopyPixels(std::ptr::null(), width * 4, &mut bgra)?;
            Ok(IconPixels { width, height, bgra })
        }
    };
    read().map_err(|e| format!("cannot read image: {}", e.message()))
}

/// Drops the alpha channel onto white: 24-bit BGR rows padded to 4 bytes.
fn flatten(p: &Pixels) -> (Vec<u8>, u32) {
    let stride = (p.width * 3).div_ceil(4) * 4;
    let mut out = vec![0u8; (stride * p.height) as usize];
    for y in 0..p.height as usize {
        for x in 0..p.width as usize {
            let s = (y * p.width as usize + x) * 4;
            let d = y * stride as usize + x * 3;
            let a = u32::from(p.bgra[s + 3]);
            for c in 0..3 {
                out[d + c] = ((u32::from(p.bgra[s + c]) * a + 255 * (255 - a)) / 255) as u8;
            }
        }
    }
    (out, stride)
}

/// Pixels in memory, described for WIC.
struct Raw<'a> {
    width: u32,
    height: u32,
    format: GUID,
    stride: u32,
    pixels: &'a [u8],
}

impl<'a> Raw<'a> {
    fn bgra(width: u32, height: u32, pixels: &'a [u8]) -> Self {
        Raw { width, height, format: GUID_WICPixelFormat32bppBGRA, stride: width * 4, pixels }
    }
}

/// Encodes a bitmap into `container` format and returns the file bytes.
fn encode(
    wic: &IWICImagingFactory,
    container: &GUID,
    raw: &Raw,
    quality: Option<f32>,
) -> windows::core::Result<Vec<u8>> {
    let Raw { width, height, stride, pixels, .. } = *raw;
    let format = &raw.format;
    unsafe {
        let bitmap = wic.CreateBitmapFromMemory(width, height, format, stride, pixels)?;
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let encoder = wic.CreateEncoder(container, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut options = None;
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        if let (Some(q), Some(bag)) = (quality, options.as_ref()) {
            let mut name: Vec<u16> = "ImageQuality".encode_utf16().chain(Some(0)).collect();
            let prop = PROPBAG2 { pstrName: windows::core::PWSTR(name.as_mut_ptr()), ..Default::default() };
            let value = VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                        vt: VT_R4,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: VARIANT_0_0_0 { fltVal: q },
                    }),
                },
            };
            let _ = bag.Write(1, &prop, &value);
        }
        frame.Initialize(options.as_ref())?;
        frame.SetSize(width, height)?;
        let mut negotiated = *format;
        frame.SetPixelFormat(&mut negotiated)?;
        let source: IWICBitmapSource = bitmap.cast()?;
        if negotiated == *format {
            frame.WriteSource(&source, std::ptr::null())?;
        } else {
            let converter = wic.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &negotiated,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            frame.WriteSource(&converter, std::ptr::null())?;
        }
        frame.Commit()?;
        encoder.Commit()?;
        read_stream(&stream)
    }
}

fn read_stream(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let mut stat = Default::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut buf = vec![0u8; stat.cbSize as usize];
        let mut read = 0u32;
        stream.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut read)).ok()?;
        buf.truncate(read as usize);
        Ok(buf)
    }
}

fn encode_jpeg(wic: &IWICImagingFactory, p: &Pixels, quality: f32) -> windows::core::Result<Vec<u8>> {
    let (bgr, stride) = flatten(p);
    let raw = Raw { width: p.width, height: p.height, format: GUID_WICPixelFormat24bppBGR, stride, pixels: &bgr };
    encode(wic, &GUID_ContainerFormatJpeg, &raw, Some(quality))
}

/// Scales an image to fit a `side` square, centered on transparency.
fn square(wic: &IWICImagingFactory, p: &Pixels, side: u32) -> windows::core::Result<Vec<u8>> {
    let scale = (side as f32 / p.width as f32).min(side as f32 / p.height as f32);
    let w = ((p.width as f32 * scale).round() as u32).clamp(1, side);
    let h = ((p.height as f32 * scale).round() as u32).clamp(1, side);
    let mut scaled = vec![0u8; (w * h * 4) as usize];
    unsafe {
        // Scale premultiplied so transparent edges do not bleed dark fringes.
        let bitmap =
            wic.CreateBitmapFromMemory(p.width, p.height, &GUID_WICPixelFormat32bppBGRA, p.width * 4, &p.bgra)?;
        let pre = wic.CreateFormatConverter()?;
        pre.Initialize(
            &bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&pre, w, h, WICBitmapInterpolationModeFant)?;
        let straight = wic.CreateFormatConverter()?;
        straight.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        straight.CopyPixels(std::ptr::null(), w * 4, &mut scaled)?;
    }
    let mut out = vec![0u8; (side * side * 4) as usize];
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    for y in 0..h {
        let src = (y * w * 4) as usize;
        let dst = (((oy + y) * side + ox) * 4) as usize;
        out[dst..dst + (w * 4) as usize].copy_from_slice(&scaled[src..src + (w * 4) as usize]);
    }
    Ok(out)
}

fn write_new(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(dest).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| {
        let _ = std::fs::remove_file(dest);
        e.to_string()
    })
}

fn convert_image(source: &Path, dest: &Path, target: Target, quality: f32) -> Result<(), String> {
    let wic = factory().map_err(|e| e.message())?;
    let p = decode(&wic, source)?;
    let bytes = match target {
        Target::Png | Target::Tiff => {
            let container = if target == Target::Png { GUID_ContainerFormatPng } else { GUID_ContainerFormatTiff };
            encode(&wic, &container, &Raw::bgra(p.width, p.height, &p.bgra), None)
        }
        Target::Jpg => encode_jpeg(&wic, &p, quality),
        Target::Bmp => {
            let (bgr, stride) = flatten(&p);
            let raw =
                Raw { width: p.width, height: p.height, format: GUID_WICPixelFormat24bppBGR, stride, pixels: &bgr };
            encode(&wic, &GUID_ContainerFormatBmp, &raw, None)
        }
        Target::Ico => (|| {
            let mut images = Vec::new();
            for side in ICO_SIZES {
                let px = square(&wic, &p, side)?;
                let png = encode(&wic, &GUID_ContainerFormatPng, &Raw::bgra(side, side, &px), None)?;
                images.push((side, png));
            }
            Ok(png_ico(&images))
        })(),
        _ => return Err("not an image format".into()),
    }
    .map_err(|e: windows::core::Error| e.message())?;
    write_new(dest, &bytes)
}

fn images_to_pdf(sources: &[PathBuf], dest: &Path, quality: f32) -> Result<(), String> {
    let wic = factory().map_err(|e| e.message())?;
    let mut pages = Vec::new();
    for source in sources {
        let p = decode(&wic, source).map_err(|e| format!("{}: {e}", source.display()))?;
        let jpeg = encode_jpeg(&wic, &p, quality).map_err(|e| e.message())?;
        pages.push((p.width, p.height, jpeg));
    }
    write_new(dest, &jpeg_pdf(&pages))
}

// ------------------------------------------------------------ audio, video

fn profile(source: &StorageFile, target: Target) -> windows::core::Result<MediaEncodingProfile> {
    let audio = AudioEncodingQuality::High;
    Ok(match target {
        Target::Mp3 => MediaEncodingProfile::CreateMp3(audio)?,
        Target::M4a => MediaEncodingProfile::CreateM4a(audio)?,
        Target::Wav => MediaEncodingProfile::CreateWav(audio)?,
        Target::Flac => MediaEncodingProfile::CreateFlac(audio)?,
        Target::Mp4 | Target::Wmv => {
            let profile = if target == Target::Mp4 {
                MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?
            } else {
                MediaEncodingProfile::CreateWmv(VideoEncodingQuality::HD1080p)?
            };
            // Keep the source's frame size instead of the preset's 1080p.
            if let Ok(props) = source.Properties().and_then(|p| p.GetVideoPropertiesAsync()).and_then(|op| op.join()) {
                let (w, h) = (props.Width()?, props.Height()?);
                if w > 0 && h > 0 {
                    let video = profile.Video()?;
                    video.SetWidth(w & !1)?;
                    video.SetHeight(h & !1)?;
                    let pixels = f64::from(w) * f64::from(h);
                    // About 0.1 bit per pixel at 30 fps, at least 1 Mbps.
                    video.SetBitrate(((pixels * 30.0 * 0.1) as u32).max(1_000_000))?;
                }
            }
            profile
        }
        _ => return Err(windows::core::Error::empty()),
    })
}

fn transcode(source: &Path, dest: &Path, target: Target) -> windows::core::Result<()> {
    let input = StorageFile::GetFileFromPathAsync(&HSTRING::from(source.as_os_str()))?.join()?;
    let dir = dest.parent().unwrap_or_else(|| Path::new("."));
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let name = dest.file_name().map(HSTRING::from).unwrap_or_default();
    let output = folder.CreateFileAsync(&name, CreationCollisionOption::FailIfExists)?.join()?;
    let run = || -> windows::core::Result<()> {
        let transcoder = MediaTranscoder::new()?;
        let prepared = transcoder.PrepareFileTranscodeAsync(&input, &output, &profile(&input, target)?)?.join()?;
        if !prepared.CanTranscode()? {
            let reason = prepared.FailureReason()?;
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                format!("cannot transcode ({reason:?})"),
            ));
        }
        prepared.TranscodeAsync()?.join()
    };
    let result = run();
    if result.is_err() {
        if let Ok(op) = output.DeleteAsyncOverloadDefaultOptions() {
            let _ = op.join();
        }
    }
    result
}

// ------------------------------------------------------- light wallpaper

/// Frame size and frame rate of a video, read from its encoding profile.
/// Blocks; COM must be initialized on the calling thread.
/// Width, height, frame rate, video codec (subtype such as "H264") and
/// whether there is an audio track.
pub fn video_info(source: &Path) -> Option<(u32, u32, f64, String, bool)> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(source.as_os_str())).ok()?.join().ok()?;
    let profile = MediaEncodingProfile::CreateFromFileAsync(&file).ok()?.join().ok()?;
    let video = profile.Video().ok()?;
    let rate = video.FrameRate().ok()?;
    let (num, den) = (rate.Numerator().ok()?, rate.Denominator().ok()?);
    let fps = if den == 0 { 0.0 } else { f64::from(num) / f64::from(den) };
    let codec = video.Subtype().map(|c| c.to_string_lossy()).unwrap_or_default();
    let audio = profile.Audio().is_ok_and(|a| a.Subtype().is_ok_and(|s| !s.is_empty()));
    Some((video.Width().ok()?, video.Height().ok()?, fps, codec, audio))
}

/// `path` opened for reading while other processes keep it open, even
/// for writing, as a WinRT stream.
fn shared_read_stream(path: &Path) -> windows::core::Result<windows::Storage::Streams::IRandomAccessStream> {
    use windows::Win32::System::Com::{STGM_READ, STGM_SHARE_DENY_NONE};
    use windows::Win32::System::WinRT::{CreateRandomAccessStreamOverStream, BSOS_DEFAULT};
    use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
    let wide = crate::wide(&path.to_string_lossy());
    unsafe {
        let stream =
            SHCreateStreamOnFileEx(PCWSTR(wide.as_ptr()), (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None)?;
        CreateRandomAccessStreamOverStream(&stream, BSOS_DEFAULT)
    }
}

/// Re-encodes `source_path` into `dest` as a light wallpaper: H.264 in MP4 at
/// `width`×`height`, `fps` and `bitrate`, without audio. Blocks; COM must
/// be initialized on the calling thread. `dest` must not exist.
pub fn light_wallpaper(
    source_path: &Path,
    dest: &Path,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
) -> windows::core::Result<()> {
    let dir = dest.parent().unwrap_or_else(|| Path::new("."));
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let name = dest.file_name().map(HSTRING::from).unwrap_or_default();
    let run = |output: &StorageFile, hardware: bool| -> windows::core::Result<()> {
        let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
        let video = profile.Video()?;
        video.SetWidth(width)?;
        video.SetHeight(height)?;
        video.SetBitrate(bitrate)?;
        let rate = video.FrameRate()?;
        rate.SetNumerator(fps)?;
        rate.SetDenominator(1)?;
        // A wallpaper is always muted: no audio track at all.
        profile.SetAudio(None)?;
        let transcoder = MediaTranscoder::new()?;
        transcoder.SetHardwareAccelerationEnabled(hardware)?;
        // Streams, not files: the file path of the transcoder asks for
        // opportunistic locks that fail while the video is playing.
        // Opened sharing reads and writes with the wallpaper that plays the
        // same video, which the file APIs of the transcoder do not allow.
        let source = shared_read_stream(source_path)?;
        let sink = output.OpenAsync(windows::Storage::FileAccessMode::ReadWrite)?.join()?;
        let prepared = transcoder.PrepareStreamTranscodeAsync(&source, &sink, &profile)?.join()?;
        if !prepared.CanTranscode()? {
            let reason = prepared.FailureReason()?;
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                format!("cannot transcode ({reason:?})"),
            ));
        }
        let done = prepared.TranscodeAsync()?.join();
        let _ = sink.FlushAsync().and_then(|f| f.join());
        let _ = sink.Close();
        let _ = source.Close();
        done
    };
    // Some drivers refuse a hardware encode (for example with a frame rate
    // change): the software encoder then does it, more slowly.
    let mut last = Ok(());
    for hardware in [true, false] {
        let output = folder.CreateFileAsync(&name, CreationCollisionOption::ReplaceExisting)?.join()?;
        last = run(&output, hardware);
        match &last {
            Ok(()) => return Ok(()),
            Err(e) => {
                log::warn!("light wallpaper ({}): {e}", if hardware { "hardware" } else { "software" });
                if let Ok(op) = output.DeleteAsyncOverloadDefaultOptions() {
                    let _ = op.join();
                }
            }
        }
    }
    last
}
