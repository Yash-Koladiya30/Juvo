//! Cheap change detection between frames, so unchanged frames are skipped.
//!
//! Each frame is reduced to a coarse grid of average-luminance cells using a
//! sparse sample of pixels. Two frames differ when any cell's average moves
//! by more than a tolerance. Cost is a few tens of thousands of pixel reads
//! per frame regardless of resolution.

use crate::platform::{CaptureTarget, Frame, PlatformResult, Rect, ScreenSource};

const GRID_COLS: u32 = 32;
const GRID_ROWS: u32 = 18;
/// Average luminance change (0–255) a cell must exceed to count as changed.
const TOLERANCE: u8 = 3;
/// Roughly how many pixels to sample per cell along each axis.
const SAMPLES_PER_CELL_AXIS: u32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Signature {
    width: u32,
    height: u32,
    cells: Vec<u8>,
}

/// Outcome of comparing a frame with the previous one.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeResult {
    pub changed: bool,
    /// Bounding box of changed cells in logical desktop coordinates.
    /// The whole frame for the first frame or a size change.
    pub region: Option<Rect>,
    /// Fraction of grid cells that changed, 0.0–1.0.
    pub changed_fraction: f32,
}

/// Remembers the last frame's signature and reports whether the next differs.
#[derive(Debug, Default)]
pub struct ChangeDetector {
    last: Option<Signature>,
}

impl ChangeDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the last frame, so the next one counts as changed.
    pub fn reset(&mut self) {
        self.last = None;
    }

    pub fn observe(&mut self, frame: &Frame) -> ChangeResult {
        let sig = signature(frame);
        let result = match &self.last {
            Some(prev) if prev.width == sig.width && prev.height == sig.height => {
                compare(prev, &sig, frame.bounds)
            }
            _ => ChangeResult {
                changed: true,
                region: Some(frame.bounds),
                changed_fraction: 1.0,
            },
        };
        self.last = Some(sig);
        result
    }
}

fn signature(frame: &Frame) -> Signature {
    let (w, h) = (frame.width, frame.height);
    let mut cells = vec![0u8; (GRID_COLS * GRID_ROWS) as usize];
    if w == 0 || h == 0 || !frame.is_well_formed() {
        return Signature {
            width: w,
            height: h,
            cells,
        };
    }
    let px = &frame.pixels;
    for row in 0..GRID_ROWS {
        let (y0, y1) = (
            row * h / GRID_ROWS,
            ((row + 1) * h / GRID_ROWS).max(row * h / GRID_ROWS + 1),
        );
        let ystep = ((y1 - y0) / SAMPLES_PER_CELL_AXIS).max(1);
        for col in 0..GRID_COLS {
            let (x0, x1) = (
                col * w / GRID_COLS,
                ((col + 1) * w / GRID_COLS).max(col * w / GRID_COLS + 1),
            );
            let xstep = ((x1 - x0) / SAMPLES_PER_CELL_AXIS).max(1);
            let (mut sum, mut n) = (0u64, 0u64);
            let mut y = y0;
            while y < y1.min(h) {
                let mut x = x0;
                while x < x1.min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    // BGRA → integer Rec. 601 luma.
                    let (b, g, r) = (px[i] as u64, px[i + 1] as u64, px[i + 2] as u64);
                    sum += (299 * r + 587 * g + 114 * b) / 1000;
                    n += 1;
                    x += xstep;
                }
                y += ystep;
            }
            cells[(row * GRID_COLS + col) as usize] = (sum / n.max(1)) as u8;
        }
    }
    Signature {
        width: w,
        height: h,
        cells,
    }
}

