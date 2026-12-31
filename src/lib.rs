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
// Small bounded headroom for the elastic transition and press feedback,
// not resting dimensions.
pub const MAX_ANIM_WIDTH_DIP: u32 = 344;
pub const MAX_ANIM_HEIGHT_DIP: u32 = 50;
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
pub enum BarKind {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub kind: BarKind,
    pub percent: u8,
    pub muted: bool,
}

impl Bar {
    pub fn volume(level: VolumeLevel) -> Self {
        Self {
            kind: BarKind::Volume,
            percent: level.percent.min(100),
            muted: level.muted,
        }
    }

    pub fn brightness(percent: u8) -> Self {
        Self {
            kind: BarKind::Brightness,
            percent: percent.min(100),
            muted: false,
        }
    }

    pub fn displayed_percent(self) -> u8 {
        if self.muted {
            0
        } else {
            self.percent
        }
    }
}

/// Presentation selected by the read-only registry mode: the current rounded
/// island (floating with a top gap) or a top-snapped notch with squared-off
/// top corners and concave outward flares at the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Island,
    Notch,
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
    pub shape: Shape,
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
        Self::for_monitor_shape(left, top, right, bottom, dpi, expanded, Shape::Island)
    }

    pub fn for_monitor_shape(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        dpi: u32,
        expanded: bool,
        shape: Shape,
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
            shape,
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
            Shape::Island,
        )
    }

    pub fn for_motion(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        dpi: u32,
        dimensions: (f64, f64),
        shape: Shape,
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
        let gap = if shape == Shape::Notch {
            0
        } else {
            i64::from(scale(TOP_GAP_DIP)).min(screen_height - expanded_height)
        };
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
            shape,
        })
    }

    /// Geometry of the progress bar in physical pixels, if the expanded strip exists.
    pub fn bar_rect(self) -> Option<(u32, u32, u32, u32)> {
        let added = self.height.checked_sub(self.idle_height)?;
        if added < 3 || self.width < 8 {
            return None;
        }
        let pad = (self.height / 4).max(2);
        let bar_height = (added / 3).max(1);
        let bar_width = (self.width.saturating_sub(2 * pad) / 2).max(bar_height);
        let bar_x = (self.width - bar_width) / 2;
        let bar_y = self.idle_height + (added - bar_height) / 2;
        Some((bar_x, bar_y, bar_width, bar_height))
    }

    /// True when a window-local point is inside the presentation's silhouette.
    pub fn in_capsule(self, x: i32, y: i32) -> bool {
        match self.shape {
            Shape::Island => in_rounded_capsule(self.width, self.height, x, y),
            Shape::Notch => in_notch(self.width, self.height, x, y),
        }
    }

    /// True when a point falls in the transient lower strip below the black capsule.
    pub fn in_lower_strip(self, x: i32, y: i32) -> bool {
        x >= 0 && x < self.width as i32 && y >= self.idle_height as i32 && y < self.height as i32
    }

    /// Maps a window-local point over the progress track to a percent (0-100).
    pub fn bar_percent_at(self, x: i32, y: i32) -> Option<u8> {
        let (bar_x, bar_y, bar_width, bar_height) = self.bar_rect()?;
        let x = i64::from(x);
        let y = i64::from(y);
        let top = i64::from(bar_y).saturating_sub(i64::from(bar_height));
        let bottom = i64::from(bar_y) + i64::from(bar_height) * 2;
        if x < i64::from(bar_x)
            || x >= i64::from(bar_x) + i64::from(bar_width)
            || y < top
            || y > bottom
        {
            return None;
        }
        let pct = (x - i64::from(bar_x)) * 100 / i64::from(bar_width.max(1));
        Some(pct.clamp(0, 100) as u8)
    }

    /// Maps a captured pointer's x coordinate to a clamped percent (0-100),
    /// allowing the drag to continue when the pointer leaves the narrow track.
    pub fn bar_percent_for_drag(self, x: i32) -> Option<u8> {
        let (bar_x, _, bar_width, _) = self.bar_rect()?;
        let pct = (i64::from(x) - i64::from(bar_x)) * 100 / i64::from(bar_width.max(1));
        Some(pct.clamp(0, 100) as u8)
    }

    /// Three media control hit boxes (prev, toggle, next) in the lower strip,
    /// inset with padding and sized to stay inside the rounded capsule.
    pub fn media_control_rects(self) -> Option<[(i32, i32, u32, u32); 3]> {
        let added = self.height.checked_sub(self.idle_height)?;
        let side_pad = (self.height / 4).max(2);
        if added < 10 || self.width < side_pad * 2 + 40 {
            return None;
        }
        let size = (added * 2 / 3).clamp(8, 24);
        let gap = size / 2;
        let total = size * 3 + gap * 2;
        let left = (self.width as i32 - total as i32) / 2;
        let top = self.idle_height as i32 + (added as i32 - size as i32) / 2;
        if left < side_pad as i32 || (left + total as i32) > self.width as i32 - side_pad as i32 {
            return None;
        }
        Some([
            (left, top, size, size),
            (left + (size + gap) as i32, top, size, size),
            (left + (size + gap) as i32 * 2, top, size, size),
        ])
    }

    pub fn media_control_at(self, x: i32, y: i32) -> Option<usize> {
        let rects = self.media_control_rects()?;
        rects.into_iter().position(|(rx, ry, rw, rh)| {
            x >= rx && x < rx + rw as i32 && y >= ry && y < ry + rh as i32
        })
    }

    /// Top-down premultiplied BGRA. The original capsule is always pure black.
    /// Volume/brightness track/fill pixels are confined to the newly added lower band.
    pub fn rasterize(self, bar: Option<Bar>) -> Option<Vec<u32>> {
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
        match self.shape {
            Shape::Island => draw_capsule(&mut pixels, width, 0, 0, width, height, 0),
            Shape::Notch => draw_notch(&mut pixels, width, width, height, 0),
        }
        if let Some(bar) = bar {
            if let Some((bar_x, bar_y, bar_width, bar_height)) = self.bar_rect() {
                draw_capsule(&mut pixels, width, bar_x, bar_y, bar_width, bar_height, 65);
                let filled = (bar_width * u32::from(bar.displayed_percent()) + 50) / 100;
                if filled != 0 {
                    draw_capsule(&mut pixels, width, bar_x, bar_y, filled, bar_height, 235);
                }
                draw_bar_icon(&mut pixels, self, bar_x, bar_y, bar_height, bar);
            }
        }
        Some(pixels)
    }
}

