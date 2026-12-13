//! Window and game capture with Windows Graphics Capture (Windows 10 1903+).
//!
//! Official API, no code injection — anti-cheat systems don't mind it. Each
//! frame arrives as a D3D11 texture on our device and is copied GPU→GPU.
//! On Windows 10 the system draws a yellow border around a captured window;
//! Windows 11 lets us turn it off.

use crate::gpu::{Gpu, Texture};
use crate::{RenderError, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub struct WindowCapture {
    hwnd: isize,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    frame: Option<Texture>,
    closed: Arc<AtomicBool>,
}

fn source_err(msg: &str, e: windows::core::Error) -> RenderError {
    RenderError::Source(format!(
        "{msg}: {} (0x{:08X})",
        e.message(),
        e.code().0 as u32
    ))
}

impl WindowCapture {
    pub fn is_supported() -> bool {
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

    pub fn new(gpu: &Gpu, hwnd: isize, with_cursor: bool) -> Result<WindowCapture> {
        if !Self::is_supported() {
            return Err(RenderError::Source(
                "Fensteraufnahme braucht Windows 10 Version 1903 oder neuer".into(),
            ));
        }
        let item: GraphicsCaptureItem = unsafe {
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            interop
                .CreateForWindow(HWND(hwnd as *mut _))
                .map_err(|e| source_err("Fenster lässt sich nicht aufnehmen", e))?
        };
        let device: IDirect3DDevice = unsafe {
            let dxgi: IDXGIDevice = gpu.device.cast()?;
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?
        };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Optional features; older Windows versions just ignore them.
        let _ = session.SetIsCursorCaptureEnabled(with_cursor);
        let _ = session.SetIsBorderRequired(false);
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Relaxed);
            Ok(())
        }))?;
        session
            .StartCapture()
            .map_err(|e| source_err("Aufnahme startet nicht", e))?;
        Ok(WindowCapture {
            hwnd,
            device,
            pool,
            session,
            size,
            frame: None,
            closed,
        })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// Takes the newest frame, if a new one arrived. Never blocks.
    pub fn update(&mut self, gpu: &Gpu) -> Result<()> {
        if self.closed.load(Ordering::Relaxed) || !crest_platform::window_list::is_window(self.hwnd)
        {
            return Err(RenderError::Source("Das Fenster wurde geschlossen".into()));
        }
        let mut newest = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(f) {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest else { return Ok(()) };
        let result = (|| -> Result<()> {
            let content = frame.ContentSize()?;
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let src: ID3D11Texture2D = unsafe { access.GetInterface()? };
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { src.GetDesc(&mut desc) };
            // The window may be smaller than the pool's buffers (just resized).
            let w = (content.Width.max(1) as u32).min(desc.Width);
            let h = (content.Height.max(1) as u32).min(desc.Height);
            let need_new = !matches!(&self.frame, Some(t) if t.width == w && t.height == h);
            if need_new {
                let own = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    ..desc
                };
                let mut t = None;
                unsafe { gpu.device.CreateTexture2D(&own, None, Some(&mut t))? };
                self.frame = Some(Texture::wrap(gpu, t.unwrap(), false)?);
            }
            let region = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: w,
                bottom: h,
                back: 1,
            };
            unsafe {
                gpu.context.CopySubresourceRegion(
                    &self.frame.as_ref().unwrap().tex,
                    0,
                    0,
                    0,
                    0,
                    &src,
                    0,
                    Some(&region),
                );
            }
            // Window size changed: grow/shrink the buffers for the next frames.
            if content.Width != self.size.Width || content.Height != self.size.Height {
                self.size = content;
                self.pool.Recreate(&self.device, FORMAT, 2, content)?;
            }
            Ok(())
        })();
        let _ = frame.Close();
        result
    }

    pub fn texture(&self) -> Option<&Texture> {
        self.frame.as_ref()
    }
}

impl Drop for WindowCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
