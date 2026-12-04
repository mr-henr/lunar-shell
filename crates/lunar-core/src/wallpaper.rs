//! Light wallpapers: a video is re-encoded once for the monitor it plays
//! on (no larger than the screen, at most 30 frames per second, no audio,
//! a modest bitrate), so playing it costs the GPU as little as possible.
//! The result is cached and reused while the source does not change.

/// Highest frame rate kept for a wallpaper.
pub const MAX_FPS: u32 = 30;
/// Bits per pixel per frame for the light encode (H.264).
const BITS_PER_PIXEL: f64 = 0.07;
const MIN_BITRATE: u32 = 1_500_000;
/// Bumped when the encode settings change, so old caches are not reused.
const CACHE_VERSION: u32 = 1;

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
pub fn plan(src_w: u32, src_h: u32, src_fps: f64, mon_w: u32, mon_h: u32) -> Option<LightEncode> {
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
    if !too_big && !too_fast {
        return None;
    }
    let bitrate = ((width as f64 * height as f64 * fps as f64 * BITS_PER_PIXEL) as u32).max(MIN_BITRATE);
    Some(LightEncode { width, height, fps, bitrate })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_video_is_scaled_to_cover_the_monitor() {
        let e = plan(3840, 2160, 60.0, 1920, 1080).unwrap();
        assert_eq!((e.width, e.height, e.fps), (1920, 1080, 30));
        // An ultrawide video on a 16:9 monitor keeps its shape and covers it.
        let e = plan(5120, 2160, 30.0, 1920, 1080).unwrap();
        assert_eq!(e.height, 1080);
        assert!(e.width >= 1920 && e.width % 2 == 0);
    }

    #[test]
    fn light_sources_are_left_alone() {
        assert_eq!(plan(1920, 1080, 30.0, 1920, 1080), None);
        assert_eq!(plan(1280, 720, 24.0, 2560, 1440), None);
        assert_eq!(plan(1980, 1110, 29.97, 1920, 1080), None);
    }

    #[test]
    fn high_frame_rate_alone_triggers_an_encode() {
        let e = plan(1920, 1080, 60.0, 1920, 1080).unwrap();
        assert_eq!((e.width, e.height, e.fps), (1920, 1080, 30));
        assert!(e.bitrate >= MIN_BITRATE);
    }

    #[test]
    fn cache_name_tracks_the_source() {
        let e = plan(3840, 2160, 60.0, 1920, 1080).unwrap();
        let a = cache_name("C:\\v\\sea.mp4", 10, 20, &e);
        assert_eq!(a, cache_name("c:\\V\\SEA.mp4", 10, 20, &e));
        assert_ne!(a, cache_name("C:\\v\\sea.mp4", 11, 20, &e));
        assert_ne!(a, cache_name("C:\\v\\sea.mp4", 10, 21, &e));
        assert!(a.ends_with("-1920x1080-30.mp4"));
    }

    #[test]
    fn bad_input_plans_nothing() {
        assert_eq!(plan(0, 1080, 30.0, 1920, 1080), None);
        assert_eq!(plan(1920, 1080, 30.0, 0, 0), None);
    }
}
