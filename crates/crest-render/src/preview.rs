//! The live preview: a borderless child window placed exactly over the
//! canvas area of the app, with its own flip-model swap chain. The canvas
//! texture is drawn straight into the back buffer — no CPU copy.
//!
//! [`PreviewWindow`] lives on the UI thread (it owns the HWND); the
//! [`Presenter`] lives on the render thread and only needs the HWND value.

use crate::compositor::{Pipeline, Quad};
use crate::gpu::{Gpu, Texture};
use crate::Result;
use crest_core::layout::Affine;
use std::sync::Once;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Mouse input goes to the app window underneath (selection, dragging later).
        WM_NCHITTEST => LRESULT(-1), // HTTRANSPARENT
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

static REGISTER: Once = Once::new();

pub struct PreviewWindow {
    hwnd: HWND,
    shown: Option<(i32, i32, i32, i32)>,
}

impl PreviewWindow {
    /// Creates the (hidden) child window. Call on the UI thread.
    pub fn create(parent: isize) -> Result<PreviewWindow> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            REGISTER.call_once(|| {
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: instance.into(),
                    lpszClassName: w!("CrestPreview"),
                    hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                    ..Default::default()
                };
                RegisterClassW(&wc);
            });
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("CrestPreview"),
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                HWND(parent as *mut _),
                None,
                instance,
                None,
            )?;
            Ok(PreviewWindow { hwnd, shown: None })
        }
    }

    pub fn raw(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Window rectangle in screen pixels `(left, top, right, bottom)`.
    pub fn screen_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut r).ok()? };
        Some((r.left, r.top, r.right, r.bottom))
    }

    /// Places the window in parent-client pixels, or hides it (`None`).
    pub fn set_rect(&mut self, rect: Option<(i32, i32, i32, i32)>) {
        if rect == self.shown {
            return;
        }
        self.shown = rect;
        unsafe {
            match rect {
                Some((x, y, w, h)) if w > 0 && h > 0 => {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                _ => {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
    }
}

impl Drop for PreviewWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub struct Presenter {
    swap: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    pub width: u32,
    pub height: u32,
}

impl Presenter {
    pub fn new(gpu: &Gpu, hwnd: isize, w: u32, h: u32) -> Result<Presenter> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let factory: IDXGIFactory2 = gpu
                .device
                .cast::<IDXGIDevice>()?
                .GetAdapter()?
                .GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: crate::gpu::FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Scaling: DXGI_SCALING_STRETCH,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let hwnd = HWND(hwnd as *mut _);
            let swap = factory.CreateSwapChainForHwnd(&gpu.device, hwnd, &desc, None, None)?;
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let mut p = Presenter {
                swap,
                rtv: None,
                width: w,
                height: h,
            };
            p.make_rtv(gpu)?;
            Ok(p)
        }
    }

    fn make_rtv(&mut self, gpu: &Gpu) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let mut rtv = None;
            gpu.device
                .CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            self.rtv = rtv;
        }
        Ok(())
    }

    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.width, self.height) {
            return Ok(());
        }
        self.rtv = None;
        unsafe {
            gpu.context.OMSetRenderTargets(None, None);
            self.swap
                .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.width = w;
        self.height = h;
        self.make_rtv(gpu)
    }

    /// Draws the canvas scaled to the window, then `overlay` quads (window
    /// pixels, e.g. the selection outline) in `overlay_color`, and shows it.
    pub fn present(
        &mut self,
        gpu: &Gpu,
        pipeline: &Pipeline,
        canvas: &Texture,
        overlay: &[Affine],
        overlay_color: &ID3D11ShaderResourceView,
    ) -> Result<()> {
        let Some(rtv) = self.rtv.clone() else {
            return Ok(());
        };
        pipeline.begin(gpu, &rtv, self.width, self.height, [0.0, 0.0, 0.0, 1.0]);
        pipeline.draw(
            gpu,
            self.width,
            self.height,
            &Quad {
                srv: &canvas.srv,
                matrix: Affine::scale(self.width as f32, self.height as f32),
                uv: [0.0, 0.0, 1.0, 1.0],
                opacity: 1.0,
                opaque: true,
            },
        )?;
        for m in overlay {
            pipeline.draw(
                gpu,
                self.width,
                self.height,
                &Quad {
                    srv: overlay_color,
                    matrix: *m,
                    uv: [0.0, 0.0, 1.0, 1.0],
                    opacity: 1.0,
                    opaque: false,
                },
            )?;
        }
        unsafe { self.swap.Present(0, DXGI_PRESENT(0)).ok()? };
        Ok(())
    }
}