fn compare(prev: &Signature, next: &Signature, bounds: Rect) -> ChangeResult {
    let (mut min_c, mut min_r, mut max_c, mut max_r) = (u32::MAX, u32::MAX, 0, 0);
    let mut count = 0u32;
    for row in 0..GRID_ROWS {
        for col in 0..GRID_COLS {
            let i = (row * GRID_COLS + col) as usize;
            if prev.cells[i].abs_diff(next.cells[i]) > TOLERANCE {
                count += 1;
                min_c = min_c.min(col);
                min_r = min_r.min(row);
                max_c = max_c.max(col);
                max_r = max_r.max(row);
            }
        }
    }
    if count == 0 {
        return ChangeResult {
            changed: false,
            region: None,
            changed_fraction: 0.0,
        };
    }
    let cw = bounds.width / GRID_COLS as f64;
    let ch = bounds.height / GRID_ROWS as f64;
    let region = Rect::new(
        bounds.x + min_c as f64 * cw,
        bounds.y + min_r as f64 * ch,
        (max_c - min_c + 1) as f64 * cw,
        (max_r - min_r + 1) as f64 * ch,
    );
    ChangeResult {
        changed: true,
        region: Some(region),
        changed_fraction: count as f32 / (GRID_COLS * GRID_ROWS) as f32,
    }
}

/// Captures a target and hands back only frames that changed.
pub struct FrameWatcher<'a> {
    source: &'a dyn ScreenSource,
    target: CaptureTarget,
    detector: ChangeDetector,
    /// Hand over an unchanged frame anyway after this long (keeps the
    /// planner's view fresh, e.g. for slow animations).
    heartbeat: Option<std::time::Duration>,
    last_sent: Option<std::time::Instant>,
}

impl<'a> FrameWatcher<'a> {
    pub fn new(source: &'a dyn ScreenSource, target: CaptureTarget) -> Self {
        Self {
            source,
            target,
            detector: ChangeDetector::new(),
            heartbeat: None,
            last_sent: None,
        }
    }

    pub fn with_heartbeat(mut self, every: std::time::Duration) -> Self {
        self.heartbeat = Some(every);
        self
    }

    /// Captures now. Returns the frame if it differs from the last one seen,
    /// or if the heartbeat interval passed since the last frame handed over.
    pub fn poll(&mut self) -> PlatformResult<Option<(Frame, ChangeResult)>> {
        let frame = self.source.capture(self.target)?;
        let change = self.detector.observe(&frame);
        let due = match (self.heartbeat, self.last_sent) {
            (Some(every), Some(t)) => t.elapsed() >= every,
            _ => false,
        };
        if change.changed || due {
            self.last_sent = Some(std::time::Instant::now());
            Ok(Some((frame, change)))
        } else {
            Ok(None)
        }
    }

    /// Captures now and always returns the frame (e.g. for verification),
    /// still updating change tracking.
    pub fn capture_fresh(&mut self) -> PlatformResult<(Frame, ChangeResult)> {
        let frame = self.source.capture(self.target)?;
        let change = self.detector.observe(&frame);
        Ok((frame, change))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::{el, window, FakePlatform, FakeScreen};
    use crate::platform::{DisplayId, Role};
    use std::time::Instant;

    fn solid(w: u32, h: u32, bgra: [u8; 4]) -> Vec<u8> {
        bgra.repeat((w * h) as usize)
    }

    fn frame(w: u32, h: u32, pixels: Vec<u8>) -> Frame {
        Frame {
            target: CaptureTarget::Display(DisplayId(1)),
            width: w,
            height: h,
            bounds: Rect::new(0.0, 0.0, w as f64, h as f64),
            pixels: pixels.into(),
            captured_at: Instant::now(),
        }
    }

    fn paint(px: &mut [u8], w: u32, r: Rect, bgra: [u8; 4]) {
        for y in r.y as u32..(r.y + r.height) as u32 {
            for x in r.x as u32..(r.x + r.width) as u32 {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&bgra);
            }
        }
    }

    #[test]
    fn first_frame_is_changed() {
        let mut d = ChangeDetector::new();
        let r = d.observe(&frame(64, 36, solid(64, 36, [0, 0, 0, 255])));
        assert!(r.changed);
        assert_eq!(r.changed_fraction, 1.0);
    }

