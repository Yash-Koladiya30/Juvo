//! Opening, switching and listing apps and windows on macOS.
//!
//! Apps are found by scanning the standard Applications folders and opened
//! with `/usr/bin/open` on the resolved bundle path or bundle id — the name
//! a person said is only ever compared, never passed to a command.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication,
    NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGRect};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowNumber, kCGWindowOwnerPID,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};

use crate::platform::app_match::best_match;
use crate::platform::{
    AppControl, AppId, AppInfo, AppRef, PlatformError, PlatformResult, Rect, WindowId, WindowInfo,
};

const LAUNCH_WAIT: Duration = Duration::from_secs(8);

#[derive(Debug, Default, Clone, Copy)]
pub struct MacApps;

impl MacApps {
    pub fn new() -> Self {
        Self
    }
}

fn info(app: &NSRunningApplication) -> Option<AppInfo> {
    let pid = u32::try_from(app.processIdentifier()).ok()?;
    let name = app.localizedName()?.to_string();
    // Apps without a bundle id (rare, unbundled tools) are keyed by pid.
    let id = app
        .bundleIdentifier()
        .map_or_else(|| format!("pid:{pid}"), |b| b.to_string());
    Some(AppInfo {
        id: AppId(id),
        name,
        pid,
    })
}

fn regular_apps() -> Vec<(Retained<NSRunningApplication>, AppInfo)> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|a| info(&a).map(|i| (a, i)))
        .collect()
}

fn bring_forward(app: &NSRunningApplication) -> PlatformResult<()> {
    if app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows) {
        Ok(())
    } else {
        Err(PlatformError::Os(
            "the app could not be brought to the front".into(),
        ))
    }
}

fn app_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices/Applications",
        // Finder and a few system apps live here; not searched deeper.
        "/System/Library/CoreServices",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Applications"));
    }
    dirs
}

/// Installed app bundles: (name without ".app", path). Looks one folder
/// deep as well, for suites such as "Microsoft Office/Word.app".
pub(crate) fn installed_in(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    fn bundle(p: &Path) -> Option<(String, PathBuf)> {
        let is_app = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"));
        let name = p.file_stem()?.to_str()?;
        (is_app && !name.starts_with('.')).then(|| (name.to_owned(), p.to_path_buf()))
    }
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if let Some(b) = bundle(&path) {
                out.push(b);
            } else if path.is_dir() && dir.as_os_str() != "/System/Library/CoreServices" {
                let Ok(inner) = std::fs::read_dir(&path) else {
                    continue;
                };
                out.extend(inner.flatten().filter_map(|e| bundle(&e.path())));
            }
        }
    }
    out
}

fn valid_bundle_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

