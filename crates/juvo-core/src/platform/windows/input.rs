//! Windows input: window messages to one process (`TargetedInput`, the
//! pointer and focus stay put) and tagged `SendInput` (`RawInput`, Autopilot).

use ::windows::core::BOOL;
use ::windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use ::windows::Win32::Graphics::Gdi::ScreenToClient;
use ::windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC};
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetGUIThreadInfo, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WindowFromPoint, GUITHREADINFO, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::platform::win_keys::{mouse_lparam, vk};
use crate::platform::{
    Key, MouseButton, PlatformError, PlatformResult, Point, ScrollDirection, TargetedInput,
};

const MK_LBUTTON: usize = 0x0001;
const MK_RBUTTON: usize = 0x0002;
const MK_MBUTTON: usize = 0x0010;
const WHEEL_DELTA: i32 = 120;

/// Window-message-backed targeted input.
#[derive(Debug, Default, Clone, Copy)]
pub struct WinInput;

impl WinInput {
    pub fn new() -> Self {
        Self
    }
}

fn os(context: &'static str) -> impl Fn(::windows::core::Error) -> PlatformError {
    move |e| PlatformError::Os(format!("{context}: 0x{:08X}", e.code().0))
}

fn owner_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid handle and out-pointer.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The window under `at`, only if it belongs to `pid`.
fn window_at(pid: u32, at: Point) -> PlatformResult<HWND> {
    let pt = POINT {
        x: at.x.round() as i32,
        y: at.y.round() as i32,
    };
    // SAFETY: plain query.
    let hwnd = unsafe { WindowFromPoint(pt) };
    if hwnd.is_invalid() || owner_pid(hwnd) != pid {
        return Err(PlatformError::NotFound(
            "that point is not in the target app".into(),
        ));
    }
    Ok(hwnd)
}

fn post(hwnd: HWND, msg: u32, w: usize, l: isize) -> PlatformResult<()> {
    // SAFETY: posting to a window owned by the target process.
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(w), LPARAM(l)) }.map_err(os("PostMessage"))
}

