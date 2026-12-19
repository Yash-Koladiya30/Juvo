//! Opening, switching and listing apps and windows on Windows.
//!
//! Installed apps come from the Start menu's own list (`Get-StartApps`,
//! which covers classic and Store apps) and are opened through
//! `shell:AppsFolder\<id>`. The name a person said is only ever compared,
//! never passed to a command.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use ::windows::core::{w, BOOL, HSTRING};
use ::windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
use ::windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use ::windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use ::windows::Win32::UI::Shell::ShellExecuteW;
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow,
    ShowWindow, GWL_EXSTYLE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WS_EX_TOOLWINDOW,
};

use super::uia::{is_cloaked, process_path};
use crate::platform::app_match::{best_match, parse_start_apps, StartApp};
use crate::platform::{
    AppControl, AppId, AppInfo, AppRef, PlatformError, PlatformResult, Rect, WindowId, WindowInfo,
};

const LAUNCH_WAIT: Duration = Duration::from_secs(8);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Default, Clone, Copy)]
pub struct WinApps;

impl WinApps {
    pub fn new() -> Self {
        Self
    }
}

fn not_found() -> PlatformError {
    PlatformError::NotFound("app".into())
}

/// Whether a process token is elevated; `None` when it cannot be read.
fn token_elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    // SAFETY: valid process handle and out-pointer; token closed below.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let mut info = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: buffer and length describe `info`.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut info as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    }
    .is_ok();
    // SAFETY: handle from OpenProcessToken.
    let _ = unsafe { CloseHandle(token) };
    ok.then_some(info.TokenIsElevated != 0)
}

/// A window Juvo cannot act on: its process is elevated and Juvo is not.
/// Anything that cannot be checked counts as elevated.
fn is_elevated(pid: u32) -> bool {
    // SAFETY: pseudo-handle, never closed.
    if token_elevated(unsafe { GetCurrentProcess() }) == Some(true) {
        return false;
    }
    // SAFETY: limited-information handle, closed below.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return true;
    };
    let elevated = token_elevated(h).unwrap_or(true);
    // SAFETY: handle from OpenProcess.
    let _ = unsafe { CloseHandle(h) };
    elevated
}

struct Top {
    hwnd: HWND,
    pid: u32,
    path: String,
    title: String,
}

fn exe_name(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file)
        .to_owned()
}

