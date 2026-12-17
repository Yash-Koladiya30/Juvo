//! What Juvo sees: changed-frame screen capture and (from M1) the
//! accessibility tree as numbered elements.
//!
//! Frames stay in memory only. Nothing here logs or stores screen content.

mod change;
mod elements;
mod image;
mod mask;

pub use change::{ChangeDetector, ChangeResult, FrameWatcher};
pub use elements::{ElementList, ListOptions, NumberedElement};
pub use image::frame_to_image;
pub use mask::{mask_secure_fields, HoldReason, Masked};
