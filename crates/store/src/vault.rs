//! Authenticated storage. Only the format, key locator and random nonce are public.
//! A system key lives in the OS credential store. A password key never leaves memory.

use std::{num::NonZeroU32, sync::Arc};

use aws_lc_rs::{
    aead::{Aad, Nonce, RandomizedNonceKey, AES_256_GCM, NONCE_LEN},
    pbkdf2, rand,
};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const VERSION: u8 = 1;
// Part of the on-disk v1 format. Changing this requires a new version.
const ITERATIONS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    System,
    Password,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyInfo {
    pub(crate) protection: Protection,
    /// 128 random bits. Also the PBKDF2 salt for a password-protected workspace.
    id: [u8; 16],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope {
    pub(crate) rustman_vault: u8,
    pub(crate) key: KeyInfo,
    nonce: [u8; NONCE_LEN],
    payload: String,
}

pub(crate) trait KeyStore {
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, String>;
    fn set(&self, id: &str, secret: &[u8]) -> Result<(), String>;
}

pub(crate) struct SystemStore;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("dev.Rustman.workspace", id).map_err(|e| e.to_string())
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl KeyStore for SystemStore {
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        entry(id)?
            .get_secret()
            .map(Zeroizing::new)
            .map_err(|e| e.to_string())
    }

    fn set(&self, id: &str, secret: &[u8]) -> Result<(), String> {
        entry(id)?.set_secret(secret).map_err(|e| e.to_string())
    }
}

// Never use keyring's volatile mock backend as a persistent store.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl KeyStore for SystemStore {
    fn get(&self, _: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        Err("System key storage is unavailable on this platform".into())
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), String> {
        Err("System key storage is unavailable on this platform".into())
    }
}

#[derive(Clone)]
pub struct Vault {
    info: KeyInfo,
    cipher: Arc<RandomizedNonceKey>,
}

impl Vault {
    fn new(info: KeyInfo, key: &[u8]) -> Result<Self, String> {
        let cipher = RandomizedNonceKey::new(&AES_256_GCM, key)
            .map_err(|_| "Could not open the encryption key")?;
        Ok(Self {
            info,
            cipher: Arc::new(cipher),
        })
    }

    pub fn protection(&self) -> Protection {
        self.info.protection
    }

    pub fn validate_password(password: &str) -> Result<(), &'static str> {
        if password.trim().chars().count() < 12 {
            return Err("Choose a passphrase with at least 12 characters.");
        }
        Ok(())
    }

    pub fn password(password: &str) -> Result<Self, String> {
        Self::validate_password(password)?;
        Self::derive(new_info(Protection::Password)?, password)
    }

    pub(crate) fn derive(info: KeyInfo, password: &str) -> Result<Self, String> {
        let mut key = Zeroizing::new([0u8; 32]);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ITERATIONS,
            &info.id,
            password.as_bytes(),
            &mut *key,
        );
        Self::new(info, &*key)
    }

    pub(crate) fn system(store: &impl KeyStore, existing: Option<KeyInfo>) -> Result<Self, String> {
        if let Some(info) = existing {
            // A missing or locked key must never be replaced with a fresh one.
            let key = store.get(&key_name(info))?;
            return Self::new(info, &key);
        }
        let info = new_info(Protection::System)?;
        let name = key_name(info);
        let mut key = Zeroizing::new([0u8; 32]);
        rand::fill(&mut *key).map_err(|_| "Cannot generate a workspace key")?;
        store.set(&name, &*key)?;
        if store.get(&name)?.as_slice() != *key {
            return Err("The system keyring did not retain the workspace key".into());
        }
        Self::new(info, &*key)
    }

    // Bind ciphertext to the file's purpose, key source and version, independent of JSON layout.
    fn context(&self, purpose: &str) -> String {
        let source = match self.info.protection {
            Protection::System => "system",
            Protection::Password => "password",
        };
        format!(
            "rustman/{VERSION}/{source}/{}/{purpose}",
            key_name(self.info)
        )
    }

    pub(crate) fn seal(&self, purpose: &str, bytes: &mut Vec<u8>) -> Result<Envelope, String> {
        let nonce = self
            .cipher
            .seal_in_place_append_tag(Aad::from(self.context(purpose)), bytes)
            .map_err(|_| "Could not encrypt data")?;
        Ok(Envelope {
            rustman_vault: VERSION,
            key: self.info,
            nonce: *nonce.as_ref(),
            payload: BASE64_STANDARD.encode(bytes),
        })
    }

    pub(crate) fn unseal(
        &self,
        purpose: &str,
        envelope: &Envelope,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        if envelope.rustman_vault != VERSION || envelope.key != self.info {
            return Err("Unsupported file version or mismatched workspace key".into());
        }
        let mut data = Zeroizing::new(
            BASE64_STANDARD
                .decode(&envelope.payload)
                .map_err(|_| "Invalid encrypted data")?,
        );
        let len = self
            .cipher
            .open_in_place(
                Nonce::assume_unique_for_key(envelope.nonce),
                Aad::from(self.context(purpose)),
                &mut data,
            )
            .map_err(|_| "Could not authenticate encrypted data")?
            .len();
        data.truncate(len);
        Ok(data)
    }
}

fn new_info(protection: Protection) -> Result<KeyInfo, String> {
    let mut id = [0; 16];
    rand::fill(&mut id).map_err(|_| "Cannot generate a workspace ID")?;
    Ok(KeyInfo { protection, id })
}

fn key_name(info: KeyInfo) -> String {
    rustman_core::Uuid::from_bytes(info.id).to_string()
}
