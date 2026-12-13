//! Direct3D 11 device, shaders and texture helpers.

use crate::{RenderError, Result};
use windows::core::{s, Interface, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

pub const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;

pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub adapter_name: String,
    pub software: bool,
}

fn try_create(
    driver: D3D_DRIVER_TYPE,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels: [D3D_FEATURE_LEVEL; 3] = [
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

impl Gpu {
    /// The default hardware adapter; WARP (CPU) if there is none or
    /// `force_software` is set (tests use that for exact, repeatable pixels).
    pub fn new(force_software: bool) -> Result<Gpu> {
        let (device, context, software) = if force_software {
            let (d, c) = try_create(D3D_DRIVER_TYPE_WARP)?;
            (d, c, true)
        } else {
            match try_create(D3D_DRIVER_TYPE_HARDWARE) {
                Ok((d, c)) => (d, c, false),
                Err(_) => {
                    let (d, c) = try_create(D3D_DRIVER_TYPE_WARP)?;
                    (d, c, true)
                }
            }
        };
        let adapter_name = unsafe {
            device
                .cast::<IDXGIDevice>()
                .and_then(|d| d.GetAdapter())
                .and_then(|a| a.GetDesc())
                .map(|d| {
                    let end = d
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(d.Description.len());
                    String::from_utf16_lossy(&d.Description[..end])
                })
                .unwrap_or_default()
        };
        Ok(Gpu {
            device,
            context,
            adapter_name,
            software,
        })
    }

    pub fn texture(
        &self,
        w: u32,
        h: u32,
        render_target: bool,
        data: Option<&[u8]>,
    ) -> Result<Texture> {
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(RenderError::Source(format!(
                "texture size {w}×{h} not supported"
            )));
        }
        let mut bind = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        if render_target {
            bind |= D3D11_BIND_RENDER_TARGET.0 as u32;
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = data.map(|d| D3D11_SUBRESOURCE_DATA {
            pSysMem: d.as_ptr() as *const _,
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        });
        if let Some(d) = data {
            if d.len() < (w * h * 4) as usize {
                return Err(RenderError::Source("texture data too short".into()));
            }
        }
        let mut tex = None;
        unsafe {
            self.device.CreateTexture2D(
                &desc,
                init.as_ref().map(|i| i as *const _),
                Some(&mut tex),
            )?;
        }
        Texture::wrap(self, tex.unwrap(), render_target)
    }

    /// Copies a texture into CPU memory as tightly packed BGRA rows.
    /// Slow (waits for the GPU) — for tests and software encoding only.
    pub fn read_back(&self, tex: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut staging = None;
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))?
        };
        let staging = staging.unwrap();
        let mut out = vec![0u8; (desc.Width * desc.Height * 4) as usize];
        unsafe {
            self.context.CopyResource(&staging, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let row = (desc.Width * 4) as usize;
            for y in 0..desc.Height as usize {
                let src = std::slice::from_raw_parts(
                    (m.pData as *const u8).add(y * m.RowPitch as usize),
                    row,
                );
                out[y * row..(y + 1) * row].copy_from_slice(src);
            }
            self.context.Unmap(&staging, 0);
        }
        Ok((desc.Width, desc.Height, out))
    }
}

/// A texture with the views the compositor needs.
pub struct Texture {
    pub tex: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
    pub rtv: Option<ID3D11RenderTargetView>,
    pub width: u32,
    pub height: u32,
}

impl Texture {
    pub fn wrap(gpu: &Gpu, tex: ID3D11Texture2D, render_target: bool) -> Result<Texture> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        let mut srv = None;
        unsafe {
            gpu.device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))?
        };
        let rtv = if render_target {
            let mut r = None;
            unsafe {
                gpu.device
                    .CreateRenderTargetView(&tex, None, Some(&mut r))?
            };
            r
        } else {
            None
        };
        Ok(Texture {
            tex,
            srv: srv.unwrap(),
            rtv,
            width: desc.Width,
            height: desc.Height,
        })
    }
}

const SHADER_SRC: &str = include_str!("shaders.hlsl");

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let r = unsafe {
        D3DCompile(
            SHADER_SRC.as_ptr() as *const _,
            SHADER_SRC.len(),
            s!("crest.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = r {
        let msg = errors
            .map(|b| unsafe {
                let p = std::slice::from_raw_parts(
                    b.GetBufferPointer() as *const u8,
                    b.GetBufferSize(),
                );
                String::from_utf8_lossy(p).into_owned()
            })
            .unwrap_or_else(|| e.to_string());
        return Err(RenderError::Shader(msg));
    }
    let b = code.ok_or_else(|| RenderError::Shader("no bytecode".into()))?;
    Ok(unsafe {
        std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
    })
}

pub fn compile_shaders() -> Result<(Vec<u8>, Vec<u8>)> {
    Ok((
        compile(s!("vs_main"), s!("vs_4_0"))?,
        compile(s!("ps_main"), s!("ps_4_0"))?,
    ))
}