    #[test]
    fn identical_frame_is_unchanged() {
        let mut d = ChangeDetector::new();
        let px = solid(320, 180, [40, 40, 40, 255]);
        d.observe(&frame(320, 180, px.clone()));
        let r = d.observe(&frame(320, 180, px));
        assert!(!r.changed);
        assert_eq!(r.region, None);
    }

    #[test]
    fn tiny_noise_is_ignored() {
        let mut d = ChangeDetector::new();
        d.observe(&frame(320, 180, solid(320, 180, [100, 100, 100, 255])));
        let r = d.observe(&frame(320, 180, solid(320, 180, [102, 101, 102, 255])));
        assert!(!r.changed);
    }

    #[test]
    fn local_change_reports_region() {
        let (w, h) = (320u32, 180u32);
        let mut d = ChangeDetector::new();
        let base = solid(w, h, [0, 0, 0, 255]);
        d.observe(&frame(w, h, base.clone()));
        let mut px = base;
        // A white box in the top-left grid cells (cells are 10×10 px here).
        paint(
            &mut px,
            w,
            Rect::new(0.0, 0.0, 30.0, 20.0),
            [255, 255, 255, 255],
        );
        let r = d.observe(&frame(w, h, px));
        assert!(r.changed);
        assert_eq!(r.region, Some(Rect::new(0.0, 0.0, 30.0, 20.0)));
        assert!(r.changed_fraction < 0.02);
    }

    #[test]
    fn size_change_counts_as_full_change() {
        let mut d = ChangeDetector::new();
        d.observe(&frame(64, 36, solid(64, 36, [0, 0, 0, 255])));
        let r = d.observe(&frame(128, 72, solid(128, 72, [0, 0, 0, 255])));
        assert!(r.changed);
        assert_eq!(r.changed_fraction, 1.0);
    }

    #[test]
    fn malformed_and_empty_frames_do_not_panic() {
        let mut d = ChangeDetector::new();
        d.observe(&frame(0, 0, vec![]));
        d.observe(&frame(10, 10, vec![0; 7]));
        d.reset();
        assert!(d.observe(&frame(1, 1, vec![0; 4])).changed);
    }

    #[test]
    fn watcher_skips_unchanged_frames() {
        let p = FakePlatform::new();
        let w = window(1, "app", "A", Rect::new(0.0, 0.0, 64.0, 36.0));
        let tree = el(1, Role::Window, "A");
        p.add_screen(
            "a",
            FakeScreen {
                tree: tree.clone(),
                windows: vec![w.clone()],
                fill: [0, 0, 0, 255],
            },
        );
        p.add_screen(
            "b",
            FakeScreen {
                tree,
                windows: vec![w],
                fill: [255, 255, 255, 255],
            },
        );
        let mut watcher =
            FrameWatcher::new(&p, CaptureTarget::Window(crate::platform::WindowId(1)));
        assert!(watcher.poll().unwrap().is_some());
        assert!(watcher.poll().unwrap().is_none());
        p.set_screen("b");
        assert!(watcher.poll().unwrap().is_some());
        let (_, change) = watcher.capture_fresh().unwrap();
        assert!(!change.changed);
        assert_eq!(p.capture_count(), 4);
    }

    #[test]
    fn heartbeat_sends_unchanged_frames_after_interval() {
        let p = FakePlatform::new();
        let w = window(1, "app", "A", Rect::new(0.0, 0.0, 64.0, 36.0));
        p.add_screen(
            "a",
            FakeScreen {
                tree: el(1, Role::Window, "A"),
                windows: vec![w],
                fill: [0, 0, 0, 255],
            },
        );
        let mut watcher =
            FrameWatcher::new(&p, CaptureTarget::Window(crate::platform::WindowId(1)))
                .with_heartbeat(std::time::Duration::from_millis(30));
        assert!(watcher.poll().unwrap().is_some());
        assert!(watcher.poll().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(40));
        let (_, change) = watcher.poll().unwrap().expect("heartbeat frame");
        assert!(!change.changed);
    }
}
