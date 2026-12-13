//! Graphics adapters and monitors via DXGI.

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Microsoft,
    Other(u32),
}

impl GpuVendor {
    pub fn from_pci_id(id: u32) -> Self {
        match id {
            0x10DE => GpuVendor::Nvidia,
            0x1002 | 0x1022 => GpuVendor::Amd,
            0x8086 => GpuVendor::Intel,
            0x1414 => GpuVendor::Microsoft,
            o => GpuVendor::Other(o),
        }
    }

    /// Which hardware encoder family this vendor *may* offer. This is only a
    /// hint for ordering the encoder list — whether an encoder really works
    /// is decided later by actually opening it (Stage 7).
    pub fn encoder_family(self) -> Option<&'static str> {
        match self {
            GpuVendor::Nvidia => Some("nvenc"),
            GpuVendor::Amd => Some("amf"),
            GpuVendor::Intel => Some("qsv"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// GDI device name, e.g. `\\.\DISPLAY1` — stable key for saved sources.
    pub device_name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Rotation in degrees (0, 90, 180, 270).
    pub rotation: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Adapter {
    pub index: u32,
    pub name: String,
    pub vendor: GpuVendor,
    pub device_id: u32,
    pub dedicated_vram_mb: u64,
    /// Software adapter (Microsoft Basic Render Driver).
    pub software: bool,
    pub monitors: Vec<Monitor>,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::from_wide;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
    };

    pub fn adapters() -> Result<Vec<Adapter>> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
        let mut out = Vec::new();
        for i in 0.. {
            let adapter = match unsafe { factory.EnumAdapters1(i) } {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => return Err(e.into()),
            };
            let d = unsafe { adapter.GetDesc1()? };
            let mut monitors = Vec::new();
            for j in 0.. {
                let output = match unsafe { adapter.EnumOutputs(j) } {
                    Ok(o) => o,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => return Err(e.into()),
                };
                let od = unsafe { output.GetDesc()? };
                if !od.AttachedToDesktop.as_bool() {
                    continue;
                }
                let r = od.DesktopCoordinates;
                monitors.push(Monitor {
                    device_name: from_wide(&od.DeviceName),
                    left: r.left,
                    top: r.top,
                    width: (r.right - r.left).max(0) as u32,
                    height: (r.bottom - r.top).max(0) as u32,
                    rotation: match od.Rotation {
                        DXGI_MODE_ROTATION_ROTATE90 => 90,
                        DXGI_MODE_ROTATION_ROTATE180 => 180,
                        DXGI_MODE_ROTATION_ROTATE270 => 270,
                        _ => 0,
                    },
                });
            }
            out.push(Adapter {
                index: i,
                name: from_wide(&d.Description),
                vendor: GpuVendor::from_pci_id(d.VendorId),
                device_id: d.DeviceId,
                dedicated_vram_mb: d.DedicatedVideoMemory as u64 / (1024 * 1024),
                software: (d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0,
                monitors,
            });
        }
        Ok(out)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn adapters() -> Result<Vec<Adapter>> {
        Err(crate::PlatformError::Unsupported)
    }
}

/// All graphics adapters, in DXGI order (index 0 = the one Windows prefers),
/// each with the monitors attached to it.
pub fn adapters() -> Result<Vec<Adapter>> {
    imp::adapters()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_mapping() {
        assert_eq!(
            GpuVendor::from_pci_id(0x10DE).encoder_family(),
            Some("nvenc")
        );
        assert_eq!(GpuVendor::from_pci_id(0x1002).encoder_family(), Some("amf"));
        assert_eq!(GpuVendor::from_pci_id(0x8086).encoder_family(), Some("qsv"));
        assert_eq!(GpuVendor::from_pci_id(0x1414).encoder_family(), None);
    }

    /// On a real Windows machine there is always at least one adapter.
    #[cfg(windows)]
    #[test]
    fn enumerates_adapters() {
        let a = adapters().unwrap();
        assert!(!a.is_empty());
        for ad in &a {
            println!(
                "{} ({:?}, {} MB) monitors={:?}",
                ad.name, ad.vendor, ad.dedicated_vram_mb, ad.monitors
            );
        }
    }
}
