//! Where the user's mouse pointer is, in Juvo's screen units (points on
//! macOS, physical pixels on Windows). Read only to draw Juvo's Spark beside
//! it; never kept, sent or logged. Reading it needs no permission.

use super::Point;

/// The pointer's place now, or `None` where it cannot be read.
pub fn pointer_location() -> Option<Point> {
    imp::location()
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2_core_graphics::CGEvent;

    use crate::platform::Point;

    pub fn location() -> Option<Point> {
        // A new, empty event carries the pointer's current place.
        let event = CGEvent::new(None)?;
        let at = CGEvent::location(Some(&event));
        Some(Point::new(at.x, at.y))
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use ::windows::Win32::Foundation::POINT;
    use ::windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    use crate::platform::Point;

    pub fn location() -> Option<Point> {
        let mut at = POINT::default();
        // SAFETY: a valid out-pointer for the duration of the call.
        unsafe { GetCursorPos(&mut at) }.ok()?;
        Some(Point::new(f64::from(at.x), f64::from(at.y)))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use crate::platform::Point;

    pub fn location() -> Option<Point> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reading_the_pointer_never_fails_loudly() {
        // On a machine without a display this may be `None`; it must not panic.
        let _ = super::pointer_location();
    }
}
