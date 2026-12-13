//! Secrets (stream keys) in the Windows Credential Manager.
//!
//! Entries are stored as generic credentials under `Crest Studios/<name>`,
//! persisted for the local user only. They show up in
//! "Anmeldeinformationsverwaltung → Windows-Anmeldeinformationen", where the
//! user can also delete them by hand.

use crate::{PlatformError, Result};

/// Prefix for every entry, so Crest never touches other apps' credentials.
pub const PREFIX: &str = "Crest Studios/";
/// Windows limit for generic credential blobs (CRED_MAX_CREDENTIAL_BLOB_SIZE).
pub const MAX_SECRET: usize = 5 * 512;

pub(crate) fn target_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() + PREFIX.len() > 256 {
        return Err(PlatformError::BadCredentialName);
    }
    Ok(format!("{PREFIX}{n}"))
}

fn check_secret(secret: &str) -> Result<()> {
    if secret.len() > MAX_SECRET {
        return Err(PlatformError::SecretTooLarge(secret.len()));
    }
    Ok(())
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::wide;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn not_found(e: &windows::core::Error) -> bool {
        e.code() == ERROR_NOT_FOUND.to_hresult()
    }

    pub fn store(name: &str, secret: &str) -> Result<()> {
        check_secret(secret)?;
        let mut target = wide(&target_name(name)?);
        let mut user = wide("crest");
        let mut blob = secret.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        let r = unsafe { CredWriteW(&cred, 0) };
        // Overwrite our copy of the secret before it is dropped.
        blob.iter_mut().for_each(|b| *b = 0);
        r?;
        Ok(())
    }

    pub fn load(name: &str) -> Result<String> {
        let target = wide(&target_name(name)?);
        let mut out: *mut CREDENTIALW = std::ptr::null_mut();
        match unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0, &mut out) } {
            Ok(()) => {}
            Err(e) if not_found(&e) => {
                return Err(PlatformError::CredentialNotFound(name.to_owned()))
            }
            Err(e) => return Err(e.into()),
        }
        // SAFETY: CredReadW succeeded, so `out` points to a valid CREDENTIALW
        // whose blob is `CredentialBlobSize` bytes long, until CredFree.
        let s = unsafe {
            let c = &*out;
            let bytes = if c.CredentialBlob.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
            };
            let s = String::from_utf8_lossy(bytes).into_owned();
            CredFree(out as *const _);
            s
        };
        Ok(s)
    }

    pub fn delete(name: &str) -> Result<()> {
        let target = wide(&target_name(name)?);
        match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0) } {
            Ok(()) => Ok(()),
            Err(e) if not_found(&e) => Err(PlatformError::CredentialNotFound(name.to_owned())),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn store(name: &str, secret: &str) -> Result<()> {
        target_name(name)?;
        check_secret(secret)?;
        Err(PlatformError::Unsupported)
    }
    pub fn load(name: &str) -> Result<String> {
        target_name(name)?;
        Err(PlatformError::Unsupported)
    }
    pub fn delete(name: &str) -> Result<()> {
        target_name(name)?;
        Err(PlatformError::Unsupported)
    }
}

/// Saves (or replaces) a secret.
pub fn store(name: &str, secret: &str) -> Result<()> {
    imp::store(name, secret)
}

/// Reads a secret. Never log the result.
pub fn load(name: &str) -> Result<String> {
    imp::load(name)
}

pub fn delete(name: &str) -> Result<()> {
    imp::delete(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_prefixed_and_checked() {
        assert_eq!(target_name(" twitch ").unwrap(), "Crest Studios/twitch");
        assert!(target_name("  ").is_err());
        assert!(target_name(&"x".repeat(300)).is_err());
        assert!(matches!(
            store("a", &"k".repeat(3000)),
            Err(PlatformError::SecretTooLarge(3000))
        ));
    }

    /// Real round trip through the Credential Manager. Runs on Windows (CI).
    #[cfg(windows)]
    #[test]
    fn roundtrip_in_credential_manager() {
        let name = format!("test/{}", std::process::id());
        store(&name, "live_123_secret").unwrap();
        assert_eq!(load(&name).unwrap(), "live_123_secret");
        store(&name, "replaced").unwrap();
        assert_eq!(load(&name).unwrap(), "replaced");
        delete(&name).unwrap();
        assert!(matches!(
            load(&name),
            Err(PlatformError::CredentialNotFound(_))
        ));
    }
}
