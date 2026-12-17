//! Hardware tier detection (SPEC §5.7): picks which local models fit.

use serde::{Deserialize, Serialize};

use crate::settings::HardwareTier;

const GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    pub dedicated_vram_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub total_ram_bytes: u64,
    /// Apple silicon: GPU shares system memory (unified).
    pub apple_silicon: bool,
    /// Discrete or integrated adapters with their own memory (Windows).
    pub gpus: Vec<GpuInfo>,
    pub logical_cpus: u32,
}

/// The SPEC's tier rule. The OS reports a little less than the installed
/// RAM, so thresholds leave slack (a "16 GB" machine reports ~15.8 GB).
pub fn tier_for(hw: &HardwareInfo) -> HardwareTier {
    let ram = hw.total_ram_bytes;
    let vram = hw
        .gpus
        .iter()
        .map(|g| g.dedicated_vram_bytes)
        .max()
        .unwrap_or(0);
    if vram >= 8 * GB - GB / 2 || ram >= 30 * GB {
        HardwareTier::T3
    } else if ram >= 15 * GB {
        HardwareTier::T2
    } else {
        HardwareTier::T1
    }
}

/// The tier to use: the user's override if set, otherwise the detected one.
pub fn effective_tier(override_tier: Option<HardwareTier>, hw: &HardwareInfo) -> HardwareTier {
    override_tier.unwrap_or_else(|| tier_for(hw))
}

fn logical_cpus() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

#[cfg(target_os = "macos")]
fn sysctl_u64(name: &str) -> Option<u64> {
    let cname = std::ffi::CString::new(name).ok()?;
    let mut value: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: valid name, out-buffer and length for a scalar sysctl.
    let r = unsafe {
        libc::sysctlbyname(
            cname.as_ptr(),
            (&mut value as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0).then_some(if len == 4 { value & 0xFFFF_FFFF } else { value })
}

/// Reads this machine's hardware.
#[cfg(target_os = "macos")]
pub fn detect() -> HardwareInfo {
    HardwareInfo {
        total_ram_bytes: sysctl_u64("hw.memsize").unwrap_or(0),
        apple_silicon: sysctl_u64("hw.optional.arm64") == Some(1),
        gpus: Vec::new(),
        logical_cpus: logical_cpus(),
    }
}

/// Reads this machine's hardware.
#[cfg(target_os = "windows")]
pub fn detect() -> HardwareInfo {
    use ::windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    use ::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: correctly sized struct.
    let ram = if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
        mem.ullTotalPhys
    } else {
        0
    };
    let mut gpus = Vec::new();
    // SAFETY: standard DXGI enumeration; each call is checked.
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        let mut i = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
            i += 1;
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            gpus.push(GpuInfo {
                name: String::from_utf16_lossy(&desc.Description[..end]),
                dedicated_vram_bytes: desc.DedicatedVideoMemory as u64,
            });
        }
    }
    HardwareInfo {
        total_ram_bytes: ram,
        apple_silicon: false,
        gpus,
        logical_cpus: logical_cpus(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(ram_gb: f64, vram_gb: f64, apple: bool) -> HardwareInfo {
        HardwareInfo {
            total_ram_bytes: (ram_gb * GB as f64) as u64,
            apple_silicon: apple,
            gpus: if vram_gb > 0.0 {
                vec![GpuInfo {
                    name: "GPU".into(),
                    dedicated_vram_bytes: (vram_gb * GB as f64) as u64,
                }]
            } else {
                vec![]
            },
            logical_cpus: 8,
        }
    }

    #[test]
    fn tiers() {
        assert_eq!(tier_for(&hw(8.0, 0.0, false)), HardwareTier::T1);
        assert_eq!(tier_for(&hw(7.8, 2.0, false)), HardwareTier::T1);
        assert_eq!(tier_for(&hw(15.8, 0.0, true)), HardwareTier::T2);
        assert_eq!(tier_for(&hw(16.0, 4.0, false)), HardwareTier::T2);
        assert_eq!(tier_for(&hw(31.9, 0.0, true)), HardwareTier::T3);
        assert_eq!(tier_for(&hw(16.0, 7.9, false)), HardwareTier::T3);
        assert_eq!(tier_for(&hw(8.0, 12.0, false)), HardwareTier::T3);
    }

    #[test]
    fn override_wins() {
        assert_eq!(
            effective_tier(Some(HardwareTier::T1), &hw(64.0, 24.0, false)),
            HardwareTier::T1
        );
        assert_eq!(
            effective_tier(None, &hw(64.0, 0.0, false)),
            HardwareTier::T3
        );
    }

    #[test]
    fn detects_this_machine() {
        let h = detect();
        assert!(h.total_ram_bytes > GB, "RAM should be detected");
        assert!(h.logical_cpus >= 1);
    }
}
