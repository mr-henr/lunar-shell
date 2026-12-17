//! Light wallpapers: a video is re-encoded once for the monitor it plays
//! on (no larger than the screen, at most 30 frames per second, no audio,
//! a modest bitrate), so playing it costs the GPU as little as possible.
//! The result is cached and reused while the source does not change.

/// Highest frame rate kept for a wallpaper.
pub const MAX_FPS: u32 = 30;
/// Bits per pixel per frame for the light encode (H.264): a wallpaper sits
/// behind icons and windows, so about 2.5 Mbps at 1080p30 is plenty, and a
/// smaller file is less to read from disk while it plays.
const BITS_PER_PIXEL: f64 = 0.04;
const MIN_BITRATE: u32 = 1_000_000;
/// Bumped when the encode settings change, so old caches are not reused.
const CACHE_VERSION: u32 = 2;

/// The light encode for a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightEncode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
}

/// What to encode for a `src_w`×`src_h` video at `src_fps` shown on a
/// `mon_w`×`mon_h` monitor, or `None` when the source is already light
/// (not larger than needed and not above [`MAX_FPS`]).
///
/// The frame is scaled to just cover the monitor, which is what "fill"
/// shows; the aspect ratio is kept and sizes are even, as H.264 needs.
///
/// A source in another codec than H.264 is always re-encoded: H.264 is the
/// one every GPU decodes in fixed-function hardware, while VP9, AV1 or
/// HEVC may fall back to decoding on the CPU. A source with sound is
/// re-encoded too: a muted track is still decoded while it plays.
pub fn plan(
    src_w: u32,
    src_h: u32,
    src_fps: f64,
    codec: &str,
    audio: bool,
    mon_w: u32,
    mon_h: u32,
) -> Option<LightEncode> {
    if src_w == 0 || src_h == 0 || mon_w == 0 || mon_h == 0 {
        return None;
    }
    let cover = (mon_w as f64 / src_w as f64).max(mon_h as f64 / src_h as f64);
    let scale = cover.min(1.0);
    let even = |v: f64| ((v.round() as u32) & !1).max(2);
    let (width, height) = (even(src_w as f64 * scale), even(src_h as f64 * scale));
    let fps = if src_fps.is_finite() && src_fps > 0.0 { (src_fps.round() as u32).clamp(1, MAX_FPS) } else { MAX_FPS };
    let too_big = scale < 0.95;
    let too_fast = src_fps.is_finite() && src_fps > MAX_FPS as f64 + 0.5;
    let foreign = !is_h264(codec);
    if !too_big && !too_fast && !foreign && !audio {
        return None;
    }
    let bitrate = ((width as f64 * height as f64 * fps as f64 * BITS_PER_PIXEL) as u32).max(MIN_BITRATE);
    Some(LightEncode { width, height, fps, bitrate })
}

/// True for the H.264 subtype names Windows reports ("H264", "AVC1", ...).
pub fn is_h264(codec: &str) -> bool {
    matches!(codec.trim().to_ascii_uppercase().as_str(), "H264" | "H264_ES" | "AVC1" | "X264" | "AVC")
}

/// Share of `monitor` hidden by `windows` (all rectangles as left, top,
/// right, bottom), sampled on a grid: overlaps are counted once.
pub fn coverage(monitor: (i32, i32, i32, i32), windows: &[(i32, i32, i32, i32)]) -> f32 {
    const COLS: i32 = 64;
    const ROWS: i32 = 36;
    let (ml, mt, mr, mb) = monitor;
    let (w, h) = ((mr - ml).max(1), (mb - mt).max(1));
    let mut hidden = 0;
    for row in 0..ROWS {
        let y = mt + (2 * row + 1) * h / (2 * ROWS);
        for col in 0..COLS {
            let x = ml + (2 * col + 1) * w / (2 * COLS);
            if windows.iter().any(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b) {
                hidden += 1;
            }
        }
    }
    hidden as f32 / (COLS * ROWS) as f32
}

/// Where something gliding around the closed `path` is at `cycles`
/// (1.0 = one lap): eased between the points, so it slows down at each.
pub fn glide(path: &[(f32, f32)], cycles: f32) -> (f32, f32) {
    let n = path.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let at = cycles.rem_euclid(1.0) * n as f32;
    let i = (at.floor() as usize).min(n - 1);
    let f = at - i as f32;
    let ease = (1.0 - (std::f32::consts::PI * f).cos()) / 2.0;
    let (a, b) = (path[i], path[(i + 1) % n]);
    (a.0 + (b.0 - a.0) * ease, a.1 + (b.1 - a.1) * ease)
}

/// File name of the cached light encode: changes when the source's path,
/// size or modification time, or the encode itself, changes.
pub fn cache_name(path: &str, len: u64, modified_secs: u64, enc: &LightEncode) -> String {
    // FNV-1a: stable across runs and builds, unlike the std hasher.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(path.to_lowercase().as_bytes());
    feed(&len.to_le_bytes());
    feed(&modified_secs.to_le_bytes());
    feed(&CACHE_VERSION.to_le_bytes());
    format!("{h:016x}-{}x{}-{}.mp4", enc.width, enc.height, enc.fps)
}

