//! File converter model: which formats a set of dropped files can become,
//! where the results go, and the geometry of the radial menu that offers
//! them. Platform independent; the Windows side does the conversions.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

/// Broad kind of a file, from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Image,
    Audio,
    Video,
}

/// A format the converter can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Png,
    Jpg,
    Bmp,
    Tiff,
    Ico,
    /// All dropped images, one per page, in a single PDF.
    Pdf,
    Mp3,
    M4a,
    Wav,
    Flac,
    /// H.264 video with AAC audio.
    Mp4,
    Wmv,
}

impl Target {
    /// File extension written, without the dot.
    pub fn ext(self) -> &'static str {
        match self {
            Target::Png => "png",
            Target::Jpg => "jpg",
            Target::Bmp => "bmp",
            Target::Tiff => "tiff",
            Target::Ico => "ico",
            Target::Pdf => "pdf",
            Target::Mp3 => "mp3",
            Target::M4a => "m4a",
            Target::Wav => "wav",
            Target::Flac => "flac",
            Target::Mp4 => "mp4",
            Target::Wmv => "wmv",
        }
    }

    /// Short label shown in the radial menu.
    pub fn label(self) -> &'static str {
        match self {
            Target::Png => "PNG",
            Target::Jpg => "JPG",
            Target::Bmp => "BMP",
            Target::Tiff => "TIFF",
            Target::Ico => "ICO",
            Target::Pdf => "PDF",
            Target::Mp3 => "MP3",
            Target::M4a => "M4A",
            Target::Wav => "WAV",
            Target::Flac => "FLAC",
            Target::Mp4 => "MP4",
            Target::Wmv => "WMV",
        }
    }

    /// What the output is.
    pub fn category(self) -> Category {
        match self {
            Target::Png | Target::Jpg | Target::Bmp | Target::Tiff | Target::Ico | Target::Pdf => Category::Image,
            Target::Mp3 | Target::M4a | Target::Wav | Target::Flac => Category::Audio,
            Target::Mp4 | Target::Wmv => Category::Video,
        }
    }

    /// True when every input goes into one output file.
    pub fn combines(self) -> bool {
        self == Target::Pdf
    }

    /// Extensions that already are this format.
    fn same_as(self, ext: &str) -> bool {
        match self {
            Target::Jpg => matches!(ext, "jpg" | "jpeg" | "jfif" | "jpe"),
            Target::Tiff => matches!(ext, "tif" | "tiff"),
            Target::M4a => matches!(ext, "m4a" | "aac"),
            Target::Mp4 => matches!(ext, "mp4" | "m4v"),
            t => t.ext() == ext,
        }
    }
}

const IMAGE_TARGETS: [Target; 6] = [Target::Png, Target::Jpg, Target::Pdf, Target::Ico, Target::Bmp, Target::Tiff];
const AUDIO_TARGETS: [Target; 4] = [Target::Mp3, Target::M4a, Target::Wav, Target::Flac];
const VIDEO_TARGETS: [Target; 4] = [Target::Mp4, Target::Wmv, Target::Mp3, Target::M4a];

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// The category of a file, or `None` when the converter cannot read it.
pub fn category_of(path: &Path) -> Option<Category> {
    match extension(path).as_str() {
        "png" | "jpg" | "jpeg" | "jfif" | "jpe" | "bmp" | "dib" | "gif" | "tif" | "tiff" | "ico" | "webp" | "heic"
        | "heif" | "avif" | "jxr" | "wdp" | "dds" => Some(Category::Image),
        "mp3" | "m4a" | "aac" | "wav" | "wma" | "flac" | "alac" | "ogg" | "opus" | "aiff" | "aif" => {
            Some(Category::Audio)
        }
        "mp4" | "m4v" | "mov" | "wmv" | "avi" | "mkv" | "webm" | "3gp" | "mts" | "m2ts" => Some(Category::Video),
        _ => None,
    }
}

