//! Windows integration.
//!
//! - [`credentials`]: stream keys in the Windows Credential Manager
//!   (encrypted per user with DPAPI), never in config files.
//! - [`gpu`]: graphics adapters and monitors via DXGI, used for encoder
//!   suggestions and the display-capture picker.
//!
//! On other platforms every call returns [`PlatformError::Unsupported`], so
//! the rest of the workspace still builds and tests there.

pub mod credentials;
pub mod dialog;
pub mod gpu;
pub mod process;
pub mod window_list;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("not supported on this operating system")]
    Unsupported,
    #[error("no credential named \"{0}\"")]
    CredentialNotFound(String),
    #[error("credential name must be 1–256 characters")]
    BadCredentialName,
    #[error("secret is too large ({0} bytes, max 2560)")]
    SecretTooLarge(usize),
    #[error("Windows error: {0}")]
    Os(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

#[cfg(windows)]
impl From<windows::core::Error> for PlatformError {
    fn from(e: windows::core::Error) -> Self {
        PlatformError::Os(format!("{} (0x{:08X})", e.message(), e.code().0 as u32))
    }
}

/// UTF-16, NUL-terminated.
#[cfg(windows)]
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer up to the first NUL.
#[cfg(any(windows, test))]
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(test)]
mod tests {
    #[test]
    fn wide_strings() {
        let w: Vec<u16> = "Hallo".encode_utf16().chain([0, 65, 66]).collect();
        assert_eq!(super::from_wide(&w), "Hallo");
        assert_eq!(super::from_wide(&[0x0053, 0x00FC]), "Sü");
    }
}
