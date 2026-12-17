//! Listen-only monitor for real user input (`UserInputMonitor`), backed by
//! low-level keyboard and mouse hooks on a dedicated message-loop thread.
//! Hooks never swallow input. Juvo's own `SendInput` events carry
//! `JUVO_EVENT_TAG` and are ignored; input injected by other programs
//! counts as the user's. If the hook thread dies, that is reported as two
//! Escapes so Juvo stops instead of acting unwatched.

use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Instant;

use ::windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
    WM_XBUTTONDOWN,
};

use crate::platform::{
    PlatformError, PlatformResult, UserInputEvent, UserInputKind, UserInputListener,
    UserInputMonitor, JUVO_EVENT_TAG,
};

const VK_ESCAPE: u32 = 0x1B;

static LISTENER: Mutex<Option<UserInputListener>> = Mutex::new(None);
static STARTED: OnceLock<bool> = OnceLock::new();

/// Low-level-hook-backed [`UserInputMonitor`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WinInputMonitor;

impl WinInputMonitor {
    pub fn new() -> Self {
        Self
    }
}

fn emit(kind: UserInputKind) {
    let guard = LISTENER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(listener) = guard.as_ref() {
        let event = UserInputEvent {
            kind,
            at: Instant::now(),
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(event)));
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for WH_KEYBOARD_LL, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != JUVO_EVENT_TAG as usize {
            emit(if k.vkCode == VK_ESCAPE {
                UserInputKind::Escape
            } else {
                UserInputKind::OtherKey
            });
        }
    }
    // SAFETY: always pass the event on; hooks never swallow input.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let msg = w.0 as u32;
    let interesting = matches!(
        msg,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    );
    if code >= 0 && interesting {
        // SAFETY: for WH_MOUSE_LL, lParam points to an MSLLHOOKSTRUCT.
        let m = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if m.dwExtraInfo != JUVO_EVENT_TAG as usize {
            emit(UserInputKind::Pointer);
        }
    }
    // SAFETY: always pass the event on.
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn start() -> PlatformResult<()> {
    if STARTED.get().is_some() {
        return Ok(());
    }
    let (tx, rx) = mpsc::sync_channel::<bool>(1);
    std::thread::Builder::new()
        .name("juvo-input-monitor".into())
        .spawn(move || {
            // SAFETY: installing global low-level hooks for this thread's message loop.
            let hooks = unsafe {
                (
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0),
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0),
                )
            };
            if hooks.0.is_err() || hooks.1.is_err() {
                let _ = tx.send(false);
                return;
            }
            let _ = tx.send(true);
            let mut msg = MSG::default();
            loop {
                // SAFETY: standard message loop. -1 is an error, not "true".
                let r = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
                if r == 0 {
                    break;
                }
                if r == -1 {
                    // The hooks can no longer be trusted: stop Juvo.
                    emit(UserInputKind::Escape);
                    emit(UserInputKind::Escape);
                    break;
                }
                // SAFETY: dispatching a message we just received.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .map_err(|e| PlatformError::Os(format!("monitor thread: {e}")))?;
    match rx.recv() {
        Ok(true) => {
            let _ = STARTED.set(true);
            Ok(())
        }
        _ => Err(PlatformError::Os("could not install input hooks".into())),
    }
}

impl UserInputMonitor for WinInputMonitor {
    fn set_user_input_listener(&self, listener: UserInputListener) -> PlatformResult<()> {
        start()?;
        *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
        Ok(())
    }

    fn clear_user_input_listener(&self) -> PlatformResult<()> {
        *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
}