/// Formats every one of `paths` can be converted to, in menu order. Empty
/// when any file is unreadable or the files have nothing in common. A format
/// that all the files already have is left out.
pub fn targets_for(paths: &[PathBuf]) -> Vec<Target> {
    let mut common: Option<Vec<Target>> = None;
    for path in paths {
        let Some(cat) = category_of(path) else { return Vec::new() };
        let list: &[Target] = match cat {
            Category::Image => &IMAGE_TARGETS,
            Category::Audio => &AUDIO_TARGETS,
            Category::Video => &VIDEO_TARGETS,
        };
        common = Some(match common {
            None => list.to_vec(),
            Some(prev) => prev.into_iter().filter(|t| list.contains(t)).collect(),
        });
    }
    let mut out = common.unwrap_or_default();
    out.retain(|t| t.combines() || !paths.iter().all(|p| t.same_as(&extension(p))));
    out
}

/// Where the conversion of `source` to `target` is written: next to the
/// source, with the new extension, and " (2)", " (3)"... when the name is
/// taken. `exists` checks the disk (passed in to keep this testable).
pub fn output_path(source: &Path, target: Target, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let dir = source.parent().unwrap_or_else(|| Path::new(""));
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let ext = target.ext();
    let first = dir.join(format!("{stem}.{ext}"));
    if !exists(&first) {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !exists(p)).expect("an unused name exists")
}

/// Geometry of the radial menu: `count` sectors in a ring between `inner`
/// and `outer` radii, the first one centered at the top, going clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radial {
    pub count: usize,
    pub inner: f32,
    pub outer: f32,
}

impl Radial {
    /// Angle of the middle of sector `i`, in radians, clockwise from the top.
    pub fn angle(&self, i: usize) -> f32 {
        TAU * i as f32 / self.count.max(1) as f32
    }

    /// Point at the middle of sector `i`, relative to the center, in screen
    /// coordinates (y grows downward).
    pub fn center_of(&self, i: usize) -> (f32, f32) {
        let r = (self.inner + self.outer) / 2.0;
        let a = self.angle(i);
        (r * a.sin(), -r * a.cos())
    }

    /// Sector under the point (`dx`, `dy`) relative to the center, or `None`
    /// in the hub (which cancels) and outside the ring.
    pub fn sector_at(&self, dx: f32, dy: f32) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        let d = (dx * dx + dy * dy).sqrt();
        if d < self.inner || d > self.outer {
            return None;
        }
        // Clockwise from the top, shifted by half a sector so each sector is
        // centered on its angle.
        let mut a = dx.atan2(-dy);
        if a < 0.0 {
            a += TAU;
        }
        let step = TAU / self.count as f32;
        Some(((a + step / 2.0) / step) as usize % self.count)
    }
}

/// Builds a PDF with one page per JPEG image. Each page is `width` x
/// `height` points; the image fills it. Pages are `(width_px, height_px,
/// jpeg_bytes)`; pixels map to points at 96 DPI.
pub fn jpeg_pdf(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let n = pages.len();
    // Objects: 1 catalog, 2 pages, then for each page: page, contents, image.
    let page_obj = |i: usize| 3 + i * 3;
    let object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    object(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    object(&mut out, &mut offsets, format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes());
    for (i, (w, h, jpeg)) in pages.iter().enumerate() {
        let pw = *w as f32 * 0.75;
        let ph = *h as f32 * 0.75;
        let (content, image) = (page_obj(i) + 1, page_obj(i) + 2);
        object(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {image} 0 R >> >> /Contents {content} 0 R >>"
            )
            .as_bytes(),
        );
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q");
        object(&mut out, &mut offsets, format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).as_bytes());
        let mut img = format!(
            "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        )
        .into_bytes();
        img.extend_from_slice(jpeg);
        img.extend_from_slice(b"\nendstream");
        object(&mut out, &mut offsets, &img);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes(),
    );
    out
}

