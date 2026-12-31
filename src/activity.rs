//! Pure activity composition. The resting rectangle never contains decoration.
use crate::{
    Bar, Layout, VolumeLevel, HEIGHT_DIP, LOCK_HEIGHT_DIP, VOLUME_HEIGHT_DIP, VOLUME_WIDTH_DIP,
    WIDTH_DIP,
};

pub const ART_SIZE: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork(Vec<u32>);
impl Artwork {
    pub fn from_bgra(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != ART_SIZE * ART_SIZE * 4 {
            return None;
        }
        Some(Self(
            bytes
                .chunks_exact(4)
                .map(|p| {
                    // Premultiplied thumbnail over black, alpha forced opaque.
                    0xff00_0000 | u32::from(p[0]) | (u32::from(p[1]) << 8) | (u32::from(p[2]) << 16)
                })
                .collect(),
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKey {
    Caps,
    Num,
    Scroll,
}
impl LockKey {
    pub fn label(self, on: bool) -> &'static str {
        match (self, on) {
            (Self::Caps, true) => "Caps Lock on",
            (Self::Caps, false) => "Caps Lock off",
            (Self::Num, true) => "Num Lock on",
            (Self::Num, false) => "Num Lock off",
            (Self::Scroll, true) => "Scroll Lock on",
            (Self::Scroll, false) => "Scroll Lock off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    Volume(VolumeLevel),
    Brightness(u8),
    Lock(LockKey, bool),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Privacy {
    pub camera: bool,
    pub mic: bool,
}
impl Privacy {
    pub fn active(self) -> bool {
        self.camera || self.mic
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Activity {
    pub popup: Option<Popup>,
    pub music: bool,
    pub artwork: Option<Artwork>,
    pub privacy: Privacy,
    /// Show transport controls while hovered over a playing music pill.
    pub controls: bool,
}

impl Activity {
    pub fn dimensions(&self) -> (u32, u32) {
        let persistent_width = match (self.music, self.privacy.active()) {
            (true, true) => VOLUME_WIDTH_DIP, // music + privacy dots, minimal
            (true, false) => 240,
            (false, true) => 232,
            (false, false) => WIDTH_DIP,
        };
        let controls = self.controls && self.music && self.popup.is_none();
        let (popup_width, height) = match self.popup {
            Some(Popup::Lock(..)) => (VOLUME_WIDTH_DIP, LOCK_HEIGHT_DIP),
            Some(_) => (240, VOLUME_HEIGHT_DIP),
            None if controls => (240, LOCK_HEIGHT_DIP),
            None => (WIDTH_DIP, HEIGHT_DIP),
        };
        (persistent_width.max(popup_width), height)
    }

    pub fn render(&self, layout: Layout, frame: u8) -> Option<Vec<u32>> {
        let bar = match self.popup {
            Some(Popup::Volume(v)) => Some(Bar::volume(v)),
            Some(Popup::Brightness(v)) => Some(Bar::brightness(v)),
            _ => None,
        };
        let mut pixels = layout.rasterize(bar)?;
        let w = layout.width;
        let h = layout.idle_height;
        let side = (w - layout.idle_width) / 2;
        let right = w - side;
        let dot = (h / 4).max(1);
        if self.controls && self.music && self.popup.is_none() {
            if let Some(rects) = layout.media_control_rects() {
                crate::draw_media_controls(
                    &mut pixels,
                    layout.width,
                    layout.width,
                    layout.height,
                    rects,
                );
            }
        }
        // Clip decoration to opaque capsule pixels, plus strict side/bottom zones.
        if self.music && side >= h / 2 && h >= 8 {
            let art = (h * 3 / 4).min(side.saturating_sub(4));
            if art >= 4 {
                let x = side.saturating_sub(art + 2);
                let y = (h - art) / 2;
                for yy in 0..art {
                    for xx in 0..art {
                        let color = self.artwork.as_ref().map_or(
                            if (xx + yy) % 7 < 3 {
                                0xff3a_3a3a
                            } else {
                                0xff1f_1f1f
                            },
                            |a| {
                                a.0[(yy as usize * ART_SIZE / art as usize) * ART_SIZE
                                    + xx as usize * ART_SIZE / art as usize]
                            },
                        );
                        let corner = (xx == 0 || xx + 1 == art) && (yy == 0 || yy + 1 == art);
                        if !corner {
                            paint(&mut pixels, layout, x + xx, y + yy, color);
                        }
                    }
                }
                if self.artwork.is_none() {
                    // Neutral note glyph; never substitute fabricated album art.
                    let cx = x + art / 2;
                    for yy in y + art / 4..y + art * 3 / 4 {
                        paint(&mut pixels, layout, cx, yy, 0xffdd_dddd);
                    }
                    for xx in x + art / 4..=cx {
                        paint(&mut pixels, layout, xx, y + art * 3 / 4, 0xffdd_dddd);
                    }
                    for xx in cx..x + art * 3 / 4 {
                        paint(&mut pixels, layout, xx, y + art / 4, 0xffdd_dddd);
                    }
                }
            }
            let bar_w = (h / 12).max(1);
            let spacing = bar_w * 2;
            let group = 4 * spacing - bar_w;
            let bx = right + (h / 4).max(2);
            if bx + group <= w {
                const HEIGHTS: [[u32; 4]; 8] = [
                    [4, 8, 6, 3],
                    [6, 5, 9, 4],
                    [9, 6, 4, 7],
                    [5, 9, 7, 6],
                    [3, 6, 9, 5],
                    [7, 4, 6, 9],
                    [5, 8, 4, 6],
                    [8, 5, 7, 4],
                ];
                for (i, value) in HEIGHTS[usize::from(frame % 8)].iter().enumerate() {
                    let bh = (h * value / 16).max(1);
                    for yy in (h - bh) / 2..(h - bh) / 2 + bh {
                        for xx in bx + i as u32 * spacing..bx + i as u32 * spacing + bar_w {
                            if xx >= right {
                                paint(&mut pixels, layout, xx, yy, 0xffef_efef);
                            }
                        }
                    }
                }
            }
        }
        if self.privacy.active() && side >= dot + 4 {
            let count = self.privacy.camera as u32 + self.privacy.mic as u32;
            let group = dot * count + dot / 2 * (count - 1);
            let inset = (h / 3).max(2);
            let end = w.saturating_sub(inset);
            let start = end.saturating_sub(group);
            if start >= right {
                let mut x = start;
                if self.privacy.camera {
                    circle(&mut pixels, layout, x, (h - dot) / 2, dot, 0xff43_e083);
                    x += dot + dot / 2;
                }
                if self.privacy.mic {
                    circle(&mut pixels, layout, x, (h - dot) / 2, dot, 0xffff_9c42);
                }
            }
        }
        if let Some(Popup::Lock(key, on)) = self.popup {
            text(&mut pixels, layout, key.label(on));
        }
        Some(pixels)
    }
}

fn paint(pixels: &mut [u32], layout: Layout, x: u32, y: u32, color: u32) {
    if x < layout.width && y < layout.height {
        let v = &mut pixels[(y * layout.width + x) as usize];
        if *v >> 24 == 255 {
            *v = color;
        }
    }
}
fn circle(pixels: &mut [u32], l: Layout, x: u32, y: u32, diameter: u32, color: u32) {
    let d = i64::from(diameter);
    for yy in 0..diameter {
        for xx in 0..diameter {
            let dx = 2 * i64::from(xx) + 1 - d;
            let dy = 2 * i64::from(yy) + 1 - d;
            if dx * dx + dy * dy <= d * d {
                paint(pixels, l, x + xx, y + yy, color);
            }
        }
    }
}

// Compact original five-by-seven bitmap letters for the six short lock labels.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'a' => [0, 0, 14, 1, 15, 17, 15],
        'p' => [0, 0, 30, 17, 30, 16, 16],
        's' => [0, 0, 15, 16, 14, 1, 30],
        'u' => [0, 0, 17, 17, 17, 19, 13],
        'm' => [0, 0, 26, 21, 21, 21, 21],
        'c' => [0, 0, 14, 16, 16, 16, 14],
        'r' => [0, 0, 22, 25, 16, 16, 16],
        'o' => [0, 0, 14, 17, 17, 17, 14],
        'l' => [12, 4, 4, 4, 4, 4, 14],
        'k' => [16, 16, 18, 20, 24, 20, 18],
        'n' => [0, 0, 30, 17, 17, 17, 17],
        'f' => [6, 9, 8, 28, 8, 8, 8],
        _ => [0; 7],
    }
}
fn text(pixels: &mut [u32], l: Layout, label: &str) {
    let added = l.height - l.idle_height;
    let chars = label.chars().count() as u32;
    let scale = (added.saturating_sub(2) / 7).min(l.width / (chars * 6));
    if scale == 0 {
        return;
    }
    let width = (chars * 6 - 1) * scale;
    let left = (l.width - width) / 2;
    let top = l.idle_height + (added - 7 * scale) / 2;
    for (i, c) in label.chars().enumerate() {
        for (y, row) in glyph(c).into_iter().enumerate() {
            for x in 0..5 {
                if row & (1 << (4 - x)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            paint(
                                pixels,
                                l,
                                left + (i as u32 * 6 + x) * scale + dx,
                                top + y as u32 * scale + dy,
                                0xffef_efef,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activities_keep_anchor_and_black_center() {
        for dpi in [96, 120, 144, 192] {
            let idle = Layout::for_activity(0, 0, 1920, 1080, dpi, &Activity::default()).unwrap();
            for popup in [
                None,
                Some(Popup::Brightness(55)),
                Some(Popup::Lock(LockKey::Scroll, false)),
            ] {
                let a = Activity {
                    popup,
                    music: true,
                    privacy: Privacy {
                        camera: true,
                        mic: true,
                    },
                    artwork: None,
                    controls: false,
                };
                let l = Layout::for_activity(0, 0, 1920, 1080, dpi, &a).unwrap();
                assert_eq!(l.y, idle.y);
                assert!((2 * l.x + l.width as i32 - 1920).abs() <= 1);
                if popup.is_none() {
                    assert_eq!(l.height, idle.height);
                }
                let p = a.render(l, 3).unwrap();
                let left = (l.width - l.idle_width) / 2;
                for y in 0..l.idle_height {
                    for x in left..left + l.idle_width {
                        assert_eq!(p[(y * l.width + x) as usize] & 0x00ff_ffff, 0);
                    }
                }
                assert!(p.contains(&0xff43_e083));
                assert!(p.contains(&0xffff_9c42));
            }
        }
    }
    #[test]
    fn hover_controls_expand_minimally_and_preserve_black_center() {
        let idle = Activity {
            music: true,
            ..Activity::default()
        };
        let hovered = Activity {
            controls: true,
            ..idle.clone()
        };
        assert_eq!(idle.dimensions(), (240, HEIGHT_DIP));
        assert_eq!(hovered.dimensions(), (240, LOCK_HEIGHT_DIP));
        for dpi in [96, 192] {
            let l = Layout::for_activity(0, 0, 1920, 1080, dpi, &hovered).unwrap();
            let p = hovered.render(l, 0).unwrap();
            let left = (l.width - l.idle_width) / 2;
            for y in 0..l.idle_height {
                for x in left..left + l.idle_width {
                    assert_eq!(p[(y * l.width + x) as usize] & 0x00ff_ffff, 0);
                }
            }
        }
    }

    #[test]
    fn lock_strings_and_artwork_validation() {
        assert_eq!(LockKey::Caps.label(true), "Caps Lock on");
        assert_eq!(LockKey::Num.label(false), "Num Lock off");
        assert_eq!(LockKey::Scroll.label(true), "Scroll Lock on");
        assert!(Artwork::from_bgra(&[0; 3]).is_none());
        assert!(Artwork::from_bgra(&vec![0; ART_SIZE * ART_SIZE * 4]).is_some());
    }
}
