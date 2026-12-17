//! Screen capture with Windows.Graphics.Capture (Windows 10 1903+).
//!
//! One-shot: create a free-threaded frame pool, take the first frame, copy it
//! to a CPU-readable staging texture and return tightly packed BGRA8.
//! Juvo's own overlay windows exclude themselves with
//! `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (see the Overlay impl).

use std::time::{Duration, Instant};

use ::windows::core::{Interface, BOOL};
use ::windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use ::windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use ::windows::Graphics::DirectX::DirectXPixelFormat;
use ::windows::Win32::Foundation::{HWND, LPARAM, RECT};
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use ::windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use ::windows::Win32::Graphics::Dxgi::IDXGIDevice;
use ::windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use ::windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use ::windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use ::windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::platform::{
    CaptureTarget, DisplayId, DisplayInfo, Frame, PlatformError, PlatformResult, Rect, ScreenSource,
};

const TIMEOUT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(4);
/// `MONITORINFOF_PRIMARY`.
const MONITOR_PRIMARY: u32 = 1;

/// Windows.Graphics.Capture-backed [`ScreenSource`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WinScreenSource;

impl WinScreenSource {
    pub fn new() -> Self {
        Self
    }
}

fn os(context: &'static str) -> impl Fn(::windows::core::Error) -> PlatformError {
    move |e| PlatformError::Os(format!("{context}: 0x{:08X}", e.code().0))
}

fn rect(r: RECT) -> Rect {
    Rect::new(
        r.left as f64,
        r.top as f64,
        (r.right - r.left) as f64,
        (r.bottom - r.top) as f64,
    )
}

