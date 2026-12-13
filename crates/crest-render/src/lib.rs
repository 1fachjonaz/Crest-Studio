//! GPU side of Crest Studios (Windows, Direct3D 11).
//!
//! - [`gpu`]: device creation (hardware, WARP fallback), shader compiling,
//!   textures, CPU readback.
//! - [`compositor`]: draws a scene into the canvas texture.
//! - [`image`]: picture files → GPU textures via WIC (no extra crates).
//! - [`display`]: monitor capture via DXGI Desktop Duplication.
//! - [`preview`]: the child window + swap chain that shows the canvas.
//! - [`engine`]: the render thread that ties it together.
//!
//! On other platforms only [`RenderError`] exists.

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("only available on Windows")]
    Unsupported,
    #[error("Windows/GPU error: {0}")]
    Os(String),
    #[error("shader compile error: {0}")]
    Shader(String),
    #[error("{0}")]
    Source(String),
}

pub type Result<T> = std::result::Result<T, RenderError>;

#[cfg(windows)]
impl From<windows::core::Error> for RenderError {
    fn from(e: windows::core::Error) -> Self {
        RenderError::Os(format!("{} (0x{:08X})", e.message(), e.code().0 as u32))
    }
}

#[cfg(windows)]
pub mod compositor;
pub mod cursor;
#[cfg(windows)]
pub mod display;
#[cfg(windows)]
pub mod engine;
#[cfg(windows)]
pub mod gpu;
#[cfg(windows)]
pub mod image;
#[cfg(windows)]
pub mod preview;
#[cfg(windows)]
pub mod window_capture;
