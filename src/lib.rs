//! Platform-independent layout, volume state, and capsule rasterization.
#![forbid(unsafe_code)]

mod activity;
mod motion;
pub use activity::{Activity, Artwork, LockKey, Popup, Privacy, ART_SIZE};
pub use motion::{ContentMotion, ResizeMotion, RESIZE_DURATION_MS, RESIZE_FRAME_MS};

pub const TITLE_BAR_DIP: u32 = 32;
pub const WIDTH_DIP: u32 = 184;
pub const HEIGHT_DIP: u32 = 24;
pub const TOP_GAP_DIP: u32 = (TITLE_BAR_DIP - HEIGHT_DIP) / 2;
pub const VOLUME_WIDTH_DIP: u32 = WIDTH_DIP * 3 / 2;
pub const VOLUME_HEIGHT_DIP: u32 = HEIGHT_DIP * 3 / 2;
pub const VOLUME_HOLD_MS: u64 = 1800;
pub const MAX_WIDTH_DIP: u32 = 332;
pub const LOCK_HEIGHT_DIP: u32 = 44;
// Small bounded headroom for the elastic transition, not resting dimensions.
pub const MAX_ANIM_WIDTH_DIP: u32 = 344;
pub const MAX_ANIM_HEIGHT_DIP: u32 = 46;
const BASE_DPI: u32 = 96;
const MAX_DPI: u32 = 768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeLevel {
    pub percent: u8,
    pub muted: bool,
}

impl VolumeLevel {
    pub fn from_scalar(scalar: f32, muted: bool) -> Option<Self> {
        if !scalar.is_finite() {
            return None;
        }
        Some(Self {
            percent: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted,
        })
    }

