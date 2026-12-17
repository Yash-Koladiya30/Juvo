//! Blacking out secure fields (passwords) in frames before any model sees
//! them. When Juvo cannot tell where secure fields are, the frame is held
//! back instead of sent.

use crate::platform::{Frame, Rect, Role, UiNode};

/// Extra margin around each secure field, in desktop units.
const PADDING: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// No accessibility tree for this frame, so secure fields are unknown.
    TreeUnavailable,
    /// A secure field exists but its position is unknown.
    SecureFieldWithoutBounds,
}

#[derive(Debug, Clone)]
pub enum Masked {
    /// Safe to hand to a model. `masked` counts blacked-out fields.
    Ready {
        frame: Frame,
        masked: usize,
    },
    Held(HoldReason),
}

fn is_secure(n: &UiNode) -> bool {
    n.states.secure || n.role == Role::SecureField
}

/// Returns a copy of `frame` with every secure field in `tree` painted black,
/// or a reason to hold the frame back.
pub fn mask_secure_fields(frame: &Frame, tree: Option<&UiNode>) -> Masked {
    let Some(tree) = tree else {
        return Masked::Held(HoldReason::TreeUnavailable);
    };
    let mut rects = Vec::new();
    for n in tree.walk().filter(|n| is_secure(n)) {
        match n.bounds {
            Some(b) if !b.is_empty() => rects.push(b),
            _ => return Masked::Held(HoldReason::SecureFieldWithoutBounds),
        }
    }
    if rects.is_empty() {
        return Masked::Ready {
            frame: frame.clone(),
            masked: 0,
        };
    }
    let mut pixels = frame.pixels.to_vec();
    let sx = frame.width as f64 / frame.bounds.width.max(1.0);
    let sy = frame.height as f64 / frame.bounds.height.max(1.0);
    let mut masked = 0;
    for r in rects {
        let padded = Rect::new(
            r.x - PADDING,
            r.y - PADDING,
            r.width + 2.0 * PADDING,
            r.height + 2.0 * PADDING,
        );
        let Some(vis) = padded.intersection(&frame.bounds) else {
            continue;
        };
        let x0 = ((vis.x - frame.bounds.x) * sx).floor().max(0.0) as u32;
        let y0 = ((vis.y - frame.bounds.y) * sy).floor().max(0.0) as u32;
        let x1 = (((vis.x + vis.width - frame.bounds.x) * sx).ceil() as u32).min(frame.width);
        let y1 = (((vis.y + vis.height - frame.bounds.y) * sy).ceil() as u32).min(frame.height);
        for y in y0..y1 {
            let row = (y * frame.width) as usize * 4;
            for x in x0..x1 {
                let i = row + x as usize * 4;
                pixels[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        masked += 1;
    }
    let mut out = frame.clone();
    out.pixels = pixels.into();
    Masked::Ready { frame: out, masked }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::{el, UiNodeExt};
    use crate::platform::{CaptureTarget, DisplayId};
    use std::time::Instant;

    /// 100×50 desktop area captured at 2× (200×100 pixels), all white.
    fn frame() -> Frame {
        Frame {
            target: CaptureTarget::Display(DisplayId(1)),
            width: 200,
            height: 100,
            bounds: Rect::new(0.0, 0.0, 100.0, 50.0),
            pixels: [255u8, 255, 255, 255].repeat(200 * 100).into(),
            captured_at: Instant::now(),
        }
    }

    fn px(f: &Frame, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * f.width + x) * 4) as usize;
        f.pixels[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn no_tree_means_hold() {
        assert!(matches!(
            mask_secure_fields(&frame(), None),
            Masked::Held(HoldReason::TreeUnavailable)
        ));
    }

    #[test]
    fn no_secure_fields_passes_through() {
        let tree =
            el(1, Role::Window, "W").child(el(2, Role::TextField, "Name").at(0.0, 0.0, 10.0, 10.0));
        let Masked::Ready { frame: f, masked } = mask_secure_fields(&frame(), Some(&tree)) else {
            panic!()
        };
        assert_eq!(masked, 0);
        assert_eq!(px(&f, 5, 5), [255; 4]);
    }

    #[test]
    fn secure_field_is_blacked_out_with_padding() {
        let tree = el(1, Role::Window, "W")
            .child(el(2, Role::SecureField, "Password").at(20.0, 20.0, 30.0, 10.0));
        let Masked::Ready { frame: f, masked } = mask_secure_fields(&frame(), Some(&tree)) else {
            panic!()
        };
        assert_eq!(masked, 1);
        // Field centre (35, 25) → pixel (70, 50); padding reaches 16 desktop units → pixel 32.
        assert_eq!(px(&f, 70, 50), [0, 0, 0, 255]);
        assert_eq!(px(&f, 33, 33), [0, 0, 0, 255]);
        assert_eq!(px(&f, 30, 50), [255; 4]);
        assert_eq!(px(&f, 150, 50), [255; 4]);
        assert!(f.is_well_formed());
    }

    #[test]
    fn secure_state_counts_even_with_other_role() {
        let mut field = el(2, Role::TextField, "PIN").at(0.0, 0.0, 10.0, 10.0);
        field.states.secure = true;
        let tree = el(1, Role::Window, "W").child(field);
        assert!(matches!(
            mask_secure_fields(&frame(), Some(&tree)),
            Masked::Ready { masked: 1, .. }
        ));
    }

    #[test]
    fn secure_field_without_bounds_holds() {
        let tree = el(1, Role::Window, "W").child(el(2, Role::SecureField, "Password"));
        assert!(matches!(
            mask_secure_fields(&frame(), Some(&tree)),
            Masked::Held(HoldReason::SecureFieldWithoutBounds)
        ));
    }

    #[test]
    fn partially_offscreen_field_is_clipped() {
        let tree = el(1, Role::Window, "W")
            .child(el(2, Role::SecureField, "P").at(90.0, 40.0, 50.0, 50.0));
        let Masked::Ready { frame: f, masked } = mask_secure_fields(&frame(), Some(&tree)) else {
            panic!()
        };
        assert_eq!(masked, 1);
        assert_eq!(px(&f, 199, 99), [0, 0, 0, 255]);
    }
}
