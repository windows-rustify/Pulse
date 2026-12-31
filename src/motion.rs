//! Time-based, bounded spring for the pill's logical dimensions. The caller
//! schedules frames only while a transition is active. Retargeting preserves
//! both the sampled position and velocity; the two axes are independent.
use crate::{Activity, Layout, HEIGHT_DIP, MAX_ANIM_HEIGHT_DIP, MAX_ANIM_WIDTH_DIP, WIDTH_DIP};
use std::time::{Duration, Instant};

pub const RESIZE_FRAME_MS: u64 = 16;
pub const RESIZE_DURATION_MS: u64 = 320;

#[derive(Clone, Copy, Debug)]
struct Axis {
    value: f64,
    velocity: f64,
    target: f64,
    min: f64,
    max: f64,
}

impl Axis {
    fn new(value: u32, min: u32, max: u32) -> Self {
        Self {
            value: f64::from(value),
            velocity: 0.0,
            target: f64::from(value),
            min: f64::from(min),
            max: f64::from(max),
        }
    }

    fn sample(self, seconds: f64) -> (f64, f64) {
        let offset = self.value - self.target;
        let (position, velocity) = if self.target == self.min {
            // Critically damped at the resting size: never bounce into the
            // reserved black region. Close quickly but settle softly.
            let decay = 28.0;
            let b = self.velocity + decay * offset;
            let envelope = (-decay * seconds).exp();
            let wave = offset + b * seconds;
            (self.target + envelope * wave, envelope * (b - decay * wave))
        } else {
            // Lightly underdamped: ~4% first overshoot from rest, with a
            // fast decay. Preserve velocity during an interrupted transition.
            let decay = 24.0;
            let frequency = 24.0;
            let b = (self.velocity + decay * offset) / frequency;
            let (sin, cos) = (frequency * seconds).sin_cos();
            let envelope = (-decay * seconds).exp();
            let wave = offset * cos + b * sin;
            (
                self.target + envelope * wave,
                envelope * (frequency * (-offset * sin + b * cos) - decay * wave),
            )
        };
        let bounded = position.clamp(self.min, self.max);
        let velocity =
            if (bounded == self.min && velocity < 0.0) || (bounded == self.max && velocity > 0.0) {
                0.0
            } else {
                velocity
            };
        (bounded, velocity)
    }
}

#[derive(Debug)]
pub struct ResizeMotion {
    x: Axis,
    y: Axis,
    start: Instant,
    moving: bool,
}

impl ResizeMotion {
    pub fn new(dimensions: (u32, u32), now: Instant) -> Self {
        Self {
            x: Axis::new(dimensions.0, WIDTH_DIP, MAX_ANIM_WIDTH_DIP),
            y: Axis::new(dimensions.1, HEIGHT_DIP, MAX_ANIM_HEIGHT_DIP),
            start: now,
            moving: false,
        }
    }

    pub fn active(&self, now: Instant) -> bool {
        self.moving
            && now.saturating_duration_since(self.start) < Duration::from_millis(RESIZE_DURATION_MS)
    }

    fn sample(&self, now: Instant) -> ((f64, f64), (f64, f64)) {
        if !self.active(now) {
            return ((self.x.target, 0.0), (self.y.target, 0.0));
        }
        let seconds = now.saturating_duration_since(self.start).as_secs_f64();
        (self.x.sample(seconds), self.y.sample(seconds))
    }

    pub fn dimensions(&self, now: Instant) -> (f64, f64) {
        let ((width, _), (height, _)) = self.sample(now);
        (width, height)
    }

    /// Retarget from the *current* spring sample, never from an old preset.
    /// Identical dimensions (e.g. repeated volume events) do not restart it.
    pub fn retarget(&mut self, dimensions: (u32, u32), now: Instant) -> bool {
        let target = (f64::from(dimensions.0), f64::from(dimensions.1));
        if target == (self.x.target, self.y.target) {
            return false;
        }
        let ((width, vx), (height, vy)) = self.sample(now);
        self.x.value = width;
        self.x.velocity = vx;
        self.x.target = target.0;
        self.y.value = height;
        self.y.velocity = vy;
        self.y.target = target.1;
        self.start = now;
        self.moving = true;
        true
    }
}