/// The size to draw a `video` (width, height) at for a `monitor` and a
/// `fit`, at the video's own proportions: the brush then crops (fill),
/// leaves bars (fit) or stretches it, scaling up as needed. The player letterboxes a video into
/// any other shape, which would defeat fill.
pub fn video_surface(fit: crate::config::WallpaperFit, monitor: (u32, u32), video: (u32, u32)) -> (f32, f32) {
    use crate::config::WallpaperFit::*;
    let (mw, mh) = (monitor.0.max(1) as f32, monitor.1.max(1) as f32);
    let (vw, vh) = (video.0.max(1) as f32, video.1.max(1) as f32);
    let scale = match fit {
        Fit => (mw / vw).min(mh / vh),
        Center => 1.0,
        Fill | Stretch => (mw / vw).max(mh / vh),
    }
    // Never larger than the video itself: the brush scales a small video
    // up on the GPU, and a smaller surface holds less memory.
    .min(1.0);
    ((vw * scale).round(), (vh * scale).round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_is_drawn_at_its_own_proportions() {
        use crate::config::WallpaperFit;
        // A 3:2 video on a 16:9 monitor.
        assert_eq!(video_surface(WallpaperFit::Fill, (1920, 1080), (720, 480)), (720.0, 480.0));
        assert_eq!(video_surface(WallpaperFit::Fit, (1920, 1080), (720, 480)), (720.0, 480.0));
        // A 4K video on a 1080p monitor is drawn at the size that covers it.
        assert_eq!(video_surface(WallpaperFit::Fill, (1920, 1080), (3840, 2160)), (1920.0, 1080.0));
        assert_eq!(video_surface(WallpaperFit::Fit, (1920, 1080), (4000, 2000)), (1920.0, 960.0));
        assert_eq!(video_surface(WallpaperFit::Center, (1920, 1080), (720, 480)), (720.0, 480.0));
        assert_eq!(video_surface(WallpaperFit::Stretch, (1920, 1080), (1920, 1080)), (1920.0, 1080.0));
    }

    #[test]
    fn big_video_is_scaled_to_cover_the_monitor() {
        let e = plan(3840, 2160, 60.0, "H264", false, 1920, 1080).unwrap();
        assert_eq!((e.width, e.height, e.fps), (1920, 1080, 30));
        // An ultrawide video on a 16:9 monitor keeps its shape and covers it.
        let e = plan(5120, 2160, 30.0, "H264", false, 1920, 1080).unwrap();
        assert_eq!(e.height, 1080);
        assert!(e.width >= 1920 && e.width % 2 == 0);
    }

    #[test]
    fn light_sources_are_left_alone() {
        assert_eq!(plan(1920, 1080, 30.0, "H264", false, 1920, 1080), None);
        assert_eq!(plan(1280, 720, 24.0, "H264", false, 2560, 1440), None);
        assert_eq!(plan(1980, 1110, 29.97, "H264", false, 1920, 1080), None);
    }

    #[test]
    fn high_frame_rate_alone_triggers_an_encode() {
        let e = plan(1920, 1080, 60.0, "H264", false, 1920, 1080).unwrap();
        assert_eq!((e.width, e.height, e.fps), (1920, 1080, 30));
        assert!(e.bitrate >= MIN_BITRATE);
    }

    #[test]
    fn cache_name_tracks_the_source() {
        let e = plan(3840, 2160, 60.0, "H264", false, 1920, 1080).unwrap();
        let a = cache_name("C:\\v\\sea.mp4", 10, 20, &e);
        assert_eq!(a, cache_name("c:\\V\\SEA.mp4", 10, 20, &e));
        assert_ne!(a, cache_name("C:\\v\\sea.mp4", 11, 20, &e));
        assert_ne!(a, cache_name("C:\\v\\sea.mp4", 10, 21, &e));
        assert!(a.ends_with("-1920x1080-30.mp4"));
    }

    #[test]
    fn bad_input_plans_nothing() {
        assert_eq!(plan(0, 1080, 30.0, "H264", false, 1920, 1080), None);
        assert_eq!(plan(1920, 1080, 30.0, "H264", false, 0, 0), None);
    }

    #[test]
    fn other_codecs_are_re_encoded_even_when_small() {
        let e = plan(1920, 1080, 30.0, "VP90", false, 1920, 1080).unwrap();
        assert_eq!((e.width, e.height, e.fps), (1920, 1080, 30));
        assert!(plan(1280, 720, 24.0, "AV01", false, 2560, 1440).is_some());
        assert_eq!(plan(1280, 720, 24.0, "avc1", false, 2560, 1440), None);
    }

    #[test]
    fn coverage_counts_overlaps_once() {
        let m = (0, 0, 1920, 1080);
        assert_eq!(coverage(m, &[]), 0.0);
        assert_eq!(coverage(m, &[(-8, -8, 1928, 1088)]), 1.0);
        let half = coverage(m, &[(0, 0, 960, 1080), (0, 0, 960, 1080)]);
        assert!((half - 0.5).abs() < 0.02);
        let both = coverage(m, &[(0, 0, 1000, 1080), (900, 0, 1920, 1080)]);
        assert_eq!(both, 1.0);
        // A second monitor's window does not count.
        assert_eq!(coverage(m, &[(1920, 0, 3840, 1080)]), 0.0);
    }

    #[test]
    fn a_sound_track_is_dropped_by_an_encode() {
        assert!(plan(1920, 1080, 30.0, "H264", true, 1920, 1080).is_some());
    }

    #[test]
    fn glide_passes_every_point_and_loops() {
        let path = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0)];
        assert_eq!(glide(&path, 0.0), (0.0, 0.0));
        assert_eq!(glide(&path, 1.0 / 3.0), (100.0, 0.0));
        assert_eq!(glide(&path, 1.0), (0.0, 0.0));
        let (x, _) = glide(&path, 1.0 / 6.0);
        assert!((x - 50.0).abs() < 0.01);
        assert_eq!(glide(&[], 0.5), (0.0, 0.0));
    }
}