/// Visible, titled, ordinary top-level windows, front to back.
fn top_windows() -> Vec<Top> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HWND>` passed below.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
        BOOL(1)
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: callback only pushes into `all`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    all.into_iter()
        .filter(|&h| unsafe { IsWindowVisible(h) }.as_bool() && !is_cloaked(h))
        // SAFETY: plain style query on a valid handle.
        .filter(|&h| unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0 == 0)
        .filter_map(|hwnd| {
            let mut buf = [0u16; 512];
            // SAFETY: buffer length is passed by the wrapper.
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) }.max(0) as usize;
            if n == 0 {
                return None;
            }
            let mut pid = 0u32;
            // SAFETY: valid window handle and out-pointer.
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            // Elevated processes may hide their path; keep the window anyway.
            let path = process_path(pid).unwrap_or_else(|| format!("pid:{pid}"));
            Some(Top {
                hwnd,
                pid,
                path,
                title: String::from_utf16_lossy(&buf[..n]),
            })
        })
        .collect()
}

fn app_info(t: &Top) -> AppInfo {
    AppInfo {
        id: AppId(t.path.clone()),
        name: exe_name(&t.path),
        pid: t.pid,
    }
}

fn same_app(path: &str, id: &AppId) -> bool {
    path.eq_ignore_ascii_case(&id.0)
}

fn bring_forward(hwnd: HWND) -> PlatformResult<()> {
    // SAFETY: plain window calls on a valid handle.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() {
            Ok(())
        } else {
            Err(PlatformError::Os(
                "Windows did not allow switching to that app".into(),
            ))
        }
    }
}

/// The Start menu's app list, asked from Windows itself.
fn start_apps() -> PlatformResult<Vec<StartApp>> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let exe = format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe");
    let out = Command::new(exe)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| PlatformError::Os(format!("app list: {e}")))?;
    Ok(parse_start_apps(&String::from_utf8_lossy(&out.stdout)))
}

fn shell_open(target: &str) -> PlatformResult<()> {
    // SAFETY: valid, NUL-terminated strings for the duration of the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// Waits for a window that was not there before and reports its app.
fn wait_new_window(before: &[isize], fallback: AppInfo) -> AppInfo {
    let end = Instant::now() + LAUNCH_WAIT;
    loop {
        if let Some(t) = top_windows()
            .iter()
            .find(|t| !before.contains(&(t.hwnd.0 as isize)))
        {
            return AppInfo {
                name: fallback.name,
                ..app_info(t)
            };
        }
        if Instant::now() >= end {
            // Launch was accepted; the caller's next look at the screen decides.
            return fallback;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl AppControl for WinApps {
    fn launch(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let tops = top_windows();
        let before: Vec<isize> = tops.iter().map(|t| t.hwnd.0 as isize).collect();
        match app {
            AppRef::Id(id) => {
                if let Some(t) = tops.iter().find(|t| same_app(&t.path, id)) {
                    bring_forward(t.hwnd)?;
                    return Ok(app_info(t));
                }
                let fallback = AppInfo {
                    id: id.clone(),
                    name: exe_name(&id.0),
                    pid: 0,
                };
                let is_exe = id.0.to_ascii_lowercase().ends_with(".exe")
                    && std::path::Path::new(&id.0).is_absolute();
                if is_exe && std::path::Path::new(&id.0).is_file() {
                    shell_open(&id.0)?;
                } else {
                    let known = start_apps()?
                        .into_iter()
                        .find(|a| a.id == id.0)
                        .ok_or_else(not_found)?;
                    shell_open(&format!(r"shell:AppsFolder\{}", known.id))?;
                }
                Ok(wait_new_window(&before, fallback))
            }
            AppRef::Name(name) => {
                let names: Vec<String> = tops.iter().map(|t| exe_name(&t.path)).collect();
                if let Some(n) = best_match(&names, name) {
                    bring_forward(tops[n].hwnd)?;
                    return Ok(app_info(&tops[n]));
                }
                let installed = start_apps()?;
                let names: Vec<&str> = installed.iter().map(|a| a.name.as_str()).collect();
                let found = &installed[best_match(&names, name).ok_or_else(not_found)?];
                shell_open(&format!(r"shell:AppsFolder\{}", found.id))?;
                let fallback = AppInfo {
                    id: AppId(found.id.clone()),
                    name: found.name.clone(),
                    pid: 0,
                };
                Ok(wait_new_window(&before, fallback))
            }
        }
    }

    fn activate(&self, app: &AppId) -> PlatformResult<()> {
        let tops = top_windows();
        let t = tops
            .iter()
            .find(|t| same_app(&t.path, app))
            .ok_or_else(|| PlatformError::NotFound("app not running".into()))?;
        bring_forward(t.hwnd)
    }

    fn quit(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let me = std::process::id();
        let tops: Vec<Top> = top_windows().into_iter().filter(|t| t.pid != me).collect();
        let found = match app {
            AppRef::Id(id) => tops.iter().position(|t| same_app(&t.path, id)),
            AppRef::Name(name) => {
                let names: Vec<String> = tops.iter().map(|t| exe_name(&t.path)).collect();
                best_match(&names, name)
            }
        };
        let pid = tops[found.ok_or_else(not_found)?].pid;
        if is_elevated(pid) {
            return Err(PlatformError::Os(
                "that app runs as administrator; Juvo cannot close it".into(),
            ));
        }
        // Like pressing each window's close button: the app may ask to save.
        let mut asked = 0;
        for t in tops.iter().filter(|t| t.pid == pid) {
            // SAFETY: a valid top-level window; WM_CLOSE takes no arguments.
            if unsafe { PostMessageW(Some(t.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() {
                asked += 1;
            }
        }
        if asked == 0 {
            return Err(PlatformError::Os("the app did not close".into()));
        }
        let first = tops.iter().find(|t| t.pid == pid).ok_or_else(not_found)?;
        Ok(app_info(first))
    }

    fn running_apps(&self) -> PlatformResult<Vec<AppInfo>> {
        let mut out: Vec<AppInfo> = Vec::new();
        for t in top_windows() {
            if !out.iter().any(|a| a.pid == t.pid) {
                out.push(app_info(&t));
            }
        }
        Ok(out)
    }

    fn windows(&self) -> PlatformResult<Vec<WindowInfo>> {
        // SAFETY: no preconditions.
        let foreground = unsafe { GetForegroundWindow() };
        Ok(top_windows()
            .into_iter()
            .filter_map(|t| {
                let mut r = RECT::default();
                // SAFETY: valid handle and out-pointer.
                unsafe { GetWindowRect(t.hwnd, &mut r) }.ok()?;
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                (w > 0 && h > 0).then(|| WindowInfo {
                    id: WindowId(t.hwnd.0 as usize as u64),
                    app: AppId(t.path.clone()),
                    pid: t.pid,
                    title: t.title.clone(),
                    bounds: Rect::new(
                        f64::from(r.left),
                        f64::from(r.top),
                        f64::from(w),
                        f64::from(h),
                    ),
                    focused: t.hwnd == foreground,
                    elevated: is_elevated(t.pid),
                })
            })
            .collect())
    }

    fn focused_window(&self) -> PlatformResult<Option<WindowInfo>> {
        Ok(self.windows()?.into_iter().find(|w| w.focused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_names() {
        assert_eq!(
            exe_name(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            "chrome"
        );
        assert_eq!(exe_name("pid:42"), "pid:42");
    }

    #[test]
    fn this_process_can_be_checked() {
        // SAFETY: pseudo-handle, never closed.
        assert!(token_elevated(unsafe { GetCurrentProcess() }).is_some());
        assert!(WinApps::new()
            .activate(&AppId(r"C:\no\such\app.exe".into()))
            .is_err());
    }

    /// Lists real apps and windows; changes nothing. Manual:
    /// `cargo test -p juvo-core win_apps_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the real app and window list; run manually"]
    fn win_apps_smoke() {
        let apps = WinApps::new();
        let windows = apps.windows().unwrap();
        assert!(windows.iter().filter(|w| w.focused).count() <= 1);
        let installed = start_apps().unwrap();
        assert!(best_match(
            &installed
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            "notepad"
        )
        .is_some());
        eprintln!(
            "{} apps, {} windows, {} installed",
            apps.running_apps().unwrap().len(),
            windows.len(),
            installed.len()
        );
    }
}
