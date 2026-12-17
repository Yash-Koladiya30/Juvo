//! Input sent to one process with window messages (`TargetedInput`), so the
//! user's pointer and focus are untouched. Raw `SendInput` lives in M1's
//! input-robustness task.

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
