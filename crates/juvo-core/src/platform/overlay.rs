use serde::{Deserialize, Serialize};

use super::PlatformResult;
use super::{Point, Rect};

/// One thing to draw on the click-through overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayItem {
    /// Focus Halo around a target element.
    Halo { rect: Rect },
    /// Teach mode arrow.
    Arrow { from: Point, to: Point },
    /// Numbered Teach mode badge.
    Badge { at: Point, label: String },
    /// Short Teach mode caption.
    Caption { at: Point, text: String },
}

/// Everything the overlay should show right now. An empty scene clears it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OverlayScene {
    pub items: Vec<OverlayItem>,
}

/// Transparent, click-through, topmost overlay windows that are excluded
/// from Juvo's own screen capture.
pub trait Overlay: Send + Sync {
    fn show_overlay(&self, scene: &OverlayScene) -> PlatformResult<()>;
    fn clear_overlay(&self) -> PlatformResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_serialize_with_kind_tag() {
        let item = OverlayItem::Halo {
            rect: Rect::new(1.0, 2.0, 3.0, 4.0),
        };
        let json = serde_json::to_string(&item).unwrap();
        assert!(json.starts_with("{\"kind\":\"halo\""));
    }
}