/// Draw a solid rounded rectangle by alpha-blending 4Ãƒâ€”4 coverage samples.
fn paint_icon_pixel(
    pixels: &mut [u32],
    stride: u32,
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    gray: u32,
) {
    if x < 0 || y < 0 {
        return;
    }
    let (x, y) = (x as u32, y as u32);
    if x >= width || y >= height {
        return;
    }
    let index = (y * stride + x) as usize;
    let old = pixels[index];
    if old >> 24 == 0 {
        return;
    }
    pixels[index] = 0xff00_0000 | (gray << 16) | (gray << 8) | gray;
}

fn draw_bar_icon(
    pixels: &mut [u32],
    layout: Layout,
    bar_x: u32,
    bar_y: u32,
    bar_height: u32,
    bar: Bar,
) {
    let (stride, height, idle_height) = (layout.width, layout.height, layout.idle_height);
    let added = height.saturating_sub(idle_height);
    let size = bar_height
        .saturating_mul(2)
        .max(5)
        .min(added.saturating_sub(1).max(1));
    let gap = (bar_height / 2).max(2);
    let x0 = bar_x as i32 - gap as i32 - size as i32;
    let y0 = (bar_y as i32 + (bar_height as i32 - size as i32) / 2).max(idle_height as i32);
    if x0 < 2 || y0 + size as i32 > height as i32 {
        return;
    }
    let s = size as i32;
    let c = 0xd8u32;
    match bar.kind {
        BarKind::Brightness => {
            let cx = x0 + s / 2;
            let cy = y0 + s / 2;
            let r = (s / 5).max(1);
            for yy in -r..=r {
                for xx in -r..=r {
                    if xx * xx + yy * yy <= r * r {
                        paint_icon_pixel(pixels, stride, stride, height, cx + xx, cy + yy, c);
                    }
                }
            }
            let arm = (s / 2).max(r + 1);
            for d in (r + 2)..=arm {
                let tmax = (s / 8).max(1);
                for t in 0..tmax {
                    paint_icon_pixel(pixels, stride, stride, height, cx + d, cy + t, c);
                    paint_icon_pixel(pixels, stride, stride, height, cx - d, cy + t, c);
                    paint_icon_pixel(pixels, stride, stride, height, cx + t, cy + d, c);
                    paint_icon_pixel(pixels, stride, stride, height, cx + t, cy - d, c);
                }
            }
        }
        BarKind::Volume => {
            let body_w = (s / 3).max(1);
            let body_h = (s / 3).max(2);
            let bx = x0 + (s / 6).max(1);
            let by = y0 + (s - body_h) / 2;
            for yy in 0..body_h {
                for xx in 0..body_w {
                    paint_icon_pixel(pixels, stride, stride, height, bx + xx, by + yy, c);
                }
            }
            let cone_x0 = bx + body_w;
            let cone_x1 = bx + body_w + (s / 4).max(1);
            for x in cone_x0..=cone_x1 {
                let t = x - cone_x0;
                let span = body_h / 2 + t * (s / 3).max(1) / ((cone_x1 - cone_x0).max(1));
                let mid = by + body_h / 2;
                for yy in (mid - span)..=(mid + span) {
                    paint_icon_pixel(pixels, stride, stride, height, x, yy, c);
                }
            }
            if bar.muted || bar.percent == 0 {
                let x1 = x0 + s - 1;
                let y1 = y0 + s - 1;
                for i in 0..s {
                    paint_icon_pixel(pixels, stride, stride, height, x0 + i, y0 + i, 0xff);
                    paint_icon_pixel(pixels, stride, stride, height, x0 + i + 1, y0 + i, 0xff);
                    paint_icon_pixel(pixels, stride, stride, height, x1 - i, y0 + i, 0xff);
                    paint_icon_pixel(pixels, stride, stride, height, x1 - i - 1, y0 + i, 0xff);
                    let _ = y1;
                }
            } else {
                let waves = if bar.percent > 66 { 2 } else { 1 };
                let wx = cone_x1 + 1;
                let mid = y0 + s / 2;
                for w in 0..waves {
                    let r = (s / 5).max(1) + w * ((s / 6).max(1));
                    for yy in -r..=r {
                        let xx = (r * r - yy * yy).max(0);
                        let x = wx + ((xx as f64).sqrt() as i32) + w;
                        if yy.abs() >= r / 2 {
                            paint_icon_pixel(pixels, stride, stride, height, x, mid + yy, c);
                        }
                    }
                }
            }
        }
    }
}

