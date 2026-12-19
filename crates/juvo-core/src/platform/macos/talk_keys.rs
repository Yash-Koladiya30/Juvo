//! Watches Fn and Right Option for talking without the talk key, with a
//! listen-only CGEventTap on its own run-loop thread. Only these two keys
//! going down and up, and "some other key", ever leave the callback: never
//! which other key. Events are never changed or held back. Juvo's own
//! events carry `JUVO_EVENT_TAG` and are ignored.
//!
//! Needs Input Monitoring. Without it the tap is not even tried, so macOS
//! does not ask on its own at start; Setup asks.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Instant;

use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType, CGPreflightListenEventAccess,
};

use super::SendBox;
use crate::ears::{TalkKey, TalkKeyEvent};
use crate::platform::{Permission, PlatformError, PlatformResult, TalkKeyListener, JUVO_EVENT_TAG};

const KEY_DOWN: u32 = 10;
const FLAGS_CHANGED: u32 = 12;

const FN_KEYCODE: i64 = 63;
const RIGHT_OPTION_KEYCODE: i64 = 61;
/// Command, Shift, Caps Lock, Option, Control on either side.
const OTHER_MODIFIER_KEYCODES: [i64; 8] = [54, 55, 56, 57, 58, 59, 60, 62];

const FLAG_FN: u64 = 0x0080_0000;
const FLAG_RIGHT_OPTION: u64 = 0x0000_0040;
/// Command, Control, Shift: with any of these down, Fn and Right Option
/// are part of a shortcut.
const FLAGS_SHORTCUT: u64 = 0x0010_0000 | 0x0004_0000 | 0x0002_0000;
const FLAG_OPTION: u64 = 0x0008_0000;

/// The keys this watcher reports on macOS.
pub const TALK_KEYS: &[TalkKey] = &[TalkKey::Fn, TalkKey::RightOption];

/// What an event means for talking. Pure, so every rule is tested.
pub(crate) fn talk_event(ty: u32, keycode: i64, flags: u64) -> Option<TalkKeyEvent> {
    match ty {
        KEY_DOWN => Some(TalkKeyEvent::Other),
        FLAGS_CHANGED => match keycode {
            FN_KEYCODE if flags & FLAG_FN == 0 => Some(TalkKeyEvent::Up(TalkKey::Fn)),
            FN_KEYCODE if flags & (FLAGS_SHORTCUT | FLAG_OPTION) != 0 => Some(TalkKeyEvent::Other),
            FN_KEYCODE => Some(TalkKeyEvent::Down(TalkKey::Fn)),
            RIGHT_OPTION_KEYCODE if flags & FLAG_RIGHT_OPTION == 0 => {
                Some(TalkKeyEvent::Up(TalkKey::RightOption))
            }
            RIGHT_OPTION_KEYCODE if flags & (FLAGS_SHORTCUT | FLAG_FN) != 0 => {
                Some(TalkKeyEvent::Other)
            }
            RIGHT_OPTION_KEYCODE => Some(TalkKeyEvent::Down(TalkKey::RightOption)),
            k if OTHER_MODIFIER_KEYCODES.contains(&k) => Some(TalkKeyEvent::Other),
            _ => None,
        },
        _ => None,
    }
}

struct Shared {
    listener: Mutex<Option<TalkKeyListener>>,
    tap: Mutex<Option<SendBox<CFRetained<CFMachPort>>>>,
}

/// One tap for the app's life.
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

unsafe extern "C-unwind" fn callback(
    _proxy: CGEventTapProxy,
    ty: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `user_info` is the `Arc<Shared>` pointer kept alive in SHARED.
    let shared = unsafe { &*(user_info as *const Shared) };
    // SAFETY: CoreGraphics passes a valid event for the callback's duration.
    let ev = unsafe { event.as_ref() };
    if ty == CGEventType::TapDisabledByTimeout || ty == CGEventType::TapDisabledByUserInput {
        if let Some(tap) = shared
            .tap
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            CGEvent::tap_enable(&tap.0, true);
        }
        return event.as_ptr();
    }
    if CGEvent::integer_value_field(Some(ev), CGEventField::EventSourceUserData) == JUVO_EVENT_TAG {
        return event.as_ptr();
    }
    let keycode = CGEvent::integer_value_field(Some(ev), CGEventField::KeyboardEventKeycode);
    let flags = CGEvent::flags(Some(ev)).0;
    if let Some(talk) = talk_event(ty.0, keycode, flags) {
        let guard = shared.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(listener) = guard.as_ref() {
            let at = Instant::now();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(talk, at)));
        }
    }
    event.as_ptr()
}

