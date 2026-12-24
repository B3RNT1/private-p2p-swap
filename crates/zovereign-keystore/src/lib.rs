//! Encrypted local keystore.
//!
//! Private keys are generated and stored on disk under Argon2id + ChaCha20-Poly1305.
//! Callers unlock with a password; raw key hex is never a CLI argument.
//! Secret buffers are zeroized when dropped.

use std::fs;
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::{Zeroize, ZeroizeOnDrop};
use zovereign_core::{SwapError, SwapRole};

const KEYSTORE_VERSION: u32 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const SHARE_LEN: usize = 32;

/// Argon2id parameters. Tests may use the cheaper [`KdfParams::for_tests`].
#[derive(Clone, Copy, Debug)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl KdfParams {
    pub fn interactive() -> Self {
        Self {
            memory_kib: 19_456,
            iterations: 2,
            parallelism: 1,
        }
    }

    pub fn for_tests() -> Self {
        Self {
            memory_kib: 8_192,
            iterations: 1,
            parallelism: 1,
        }
    }
}

#[derive(Debug, Error)]
pub enum KeystoreError {
    #[error("keystore I/O error: {0}")]
    Io(String),
    #[error("keystore format error: {0}")]
    Format(String),
    #[error("wrong password or corrupted keystore")]
    WrongPassword,
    #[error("password must not be empty")]
    EmptyPassword,
    #[error("cryptographic error: {0}")]
    Crypto(String),
}

impl From<KeystoreError> for SwapError {
    fn from(value: KeystoreError) -> Self {
        SwapError::Keystore(value.to_string())
    }
}

/// Secret swap material held only in memory after unlock.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct PartySecrets {
    kas_spend_key: [u8; SHARE_LEN],
    adaptor_share: [u8; SHARE_LEN],
}

impl PartySecrets {
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let mut kas_spend_key = [0u8; SHARE_LEN];
        let mut adaptor_share = [0u8; SHARE_LEN];
        loop {
            rng.fill_bytes(&mut kas_spend_key);
            kas_spend_key[31] &= 0x0F;
            if kas_spend_key.iter().any(|b| *b != 0) {
                break;
            }
        }
        loop {
            rng.fill_bytes(&mut adaptor_share);
            adaptor_share[31] &= 0x0F;
            if adaptor_share.iter().any(|b| *b != 0) {
                break;
            }
        }
        Self {
            kas_spend_key,
            adaptor_share,
        }
    }

    pub fn kas_spend_key(&self) -> &[u8; SHARE_LEN] {
        &self.kas_spend_key
    }

    pub fn adaptor_share(&self) -> &[u8; SHARE_LEN] {
        &self.adaptor_share
    }
}

impl std::fmt::Debug for PartySecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PartySecrets { ..zeroized.. }")
    }
}

/// Public metadata returned by `keystore info` without printing secrets.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeystoreInfo {
    pub version: u32,
    pub label: String,
    pub role: SwapRole,
    pub kas_pubkey_hex: String,
    pub adaptor_commit_hex: String,
}

#[derive(Serialize, Deserialize)]
struct KeystoreFile {
    version: u32,
    kdf: String,
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
    salt_hex: String,
    nonce_hex: String,
    ciphertext_hex: String,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct PlainPayload {
    label: String,
    role: String,
    kas_spend_key_hex: String,
    adaptor_share_hex: String,
    kas_pubkey_hex: String,
    adaptor_commit_hex: String,
}

/// Unlocked keystore. Secrets are zeroized on drop.
#[derive(Debug)]
pub struct UnlockedKeystore {
    pub info: KeystoreInfo,
    secrets: PartySecrets,
}

impl UnlockedKeystore {
    pub fn secrets(&self) -> &PartySecrets {
        &self.secrets
    }
}

/// Parameters for creating a new encrypted keystore.
pub struct InitKeystoreRequest<'a> {
    pub path: &'a Path,
    pub password: &'a str,
    pub label: &'a str,
    pub role: SwapRole,
    pub kdf: KdfParams,
    pub kas_pubkey_hex: String,
    pub adaptor_commit_hex: String,
    pub secrets: PartySecrets,
}

/// Create a new encrypted keystore at `path`. Fails if the file already exists.
pub fn init_keystore(req: InitKeystoreRequest<'_>) -> Result<KeystoreInfo, KeystoreError> {
    let InitKeystoreRequest {
        path,
        password,
        label,
        role,
        kdf,
        kas_pubkey_hex,
        adaptor_commit_hex,
        secrets,
    } = req;
    if password.is_empty() {
        return Err(KeystoreError::EmptyPassword);
    }
    if path.exists() {
        return Err(KeystoreError::Io(format!(
            "keystore already exists at {}",
            path.display()
        )));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| KeystoreError::Io(e.to_string()))?;
    }

    let payload = PlainPayload {
        label: label.to_string(),
        role: match role {
            SwapRole::Maker => "maker".into(),
            SwapRole::Taker => "taker".into(),
        },
        kas_spend_key_hex: hex::encode(secrets.kas_spend_key()),
        adaptor_share_hex: hex::encode(secrets.adaptor_share()),
        kas_pubkey_hex: kas_pubkey_hex.clone(),
        adaptor_commit_hex: adaptor_commit_hex.clone(),
    };
    let plaintext =
        serde_json::to_vec(&payload).map_err(|e| KeystoreError::Format(e.to_string()))?;

    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let mut key = derive_key(password, &salt, kdf)?;
    let cipher =
        ChaCha20Poly1305::new_from_slice(&key).map_err(|e| KeystoreError::Crypto(e.to_string()))?;
    key.zeroize();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| KeystoreError::Crypto(e.to_string()))?;

    let file = KeystoreFile {
        version: KEYSTORE_VERSION,
        kdf: "argon2id".into(),
        memory_kib: kdf.memory_kib,
        iterations: kdf.iterations,
        parallelism: kdf.parallelism,
        salt_hex: hex::encode(salt),
        nonce_hex: hex::encode(nonce_bytes),
        ciphertext_hex: hex::encode(ciphertext),
    };
    let json =
        serde_json::to_vec_pretty(&file).map_err(|e| KeystoreError::Format(e.to_string()))?;
    fs::write(path, json).map_err(|e| KeystoreError::Io(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| KeystoreError::Io(e.to_string()))?;
    }

    Ok(KeystoreInfo {
        version: KEYSTORE_VERSION,
        label: label.to_string(),
        role,
        kas_pubkey_hex,
        adaptor_commit_hex,
    })
}

