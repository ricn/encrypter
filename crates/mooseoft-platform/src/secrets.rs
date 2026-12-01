use age::secrecy::{ExposeSecret, SecretString};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use zeroize::Zeroizing;

const MAX_SECRET: usize = 8 * 1024;
const VAULT_COST: u8 = 17;

#[derive(Serialize, Deserialize)]
pub enum Protected {
    Vault(Vec<u8>),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    System,
    #[cfg(windows)]
    Dpapi(Vec<u8>),
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn entry(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("com.mooseoft.encrypter.device.v1", id)?)
}

impl Protected {
    pub fn is_vault(&self) -> bool {
        matches!(self, Self::Vault(_))
    }

    pub fn seal(id: &str, secret: &[u8], passphrase: Option<SecretString>) -> Result<Self> {
        ensure!(secret.len() <= MAX_SECRET, "device record too large");
        if let Some(passphrase) = passphrase {
            ensure!(
                !passphrase.expose_secret().is_empty(),
                "a vault passphrase is required"
            );
            let mut recipient = age::scrypt::Recipient::new(passphrase);
            recipient.set_work_factor(VAULT_COST);
            let mut bytes = Vec::new();
            let mut stream = age::Encryptor::with_recipients(std::iter::once(
                &recipient as &dyn age::Recipient,
            ))?
            .wrap_output(&mut bytes)?;
            stream.write_all(secret)?;
            stream.finish()?;
            return Ok(Self::Vault(bytes));
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            entry(id)?.set_secret(secret).context(
                "the system secret store is unavailable. Unlock it or choose a passphrase vault when creating the identity",
            )?;
            Ok(Self::System)
        }
        #[cfg(windows)]
        {
            Ok(Self::Dpapi(dpapi::transform(secret, id, true)?.to_vec()))
        }
    }

    pub fn open(&self, id: &str, passphrase: Option<SecretString>) -> Result<Zeroizing<Vec<u8>>> {
        match self {
            Self::Vault(bytes) => {
                ensure!(bytes.len() <= MAX_SECRET + 1024, "oversized device vault");
                let decryptor = age::Decryptor::new_buffered(bytes.as_slice())?;
                ensure!(
                    decryptor.is_scrypt(),
                    "expected a passphrase-protected vault"
                );
                let mut key = age::scrypt::Identity::new(
                    passphrase.context("this identity requires a vault passphrase")?,
                );
                key.set_max_work_factor(VAULT_COST);
                let stream = decryptor.decrypt(std::iter::once(&key as &dyn age::Identity))?;
                let mut data = Zeroizing::new(Vec::new());
                stream.take(MAX_SECRET as u64 + 1).read_to_end(&mut data)?;
                ensure!(data.len() <= MAX_SECRET, "oversized device record");
                Ok(data)
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::System => {
                Ok(Zeroizing::new(entry(id)?.get_secret().context(
                    "unlock the system secret store to use this identity",
                )?))
            }
            #[cfg(windows)]
            Self::Dpapi(bytes) => dpapi::transform(bytes, id, false),
        }
    }
}

#[cfg(windows)]
mod dpapi {
    use super::*;
    use std::{io, ptr, slice};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    pub fn transform(input: &[u8], id: &str, seal: bool) -> Result<Zeroizing<Vec<u8>>> {
        let blob = |bytes: &[u8]| -> Result<CRYPT_INTEGER_BLOB> {
            Ok(CRYPT_INTEGER_BLOB {
                cbData: bytes.len().try_into()?,
                pbData: bytes.as_ptr().cast_mut(),
            })
        };
        let input = blob(input)?;
        let context = blob(id.as_bytes())?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // DPAPI borrows both input blobs and returns one LocalAlloc buffer.
        let ok = unsafe {
            if seal {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    &context,
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    &context,
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
        };
        ensure!(
            ok != 0,
            "Windows device protection failed: {}",
            io::Error::last_os_error()
        );
        unsafe {
            if out.cbData == 0 {
                LocalFree(out.pbData.cast());
                return Ok(Zeroizing::new(Vec::new()));
            }
            ensure!(!out.pbData.is_null(), "DPAPI returned an invalid buffer");
            let bytes = slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let result = Zeroizing::new(bytes.to_vec());
            zeroize::Zeroize::zeroize(bytes);
            LocalFree(out.pbData.cast());
            Ok(result)
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_binds_the_user_record_to_its_profile() -> Result<()> {
        let data = Protected::seal("test-generation", b"test data", None)?;
        assert_eq!(data.open("test-generation", None)?.as_slice(), b"test data");
        assert!(data.open("different-generation", None).is_err());
        Ok(())
    }
}
