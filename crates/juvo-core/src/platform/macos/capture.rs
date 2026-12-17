//! Screen capture with ScreenCaptureKit (`SCScreenshotManager`, macOS 14+).
//!
//! Juvo's own windows (the Juvo Bar and overlays) are excluded from display
//! captures by excluding Juvo's process. Frames are returned in memory only.

use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDirectDisplayID, CGDisplayBounds,
    CGDisplayCopyDisplayMode, CGDisplayMode, CGGetActiveDisplayList, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGMainDisplayID, CGPreflightScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCRunningApplication, SCScreenshotManager, SCShareableContent,
    SCStreamConfiguration, SCWindow,
};

use super::SendBox;
use crate::platform::{
    CaptureTarget, DisplayId, DisplayInfo, Frame, Permission, PlatformError, PlatformResult, Rect,
    ScreenSource,
};

const TIMEOUT: Duration = Duration::from_secs(5);
/// `kCVPixelFormatType_32BGRA`.
const PIXEL_FORMAT_BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const MAX_DISPLAYS: usize = 16;

/// ScreenCaptureKit-backed [`ScreenSource`].
#[derive(Debug, Default, Clone, Copy)]
pub struct MacScreenSource;

impl MacScreenSource {
    pub fn new() -> Self {
        Self
    }
}

fn rect(r: CGRect) -> Rect {
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

fn ensure_supported() -> PlatformResult<()> {
    if !objc2::available!(macos = 14.0) {
        return Err(PlatformError::Unsupported(
            "screen capture needs macOS 14 or later",
        ));
    }
    if !CGPreflightScreenCaptureAccess() {
        return Err(PlatformError::PermissionDenied(Permission::ScreenRecording));
    }
    Ok(())
}

fn display_info(id: CGDirectDisplayID) -> DisplayInfo {
    let bounds = rect(CGDisplayBounds(id));
    let mode = CGDisplayCopyDisplayMode(id);
    let pixel_width = CGDisplayMode::pixel_width(mode.as_deref()) as f64;
    let scale = if bounds.width > 0.0 && pixel_width > 0.0 {
        pixel_width / bounds.width
    } else {
        1.0
    };
    DisplayInfo {
        id: DisplayId(id),
        bounds,
        scale,
        primary: id == CGMainDisplayID(),
    }
}

fn active_displays() -> PlatformResult<Vec<DisplayInfo>> {
    let mut ids = [0 as CGDirectDisplayID; MAX_DISPLAYS];
    let mut count = 0u32;
    // SAFETY: both pointers are valid for MAX_DISPLAYS / one element.
    let err = unsafe { CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count) };
    if err.0 != 0 {
        return Err(PlatformError::Os(format!(
            "CGGetActiveDisplayList failed ({})",
            err.0
        )));
    }
    Ok(ids[..count as usize]
        .iter()
        .map(|&id| display_info(id))
        .collect())
}

fn shareable_content() -> PlatformResult<Retained<SCShareableContent>> {
    let (tx, rx) = mpsc::sync_channel::<Option<SendBox<Retained<SCShareableContent>>>>(1);
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, _err: *mut NSError| {
            // SAFETY: ScreenCaptureKit passes a valid object or null.
            let content = unsafe { Retained::retain(content) }.map(SendBox);
            let _ = tx.send(content);
        },
    );
    // SAFETY: the block matches the documented completion handler signature.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, true, &handler,
        );
    }
    match rx.recv_timeout(TIMEOUT) {
        Ok(Some(SendBox(c))) => Ok(c),
        Ok(None) => Err(PlatformError::PermissionDenied(Permission::ScreenRecording)),
        Err(_) => Err(PlatformError::Timeout),
    }
}

fn own_apps(content: &SCShareableContent) -> Retained<NSArray<SCRunningApplication>> {
    let pid = std::process::id() as i32;
    // SAFETY: plain property reads on a valid SCShareableContent.
    let apps: Vec<Retained<SCRunningApplication>> = unsafe { content.applications() }
        .iter()
        .filter(|a| unsafe { a.processID() } == pid)
        .collect();
    NSArray::from_retained_slice(&apps)
}

fn find_window(content: &SCShareableContent, id: u64) -> Option<Retained<SCWindow>> {
    // SAFETY: plain property reads on a valid SCShareableContent.
    unsafe { content.windows() }
        .iter()
        .find(|w| u64::from(unsafe { w.windowID() }) == id)
}

fn screenshot(
    filter: &SCContentFilter,
    width: u32,
    height: u32,
) -> PlatformResult<CFRetained<CGImage>> {
    // SAFETY: configuring a freshly created SCStreamConfiguration.
    let config = unsafe {
        let c = SCStreamConfiguration::new();
        c.setWidth(width as usize);
        c.setHeight(height as usize);
        c.setPixelFormat(PIXEL_FORMAT_BGRA);
        c.setShowsCursor(false);
        c
    };
    let (tx, rx) = mpsc::sync_channel::<Option<SendBox<CFRetained<CGImage>>>>(1);
    let handler = RcBlock::new(move |image: *mut CGImage, _err: *mut NSError| {
        // SAFETY: ScreenCaptureKit passes a valid CGImage or null; we retain it.
        let image = NonNull::new(image).map(|p| SendBox(unsafe { CFRetained::retain(p) }));
        let _ = tx.send(image);
    });
    // SAFETY: valid filter/config; block matches the documented signature.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            filter,
            &config,
            Some(&handler),
        );
    }
    match rx.recv_timeout(TIMEOUT) {
        Ok(Some(SendBox(img))) => Ok(img),
        Ok(None) => Err(PlatformError::Os("screenshot failed".into())),
        Err(_) => Err(PlatformError::Timeout),
    }
}