/// Short content crossfade, separate from the spring. Keep a bounded weighted
/// snapshot when a new event interrupts a fade, so rapid activity changes
/// start from the visible mix instead of replacing outgoing artwork abruptly.
const CONTENT_MS: u64 = 120;
const MAX_OUTGOING: usize = 3;

pub struct ContentMotion {
    target: Activity,
    outgoing: Vec<(Activity, f64)>,
    start: Instant,
}

impl ContentMotion {
    pub fn new(target: Activity, now: Instant) -> Self {
        Self {
            target,
            outgoing: Vec::new(),
            start: now,
        }
    }

    pub fn active(&self, now: Instant) -> bool {
        !self.outgoing.is_empty()
            && now.saturating_duration_since(self.start) < Duration::from_millis(CONTENT_MS)
    }

    fn progress(&self, now: Instant) -> f64 {
        if !self.active(now) {
            return 1.0;
        }
        let t = (now.saturating_duration_since(self.start).as_secs_f64() * 1000.0
            / CONTENT_MS as f64)
            .clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    pub fn retarget(&mut self, target: &Activity, now: Instant) {
        if &self.target == target {
            return;
        }
        let progress = self.progress(now);
        for (_, weight) in &mut self.outgoing {
            *weight *= 1.0 - progress;
        }
        if let Some(index) = self
            .outgoing
            .iter()
            .position(|(activity, _)| activity == &self.target)
        {
            self.outgoing[index].1 += progress;
        } else {
            self.outgoing.push((self.target.clone(), progress));
        }
        self.outgoing.retain(|(_, weight)| *weight >= 1.0 / 255.0);
        self.outgoing.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.outgoing.truncate(MAX_OUTGOING);
        let sum: f64 = self.outgoing.iter().map(|(_, weight)| *weight).sum();
        for (_, weight) in &mut self.outgoing {
            *weight /= sum;
        }
        self.target = target.clone();
        self.start = now;
    }

    pub fn render(&mut self, layout: Layout, frame: u8, now: Instant) -> Option<Vec<u32>> {
        if !self.active(now) {
            self.outgoing.clear();
            return self.target.render(layout, frame);
        }
        let progress = self.progress(now);
        let mut pixels = self.target.render(layout, frame)?;
        let mut total = progress;
        for (activity, weight) in &self.outgoing {
            let weight = weight * (1.0 - progress);
            if weight <= 0.0 {
                continue;
            }
            total += weight;
            let mix = (weight / total * 255.0).round() as u32;
            let other = activity.render(layout, frame)?;
            for (a, b) in pixels.iter_mut().zip(other) {
                *a = blend(*a, b, mix);
            }
        }
        Some(pixels)
    }
}

fn blend(a: u32, b: u32, mix: u32) -> u32 {
    // All channels are premultiplied; weighted sums preserve that invariant.
    let channel = |shift: u32| {
        ((((a >> shift) & 255) * (255 - mix) + ((b >> shift) & 255) * mix + 127) / 255) << shift
    };
    channel(0) | channel(8) | channel(16) | channel(24)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LockKey, Popup, Privacy};

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn elastic_expansion_and_exact_rest() {
        let start = Instant::now();
        let mut motion = ResizeMotion::new((184, 24), start);
        assert!(!motion.active(start));
        assert!(motion.retarget((276, 36), start));
        assert_eq!(motion.dimensions(start), (184.0, 24.0));
        let early = motion.dimensions(at(start, 48));
        assert!(early.0 > 184.0 && early.0 < 276.0);
        assert!(early.1 > 24.0 && early.1 < 36.0);
        let overshoot = motion.dimensions(at(start, 131));
        assert!(overshoot.0 > 276.0 && overshoot.0 < 282.0);
        assert!(overshoot.1 > 36.0 && overshoot.1 < 37.0);
        assert_eq!(motion.dimensions(at(start, 320)), (276.0, 36.0));
        assert!(!motion.active(at(start, 320)));
        let close = at(start, 500);
        assert!(motion.retarget((184, 24), close));
        for ms in 0..=320 {
            let size = motion.dimensions(at(close, ms));
            assert!(size.0 >= 184.0 && size.1 >= 24.0);
        }
        assert_eq!(motion.dimensions(at(close, 320)), (184.0, 24.0));
    }