fn open(args: &[&std::ffi::OsStr]) -> PlatformResult<()> {
    let status = Command::new("/usr/bin/open")
        .args(args)
        .status()
        .map_err(|e| PlatformError::Os(format!("open: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::NotFound("app".into()))
    }
}

/// Waits until a running app satisfies `found`, then brings it forward.
fn wait_running(found: impl Fn(&AppInfo) -> bool, fallback: AppInfo) -> AppInfo {
    let end = Instant::now() + LAUNCH_WAIT;
    loop {
        if let Some((app, i)) = regular_apps().into_iter().find(|(_, i)| found(i)) {
            let _ = bring_forward(&app);
            return i;
        }
        if Instant::now() >= end {
            // Launch was accepted; the caller's next look at the screen decides.
            return fallback;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl AppControl for MacApps {
    fn launch(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let running = regular_apps();
        match app {
            AppRef::Id(id) => {
                if let Some((a, i)) = running.iter().find(|(_, i)| &i.id == id) {
                    bring_forward(a)?;
                    return Ok(i.clone());
                }
                if !valid_bundle_id(&id.0) {
                    return Err(PlatformError::NotFound("app".into()));
                }
                open(&["-b".as_ref(), id.0.as_ref()])?;
                let fallback = AppInfo {
                    id: id.clone(),
                    name: id.0.clone(),
                    pid: 0,
                };
                Ok(wait_running(|i| &i.id == id, fallback))
            }
            AppRef::Name(name) => {
                let names: Vec<&str> = running.iter().map(|(_, i)| i.name.as_str()).collect();
                if let Some(n) = best_match(&names, name) {
                    bring_forward(&running[n].0)?;
                    return Ok(running[n].1.clone());
                }
                let installed = installed_in(&app_dirs());
                let names: Vec<&str> = installed.iter().map(|(n, _)| n.as_str()).collect();
                let n = best_match(&names, name)
                    .ok_or_else(|| PlatformError::NotFound("app".into()))?;
                let (found_name, path) = &installed[n];
                open(&["-a".as_ref(), path.as_os_str()])?;
                let fallback = AppInfo {
                    id: AppId(format!("path:{}", path.display())),
                    name: found_name.clone(),
                    pid: 0,
                };
                let before: Vec<u32> = running.iter().map(|(_, i)| i.pid).collect();
                let wanted = found_name.clone();
                Ok(wait_running(
                    move |i| {
                        !before.contains(&i.pid)
                            && best_match(&[i.name.as_str()], &wanted).is_some()
                    },
                    fallback,
                ))
            }
        }
    }

    fn activate(&self, app: &AppId) -> PlatformResult<()> {
        let running = regular_apps();
        let (a, _) = running
            .iter()
            .find(|(_, i)| &i.id == app)
            .ok_or_else(|| PlatformError::NotFound("app not running".into()))?;
        bring_forward(a)
    }

    fn quit(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let me = std::process::id();
        let running: Vec<_> = regular_apps()
            .into_iter()
            .filter(|(_, i)| i.pid != me)
            .collect();
        let found = match app {
            AppRef::Id(id) => running.iter().position(|(_, i)| &i.id == id),
            AppRef::Name(name) => {
                let names: Vec<&str> = running.iter().map(|(_, i)| i.name.as_str()).collect();
                best_match(&names, name)
            }
        };
        let (a, i) = &running[found.ok_or_else(|| PlatformError::NotFound("app".into()))?];
        // The same as the app's own Quit: it may ask to save, or refuse.
        if a.terminate() {
            Ok(i.clone())
        } else {
            Err(PlatformError::Os("the app did not quit".into()))
        }
    }

    fn running_apps(&self) -> PlatformResult<Vec<AppInfo>> {
        Ok(regular_apps().into_iter().map(|(_, i)| i).collect())
    }

    fn windows(&self) -> PlatformResult<Vec<WindowInfo>> {
        let options =
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        let Some(list) = CGWindowListCopyWindowInfo(options, 0) else {
            return Err(PlatformError::Os("window list unavailable".into()));
        };
        let apps = regular_apps();
        let front_pid = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|a| u32::try_from(a.processIdentifier()).ok());
        // SAFETY: documented to be an array of dictionaries keyed by strings.
        let dicts = unsafe { list.cast_unchecked::<CFDictionary>() };
        let mut out = Vec::new();
        let mut front_seen = false;
        for d in dicts.iter() {
            // SAFETY: values are CF objects; each is type-checked below.
            let d = unsafe { d.cast_unchecked::<CFString, CFType>() };
            // SAFETY: reading immutable CoreGraphics key constants.
            let (k_layer, k_pid, k_num, k_bounds, k_name) = unsafe {
                (
                    kCGWindowLayer,
                    kCGWindowOwnerPID,
                    kCGWindowNumber,
                    kCGWindowBounds,
                    kCGWindowName,
                )
            };
            let number = |k: &CFString| d.get(k)?.downcast_ref::<CFNumber>()?.as_i64();
            // Layer 0 is ordinary app windows (no menu bar, Dock or overlays).
            if number(k_layer) != Some(0) {
                continue;
            }
            let (Some(pid), Some(id)) = (number(k_pid), number(k_num)) else {
                continue;
            };
            let Ok(pid) = u32::try_from(pid) else {
                continue;
            };
            let Some((_, app)) = apps.iter().find(|(_, i)| i.pid == pid) else {
                continue;
            };
            let mut rect = CGRect::default();
            let ok = d
                .get(k_bounds)
                .and_then(|b| b.downcast::<CFDictionary>().ok())
                .is_some_and(|b| {
                    // SAFETY: valid dictionary and out-pointer.
                    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&b), &mut rect) }
                });
            if !ok || rect.size.width < 1.0 || rect.size.height < 1.0 {
                continue;
            }
            // Titles need Screen Recording permission; empty without it.
            let title = d
                .get(k_name)
                .and_then(|n| n.downcast_ref::<CFString>().map(ToString::to_string))
                .unwrap_or_default();
            let focused = !front_seen && Some(pid) == front_pid;
            front_seen |= focused;
            out.push(WindowInfo {
                id: WindowId(id as u64),
                app: app.id.clone(),
                pid,
                title,
                bounds: Rect::new(
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ),
                focused,
                // macOS has no elevated app windows in the Windows sense.
                elevated: false,
            });
        }
        Ok(out)
    }

    fn focused_window(&self) -> PlatformResult<Option<WindowInfo>> {
        Ok(self.windows()?.into_iter().find(|w| w.focused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_bundles_one_folder_deep() {
        let dir = tempfile::tempdir().unwrap();
        for p in [
            "Notes.app",
            "Suite/Word.app",
            "Suite/Deep/Hidden.app",
            ".Trash.app",
            "readme.txt",
        ] {
            let path = dir.path().join(p);
            if p.ends_with(".app") {
                std::fs::create_dir_all(&path).unwrap();
            } else {
                std::fs::write(&path, "").unwrap();
            }
        }
        let mut names: Vec<String> =
            installed_in(&[dir.path().to_path_buf(), dir.path().join("missing")])
                .into_iter()
                .map(|(n, _)| n)
                .collect();
        names.sort();
        assert_eq!(names, vec!["Notes", "Word"]);
    }

    #[test]
    fn bundle_ids_cannot_be_options_or_paths() {
        assert!(valid_bundle_id("com.apple.TextEdit"));
        assert!(!valid_bundle_id("-a"));
        assert!(!valid_bundle_id("com.x/../y"));
        assert!(!valid_bundle_id(""));
    }

    #[test]
    fn unknown_apps_are_not_found() {
        let r = MacApps::new().launch(&AppRef::Name("No Such App 7Q9".into()));
        assert_eq!(r, Err(PlatformError::NotFound("app".into())));
        let r = MacApps::new().launch(&AppRef::Id(AppId("--args".into())));
        assert_eq!(r, Err(PlatformError::NotFound("app".into())));
        assert!(MacApps::new()
            .activate(&AppId("com.example.not-running".into()))
            .is_err());
    }

    /// Lists real apps and windows; changes nothing. Manual:
    /// `cargo test -p juvo-core mac_apps_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the real app and window list; run manually"]
    fn mac_apps_smoke() {
        let apps = MacApps::new();
        let running = apps.running_apps().unwrap();
        assert!(running.iter().any(|a| a.id.0 == "com.apple.finder"));
        let windows = apps.windows().unwrap();
        assert!(windows.iter().filter(|w| w.focused).count() <= 1);
        eprintln!(
            "{} apps, {} windows, focused: {}",
            running.len(),
            windows.len(),
            apps.focused_window().unwrap().is_some()
        );
    }
}
