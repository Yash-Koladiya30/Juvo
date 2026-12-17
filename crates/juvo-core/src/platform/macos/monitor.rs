//! Listen-only monitor for real user input (`UserInputMonitor`), backed by a
//! CGEventTap on a dedicated run-loop thread. Juvo's own events carry
//! `JUVO_EVENT_TAG` and are ignored. Only the event *kind* is reported:
//! Pointer, Escape or OtherKey — never which key.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Instant;

use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};

use super::SendBox;
use crate::platform::{
    Permission, PlatformError, PlatformResult, UserInputEvent, UserInputKind, UserInputListener,
    UserInputMonitor, JUVO_EVENT_TAG,
};

const ESCAPE_KEYCODE: i64 = 53;

struct Shared {
    listener: Mutex<Option<UserInputListener>>,
    tap: Mutex<Option<SendBox<CFRetained<CFMachPort>>>>,
}

/// One tap per process, started on first use and kept for the app's life.
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// CGEventTap-backed [`UserInputMonitor`].
#[derive(Debug, Default, Clone, Copy)]
pub struct MacInputMonitor;

impl MacInputMonitor {
    pub fn new() -> Self {
        Self
    }
}

/// Maps a CG event type (+ keycode) to the coarse kind Juvo reports.
pub(crate) fn classify(ty: u32, keycode: i64) -> Option<UserInputKind> {
    match ty {
        10 if keycode == ESCAPE_KEYCODE => Some(UserInputKind::Escape),
        10 | 12 => Some(UserInputKind::OtherKey),
        1 | 3 | 5 | 6 | 7 | 22 | 25 | 27 => Some(UserInputKind::Pointer),
        _ => None,
    }
}

fn mask() -> CGEventMask {
    [1u32, 3, 5, 6, 7, 10, 12, 22, 25, 27]
        .iter()
        .fold(0, |m, t| m | (1 << t))
}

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
    if let Some(kind) = classify(ty.0, keycode) {
        let guard = shared.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(listener) = guard.as_ref() {
            let event = UserInputEvent {
                kind,
                at: Instant::now(),
            };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(event)));
        }
    }
    event.as_ptr()
}

fn start() -> PlatformResult<Arc<Shared>> {
    if let Some(s) = SHARED.get() {
        return Ok(s.clone());
    }
    let shared = Arc::new(Shared {
        listener: Mutex::new(None),
        tap: Mutex::new(None),
    });
    let (tx, rx) = mpsc::sync_channel::<bool>(1);
    let for_thread = shared.clone();
    std::thread::Builder::new()
        .name("juvo-input-monitor".into())
        .spawn(move || {
            let user_info = Arc::as_ptr(&for_thread) as *mut c_void;
            // SAFETY: valid callback and user_info that outlives the tap (kept in SHARED).
            let tap = unsafe {
                CGEvent::tap_create(
                    CGEventTapLocation::SessionEventTap,
                    CGEventTapPlacement::HeadInsertEventTap,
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
        .map_err(|e| PlatformError::Os(format!("monitor thread: {e}")))?;
    match rx.recv() {
        Ok(true) => {
            let _ = SHARED.set(shared.clone());
            Ok(SHARED.get().cloned().unwrap_or(shared))
        }
        _ => Err(PlatformError::PermissionDenied(Permission::InputMonitoring)),
    }
}

impl UserInputMonitor for MacInputMonitor {
    fn set_user_input_listener(&self, listener: UserInputListener) -> PlatformResult<()> {
        let shared = start()?;
        *shared.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
        Ok(())
    }

    fn clear_user_input_listener(&self) -> PlatformResult<()> {
        if let Some(shared) = SHARED.get() {
            *shared.listener.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_is_coarse() {
        assert_eq!(classify(10, ESCAPE_KEYCODE), Some(UserInputKind::Escape));
        assert_eq!(classify(10, 0), Some(UserInputKind::OtherKey));
        assert_eq!(classify(12, 0), Some(UserInputKind::OtherKey));
        assert_eq!(classify(1, 0), Some(UserInputKind::Pointer));
        assert_eq!(classify(22, 0), Some(UserInputKind::Pointer));
        assert_eq!(classify(11, 0), None, "key-up events are ignored");
    }

    #[test]
    fn mask_covers_listened_types() {
        let m = mask();
        for t in [1u32, 5, 10, 12, 22] {
            assert_ne!(m & (1 << t), 0);
        }
        assert_eq!(m & (1 << 11), 0);
    }
}