/// Wraps PNG-encoded images in an ICO file. Each entry is `(side, png)`;
/// sides of 256 or more are written as 0, as the format requires.
pub fn png_ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (side, png) in images {
        let b = if *side >= 256 { 0 } else { *side as u8 };
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn categories_by_extension() {
        assert_eq!(category_of(Path::new("a.JPG")), Some(Category::Image));
        assert_eq!(category_of(Path::new("a.flac")), Some(Category::Audio));
        assert_eq!(category_of(Path::new("a.mkv")), Some(Category::Video));
        assert_eq!(category_of(Path::new("a.docx")), None);
        assert_eq!(category_of(Path::new("folder")), None);
    }

    #[test]
    fn targets_skip_own_format() {
        let t = targets_for(&paths(&["a.png"]));
        assert!(!t.contains(&Target::Png));
        assert!(t.contains(&Target::Jpg) && t.contains(&Target::Pdf));
        let t = targets_for(&paths(&["a.jpeg", "b.jpg"]));
        assert!(!t.contains(&Target::Jpg));
        // Mixed image formats can still become either one.
        let t = targets_for(&paths(&["a.png", "b.jpg"]));
        assert!(t.contains(&Target::Png) && t.contains(&Target::Jpg));
    }

    #[test]
    fn pdf_offered_even_for_pdf_like_inputs() {
        assert!(targets_for(&paths(&["a.png", "b.png"])).contains(&Target::Pdf));
    }

    #[test]
    fn video_and_audio_share_audio_targets() {
        let t = targets_for(&paths(&["clip.mp4", "song.wav"]));
        assert_eq!(t, vec![Target::Mp3, Target::M4a]);
        let t = targets_for(&paths(&["clip.mp4"]));
        assert_eq!(t, vec![Target::Wmv, Target::Mp3, Target::M4a]);
    }

    #[test]
    fn unknown_or_unrelated_files_offer_nothing() {
        assert!(targets_for(&paths(&["a.png", "b.txt"])).is_empty());
        assert!(targets_for(&paths(&["a.png", "b.mp3"])).is_empty());
        assert!(targets_for(&[]).is_empty());
    }

    #[test]
    fn output_names_avoid_existing_files() {
        let src = Path::new("C:/pics/cat.webp");
        assert_eq!(output_path(src, Target::Png, |_| false), Path::new("C:/pics/cat.png"));
        let taken = [PathBuf::from("C:/pics/cat.png"), PathBuf::from("C:/pics/cat (2).png")];
        assert_eq!(output_path(src, Target::Png, |p| taken.iter().any(|t| t == p)), Path::new("C:/pics/cat (3).png"));
    }

    #[test]
    fn radial_hit_testing() {
        let r = Radial { count: 4, inner: 40.0, outer: 140.0 };
        assert_eq!(r.sector_at(0.0, -90.0), Some(0)); // top
        assert_eq!(r.sector_at(90.0, 0.0), Some(1)); // right
        assert_eq!(r.sector_at(0.0, 90.0), Some(2)); // bottom
        assert_eq!(r.sector_at(-90.0, 0.0), Some(3)); // left
        assert_eq!(r.sector_at(-30.0, -85.0), Some(0)); // a bit left of top
        assert_eq!(r.sector_at(5.0, 5.0), None); // hub
        assert_eq!(r.sector_at(0.0, -200.0), None); // outside
        let (x, y) = r.center_of(1);
        assert!((x - 90.0).abs() < 0.01 && y.abs() < 0.01);
    }

    #[test]
    fn pdf_structure() {
        let pdf = jpeg_pdf(&[(100, 50, vec![0xFF, 0xD8, 0xFF, 0xD9]), (10, 10, vec![1, 2, 3])]);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("/MediaBox [0 0 75.00 37.50]"));
        assert!(text.trim_end().ends_with("%%EOF"));
        // The xref offsets are byte offsets of the objects.
        let xref_at: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(pdf[xref_at..].starts_with(b"xref"));
        let table = String::from_utf8_lossy(&pdf[xref_at..]).to_string();
        let off: usize = table.lines().nth(3).unwrap()[..10].parse().unwrap();
        assert!(pdf[off..].starts_with(b"1 0 obj"));
    }

    #[test]
    fn ico_header() {
        let ico = png_ico(&[(16, vec![1; 10]), (256, vec![2; 20])]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!(ico[6], 16);
        assert_eq!(ico[22], 0); // 256 is written as 0
        let first_offset = u32::from_le_bytes(ico[18..22].try_into().unwrap());
        assert_eq!(first_offset, 6 + 32);
        assert_eq!(ico.len(), 6 + 32 + 30);
    }
}
