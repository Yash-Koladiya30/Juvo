use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::{PlatformResult, Rect, WindowId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DisplayId(pub u32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: DisplayId,
    /// Bounds in logical points.
    pub bounds: Rect,
    /// Physical pixels per logical point.
    pub scale: f64,
    pub primary: bool,
}

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CaptureTarget {
    Display(DisplayId),
    /// A single window (used by Private Window mode).
    Window(WindowId),
}

/// One captured image. Lives in memory only: never written to disk or logged.
#[derive(Clone)]
pub struct Frame {
    pub target: CaptureTarget,
    /// Width and height in physical pixels.
    pub width: u32,
    pub height: u32,
    /// Area covered, in logical desktop coordinates.
    pub bounds: Rect,
    /// Tightly packed BGRA8 pixels, `width * height * 4` bytes.
    pub pixels: Arc<[u8]>,
    pub captured_at: Instant,
}

impl Frame {
    /// Number of bytes a frame of this size must have.
    pub fn expected_len(width: u32, height: u32) -> usize {
        width as usize * height as usize * 4
    }

    pub fn is_well_formed(&self) -> bool {
        self.pixels.len() == Self::expected_len(self.width, self.height)
    }
}

// Pixels are deliberately left out so a stray `{:?}` never dumps screen content.
impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("target", &self.target)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bounds", &self.bounds)
            .finish_non_exhaustive()
    }
}

/// Screen capture. Change detection lives in `eyes`, not here.
pub trait ScreenSource: Send + Sync {
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>>;
    /// Captures one frame. Juvo's own overlays must be excluded.
    fn capture(&self, target: CaptureTarget) -> PlatformResult<Frame>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, len: usize) -> Frame {
        Frame {
            target: CaptureTarget::Display(DisplayId(1)),
            width: w,
            height: h,
            bounds: Rect::new(0.0, 0.0, w as f64, h as f64),
            pixels: vec![0u8; len].into(),
            captured_at: Instant::now(),
        }
    }

    #[test]
    fn well_formed_checks_length() {
        assert!(frame(2, 3, 24).is_well_formed());
        assert!(!frame(2, 3, 23).is_well_formed());
    }

    #[test]
    fn debug_never_prints_pixels() {
        let dbg = format!("{:?}", frame(1, 1, 4));
        assert!(!dbg.contains("pixels"));
        assert!(dbg.contains("width"));
    }
}
