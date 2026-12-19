//! Watches Right Alt for talking without the talk key (pressed twice:
//! listen for one request), with a low-level keyboard hook on its own
//! message-loop thread. Windows never sees the Fn key: keyboards handle it
//! themselves. Only Right Alt going down and up, and "some other key", ever
//! leave the hook: never which other key. The hook never swallows input.
//! Juvo's own `SendInput` events carry `JUVO_EVENT_TAG` and are ignored.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Instant;

use ::windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::ears::{TalkKey, TalkKeyEvent};
use crate::platform::{PlatformError, PlatformResult, TalkKeyListener, JUVO_EVENT_TAG};

const VK_RMENU: u32 = 0xA5;
const VK_LCONTROL: u32 = 0xA2;
/// Keyboard layouts with AltGr send a made-up Left Ctrl with Right Alt; its
/// scan code has this bit.
const FAKE_CTRL_SCAN: u32 = 0x200;

/// The keys this watcher reports on Windows.
pub const TALK_KEYS: &[TalkKey] = &[TalkKey::RightOption];

static LISTENER: Mutex<Option<TalkKeyListener>> = Mutex::new(None);
static STARTED: OnceLock<bool> = OnceLock::new();
/// Right Alt is down (Windows repeats key-down while it is held).
static RIGHT_DOWN: AtomicBool = AtomicBool::new(false);

/// What a key event means for talking. Pure, so every rule is tested.
/// `right_down` is whether Right Alt was already down.
pub(crate) fn talk_event(msg: u32, vk: u32, scan: u32, right_down: bool) -> Option<TalkKeyEvent> {
    let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
    let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
    match vk {
        VK_RMENU if down && !right_down => Some(TalkKeyEvent::Down(TalkKey::RightOption)),
        VK_RMENU if up => Some(TalkKeyEvent::Up(TalkKey::RightOption)),
        VK_RMENU => None,
        VK_LCONTROL if scan & FAKE_CTRL_SCAN != 0 => None,
        _ if down => Some(TalkKeyEvent::Other),
        _ => None,
    }
}

fn emit(event: TalkKeyEvent) {
    let guard = LISTENER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(listener) = guard.as_ref() {
        let at = Instant::now();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(event, at)));
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != JUVO_EVENT_TAG as usize {
            let right_down = RIGHT_DOWN.load(Ordering::SeqCst);
            if let Some(event) = talk_event(w.0 as u32, k.vkCode, k.scanCode, right_down) {
                match event {
                    TalkKeyEvent::Down(_) => RIGHT_DOWN.store(true, Ordering::SeqCst),
                    TalkKeyEvent::Up(_) => RIGHT_DOWN.store(false, Ordering::SeqCst),
                    TalkKeyEvent::Other => {}
                }
                emit(event);
            }
        }
    }
    // SAFETY: always pass the event on; the hook never swallows input.
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn start() -> PlatformResult<()> {
    if STARTED.get().is_some() {
        return Ok(());
    }
    let (tx, rx) = mpsc::sync_channel::<bool>(1);
    std::thread::Builder::new()
        .name("juvo-talk-keys".into())
        .spawn(move || {
            // SAFETY: installing a global low-level hook for this thread's message loop.
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0) };
            if hook.is_err() {
                let _ = tx.send(false);
                return;
            }
            let _ = tx.send(true);
            let mut msg = MSG::default();
            // SAFETY: standard message loop; 0 is quit and -1 an error.
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                // SAFETY: dispatching a message we just received.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .map_err(|e| PlatformError::Os(format!("talk keys thread: {e}")))?;
    match rx.recv() {
        Ok(true) => {
            let _ = STARTED.set(true);
            Ok(())
        }
        _ => Err(PlatformError::Os(
            "could not install the keyboard hook".into(),
        )),
    }
}

/// Starts reporting Right Alt to `listener` (replacing any earlier one) for
/// the rest of the app's life.
pub fn watch_talk_keys(listener: TalkKeyListener) -> PlatformResult<()> {
    start()?;
    *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use TalkKeyEvent::{Down, Other, Up};

    #[test]
    fn right_alt_goes_down_once_and_up() {
        assert_eq!(
            talk_event(WM_SYSKEYDOWN, VK_RMENU, 0x38, false),
            Some(Down(TalkKey::RightOption))
        );
        // Repeats while held are not new presses.
        assert_eq!(talk_event(WM_SYSKEYDOWN, VK_RMENU, 0x38, true), None);
        assert_eq!(
            talk_event(WM_KEYUP, VK_RMENU, 0x38, true),
            Some(Up(TalkKey::RightOption))
        );
    }

    #[test]
    fn altgr_layouts_fake_ctrl_is_not_another_key() {
        assert_eq!(talk_event(WM_KEYDOWN, VK_LCONTROL, 0x21D, false), None);
        assert_eq!(
            talk_event(WM_KEYDOWN, VK_LCONTROL, 0x1D, false),
            Some(Other)
        );
    }

    #[test]
    fn other_keys_only_count_going_down() {
        assert_eq!(talk_event(WM_KEYDOWN, 0x41, 0x1E, false), Some(Other));
        assert_eq!(talk_event(WM_KEYUP, 0x41, 0x1E, false), None);
    }
}