/// Rounded hover buttons and a single standardised 7x7 icon grid (previous,
/// pause, next). All glyph cells scale with the button and clip to opaque
/// capsule pixels; no square content corners are drawn.
pub(crate) fn draw_media_controls(
    pixels: &mut [u32],
    stride: u32,
    width: u32,
    height: u32,
    rects: [(i32, i32, u32, u32); 3],
) {
    let color = 0xd8u32;
    let bg = 0x1cu32;
    for (i, (x, y, w, h)) in rects.into_iter().enumerate() {
        let size = w.min(h);
        if size < 8 {
            continue;
        }
        draw_capsule(pixels, stride, x as u32, y as u32, w, h, bg);
        let unit = (size / 8).max(1);
        let ox = x + (w as i32 - 7 * unit as i32) / 2;
        let oy = y + (h as i32 - 7 * unit as i32) / 2;
        let mut cell = |gx: i32, gy: i32| {
            for dy in 0..unit as i32 {
                for dx in 0..unit as i32 {
                    paint_icon_pixel(
                        pixels,
                        stride,
                        width,
                        height,
                        ox + gx * unit as i32 + dx,
                        oy + gy * unit as i32 + dy,
                        color,
                    );
                }
            }
        };
        match i {
            0 => {
                for gy in 0..7 {
                    cell(0, gy);
                    let dy = (gy - 3).abs();
                    if dy <= 2 {
                        for gx in (1 + dy)..=3 {
                            cell(gx, gy);
                        }
                        for gx in (4 + dy)..=6 {
                            cell(gx, gy);
                        }
                    }
                }
            }
            1 => {
                let bar = if size >= 14 { 2 } else { 1 };
                let left = if bar == 2 { 1 } else { 2 };
                let right = 4;
                for gy in 0..7 {
                    for gx in left..left + bar {
                        cell(gx, gy);
                    }
                    for gx in right..right + bar {
                        cell(gx, gy);
                    }
                }
            }
            2 => {
                for gy in 0..7 {
                    cell(6, gy);
                    let dy = (gy - 3).abs();
                    if dy <= 2 {
                        for gx in 0..=2 - dy {
                            cell(gx, gy);
                        }
                        for gx in 3..=5 - dy {
                            cell(gx, gy);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Radius of the concave bottom fillets, in physical pixels. The flat top
/// spans `width - 2 * flare` and the vertical sides end at `height - flare`.
pub fn notch_flare(width: u32, height: u32) -> i64 {
    i64::from((height / 3).min(width / 4).max(1))
}

/// Pure 4x4-sampled notch silhouette in subpixel (1/8 px) coordinates.
/// Square top corners at `(flare, 0)` and `(width - flare, 0)`, vertical sides,
/// and concave quarter-circle fillets centred at `(0, height - flare)` and
/// `(width, height - flare)` flaring outward to `(0, height)` and
/// `(width, height)`.
fn notch_contains(width: u32, height: u32, px: i64, py: i64) -> bool {
    let w = i64::from(width) * 8;
    let h = i64::from(height) * 8;
    let flare = notch_flare(width, height) * 8;
    let side = h - flare;
    if px < 0 || px > w || py < 0 || py > h {
        return false;
    }
    let dx = px.min(w - px);
    if py <= side {
        dx >= flare
    } else {
        let dy = py - side;
        dx * dx + dy * dy >= flare * flare
    }
}

/// Pure center-sampled notch silhouette matching `draw_notch`.
/// Used by layout and rasterization tests; input acceptance is handled by
/// `WM_NCHITTEST`, which treats the entire layered window as client.
pub fn in_notch(width: u32, height: u32, x: i32, y: i32) -> bool {
    if width == 0 || height == 0 || x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return false;
    }
    notch_contains(width, height, i64::from(x) * 8 + 4, i64::from(y) * 8 + 4)
}

/// Pure 4x4-sampled capsule silhouette matching `draw_capsule`.
/// Used by layout and rasterization tests; input acceptance is handled by
/// `WM_NCHITTEST`, which treats the entire layered window as client.
pub fn in_rounded_capsule(width: u32, height: u32, x: i32, y: i32) -> bool {
    if width == 0 || height == 0 || x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return false;
    }
    let radius = i64::from(width.min(height)) * 4;
    let px = i64::from(x) * 8 + 4;
    let py = i64::from(y) * 8 + 4;
    let dx = px - px.clamp(radius, i64::from(width) * 8 - radius);
    let dy = py - py.clamp(radius, i64::from(height) * 8 - radius);
    dx * dx + dy * dy <= radius * radius
}

fn blend(pixels: &mut [u32], index: usize, covered: u32, gray: u32) {
    if covered == 0 {
        return;
    }
    let alpha = (covered * 255 + 8) / 16;
    let old = pixels[index];
    let old_alpha = old >> 24;
    let old_gray = old & 255;
    let new_alpha = alpha + (old_alpha * (255 - alpha) + 127) / 255;
    let color = (gray * alpha + old_gray * (255 - alpha) + 127) / 255;
    pixels[index] = (new_alpha << 24) | (color << 16) | (color << 8) | color;
}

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
            blend(
                pixels,
                ((top + y) * stride + left + x) as usize,
                covered,
                gray,
            );
        }
    }
}

/// Top-snapped notch silhouette, sharing the capsule's 4x4 coverage and black body.
fn draw_notch(pixels: &mut [u32], stride: u32, width: u32, height: u32, gray: u32) {
    let flare = notch_flare(width, height) * 8;
    let w = i64::from(width) * 8;
    for y in 0..height {
        for x in 0..width {
            let px0 = i64::from(x) * 8;
            let py0 = i64::from(y) * 8;
            let covered = if px0 >= flare && px0 + 8 <= w - flare {
                16
            } else {
                let mut covered = 0u32;
                for sy in [1, 3, 5, 7] {
                    for sx in [1, 3, 5, 7] {
                        if notch_contains(width, height, px0 + sx, py0 + sy) {
                            covered += 1;
                        }
                    }
                }
                covered
            };
            blend(pixels, (y * stride + x) as usize, covered, gray);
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
            let empty = l
                .rasterize(Some(Bar::volume(
                    VolumeLevel::from_scalar(0.0, false).unwrap(),
                )))
                .unwrap();
            let half = l
                .rasterize(Some(Bar::volume(
                    VolumeLevel::from_scalar(0.5, false).unwrap(),
                )))
                .unwrap();
            let full = l
                .rasterize(Some(Bar::volume(
                    VolumeLevel::from_scalar(1.0, false).unwrap(),
                )))
                .unwrap();
            let mute = l
                .rasterize(Some(Bar::volume(
                    VolumeLevel::from_scalar(1.0, true).unwrap(),
                )))
                .unwrap();
            let cutoff = (l.width * l.idle_height) as usize;
            for pixels in [&empty, &half, &full, &mute] {
                for (i, &p) in pixels[..cutoff].iter().enumerate() {
                    if p & 0x00ff_ffff != 0 {
                        let y = i as u32 / l.width;
                        let x = i as u32 % l.width;
                        panic!(
                            "offending y={} x={} idle={} h={} p={:#x}",
                            y, x, l.idle_height, l.height, p
                        );
                    }
                }
                assert!(pixels[cutoff..].iter().any(|&p| p & 0x00ff_ffff != 0));
            }
            assert_eq!(empty, mute);
            let bright = |pixels: &[u32]| pixels.iter().filter(|&&p| (p & 255) > 100).count();
            let empty_bright = bright(&empty);
            assert!(bright(&half) > empty_bright);
            assert!(bright(&full) > bright(&half));
        }
    }

    #[test]
    fn media_control_rects_are_padded_rounded_and_hit_testable() {
        for dpi in [96, 144, 192] {
            let a = Activity {
                music: true,
                controls: true,
                ..Activity::default()
            };
            let l = Layout::for_activity(0, 0, 1920, 1080, dpi, &a).unwrap();
            let rects = l.media_control_rects().unwrap();
            let pad = (l.height / 4).max(2);
            assert_eq!(rects.len(), 3);
            for (i, (x, y, w, h)) in rects.into_iter().enumerate() {
                assert_eq!(w, h);
                assert!((8..=24).contains(&w));
                assert!(x >= pad as i32 && (x + w as i32) <= l.width as i32 - pad as i32);
                assert!(y >= l.idle_height as i32 && (y + h as i32) <= l.height as i32);
                assert_eq!(
                    l.media_control_at(x + w as i32 / 2, y + h as i32 / 2),
                    Some(i)
                );
            }
            assert_eq!(rects[0].1, rects[1].1);
            assert_eq!(rects[1].1, rects[2].1);
            assert!(rects[0].0 < rects[1].0 && rects[1].0 < rects[2].0);
            assert_eq!(l.media_control_at(0, 0), None);
        }
    }

    #[test]
    fn draw_media_controls_keeps_rounded_corners_and_black_center() {
        let a = Activity {
            music: true,
            controls: true,
            ..Activity::default()
        };
        let l = Layout::for_activity(0, 0, 1920, 1080, 96, &a).unwrap();
        let p = a.render(l, 0).unwrap();
        let left = (l.width - l.idle_width) / 2;
        for y in 0..l.idle_height {
            for x in left..left + l.idle_width {
                assert_eq!(p[(y * l.width + x) as usize] & 0x00ff_ffff, 0);
            }
        }
        assert_eq!(p[0], 0);
        assert!(p.contains(&0xffd8_d8d8));
        assert!(p.contains(&0xff1c_1c1c));
        for (x, y, _, _) in l.media_control_rects().unwrap() {
            let corner = p[((y as u32) * l.width + x as u32) as usize];
            assert_ne!(corner, 0xff1c_1c1c);
            assert_ne!(corner, 0xffd8_d8d8);
        }
    }

    #[test]
    fn bar_hit_test_and_icons_leave_center_black() {
        let l = Layout::for_monitor(0, 0, 1920, 1080, 96, true).unwrap();
        let (bx, by, bw, _bh) = l.bar_rect().unwrap();
        let (bx, by, bw) = (bx as i32, by as i32, bw as i32);
        assert_eq!(l.bar_percent_at(bx, by), Some(0));
        assert_eq!(l.bar_percent_at(bx + bw - 1, by), Some(99));
        assert_eq!(l.bar_percent_at(bx - 1, by), None);
        assert_eq!(l.bar_percent_at(bx + bw, by), None);
        assert_eq!(l.bar_percent_at(bx, l.idle_height as i32 - 1), None);
        assert_eq!(l.bar_percent_for_drag(bx - 100), Some(0));
        assert_eq!(l.bar_percent_for_drag(bx + bw + 100), Some(100));
        assert!(l.in_lower_strip(bx - 4, by));
        assert!(!l.in_lower_strip(bx, l.idle_height as i32 - 1));
        assert!(l.in_capsule(l.width as i32 / 2, l.idle_height as i32 / 2));
        assert!(l.in_capsule(1, l.idle_height as i32 / 2));
        assert!(!l.in_capsule(0, 0));
        assert!(!l.in_capsule(0, l.height as i32 - 1));
        assert!(!in_rounded_capsule(0, 0, 0, 0));
        let volume = l
            .rasterize(Some(Bar::volume(VolumeLevel {
                percent: 50,
                muted: false,
            })))
            .unwrap();
        let brightness = l.rasterize(Some(Bar::brightness(50))).unwrap();
        let mute = l
            .rasterize(Some(Bar::volume(VolumeLevel {
                percent: 50,
                muted: true,
            })))
            .unwrap();
        let cutoff = (l.width * l.idle_height) as usize;
        for pixels in [&volume, &brightness, &mute] {
            assert!(pixels[..cutoff].iter().all(|&p| p & 0x00ff_ffff == 0));
        }
        assert_ne!(volume, brightness);
        assert_ne!(volume, mute);
    }

    #[test]
    fn notch_snaps_to_top_and_matches_island_dimensions() {
        for (dpi, flare) in [(96, 8), (120, 10), (144, 12), (192, 16)] {
            let island =
                Layout::for_monitor_shape(0, 0, 1920, 1080, dpi, false, Shape::Island).unwrap();
            let notch =
                Layout::for_monitor_shape(0, 0, 1920, 1080, dpi, false, Shape::Notch).unwrap();
            assert_eq!(
                (notch.x, notch.width, notch.height),
                (island.x, island.width, island.height)
            );
            assert_eq!(notch.y, 0);
            assert_eq!(
                island.y,
                ((dpi * TOP_GAP_DIP + BASE_DPI / 2) / BASE_DPI) as i32
            );
            assert_eq!(notch_flare(notch.width, notch.height), flare);
            let notch_expanded =
                Layout::for_monitor_shape(0, 0, 1920, 1080, dpi, true, Shape::Notch).unwrap();
            let island_expanded =
                Layout::for_monitor_shape(0, 0, 1920, 1080, dpi, true, Shape::Island).unwrap();
            assert_eq!(notch_expanded.y, 0);
            assert_eq!(
                (notch_expanded.width, notch_expanded.height),
                (island_expanded.width, island_expanded.height)
            );
        }
    }

    #[test]
    fn notch_silhouette_has_square_top_and_concave_bottom_flare() {
        for (width, height) in [(184, 24), (276, 36), (368, 48), (5, 4)] {
            let flare = notch_flare(width, height) as i32;
            let pixels = Layout {
                x: 0,
                y: 0,
                width,
                height,
                idle_height: height,
                idle_width: width,
                shape: Shape::Notch,
            }
            .rasterize(None)
            .unwrap();
            for y in 0..height as i32 {
                for x in 0..width as i32 {
                    let alpha = pixels[(y as u32 * width + x as u32) as usize] >> 24;
                    let inside = in_notch(width, height, x, y);
                    assert_eq!(inside, in_notch(width, height, width as i32 - 1 - x, y));
                    let mirrored = (width as i32 - 1 - x) as u32;
                    assert_eq!(alpha, pixels[(y as u32 * width + mirrored) as usize] >> 24);
                    if x >= flare && x < width as i32 - flare && y < height as i32 - flare {
                        assert_eq!(alpha, 255);
                        assert!(inside);
                    }
                    if x < flare - 1 && y < height as i32 - flare {
                        assert_eq!(alpha, 0);
                        assert!(!inside);
                    }
                }
            }
            // Flat, square top edge; transparent top corners outside the flare.
            for x in flare..width as i32 - flare {
                assert!(in_notch(width, height, x, 0));
            }
            assert!(!in_notch(width, height, 0, 0));
            assert!(!in_notch(width, height, width as i32 - 1, 0));
            // Vertical sides above the fillet, pure black body, antialiased edges.
            assert!(in_notch(width, height, flare, (height as i32 - flare) / 2));
            assert!(!in_notch(
                width,
                height,
                flare - 1,
                (height as i32 - flare) / 2
            ));
            assert_eq!(
                pixels[height as usize / 2 * width as usize + width as usize / 2],
                0xff00_0000
            );
            assert!(pixels.iter().any(|&p| p > 0 && p < 0xff00_0000));
            assert!(pixels.iter().all(|&p| p & 0x00ff_ffff == 0));
            // Bottom concave fillets flare outward compared with the upper sides.
            assert!(!in_notch(width, height, 0, height as i32 - flare));
            let bottom_inside = (0..flare)
                .filter(|&x| in_notch(width, height, x, height as i32 - 1))
                .count();
            let upper_inside = (0..flare)
                .filter(|&x| in_notch(width, height, x, (height as i32 - flare) / 2))
                .count();
            assert!(bottom_inside >= upper_inside);
            if flare >= 4 {
                assert!(bottom_inside > upper_inside);
            }
        }
        assert!(!in_notch(0, 0, 0, 0));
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
                shape: Shape::Island,
            }
            .rasterize(None)
            .is_none());
        }
    }
}