/// The window that should receive typed characters in `pid`: its GUI
/// thread's focus window, else caret window, else active window.
fn focus_window(pid: u32) -> PlatformResult<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HWND>` passed below.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
        BOOL(1)
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: callback only pushes into `all`.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    for top in all
        .into_iter()
        .filter(|&h| unsafe { IsWindowVisible(h) }.as_bool() && owner_pid(h) == pid)
    {
        // SAFETY: valid handle.
        let tid = unsafe { GetWindowThreadProcessId(top, None) };
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: correctly sized struct.
        if unsafe { GetGUIThreadInfo(tid, &mut info) }.is_ok() {
            for h in [info.hwndFocus, info.hwndCaret, info.hwndActive] {
                if !h.is_invalid() {
                    return Ok(h);
                }
            }
        }
    }
    Err(PlatformError::NotFound(
        "no focused window in the target app".into(),
    ))
}

fn button_messages(button: MouseButton) -> (u32, u32, usize) {
    match button {
        MouseButton::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON),
        MouseButton::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, MK_RBUTTON),
        MouseButton::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, MK_MBUTTON),
    }
}

impl TargetedInput for WinInput {
    fn targeted_click(
        &self,
        pid: u32,
        at: Point,
        button: MouseButton,
        count: u8,
    ) -> PlatformResult<()> {
        let hwnd = window_at(pid, at)?;
        let mut pt = POINT {
            x: at.x.round() as i32,
            y: at.y.round() as i32,
        };
        // SAFETY: valid window and point.
        let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
        let l = mouse_lparam(pt.x, pt.y);
        let (down, up, mk) = button_messages(button);
        post(hwnd, down, mk, l)?;
        post(hwnd, up, 0, l)?;
        if count >= 2 && button == MouseButton::Left {
            post(hwnd, WM_LBUTTONDBLCLK, mk, l)?;
            post(hwnd, up, 0, l)?;
        }
        Ok(())
    }

    fn targeted_scroll(
        &self,
        pid: u32,
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    ) -> PlatformResult<()> {
        let hwnd = window_at(pid, at)?;
        let n = amount.clamp(1, 50) as i32 * WHEEL_DELTA;
        let (msg, delta) = match direction {
            ScrollDirection::Up => (WM_MOUSEWHEEL, n),
            ScrollDirection::Down => (WM_MOUSEWHEEL, -n),
            ScrollDirection::Right => (WM_MOUSEHWHEEL, n),
            ScrollDirection::Left => (WM_MOUSEHWHEEL, -n),
        };
        let w = ((delta as u32 & 0xFFFF) << 16) as usize;
        // Wheel messages take screen coordinates.
        post(
            hwnd,
            msg,
            w,
            mouse_lparam(at.x.round() as i32, at.y.round() as i32),
        )
    }

    fn targeted_key_chord(&self, pid: u32, keys: &[Key]) -> PlatformResult<()> {
        let [key] = keys else {
            return Err(PlatformError::ActionUnsupported(
                "shortcuts with modifiers need Autopilot on Windows",
            ));
        };
        let code = vk(*key).ok_or(PlatformError::ActionUnsupported(
            "this key needs Autopilot on Windows",
        ))?;
        let hwnd = focus_window(pid)?;
        // SAFETY: plain conversion.
        let scan = unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_VSC) } as isize;
        post(hwnd, WM_KEYDOWN, code as usize, 1 | (scan << 16))?;
        post(
            hwnd,
            WM_KEYUP,
            code as usize,
            1 | (scan << 16) | (0b11 << 30),
        )
    }

    fn targeted_type_text(&self, pid: u32, text: &str) -> PlatformResult<()> {
        let hwnd = focus_window(pid)?;
        for unit in text.encode_utf16() {
            post(hwnd, WM_CHAR, unit as usize, 1)?;
        }
        Ok(())
    }
}

// ---- Raw input (Autopilot) ------------------------------------------------

use std::time::Duration;

use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, SendInput, VkKeyScanExW, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS,
    VIRTUAL_KEY,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::platform::win_keys::{
    chord_sequence, to_absolute, MAX_TYPED_CHARS, VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT,
};
use crate::platform::{RawInput, JUVO_EVENT_TAG};

/// Pause between typed characters: one big burst drops and repeats
/// characters in some apps (e.g. Windows 11 Notepad).
const TYPE_PAUSE: Duration = Duration::from_millis(10);

fn tag() -> usize {
    JUVO_EVENT_TAG as usize
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag(),
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag(),
            },
        },
    }
}

/// Sends inputs; a short count means UIPI or the secure desktop blocked
/// them, so held modifiers are released and the failure is reported.
fn send(inputs: &[INPUT]) -> PlatformResult<()> {
    // SAFETY: slice of fully initialised INPUT records.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }
    release_modifiers();
    Err(PlatformError::Os(
        "input was blocked (elevated window or secure desktop)".into(),
    ))
}

fn release_modifiers() {
    let ups: Vec<INPUT> = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN]
        .iter()
        .map(|&v| key_input(v, 0, KEYEVENTF_KEYUP))
        .collect();
    // SAFETY: as in `send`; best effort.
    unsafe { SendInput(&ups, std::mem::size_of::<INPUT>() as i32) };
}

fn user_holds_modifier() -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN]
        .iter()
        // SAFETY: plain state query.
        .any(|&v| (unsafe { GetAsyncKeyState(i32::from(v)) } as u16 & 0x8000) != 0)
}

/// Virtual key for a key on the foreground window's keyboard layout.
/// Keys that need Shift/Ctrl/Alt on that layout are refused.
fn layout_vk(key: Key) -> PlatformResult<u16> {
    if let Some(code) = vk(key) {
        return Ok(code);
    }
    let Key::Char(c) = key else {
        return Err(PlatformError::ActionUnsupported("key"));
    };
    // SAFETY: plain queries on the foreground window's thread layout.
    let scan = unsafe {
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        VkKeyScanExW(c as u16, GetKeyboardLayout(tid))
    };
    if scan == -1 || (scan as u16 >> 8) != 0 {
        return Err(PlatformError::ActionUnsupported(
            "this character needs type, not a key press",
        ));
    }
    Ok(scan as u16 & 0xFF)
}

fn absolute(at: Point) -> (i32, i32) {
    // SAFETY: plain metric queries.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    (to_absolute(at.x, vx, vw), to_absolute(at.y, vy, vh))
}

fn move_input(at: Point) -> INPUT {
    let (dx, dy) = absolute(at);
    mouse_input(
        dx,
        dy,
        0,
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
    )
}

impl RawInput for WinInput {
    fn move_pointer(&self, to: Point) -> PlatformResult<()> {
        send(&[move_input(to)])
    }

    fn click(&self, at: Point, button: MouseButton, count: u8) -> PlatformResult<()> {
        let (down, up) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        let mut inputs = vec![move_input(at)];
        for _ in 0..count.clamp(1, 3) {
            inputs.push(mouse_input(0, 0, 0, down));
            inputs.push(mouse_input(0, 0, 0, up));
        }
        send(&inputs)
    }

    fn scroll(&self, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()> {
        let n = amount.clamp(1, 50) as i32 * WHEEL_DELTA;
        let (flag, delta) = match direction {
            ScrollDirection::Up => (MOUSEEVENTF_WHEEL, n),
            ScrollDirection::Down => (MOUSEEVENTF_WHEEL, -n),
            ScrollDirection::Right => (MOUSEEVENTF_HWHEEL, n),
            ScrollDirection::Left => (MOUSEEVENTF_HWHEEL, -n),
        };
        send(&[move_input(at), mouse_input(0, 0, delta, flag)])
    }

    fn key_chord(&self, keys: &[Key]) -> PlatformResult<()> {
        if user_holds_modifier() {
            return Err(PlatformError::ActionUnsupported(
                "waiting: a modifier key is held down",
            ));
        }
        let vks = keys
            .iter()
            .map(|k| layout_vk(*k))
            .collect::<PlatformResult<Vec<_>>>()?;
        let inputs: Vec<INPUT> = chord_sequence(&vks)
            .into_iter()
            .map(|(v, down)| {
                key_input(
                    v,
                    0,
                    if down {
                        KEYBD_EVENT_FLAGS(0)
                    } else {
                        KEYEVENTF_KEYUP
                    },
                )
            })
            .collect();
        send(&inputs)
    }

    fn type_text(&self, text: &str) -> PlatformResult<()> {
        if text.chars().count() > MAX_TYPED_CHARS {
            return Err(PlatformError::ActionUnsupported(
                "text too long to type key by key",
            ));
        }
        if user_holds_modifier() {
            return Err(PlatformError::ActionUnsupported(
                "waiting: a modifier key is held down",
            ));
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut i = 0;
        while i < units.len() {
            // Keep surrogate pairs in one call.
            let n = if (0xD800..0xDC00).contains(&units[i]) && i + 1 < units.len() {
                2
            } else {
                1
            };
            let mut inputs = Vec::with_capacity(n * 2);
            for &u in &units[i..i + n] {
                inputs.push(key_input(0, u, KEYEVENTF_UNICODE));
                inputs.push(key_input(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
            send(&inputs)?;
            std::thread::sleep(TYPE_PAUSE);
            i += n;
        }
        Ok(())
    }

    fn release_all(&self) -> PlatformResult<()> {
        release_modifiers();
        Ok(())
    }
}

impl WinInput {
    /// Taps one virtual key (media and volume keys), tagged as Juvo's.
    pub(crate) fn virtual_key(&self, vk: u16) -> PlatformResult<()> {
        self.virtual_chord(&[vk])
    }

    /// Presses virtual keys in order and releases them in reverse.
    pub(crate) fn virtual_chord(&self, vks: &[u16]) -> PlatformResult<()> {
        let inputs: Vec<INPUT> = chord_sequence(vks)
            .into_iter()
            .map(|(v, down)| {
                key_input(
                    v,
                    0,
                    if down {
                        KEYBD_EVENT_FLAGS(0)
                    } else {
                        KEYEVENTF_KEYUP
                    },
                )
            })
            .collect();
        send(&inputs)
    }
}
