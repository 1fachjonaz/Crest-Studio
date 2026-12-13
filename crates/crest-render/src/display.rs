//! Monitor capture with DXGI Desktop Duplication. The captured frame stays
//! on the GPU: it is copied texture-to-texture, never through the CPU.
//!
//! Limits of this first version (Stage 5 work): the mouse cursor is not
//! drawn, rotated monitors are shown unrotated, and the monitor must be
//! attached to the same GPU Crest renders on.

use crate::gpu::{Gpu, Texture};
use crate::{RenderError, Result};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::*;

pub struct DisplayCapture {
    monitor: Option<String>,
    dup: Option<IDXGIOutputDuplication>,
    frame: Option<Texture>,
    pub device_name: String,
}

fn name_of(desc: &DXGI_OUTPUT_DESC) -> String {
    let end = desc
        .DeviceName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.DeviceName.len());
    String::from_utf16_lossy(&desc.DeviceName[..end])
}

/// Finds the output on the device's adapter: by GDI name, or the primary
/// monitor (the one at desktop position 0,0) when `monitor` is `None`.
fn find_output(gpu: &Gpu, monitor: Option<&str>) -> Result<(IDXGIOutput1, String)> {
    let adapter = unsafe { gpu.device.cast::<IDXGIDevice>()?.GetAdapter()? };
    let mut first = None;
    for i in 0.. {
        let out = match unsafe { adapter.EnumOutputs(i) } {
            Ok(o) => o,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(e.into()),
        };
        let desc = unsafe { out.GetDesc()? };
        let name = name_of(&desc);
        let matches = match monitor {
            Some(m) => name.eq_ignore_ascii_case(m),
            None => desc.DesktopCoordinates.left == 0 && desc.DesktopCoordinates.top == 0,
        };
        if matches {
            return Ok((out.cast()?, name));
        }
        if first.is_none() {
            first = Some((out, name));
        }
    }
    match (monitor, first) {
        (None, Some((o, n))) => Ok((o.cast()?, n)),
        (Some(m), _) => Err(RenderError::Source(format!(
            "Monitor {m} ist nicht an der Grafikkarte „{}“ angeschlossen oder nicht verbunden",
            gpu.adapter_name
        ))),
        (None, None) => Err(RenderError::Source(format!(
            "An der Grafikkarte „{}“ ist kein Monitor angeschlossen",
            gpu.adapter_name
        ))),
    }
}

impl DisplayCapture {
    pub fn new(gpu: &Gpu, monitor: Option<&str>) -> Result<DisplayCapture> {
        let mut c = DisplayCapture {
            monitor: monitor.map(str::to_owned),
            dup: None,
            frame: None,
            device_name: String::new(),
        };
        c.reconnect(gpu)?;
        Ok(c)
    }

    fn reconnect(&mut self, gpu: &Gpu) -> Result<()> {
        self.dup = None;
        let (output, name) = find_output(gpu, self.monitor.as_deref())?;
        self.device_name = name;
        let dup = unsafe { output.DuplicateOutput(&gpu.device) }.map_err(|e| {
            RenderError::Source(format!(
                "Bildschirmaufnahme von {} nicht möglich: {} (0x{:08X})",
                self.device_name,
                e.message(),
                e.code().0 as u32
            ))
        })?;
        self.dup = Some(dup);
        Ok(())
    }

    /// Picks up a new frame if the desktop changed. Never blocks.
    pub fn update(&mut self, gpu: &Gpu) -> Result<()> {
        if self.dup.is_none() {
            self.reconnect(gpu)?;
        }
        let dup = self.dup.as_ref().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(0, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(()),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                // Resolution change, full-screen switch, UAC prompt… try again next frame.
                self.dup = None;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }
        let result = (|| -> Result<()> {
            if info.LastPresentTime == 0 && self.frame.is_some() {
                return Ok(()); // only the mouse moved
            }
            let src: ID3D11Texture2D = resource.as_ref().unwrap().cast()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { src.GetDesc(&mut desc) };
            let need_new = match &self.frame {
                Some(f) => f.width != desc.Width || f.height != desc.Height,
                None => true,
            };
            if need_new {
                let own = D3D11_TEXTURE2D_DESC {
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    MipLevels: 1,
                    ArraySize: 1,
                    ..desc
                };
                let mut t = None;
                unsafe { gpu.device.CreateTexture2D(&own, None, Some(&mut t))? };
                self.frame = Some(Texture::wrap(gpu, t.unwrap(), false)?);
            }
            unsafe {
                gpu.context
                    .CopyResource(&self.frame.as_ref().unwrap().tex, &src)
            };
            Ok(())
        })();
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        result
    }

    pub fn texture(&self) -> Option<&Texture> {
        self.frame.as_ref()
    }
}