    #[test]
    fn interruption_preserves_position_and_velocity_and_no_restart() {
        let start = Instant::now();
        let mut motion = ResizeMotion::new((184, 24), start);
        motion.retarget((332, 44), start);
        let next = at(start, 48);
        let before = motion.sample(next);
        assert!(motion.retarget((240, 24), next));
        let after = motion.sample(next);
        for (a, b) in [
            (before.0 .0, after.0 .0),
            (before.0 .1, after.0 .1),
            (before.1 .0, after.1 .0),
            (before.1 .1, after.1 .1),
        ] {
            assert!((a - b).abs() < 0.000_001);
        }
        assert!(!motion.retarget((240, 24), at(start, 80)));
        assert_eq!(motion.dimensions(at(next, 320)), (240.0, 24.0));
    }

    #[test]
    fn content_fades_and_releases_outgoing_artwork() {
        let start = Instant::now();
        let idle = Activity::default();
        let expanded = Activity {
            popup: Some(Popup::Brightness(80)),
            ..Activity::default()
        };
        let layout = Layout::for_activity(0, 0, 1920, 1080, 96, &expanded).unwrap();
        let mut content = ContentMotion::new(idle.clone(), start);
        content.retarget(&expanded, start);
        assert_eq!(content.render(layout, 0, start), idle.render(layout, 0));
        let halfway = content.render(layout, 0, at(start, 60)).unwrap();
        assert_ne!(halfway, idle.render(layout, 0).unwrap());
        assert_ne!(halfway, expanded.render(layout, 0).unwrap());
        content.retarget(&idle, at(start, 60));
        let interrupted = content.render(layout, 0, at(start, 60)).unwrap();
        for (a, b) in halfway.iter().zip(interrupted) {
            assert!((i32::from((*a & 255) as u8) - i32::from((b & 255) as u8)).abs() <= 1);
        }
        assert_eq!(
            content.render(layout, 0, at(start, 180)),
            idle.render(layout, 0)
        );
        assert!(!content.active(at(start, 180)));
        assert!(content.outgoing.is_empty());
    }

    #[test]
    fn all_activity_pairs_keep_anchor_and_black_region_every_frame() {
        let start = Instant::now();
        let states = [
            Activity::default(),
            Activity {
                popup: Some(Popup::Brightness(50)),
                ..Activity::default()
            },
            Activity {
                popup: Some(Popup::Lock(LockKey::Caps, true)),
                ..Activity::default()
            },
            Activity {
                music: true,
                ..Activity::default()
            },
            Activity {
                privacy: Privacy {
                    camera: true,
                    mic: true,
                },
                ..Activity::default()
            },
            Activity {
                music: true,
                privacy: Privacy {
                    camera: true,
                    mic: true,
                },
                popup: Some(Popup::Lock(LockKey::Num, false)),
                ..Activity::default()
            },
        ];
        for dpi in [96, 120, 144, 192, 768] {
            let idle = Layout::for_activity(-1920, -100, 0, 980, dpi, &states[0]).unwrap();
            for from in &states {
                for to in &states {
                    let mut motion = ResizeMotion::new(from.dimensions(), start);
                    motion.retarget(to.dimensions(), start);
                    for ms in (0..=320).step_by(16) {
                        let size = motion.dimensions(at(start, ms));
                        let layout = Layout::for_motion(
                            -1920,
                            -100,
                            0,
                            980,
                            dpi,
                            size,
                            crate::Shape::Island,
                        )
                        .unwrap();
                        assert_eq!(layout.y, idle.y);
                        assert!((2 * layout.x + layout.width as i32 + 1920).abs() <= 1);
                        assert!(layout.width >= idle.width && layout.height >= idle.height);
                        if from.dimensions().1 == HEIGHT_DIP && to.dimensions().1 == HEIGHT_DIP {
                            assert_eq!(layout.height, idle.height);
                        }
                        if dpi == 96 {
                            let pixels = to.render(layout, 0).unwrap();
                            let left = (layout.width - layout.idle_width) / 2;
                            for y in 0..layout.idle_height {
                                for x in left..left + layout.idle_width {
                                    assert_eq!(
                                        pixels[(y * layout.width + x) as usize] & 0x00ff_ffff,
                                        0
                                    );
                                }
                            }
                        }
                    }
                    assert_eq!(
                        motion.dimensions(at(start, 320)),
                        (f64::from(to.dimensions().0), f64::from(to.dimensions().1))
                    );
                }
            }
        }
    }
}