/// Draws a CGImage into a tightly packed BGRA8 buffer.
fn to_bgra(image: &CGImage) -> PlatformResult<(u32, u32, Vec<u8>)> {
    let w = CGImage::width(Some(image));
    let h = CGImage::height(Some(image));
    let mut buf = vec![0u8; w * h * 4];
    let space = CGColorSpace::new_device_rgb();
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    {
        // SAFETY: `buf` is w*h*4 bytes, matching width/height/bytes_per_row,
        // and outlives the context, which is dropped at the end of this block.
        let ctx = unsafe {
            CGBitmapContextCreate(
                buf.as_mut_ptr().cast(),
                w,
                h,
                8,
                w * 4,
                space.as_deref(),
                info,
            )
        }
        .ok_or_else(|| PlatformError::Os("could not create bitmap context".into()))?;
        let full = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
        CGContext::draw_image(Some(&ctx), full, Some(image));
    }
    Ok((w as u32, h as u32, buf))
}

impl ScreenSource for MacScreenSource {
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> {
        active_displays()
    }

    fn capture(&self, target: CaptureTarget) -> PlatformResult<Frame> {
        ensure_supported()?;
        let content = shareable_content()?;
        let (filter, bounds, scale) = match target {
            CaptureTarget::Display(id) => {
                // SAFETY: plain property reads on a valid SCShareableContent.
                let display = unsafe { content.displays() }
                    .iter()
                    .find(|d| unsafe { d.displayID() } == id.0)
                    .ok_or_else(|| PlatformError::NotFound(format!("display {}", id.0)))?;
                let info = display_info(id.0);
                let exclude = own_apps(&content);
                // SAFETY: valid display and arrays.
                let filter = unsafe {
                    SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                        SCContentFilter::alloc(),
                        &display,
                        &exclude,
                        &NSArray::new(),
                    )
                };
                (filter, info.bounds, info.scale)
            }
            CaptureTarget::Window(id) => {
                let window = find_window(&content, id.0)
                    .ok_or_else(|| PlatformError::NotFound(format!("window {}", id.0)))?;
                // SAFETY: plain property read on a valid SCWindow.
                let bounds = rect(unsafe { window.frame() });
                let center = bounds.center();
                let scale = active_displays()?
                    .into_iter()
                    .find(|d| d.bounds.contains(center))
                    .map_or(1.0, |d| d.scale);
                // SAFETY: valid window.
                let filter = unsafe {
                    SCContentFilter::initWithDesktopIndependentWindow(
                        SCContentFilter::alloc(),
                        &window,
                    )
                };
                (filter, bounds, scale)
            }
        };
        let width = (bounds.width * scale).round().max(1.0) as u32;
        let height = (bounds.height * scale).round().max(1.0) as u32;
        let image = screenshot(&filter, width, height)?;
        let (w, h, pixels) = to_bgra(&image)?;
        Ok(Frame {
            target,
            width: w,
            height: h,
            bounds,
            pixels: pixels.into(),
            captured_at: Instant::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eyes::ChangeDetector;

    #[test]
    fn pixel_format_fourcc() {
        assert_eq!(PIXEL_FORMAT_BGRA, 0x4247_5241);
    }

    /// Reads display geometry only; needs no permission and captures nothing.
    #[test]
    fn lists_displays() {
        let displays = MacScreenSource::new().displays().unwrap();
        // CI runners and headless Macs may have zero or more displays.
        for d in &displays {
            assert!(d.scale >= 1.0);
            assert!(!d.bounds.is_empty());
        }
        assert!(displays.iter().filter(|d| d.primary).count() <= 1);
    }

    /// Captures the real screen. Needs Screen Recording permission. Run manually:
    /// `cargo test -p juvo-core mac_capture_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "captures the real screen; run manually"]
    fn mac_capture_smoke() {
        let src = MacScreenSource::new();
        let main = src
            .displays()
            .unwrap()
            .into_iter()
            .find(|d| d.primary)
            .unwrap();
        let start = Instant::now();
        let f = src.capture(CaptureTarget::Display(main.id)).unwrap();
        let took = start.elapsed();
        assert!(f.is_well_formed());
        assert_eq!(f.width, (main.bounds.width * main.scale).round() as u32);
        assert!(
            f.pixels.chunks(4).any(|p| p[..3] != [0, 0, 0]),
            "frame is all black"
        );
        let mut d = ChangeDetector::new();
        assert!(d.observe(&f).changed);
        // Only sizes and timing are printed: never pixel content.
        eprintln!("captured {}x{} in {took:?}", f.width, f.height);
    }
}
