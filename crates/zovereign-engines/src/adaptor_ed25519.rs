//! Local/simnet Ed25519 adaptor signatures for the XMR↔ZKAS adapter.
//!
//! This is a protocol simulation of a Schnorr-style adaptor on Ed25519. It is
//! not a live Monero CLSAG implementation and must not be used with mainnet XMR.

use curve25519_dalek::constants::ED25519_BASEPOINT_POINT;
use curve25519_dalek::edwards::{CompressedEdwardsY, EdwardsPoint};
use curve25519_dalek::scalar::Scalar;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use zovereign_core::{Result, SwapError};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EdAdaptorSignature {
    pub r_prime_hex: String,
    pub r_adapt_hex: String,
    pub s_prime_hex: String,
}

pub fn pubkey_from_secret(secret: &Scalar) -> EdwardsPoint {
    ED25519_BASEPOINT_POINT * secret
}

pub fn point_hex(point: &EdwardsPoint) -> String {
    hex::encode(point.compress().to_bytes())
}

pub fn parse_point(hex_str: &str) -> Result<EdwardsPoint> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    let bytes: [u8; 32] = raw
        .try_into()
        .map_err(|_| SwapError::Crypto("Ed25519 point must be 32 bytes".into()))?;
    CompressedEdwardsY(bytes)
        .decompress()
        .ok_or_else(|| SwapError::Crypto("invalid Ed25519 point".into()))
}

pub fn scalar_from_bytes(bytes: [u8; 32]) -> Scalar {
    Scalar::from_bytes_mod_order(bytes)
}

pub fn random_scalar() -> Scalar {
    let mut rng = rand::thread_rng();
    loop {
        let mut buf = [0u8; 32];
        rng.fill_bytes(&mut buf);
        let scalar = Scalar::from_bytes_mod_order(buf);
        if scalar != Scalar::ZERO {
            return scalar;
        }
    }
}

fn challenge(r: &EdwardsPoint, pk: &EdwardsPoint, msg: &[u8; 32]) -> Scalar {
    let mut hasher = Sha512::new();
    hasher.update(b"ZOV_ED25519_ADAPTOR_V1");
    hasher.update(r.compress().as_bytes());
    hasher.update(pk.compress().as_bytes());
    hasher.update(msg);
    Scalar::from_hash(hasher)
}

/// Create an adaptor pre-signature encrypted under `adaptor_pub = t * G`.
pub fn encrypt_adaptor(
    signer: &Scalar,
    adaptor_pub: &EdwardsPoint,
    msg: &[u8; 32],
) -> Result<EdAdaptorSignature> {
    let pk = pubkey_from_secret(signer);
    let k = random_scalar();
    let r_prime = pubkey_from_secret(&k);
    let r_adapt = r_prime + adaptor_pub;
    let e = challenge(&r_adapt, &pk, msg);
    let s_prime = k + e * signer;
    Ok(EdAdaptorSignature {
        r_prime_hex: point_hex(&r_prime),
        r_adapt_hex: point_hex(&r_adapt),
        s_prime_hex: hex::encode(s_prime.to_bytes()),
    })
}

pub fn verify_adaptor(
    sig: &EdAdaptorSignature,
    signer_pub: &EdwardsPoint,
    adaptor_pub: &EdwardsPoint,
    msg: &[u8; 32],
) -> Result<()> {
    let r_prime = parse_point(&sig.r_prime_hex)?;
    let r_adapt = parse_point(&sig.r_adapt_hex)?;
    if r_prime + adaptor_pub != r_adapt {
        return Err(SwapError::Crypto("Ed25519 adaptor R'+T mismatch".into()));
    }
    let s_prime = parse_scalar(&sig.s_prime_hex)?;
    let e = challenge(&r_adapt, signer_pub, msg);
    let lhs = pubkey_from_secret(&s_prime);
    let rhs = r_prime + signer_pub * e;
    if lhs != rhs {
        return Err(SwapError::Crypto(
            "Ed25519 adaptor pre-signature verification failed".into(),
        ));
    }
    Ok(())
}

pub fn complete_adaptor(sig: &EdAdaptorSignature, adaptor_secret: &Scalar) -> Result<[u8; 64]> {
    let s_prime = parse_scalar(&sig.s_prime_hex)?;
    let s_final = s_prime + adaptor_secret;
    let r_adapt = parse_point(&sig.r_adapt_hex)?;
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(r_adapt.compress().as_bytes());
    out[32..].copy_from_slice(&s_final.to_bytes());
    Ok(out)
}

pub fn recover_adaptor_secret(pre: &EdAdaptorSignature, published: &[u8; 64]) -> Result<Scalar> {
    let r_adapt = parse_point(&pre.r_adapt_hex)?;
    if published[..32] != r_adapt.compress().to_bytes() {
        return Err(SwapError::Crypto(
            "published Ed25519 signature R does not match adaptor".into(),
        ));
    }
    let s_prime = parse_scalar(&pre.s_prime_hex)?;
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&published[32..]);
    let s_final = Scalar::from_canonical_bytes(s_bytes)
        .into_option()
        .ok_or_else(|| SwapError::Crypto("published Ed25519 s is not canonical".into()))?;
    Ok(s_final - s_prime)
}

pub fn verify_completed(
    published: &[u8; 64],
    signer_pub: &EdwardsPoint,
    msg: &[u8; 32],
) -> Result<()> {
    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&published[..32]);
    let r = CompressedEdwardsY(r_bytes)
        .decompress()
        .ok_or_else(|| SwapError::Crypto("invalid completed R".into()))?;
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&published[32..]);
    let s = Scalar::from_canonical_bytes(s_bytes)
        .into_option()
        .ok_or_else(|| SwapError::Crypto("invalid completed s".into()))?;
    let e = challenge(&r, signer_pub, msg);
    if pubkey_from_secret(&s) != r + signer_pub * e {
        return Err(SwapError::Crypto(
            "completed Ed25519 signature verification failed".into(),
        ));
    }
    Ok(())
}

fn parse_scalar(hex_str: &str) -> Result<Scalar> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    let bytes: [u8; 32] = raw
        .try_into()
        .map_err(|_| SwapError::Crypto("Ed25519 scalar must be 32 bytes".into()))?;
    Scalar::from_canonical_bytes(bytes)
        .into_option()
        .ok_or_else(|| SwapError::Crypto("non-canonical Ed25519 scalar".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ed25519_adaptor_roundtrip() {
        let signer = random_scalar();
        let adaptor = random_scalar();
        let adaptor_pub = pubkey_from_secret(&adaptor);
        let msg = [7u8; 32];
        let pre = encrypt_adaptor(&signer, &adaptor_pub, &msg).unwrap();
        verify_adaptor(&pre, &pubkey_from_secret(&signer), &adaptor_pub, &msg).unwrap();
        let published = complete_adaptor(&pre, &adaptor).unwrap();
        verify_completed(&published, &pubkey_from_secret(&signer), &msg).unwrap();
        let recovered = recover_adaptor_secret(&pre, &published).unwrap();
        assert_eq!(recovered, adaptor);
    }
}