    pub fn displayed_percent(self) -> u8 {
        if self.muted {
            0
        } else {
            self.percent.min(100)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// The volume bar must remain strictly below this resting height.
    pub idle_height: u32,
    pub idle_width: u32,
}

impl Layout {
    /// Physical-pixel bounds of the primary monitor, with a fixed top anchor.
    /// Reserve room for the expanded state before calculating either layout.
    /// Both modes therefore use exactly the same top gap even on tiny displays.
    pub fn for_monitor(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        dpi: u32,
        expanded: bool,
    ) -> Option<Self> {
        let dimensions = if expanded {
            (VOLUME_WIDTH_DIP, VOLUME_HEIGHT_DIP)
        } else {
            (WIDTH_DIP, HEIGHT_DIP)
        };
        Self::for_motion(
            left,
            top,
            right,
            bottom,
            dpi,
            (f64::from(dimensions.0), f64::from(dimensions.1)),
        )
    }

    pub fn for_activity(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        dpi: u32,
        activity: &Activity,
    ) -> Option<Self> {
        let (width, height) = activity.dimensions();
        Self::for_motion(
            left,
            top,
            right,
            bottom,
            dpi,
            (f64::from(width), f64::from(height)),
        )
    }

    pub fn for_motion(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        dpi: u32,
        dimensions: (f64, f64),
    ) -> Option<Self> {
        let screen_width = i64::from(right) - i64::from(left);
        let screen_height = i64::from(bottom) - i64::from(top);
        if screen_width < 3
            || screen_height < 3
            || dpi == 0
            || !dimensions.0.is_finite()
            || !dimensions.1.is_finite()
        {
            return None;
        }
        let dpi = dpi.min(MAX_DPI);
        let scale = |v: u32| (v * dpi + BASE_DPI / 2) / BASE_DPI;
        let expanded_width = i64::from(scale(MAX_ANIM_WIDTH_DIP).max(2)).min(screen_width);
        let expanded_height = i64::from(scale(MAX_ANIM_HEIGHT_DIP).max(2))
            .min(expanded_width)
            .min(screen_height);
        let idle_width = i64::from(scale(WIDTH_DIP).max(2)).min(expanded_width);
        let idle_height = i64::from(scale(HEIGHT_DIP).max(2))
            .min(idle_width)
            .min(expanded_height);
        let gap = i64::from(scale(TOP_GAP_DIP)).min(screen_height - expanded_height);
        let scale_fraction = |v: f64| (v * f64::from(dpi) / f64::from(BASE_DPI)).round() as u32;
        let width = i64::from(
            scale_fraction(
                dimensions
                    .0
                    .clamp(f64::from(WIDTH_DIP), f64::from(MAX_ANIM_WIDTH_DIP)),
            )
            .max(2),
        )
        .min(expanded_width);
        let height = i64::from(
            scale_fraction(
                dimensions
                    .1
                    .clamp(f64::from(HEIGHT_DIP), f64::from(MAX_ANIM_HEIGHT_DIP)),
            )
            .max(2),
        )
        .min(width)
        .min(expanded_height);
        Some(Self {
            x: i32::try_from(i64::from(left) + (screen_width - width) / 2).ok()?,
            y: i32::try_from(i64::from(top) + gap).ok()?,
            width: width as u32,
            height: height as u32,
            idle_height: idle_height.min(height) as u32,
            idle_width: idle_width.min(width) as u32,
        })
    }

    /// Top-down premultiplied BGRA. The original capsule is always pure black.
    /// Volume track/fill pixels are confined to the newly added lower band.
    pub fn rasterize(self, volume: Option<VolumeLevel>) -> Option<Vec<u32>> {
        let width = self.width;
        let height = self.height;
        if height == 0
            || height > width
            || self.idle_height == 0
            || self.idle_height > height
            || self.idle_width == 0
            || self.idle_width > width
            || width > MAX_ANIM_WIDTH_DIP * MAX_DPI / BASE_DPI
            || height > MAX_ANIM_HEIGHT_DIP * MAX_DPI / BASE_DPI
        {
            return None;
        }
        let mut pixels = vec![0; (width * height) as usize];
        draw_capsule(&mut pixels, width, 0, 0, width, height, 0);
        if let Some(volume) = volume {
            let added = height - self.idle_height;
            // A tiny physical display may have no room for the added strip.
            if added >= 3 && width >= 8 {
                let bar_height = (added / 3).max(1);
                let bar_width = (width / 2).max(bar_height);
                let bar_x = (width - bar_width) / 2;
                let bar_y = self.idle_height + (added - bar_height) / 2;
                draw_capsule(&mut pixels, width, bar_x, bar_y, bar_width, bar_height, 65);
                let filled = (bar_width * u32::from(volume.displayed_percent()) + 50) / 100;
                if filled != 0 {
                    // At very low volumes a narrow fill has a proportionally
                    // smaller radius, but still occupies its proper fraction.
                    draw_capsule(&mut pixels, width, bar_x, bar_y, filled, bar_height, 235);
                }
            }
        }
        Some(pixels)
    }
}

/// Draw a solid rounded rectangle by alpha-blending 4×4 coverage samples.
/// RGB is premultiplied throughout; the track and fill composite over black.
#[allow(clippy::too_many_arguments)]
fn draw_capsule(
    pixels: &mut [u32],
    stride: u32,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    gray: u32,
) {
    let radius = i64::from(width.min(height)) * 4;
    let far_x = i64::from(width) * 8 - radius;
    let far_y = i64::from(height) * 8 - radius;
    for y in 0..height {
        for x in 0..width {
            let px0 = i64::from(x) * 8;
            let py0 = i64::from(y) * 8;
            let mut covered = 0u32;
            if (px0 >= radius && px0 + 8 <= far_x) || (py0 >= radius && py0 + 8 <= far_y) {
                covered = 16;
            } else {
                for sy in [1, 3, 5, 7] {
                    for sx in [1, 3, 5, 7] {
                        let px = i64::from(x) * 8 + sx;
                        let py = i64::from(y) * 8 + sy;
                        let dx = px - px.clamp(radius, far_x);
                        let dy = py - py.clamp(radius, far_y);
                        if dx * dx + dy * dy <= radius * radius {
                            covered += 1;
                        }
                    }
                }
            }
            if covered == 0 {
                continue;
            }
            let alpha = (covered * 255 + 8) / 16;
            let index = ((top + y) * stride + left + x) as usize;
            let old = pixels[index];
            let old_alpha = old >> 24;
            let old_gray = old & 255;
            let new_alpha = alpha + (old_alpha * (255 - alpha) + 127) / 255;
            let color = (gray * alpha + old_gray * (255 - alpha) + 127) / 255;
            pixels[index] = (new_alpha << 24) | (color << 16) | (color << 8) | color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bar_center_and_expansion() {
        for (dpi, idle_width, idle_height, width, height, gap) in [
            (96, 184, 24, 276, 36, 4),
            (120, 230, 30, 345, 45, 5),
            (144, 276, 36, 414, 54, 6),
            (192, 368, 48, 552, 72, 8),
        ] {
            let idle = Layout::for_monitor(0, 0, 1920, 1080, dpi, false).unwrap();
            let expanded = Layout::for_monitor(0, 0, 1920, 1080, dpi, true).unwrap();
            assert_eq!((idle.width, idle.height), (idle_width, idle_height));
            assert_eq!((expanded.width, expanded.height), (width, height));
            assert_eq!(idle.x, (1920 - idle_width as i32) / 2);
            assert_eq!(expanded.x, (1920 - width as i32) / 2);
            assert_eq!(idle.y, gap);
            assert_eq!(expanded.y, gap);
            assert_eq!(expanded.idle_height, idle.height);
        }
    }

    #[test]
    fn handles_offsets_and_bounds() {
        let l = Layout::for_monitor(-1920, -1080, 0, 0, 96, false).unwrap();
        assert_eq!((l.x, l.y), (-1052, -1076));
        let tiny = Layout::for_monitor(0, 0, 5, 4, 192, true).unwrap();
        let tiny_idle = Layout::for_monitor(0, 0, 5, 4, 192, false).unwrap();
        assert_eq!((tiny.x, tiny.y, tiny.width, tiny.height), (0, 0, 5, 4));
        assert_eq!(tiny_idle.y, tiny.y);
        assert!(Layout::for_monitor(0, 0, 0, 100, 96, false).is_none());
        assert!(Layout::for_monitor(0, 0, 100, 100, 0, false).is_none());
        let clamped =
            Layout::for_monitor(i32::MIN, i32::MIN, i32::MAX, i32::MAX, u32::MAX, true).unwrap();
        assert_eq!(clamped.width, VOLUME_WIDTH_DIP * 8);
    }

    #[test]
    fn resting_pill_is_pure_black_and_symmetric() {
        let l = Layout::for_monitor(0, 0, 1920, 1080, 96, false).unwrap();
        let p = l.rasterize(None).unwrap();
        let w = l.width as usize;
        let h = l.height as usize;
        assert_eq!(p.len(), w * h);
        assert_eq!(p[0], 0);
        assert_eq!(p[w - 1], 0);
        assert_eq!(p[(h - 1) * w], 0);
        assert_eq!(p[h * w - 1], 0);
        assert_eq!(p[h / 2 * w + w / 2], 0xff00_0000);
        assert!(p.iter().any(|&v| v > 0 && v < 0xff00_0000));
        assert!(p.iter().all(|&v| v & 0x00ff_ffff == 0));
        for y in 0..h {
            for x in 0..w {
                assert_eq!(p[y * w + x], p[y * w + w - x - 1]);
                assert_eq!(p[y * w + x], p[(h - y - 1) * w + x]);
            }
        }
    }

    #[test]
    fn volume_never_colors_the_original_zone_and_respects_mute() {
        for dpi in [96, 120, 144, 192, 240] {
            let l = Layout::for_monitor(0, 0, 1920, 1080, dpi, true).unwrap();
            let empty = l.rasterize(VolumeLevel::from_scalar(0.0, false)).unwrap();
            let half = l.rasterize(VolumeLevel::from_scalar(0.5, false)).unwrap();
            let full = l.rasterize(VolumeLevel::from_scalar(1.0, false)).unwrap();
            let mute = l.rasterize(VolumeLevel::from_scalar(1.0, true)).unwrap();
            let cutoff = (l.width * l.idle_height) as usize;
            for pixels in [&empty, &half, &full, &mute] {
                assert!(pixels[..cutoff].iter().all(|&p| p & 0x00ff_ffff == 0));
                assert!(pixels[cutoff..].iter().any(|&p| p & 0x00ff_ffff != 0));
            }
            assert_eq!(empty, mute);
            let bright = |pixels: &[u32]| pixels.iter().filter(|&&p| (p & 255) > 100).count();
            assert_eq!(bright(&empty), 0);
            assert!(bright(&half) > 0);
            assert!(bright(&full) > bright(&half));
        }
    }

    #[test]
    fn invalid_volume_and_raster_size() {
        assert!(VolumeLevel::from_scalar(f32::NAN, false).is_none());
        assert!(VolumeLevel::from_scalar(f32::INFINITY, false).is_none());
        assert_eq!(VolumeLevel::from_scalar(-2.0, false).unwrap().percent, 0);
        assert_eq!(VolumeLevel::from_scalar(3.0, false).unwrap().percent, 100);
        for (width, height) in [(0, 0), (1, 2), (u32::MAX, 1), (184, 300)] {
            assert!(Layout {
                x: 0,
                y: 0,
                width,
                height,
                idle_height: height,
                idle_width: width,
            }
            .rasterize(None)
            .is_none());
        }
    }
}
