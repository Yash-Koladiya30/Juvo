//! What Juvo sees: changed-frame screen capture and (from M1) the
//! accessibility tree as numbered elements.
//!
//! Frames stay in memory only. Nothing here logs or stores screen content.

mod change;
mod elements;

pub use change::{ChangeDetector, ChangeResult, FrameWatcher};
pub use elements::{ElementList, ListOptions, NumberedElement};