/// Unlock a keystore. Wrong passwords fail closed.
pub fn unlock_keystore(path: &Path, password: &str) -> Result<UnlockedKeystore, KeystoreError> {
    if password.is_empty() {
        return Err(KeystoreError::EmptyPassword);
    }
    let bytes = fs::read(path).map_err(|e| KeystoreError::Io(e.to_string()))?;
    let file: KeystoreFile =
        serde_json::from_slice(&bytes).map_err(|e| KeystoreError::Format(e.to_string()))?;
    if file.version != KEYSTORE_VERSION {
        return Err(KeystoreError::Format(format!(
            "unsupported keystore version {}",
            file.version
        )));
    }
    if file.kdf != "argon2id" {
        return Err(KeystoreError::Format(format!(
            "unsupported KDF {}",
            file.kdf
        )));
    }

    let salt = decode_fixed::<SALT_LEN>(&file.salt_hex)?;
    let nonce_bytes = decode_fixed::<NONCE_LEN>(&file.nonce_hex)?;
    let ciphertext =
        hex::decode(&file.ciphertext_hex).map_err(|e| KeystoreError::Format(e.to_string()))?;
    let kdf = KdfParams {
        memory_kib: file.memory_kib,
        iterations: file.iterations,
        parallelism: file.parallelism,
    };
    let mut key = derive_key(password, &salt, kdf)?;
    let cipher =
        ChaCha20Poly1305::new_from_slice(&key).map_err(|e| KeystoreError::Crypto(e.to_string()))?;
    key.zeroize();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let mut plaintext = cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| KeystoreError::WrongPassword)?;

    let payload: PlainPayload =
        serde_json::from_slice(&plaintext).map_err(|e| KeystoreError::Format(e.to_string()))?;
    plaintext.zeroize();

    let kas_spend_key = decode_fixed::<SHARE_LEN>(&payload.kas_spend_key_hex)?;
    let adaptor_share = decode_fixed::<SHARE_LEN>(&payload.adaptor_share_hex)?;
    let role = match payload.role.as_str() {
        "maker" => SwapRole::Maker,
        "taker" => SwapRole::Taker,
        other => {
            return Err(KeystoreError::Format(format!("unknown role {other}")));
        }
    };

    Ok(UnlockedKeystore {
        info: KeystoreInfo {
            version: file.version,
            label: payload.label.clone(),
            role,
            kas_pubkey_hex: payload.kas_pubkey_hex.clone(),
            adaptor_commit_hex: payload.adaptor_commit_hex.clone(),
        },
        secrets: PartySecrets {
            kas_spend_key,
            adaptor_share,
        },
    })
}

/// Read public keystore metadata. Requires the password so ciphertext is authenticated.
pub fn keystore_info(path: &Path, password: &str) -> Result<KeystoreInfo, KeystoreError> {
    Ok(unlock_keystore(path, password)?.info.clone())
}

fn derive_key(password: &str, salt: &[u8], kdf: KdfParams) -> Result<[u8; KEY_LEN], KeystoreError> {
    let params = Params::new(
        kdf.memory_kib,
        kdf.iterations,
        kdf.parallelism,
        Some(KEY_LEN),
    )
    .map_err(|e| KeystoreError::Crypto(e.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| KeystoreError::Crypto(e.to_string()))?;
    Ok(key)
}

fn decode_fixed<const N: usize>(hex_str: &str) -> Result<[u8; N], KeystoreError> {
    let raw = hex::decode(hex_str).map_err(|e| KeystoreError::Format(e.to_string()))?;
    raw.try_into()
        .map_err(|_| KeystoreError::Format(format!("expected {N} bytes")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("zov-ks-{nanos}.keystore.json"))
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let path = temp_path();
        let secrets = PartySecrets::generate();
        let share = *secrets.adaptor_share();
        init_keystore(InitKeystoreRequest {
            path: &path,
            password: "correct horse",
            label: "maker",
            role: SwapRole::Maker,
            kdf: KdfParams::for_tests(),
            kas_pubkey_hex: "aa".repeat(32),
            adaptor_commit_hex: "bb".repeat(32),
            secrets,
        })
        .unwrap();
        let unlocked = unlock_keystore(&path, "correct horse").unwrap();
        assert_eq!(unlocked.secrets().adaptor_share(), &share);
        assert_eq!(unlocked.info.label, "maker");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn wrong_password_is_rejected() {
        let path = temp_path();
        init_keystore(InitKeystoreRequest {
            path: &path,
            password: "right-password",
            label: "taker",
            role: SwapRole::Taker,
            kdf: KdfParams::for_tests(),
            kas_pubkey_hex: "aa".repeat(32),
            adaptor_commit_hex: "bb".repeat(32),
            secrets: PartySecrets::generate(),
        })
        .unwrap();
        let err = unlock_keystore(&path, "wrong-password").unwrap_err();
        assert!(matches!(err, KeystoreError::WrongPassword));
        let _ = fs::remove_file(&path);
    }
}
