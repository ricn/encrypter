use age::secrecy::{ExposeSecret, SecretString};
use anyhow::{Context, Result, ensure};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use std::io::Read;
use zeroize::Zeroizing;

const MAX_SECRET: usize = 8 * 1024;
const VAULT_COST: u8 = 17;

#[derive(Serialize, Deserialize)]
pub enum Protected {
    Vault(Vec<u8>), // Earlier, age-protected v1 profiles.
    Aes256VaultV1(Vec<u8>),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    System,
    #[cfg(windows)]
    Dpapi(Vec<u8>),
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn entry(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("com.mooseoft.encrypter.device.v1", id)?)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn delete_entry(entry: &keyring::Entry) -> Result<()> {
    match entry.delete_credential() {
        Err(keyring::Error::NoEntry) => return Ok(()),
        result => result?,
    }
    // The macOS backend can report success without propagating a deletion error.
    match entry.get_secret().map(Zeroizing::new) {
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => anyhow::bail!("The previous credential is still in the system store."),
    }
}

fn vault_key(passphrase: &SecretString, salt: &[u8]) -> Result<LessSafeKey> {
    let mut key = Zeroizing::new([0; 32]);
    let params = scrypt::Params::new(VAULT_COST, 8, 1, 32).expect("fixed vault parameters");
    scrypt::scrypt(
        passphrase.expose_secret().as_bytes(),
        salt,
        &params,
        key.as_mut(),
    )
    .map_err(|_| anyhow::anyhow!("vault key derivation failed"))?;
    Ok(LessSafeKey::new(UnboundKey::new(
        &AES_256_GCM,
        key.as_ref(),
    )?))
}

fn vault_aad(id: &str) -> Vec<u8> {
    [
        b"Mooseoft device vault AES-256 v1\0".as_slice(),
        id.as_bytes(),
    ]
    .concat()
}

impl Protected {
    pub fn is_system_entry(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            matches!(self, Self::System)
        }
        #[cfg(windows)]
        {
            false
        }
    }

    pub fn remove_system_entry(id: &str) -> Result<()> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            delete_entry(&entry(id)?)
        }
        #[cfg(windows)]
        {
            let _ = id;
            anyhow::bail!(
                "Open this profile on the computer with its original system secret store."
            )
        }
    }

    /// A portable profile from an earlier upgrade has no record of its original store.
    pub fn system_entry_exists(id: &str) -> Result<bool> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        match entry(id)?.get_secret().map(Zeroizing::new) {
            Ok(_) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(error) => Err(error.into()),
        }
        #[cfg(windows)]
        {
            let _ = id;
            Ok(false)
        }
    }

    pub fn is_vault(&self) -> bool {
        matches!(self, Self::Aes256VaultV1(_) | Self::Vault(_))
    }

    pub fn seal(id: &str, secret: &[u8], passphrase: Option<SecretString>) -> Result<Self> {
        ensure!(secret.len() <= MAX_SECRET, "device record too large");
        if let Some(passphrase) = passphrase {
            ensure!(
                !passphrase.expose_secret().is_empty(),
                "a vault passphrase is required"
            );
            let mut header = [0; 44]; // scrypt salt followed by the GCM nonce
            OsRng.try_fill_bytes(&mut header)?;
            let key = vault_key(&passphrase, &header[..32])?;
            let nonce = Nonce::try_assume_unique_for_key(&header[32..])?;
            let mut body = Zeroizing::new(secret.to_vec());
            key.seal_in_place_append_tag(nonce, Aad::from(vault_aad(id)), &mut *body)?;
            let mut bytes = header.to_vec();
            bytes.extend_from_slice(&body);
            return Ok(Self::Aes256VaultV1(bytes));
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
            Self::Aes256VaultV1(bytes) => {
                ensure!(
                    (60..=MAX_SECRET + 60).contains(&bytes.len()),
                    "invalid AES-256 vault size"
                );
                let pass = passphrase.context("this identity requires a vault passphrase")?;
                let key = vault_key(&pass, &bytes[..32])?;
                let nonce = Nonce::try_assume_unique_for_key(&bytes[32..44])?;
                let mut body = Zeroizing::new(bytes[44..].to_vec());
                let len = key
                    .open_in_place(nonce, Aad::from(vault_aad(id)), &mut body)
                    .map_err(|_| anyhow::anyhow!("could not unlock this device vault"))?
                    .len();
                body.truncate(len);
                Ok(body)
            }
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

#[cfg(test)]
mod vault_tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn system_entry_removal_retries_and_accepts_an_already_deleted_entry() -> Result<()> {
        let entry =
            keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default());
        entry.set_secret(b"disposable")?;
        let mock = entry
            .get_credential()
            .downcast_ref::<keyring::mock::MockCredential>()
            .unwrap();
        mock.set_error(keyring::Error::Invalid(
            "store".into(),
            "unavailable".into(),
        ));
        assert!(delete_entry(&entry).is_err());
        assert_eq!(entry.get_secret()?, b"disposable");
        delete_entry(&entry)?;
        assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        delete_entry(&entry)
    }

    #[test]
    fn current_vault_authenticates_the_store_id_and_complete_record() -> Result<()> {
        let pass = || Some(SecretString::from("disposable test vault"));
        let vault = Protected::seal("root/generation", b"device seed", pass())?;
        assert_eq!(&*vault.open("root/generation", pass())?, b"device seed");
        assert!(vault.open("root/other-generation", pass()).is_err());
        let Protected::Aes256VaultV1(mut bytes) = vault else {
            panic!("expected an AES-256 vault")
        };
        *bytes.last_mut().unwrap() ^= 1;
        assert!(
            Protected::Aes256VaultV1(bytes)
                .open("root/generation", pass())
                .is_err()
        );
        Ok(())
    }
}
