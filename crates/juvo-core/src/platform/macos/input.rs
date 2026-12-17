//! Synthetic input with CGEvent: system-wide (`RawInput`, Autopilot) or
//! delivered to one process only (`TargetedInput`, Assist). Every event is
//! stamped with `JUVO_EVENT_TAG` so the user-input monitor ignores it.

use std::time::Duration;

use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton,
    CGScrollEventUnit,
};

use super::keys::{keycode, ALT, CMD, CTRL, SHIFT};
use crate::platform::{
    Key, MouseButton, PlatformError, PlatformResult, Point, RawInput, ScrollDirection,
    TargetedInput, JUVO_EVENT_TAG,
};

/// UTF-16 units per synthetic text event.
const TEXT_CHUNK: usize = 16;
const TEXT_PAUSE: Duration = Duration::from_millis(3);

/// CGEvent-backed input.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacInput;

impl MacInput {
    pub fn new() -> Self {
        Self
    }
}

#[derive(Clone, Copy)]
enum Dest {
    Global,
    Pid(i32),
}

fn post(dest: Dest, event: &CGEvent) {
    CGEvent::set_integer_value_field(
        Some(event),
        CGEventField::EventSourceUserData,
        JUVO_EVENT_TAG,
    );
    match dest {
        Dest::Global => CGEvent::post(CGEventTapLocation::HIDEventTap, Some(event)),
        Dest::Pid(pid) => CGEvent::post_to_pid(pid, Some(event)),
    }
}

fn made(e: Option<CFRetained<CGEvent>>) -> PlatformResult<CFRetained<CGEvent>> {
    e.ok_or_else(|| PlatformError::Os("could not create input event".into()))
}

fn cg(p: Point) -> CGPoint {
    CGPoint::new(p.x, p.y)
}

fn mouse_types(button: MouseButton) -> (CGEventType, CGEventType, CGMouseButton) {
    match button {
        MouseButton::Left => (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        ),
        MouseButton::Right => (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        ),
        MouseButton::Middle => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
        ),
    }
}

fn click(dest: Dest, at: Point, button: MouseButton, count: u8) -> PlatformResult<()> {
    let (down, up, b) = mouse_types(button);
    for n in 1..=i64::from(count.clamp(1, 3)) {
        for ty in [down, up] {
            let e = made(CGEvent::new_mouse_event(None, ty, cg(at), b))?;
            CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventClickState, n);
            post(dest, &e);
        }
    }
    Ok(())
}

fn scroll(dest: Dest, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()> {
    let n = amount.clamp(1, 50) as i32;
    let (dy, dx) = match direction {
        ScrollDirection::Up => (n, 0),
        ScrollDirection::Down => (-n, 0),
        ScrollDirection::Left => (0, n),
        ScrollDirection::Right => (0, -n),
    };
    let e = made(CGEvent::new_scroll_wheel_event2(
        None,
        CGScrollEventUnit::Line,
        2,
        dy,
        dx,
        0,
    ))?;
    CGEvent::set_location(Some(&e), cg(at));
    post(dest, &e);
    Ok(())
}

fn flags_for(mods: &[Key]) -> CGEventFlags {
    let mut f = CGEventFlags(0);
    for m in mods {
        f.0 |= match m {
            Key::Ctrl => CGEventFlags::MaskControl.0,
            Key::Meta => CGEventFlags::MaskCommand.0,
            Key::Alt => CGEventFlags::MaskAlternate.0,
            Key::Shift => CGEventFlags::MaskShift.0,
            _ => 0,
        };
    }
    f
}

fn key_chord(dest: Dest, keys: &[Key]) -> PlatformResult<()> {
    let (last, mods) = keys
        .split_last()
        .ok_or(PlatformError::ActionUnsupported("empty chord"))?;
    let code = keycode(*last).ok_or(PlatformError::ActionUnsupported("key without a key code"))?;
    let flags = flags_for(mods);
    for down in [true, false] {
        let e = made(CGEvent::new_keyboard_event(None, code, down))?;
        CGEvent::set_flags(Some(&e), flags);
        post(dest, &e);
    }
    Ok(())
}

fn type_text(dest: Dest, text: &str) -> PlatformResult<()> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut start = 0;
    while start < units.len() {
        let mut end = (start + TEXT_CHUNK).min(units.len());
        // Never split a surrogate pair across events.
        if end < units.len() && (0xD800..0xDC00).contains(&units[end - 1]) {
            end -= 1;
        }
        let chunk = &units[start..end];
        for down in [true, false] {
            let e = made(CGEvent::new_keyboard_event(None, 0, down))?;
            // SAFETY: pointer and length describe `chunk`, alive for the call.
            unsafe {
                CGEvent::keyboard_set_unicode_string(Some(&e), chunk.len() as _, chunk.as_ptr())
            };
            post(dest, &e);
        }
        std::thread::sleep(TEXT_PAUSE);
        start = end;
    }
    Ok(())
}

impl RawInput for MacInput {
    fn move_pointer(&self, to: Point) -> PlatformResult<()> {
        let e = made(CGEvent::new_mouse_event(
            None,
            CGEventType::MouseMoved,
            cg(to),
            CGMouseButton::Left,
        ))?;
        post(Dest::Global, &e);
        Ok(())
    }

    fn click(&self, at: Point, button: MouseButton, count: u8) -> PlatformResult<()> {
        click(Dest::Global, at, button, count)
    }

    fn scroll(&self, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()> {
        scroll(Dest::Global, at, direction, amount)
    }

    fn key_chord(&self, keys: &[Key]) -> PlatformResult<()> {
        key_chord(Dest::Global, keys)
    }

    fn type_text(&self, text: &str) -> PlatformResult<()> {
        type_text(Dest::Global, text)
    }

    fn release_all(&self) -> PlatformResult<()> {
        // Chords are atomic, but release modifiers in case a post was cut short.
        for code in [CMD, SHIFT, ALT, CTRL] {
            let e = made(CGEvent::new_keyboard_event(None, code, false))?;
            post(Dest::Global, &e);
        }
        Ok(())
    }
}

fn pid(p: u32) -> PlatformResult<Dest> {
    i32::try_from(p)
        .map(Dest::Pid)
        .map_err(|_| PlatformError::NotFound("process".into()))
}

impl TargetedInput for MacInput {
    fn targeted_click(
        &self,
        p: u32,
        at: Point,
        button: MouseButton,
        count: u8,
    ) -> PlatformResult<()> {
        click(pid(p)?, at, button, count)
    }

    fn targeted_scroll(
        &self,
        p: u32,
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    ) -> PlatformResult<()> {
        scroll(pid(p)?, at, direction, amount)
    }

    fn targeted_key_chord(&self, p: u32, keys: &[Key]) -> PlatformResult<()> {
        key_chord(pid(p)?, keys)
    }

    fn targeted_type_text(&self, p: u32, text: &str) -> PlatformResult<()> {
        type_text(pid(p)?, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_combine() {
        let f = flags_for(&[Key::Meta, Key::Shift]);
        assert_eq!(f.0, CGEventFlags::MaskCommand.0 | CGEventFlags::MaskShift.0);
    }

    #[test]
    fn bad_pids_and_chords_fail_without_posting() {
        assert!(pid(u32::MAX).is_err());
        // An unmappable key is refused before any event is created.
        assert_eq!(
            key_chord(Dest::Pid(-1), &[Key::Char('é')]),
            Err(PlatformError::ActionUnsupported("key without a key code"))
        );
    }
}
