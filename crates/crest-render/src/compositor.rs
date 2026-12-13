//! Draws textured quads into a render target — the canvas, or the preview
//! window's back buffer. One pipeline, no vertex buffers.

use crate::gpu::{compile_shaders, Gpu, Texture};
use crate::Result;
use crest_core::layout::Affine;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    row0: [f32; 4],
    row1: [f32; 4],
    uv: [f32; 4],
    params: [f32; 4],
}

pub struct Pipeline {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
}

/// One quad to draw.
pub struct Quad<'a> {
    pub srv: &'a ID3D11ShaderResourceView,
    /// Unit square → target pixels.
    pub matrix: Affine,
    pub uv: [f32; 4],
    pub opacity: f32,
    /// Ignore the source's alpha channel (desktop capture has garbage alpha).
    pub opaque: bool,
}

impl Pipeline {
    pub fn new(gpu: &Gpu) -> Result<Pipeline> {
        let (vs_code, ps_code) = compile_shaders()?;
        let d = &gpu.device;
        let mut vs = None;
        let mut ps = None;
        let mut cb = None;
        let mut sampler = None;
        let mut blend = None;
        let mut raster = None;
        unsafe {
            d.CreateVertexShader(&vs_code, None, Some(&mut vs))?;
            d.CreatePixelShader(&ps_code, None, Some(&mut ps))?;
            d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Constants>() as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                },
                None,
                Some(&mut cb),
            )?;
            d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            d.CreateBlendState(&bd, Some(&mut blend))?;
            d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE, // flipped items face the other way
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
        }
        Ok(Pipeline {
            vs: vs.unwrap(),
            ps: ps.unwrap(),
            cb: cb.unwrap(),
            sampler: sampler.unwrap(),
            blend: blend.unwrap(),
            raster: raster.unwrap(),
        })
    }

    /// Binds `rtv` (`w`×`h` pixels), clears it and sets up the pipeline.
    pub fn begin(&self, gpu: &Gpu, rtv: &ID3D11RenderTargetView, w: u32, h: u32, clear: [f32; 4]) {
        let c = &gpu.context;
        unsafe {
            c.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            c.ClearRenderTargetView(rtv, &clear);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            c.RSSetState(&self.raster);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.OMSetBlendState(&self.blend, None, 0xFFFF_FFFF);
        }
    }

    /// Draws one quad into the target bound by `begin` (`w`×`h` pixels).
    pub fn draw(&self, gpu: &Gpu, w: u32, h: u32, q: &Quad) -> Result<()> {
        let m = q.matrix;
        let k = Constants {
            row0: [m.a, m.c, m.tx, 0.0],
            row1: [m.b, m.d, m.ty, 0.0],
            uv: q.uv,
            params: [
                2.0 / w as f32,
                -2.0 / h as f32,
                q.opacity,
                if q.opaque { 1.0 } else { 0.0 },
            ],
        };
        let c = &gpu.context;
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::write(mapped.pData as *mut Constants, k);
            c.Unmap(&self.cb, 0);
            c.PSSetShaderResources(0, Some(&[Some(q.srv.clone())]));
            c.Draw(4, 0);
            // Unbind so the texture can become a render target elsewhere.
            c.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

/// The canvas the scene is composed into, at base resolution.
pub struct Canvas {
    pub target: Texture,
}

impl Canvas {
    pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Canvas> {
        Ok(Canvas {
            target: gpu.texture(w, h, true, None)?,
        })
    }
    pub fn size(&self) -> (u32, u32) {
        (self.target.width, self.target.height)
    }
    pub fn rtv(&self) -> &ID3D11RenderTargetView {
        self.target.rtv.as_ref().expect("canvas is a render target")
    }
}