/// `DisplayId` is the HMONITOR value truncated to 32 bits; HMONITORs are
/// small handle values, stable while the monitor stays connected.
fn monitor_id(m: HMONITOR) -> DisplayId {
    DisplayId(m.0 as usize as u32)
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HMONITOR>` passed below, alive for the call.
        let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        list.push(m);
        BOOL(1)
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only touches `list`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list
}

fn display_info(m: HMONITOR) -> Option<DisplayInfo> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a correctly sized MONITORINFO.
    if !unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
        return None;
    }
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: valid monitor and out-pointers.
    let scale = match unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } {
        Ok(()) => dx as f64 / 96.0,
        Err(_) => 1.0,
    };
    Some(DisplayInfo {
        id: monitor_id(m),
        bounds: rect(info.rcMonitor),
        scale,
        primary: info.dwFlags & MONITOR_PRIMARY != 0,
    })
}

fn d3d_device() -> PlatformResult<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice)> {
    let mut device = None;
    let mut context = None;
    // SAFETY: standard device creation with out-params.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(os("D3D11CreateDevice"))?;
    let device = device.ok_or_else(|| PlatformError::Os("no D3D11 device".into()))?;
    let context = context.ok_or_else(|| PlatformError::Os("no D3D11 context".into()))?;
    // The free-threaded frame pool touches the device from its own thread.
    let mt: ID3D11Multithread = context.cast().map_err(os("ID3D11Multithread"))?;
    // SAFETY: valid interface; the previous state is not needed.
    let _ = unsafe { mt.SetMultithreadProtected(true) };
    let dxgi: IDXGIDevice = device.cast().map_err(os("IDXGIDevice"))?;
    // SAFETY: valid DXGI device.
    let winrt =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }.map_err(os("WinRT device"))?;
    let winrt: IDirect3DDevice = winrt.cast().map_err(os("IDirect3DDevice"))?;
    Ok((device, context, winrt))
}

fn capture_item(target: CaptureTarget) -> PlatformResult<GraphicsCaptureItem> {
    let interop = ::windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
        .map_err(os("capture interop"))?;
    // SAFETY: handles come from the OS enumeration / window list.
    unsafe {
        match target {
            CaptureTarget::Display(id) => {
                let m = monitors()
                    .into_iter()
                    .find(|m| monitor_id(*m) == id)
                    .ok_or_else(|| PlatformError::NotFound(format!("display {}", id.0)))?;
                interop.CreateForMonitor(m).map_err(os("CreateForMonitor"))
            }
            CaptureTarget::Window(id) => {
                let hwnd = HWND(id.0 as usize as *mut _);
                interop.CreateForWindow(hwnd).map_err(os("CreateForWindow"))
            }
        }
    }
}

/// Copies a GPU texture into a tightly packed BGRA8 buffer.
fn read_texture(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
) -> PlatformResult<(u32, u32, Vec<u8>)> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: valid texture and out-param.
    unsafe { texture.GetDesc(&mut desc) };
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    desc.MiscFlags = 0;
    let mut staging = None;
    // SAFETY: valid description; out-param.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging)) }
        .map_err(os("staging texture"))?;
    let staging = staging.ok_or_else(|| PlatformError::Os("no staging texture".into()))?;
    let (w, h) = (desc.Width as usize, desc.Height as usize);
    let mut out = vec![0u8; w * h * 4];
    // SAFETY: same-size textures; mapped memory is read within RowPitch bounds and unmapped.
    unsafe {
        context.CopyResource(&staging, texture);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(os("Map"))?;
        let src = mapped.pData as *const u8;
        for row in 0..h {
            let from = std::slice::from_raw_parts(src.add(row * mapped.RowPitch as usize), w * 4);
            out[row * w * 4..(row + 1) * w * 4].copy_from_slice(from);
        }
        context.Unmap(&staging, 0);
    }
    Ok((w as u32, h as u32, out))
}

impl ScreenSource for WinScreenSource {
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> {
        Ok(monitors().into_iter().filter_map(display_info).collect())
    }

    fn capture(&self, target: CaptureTarget) -> PlatformResult<Frame> {
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(PlatformError::Unsupported(
                "screen capture needs Windows 10 1903 or later",
            ));
        }
        let item = capture_item(target)?;
        let size = item.Size().map_err(os("item size"))?;
        // Minimised or mid-resize windows report an empty size.
        if size.Width <= 0 || size.Height <= 0 {
            return Err(PlatformError::NotFound("nothing visible to capture".into()));
        }
        let (device, context, winrt) = d3d_device()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )
        .map_err(os("frame pool"))?;
        let session = pool
            .CreateCaptureSession(&item)
            .map_err(os("capture session"))?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        // Windows 11 only; older systems keep the yellow border.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture().map_err(os("StartCapture"))?;

        let start = Instant::now();
        let frame = loop {
            if let Ok(f) = pool.TryGetNextFrame() {
                break f;
            }
            if start.elapsed() > TIMEOUT {
                let _ = session.Close();
                let _ = pool.Close();
                return Err(PlatformError::Timeout);
            }
            std::thread::sleep(POLL);
        };
        let surface = frame.Surface().map_err(os("frame surface"))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(os("dxgi access"))?;
        // SAFETY: the surface wraps an ID3D11Texture2D.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(os("texture"))?;
        let result = read_texture(&device, &context, &texture);
        let _ = frame.Close();
        let _ = session.Close();
        let _ = pool.Close();
        let (width, height, pixels) = result?;

        let bounds = match target {
            CaptureTarget::Display(id) => self
                .displays()?
                .into_iter()
                .find(|d| d.id == id)
                .map(|d| d.bounds)
                .unwrap_or(Rect::new(0.0, 0.0, width as f64, height as f64)),
            CaptureTarget::Window(_) => Rect::new(0.0, 0.0, width as f64, height as f64),
        };
        Ok(Frame {
            target,
            width,
            height,
            bounds,
            pixels: pixels.into(),
            captured_at: Instant::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_displays() {
        let displays = WinScreenSource::new().displays().unwrap();
        for d in &displays {
            assert!(d.scale >= 1.0);
            assert!(!d.bounds.is_empty());
        }
        assert!(displays.iter().filter(|d| d.primary).count() <= 1);
    }

    /// Captures the real screen. Run manually on Windows:
    /// `cargo test -p juvo-core win_capture_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "captures the real screen; run manually"]
    fn win_capture_smoke() {
        let src = WinScreenSource::new();
        let main = src
            .displays()
            .unwrap()
            .into_iter()
            .find(|d| d.primary)
            .unwrap();
        let start = Instant::now();
        let f = src.capture(CaptureTarget::Display(main.id)).unwrap();
        assert!(f.is_well_formed());
        assert_eq!(f.width as f64, main.bounds.width);
        eprintln!("captured {}x{} in {:?}", f.width, f.height, start.elapsed());
    }
}