fn mask() -> CGEventMask {
    (1 << KEY_DOWN) | (1 << FLAGS_CHANGED)
}

fn start() -> PlatformResult<Arc<Shared>> {
    if let Some(s) = SHARED.get() {
        return Ok(s.clone());
    }
    if !CGPreflightListenEventAccess() {
        return Err(PlatformError::PermissionDenied(Permission::InputMonitoring));
    }
    let shared = Arc::new(Shared {
        listener: Mutex::new(None),
        tap: Mutex::new(None),
    });
    let (tx, rx) = mpsc::sync_channel::<bool>(1);
    let for_thread = shared.clone();
    std::thread::Builder::new()
        .name("juvo-talk-keys".into())
        .spawn(move || {
            let user_info = Arc::as_ptr(&for_thread) as *mut c_void;
            // SAFETY: valid callback and user_info that outlives the tap (kept in SHARED).
            let tap = unsafe {
                CGEvent::tap_create(
                    CGEventTapLocation::SessionEventTap,
                    CGEventTapPlacement::TailAppendEventTap,
                    CGEventTapOptions::ListenOnly,
                    mask(),
                    Some(callback),
                    user_info,
                )
            };
            let Some(tap) = tap else {
                let _ = tx.send(false);
                return;
            };
            let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0);
            let Some(run_loop) = CFRunLoop::current() else {
                let _ = tx.send(false);
                return;
            };
            // SAFETY: reading an immutable CF constant.
            run_loop.add_source(source.as_deref(), unsafe { kCFRunLoopCommonModes });
            CGEvent::tap_enable(&tap, true);
            *for_thread.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(SendBox(tap));
            let _ = tx.send(true);
            CFRunLoop::run();
        })
        .map_err(|e| PlatformError::Os(format!("talk keys thread: {e}")))?;
    match rx.recv() {
        Ok(true) => {
            let _ = SHARED.set(shared.clone());
            Ok(SHARED.get().cloned().unwrap_or(shared))
        }
        _ => Err(PlatformError::PermissionDenied(Permission::InputMonitoring)),
    }
}

/// Starts reporting Fn and Right Option to `listener` (replacing any
/// earlier one) for the rest of the app's life.
pub fn watch_talk_keys(listener: TalkKeyListener) -> PlatformResult<()> {
    let shared = start()?;
    *shared.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use TalkKey::{Fn, RightOption};
    use TalkKeyEvent::{Down, Other, Up};

    #[test]
    fn fn_alone_goes_down_and_up() {
        assert_eq!(talk_event(12, 63, FLAG_FN), Some(Down(Fn)));
        assert_eq!(talk_event(12, 63, 0), Some(Up(Fn)));
        // With Command or Shift down it is a shortcut.
        assert_eq!(talk_event(12, 63, FLAG_FN | 0x0010_0000), Some(Other));
        assert_eq!(talk_event(12, 63, FLAG_FN | 0x0002_0000), Some(Other));
    }

    #[test]
    fn right_option_goes_down_and_up() {
        let down = FLAG_OPTION | FLAG_RIGHT_OPTION;
        assert_eq!(talk_event(12, 61, down), Some(Down(RightOption)));
        assert_eq!(talk_event(12, 61, 0), Some(Up(RightOption)));
        // Left Option still held: right one came up.
        assert_eq!(
            talk_event(12, 61, FLAG_OPTION | 0x20),
            Some(Up(RightOption))
        );
        assert_eq!(talk_event(12, 61, down | 0x0004_0000), Some(Other));
    }

    #[test]
    fn everything_else_is_just_another_key() {
        assert_eq!(talk_event(10, 0, 0), Some(Other), "any key down");
        assert_eq!(talk_event(10, 51, FLAG_FN), Some(Other), "Fn+Delete");
        for k in OTHER_MODIFIER_KEYCODES {
            assert_eq!(talk_event(12, k, 0), Some(Other));
        }
        assert_eq!(talk_event(11, 0, 0), None, "key up is not reported");
        assert_eq!(talk_event(1, 0, 0), None, "the pointer is not watched");
    }
}
