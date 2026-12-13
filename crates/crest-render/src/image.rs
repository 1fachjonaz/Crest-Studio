//! Picture files (PNG, JPEG, BMP, GIF, TIFF, …) → premultiplied BGRA via
//! the Windows Imaging Component that ships with Windows.

use crate::gpu::{Gpu, Texture};
use crate::{RenderError, Result};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

/// Decoded image: `width`×`height`, premultiplied BGRA, tightly packed.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Must be called once on any thread that decodes images.
pub fn init_com() {
    // Already initialised (possibly in another mode) is fine for WIC.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub fn decode(path: &Path) -> Result<Pixels> {
    if path.as_os_str().is_empty() {
        return Err(RenderError::Source("keine Bilddatei ausgewählt".into()));
    }
    init_com();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| {
                RenderError::Source(format!(
                    "„{}“ kann nicht geöffnet werden: {}",
                    path.display(),
                    e.message()
                ))
            })?;
        let frame = decoder.GetFrame(0)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut w, mut h) = (0u32, 0u32);
        converter.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(RenderError::Source(format!(
                "Bildgröße {w}×{h} wird nicht unterstützt (max. 16384)"
            )));
        }
        let mut data = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        Ok(Pixels {
            width: w,
            height: h,
            data,
        })
    }
}

pub fn load_texture(gpu: &Gpu, path: &Path) -> Result<Texture> {
    let p = decode(path)?;
    gpu.texture(p.width, p.height, false, Some(&p.data))
}
