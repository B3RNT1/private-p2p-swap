//! BIP-340 Schnorr adaptor signatures on secp256k1.
//!
//! This is an original local/simnet implementation of the adaptor algebra used
//! by KAS claims and refunds. Live Kaspa VM execution is out of scope here; see
//! [`crate::live_boundary`].

use rand::RngCore;
use secp256k1::schnorr::Signature as Bip340Signature;
use secp256k1::{Message, Parity, PublicKey, Scalar, Secp256k1, SecretKey, XOnlyPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zovereign_core::{Result, SwapError};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdaptorSignature {
    pub r_prime_hex: String,
    pub r_x_hex: String,
    pub t_negated: bool,
    pub s_prime_hex: String,
}

impl AdaptorSignature {
    pub fn to_hex_blob(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| SwapError::Crypto(e.to_string()))
    }

    pub fn from_hex_blob(blob: &str) -> Result<Self> {
        serde_json::from_str(blob).map_err(|e| SwapError::Crypto(e.to_string()))
    }
}

fn tagged_challenge(r_x: &[u8; 32], pk_x: &[u8; 32], msg: &[u8; 32]) -> Result<SecretKey> {
    let tag = Sha256::digest(b"BIP0340/challenge");
    let mut hasher = Sha256::new();
    hasher.update(tag);
    hasher.update(tag);
    hasher.update(r_x);
    hasher.update(pk_x);
    hasher.update(msg);
    let digest: [u8; 32] = hasher.finalize().into();
    SecretKey::from_slice(&digest).map_err(|e| SwapError::Crypto(format!("challenge: {e}")))
}

fn even_key(signer: &SecretKey) -> (SecretKey, XOnlyPublicKey) {
    let secp = Secp256k1::new();
    let pk = PublicKey::from_secret_key(&secp, signer);
    let (xonly, parity) = pk.x_only_public_key();
    if parity == Parity::Odd {
        (signer.negate(), xonly)
    } else {
        (*signer, xonly)
    }
}

fn random_nonce() -> SecretKey {
    let mut rng = rand::thread_rng();
    loop {
        let mut buf = [0u8; 32];
        rng.fill_bytes(&mut buf);
        if let Ok(sk) = SecretKey::from_slice(&buf) {
            return sk;
        }
    }
}

fn add_secret(a: &SecretKey, b: &SecretKey) -> Result<SecretKey> {
    let tweak = Scalar::from_be_bytes(b.secret_bytes())
        .map_err(|e| SwapError::Crypto(format!("scalar add: {e}")))?;
    a.add_tweak(&tweak)
        .map_err(|e| SwapError::Crypto(format!("scalar add tweak: {e}")))
}

fn mul_secret(a: &SecretKey, b: &SecretKey) -> Result<SecretKey> {
    let tweak = Scalar::from_be_bytes(b.secret_bytes())
        .map_err(|e| SwapError::Crypto(format!("scalar mul: {e}")))?;
    a.mul_tweak(&tweak)
        .map_err(|e| SwapError::Crypto(format!("scalar mul tweak: {e}")))
}

fn parse_pubkey(hex_str: &str) -> Result<PublicKey> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    PublicKey::from_slice(&raw).map_err(|e| SwapError::Crypto(e.to_string()))
}

fn parse_secret(hex_str: &str) -> Result<SecretKey> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    SecretKey::from_slice(&raw).map_err(|e| SwapError::Crypto(e.to_string()))
}

fn parse_r_x(hex_str: &str) -> Result<[u8; 32]> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    raw.try_into()
        .map_err(|_| SwapError::Crypto("r_x must be 32 bytes".into()))
}

/// Create an adaptor pre-signature encrypted under `adaptor_pub = t * G`.
pub fn encrypt_adaptor(
    signer: &SecretKey,
    adaptor_pub: &PublicKey,
    msg: &[u8; 32],
) -> Result<AdaptorSignature> {
    let secp = Secp256k1::new();
    let (d_even, pk_xonly) = even_key(signer);
    let pk_x = pk_xonly.serialize();

    loop {
        let k_raw = random_nonce();
        let r_prime = PublicKey::from_secret_key(&secp, &k_raw);
        let Ok(r_sum) = r_prime.combine(adaptor_pub) else {
            continue;
        };
        let (r_xonly, r_parity) = r_sum.x_only_public_key();
        let r_x = r_xonly.serialize();
        let (k_eff, t_negated) = if r_parity == Parity::Odd {
            (k_raw.negate(), true)
        } else {
            (k_raw, false)
        };
        let e = tagged_challenge(&r_x, &pk_x, msg)?;
        let ed = mul_secret(&e, &d_even)?;
        let Ok(s_prime) = add_secret(&k_eff, &ed) else {
            continue;
        };
        return Ok(AdaptorSignature {
            r_prime_hex: hex::encode(r_prime.serialize()),
            r_x_hex: hex::encode(r_x),
            t_negated,
            s_prime_hex: hex::encode(s_prime.secret_bytes()),
        });
    }
}

/// Verify an adaptor pre-signature without the adaptor secret.
pub fn verify_adaptor(
    sig: &AdaptorSignature,
    signer_xonly: &XOnlyPublicKey,
    adaptor_pub: &PublicKey,
    msg: &[u8; 32],
) -> Result<()> {
    let secp = Secp256k1::new();
    let r_prime = parse_pubkey(&sig.r_prime_hex)?;
    let r_x = parse_r_x(&sig.r_x_hex)?;
    let s_prime = parse_secret(&sig.s_prime_hex)?;

    let r_sum = r_prime
        .combine(adaptor_pub)
        .map_err(|e| SwapError::Crypto(format!("R'+T: {e}")))?;
    let (r_xonly, r_parity) = r_sum.x_only_public_key();
    if r_xonly.serialize() != r_x {
        return Err(SwapError::Crypto("adaptor R.x mismatch".into()));
    }
    if (r_parity == Parity::Odd) != sig.t_negated {
        return Err(SwapError::Crypto("adaptor parity flag mismatch".into()));
    }

    let pk_x = signer_xonly.serialize();
    let pk_even = PublicKey::from_x_only_public_key(*signer_xonly, Parity::Even);
    let e = tagged_challenge(&r_x, &pk_x, msg)?;
    let r_prime_eff = if sig.t_negated {
        r_prime.negate(&secp)
    } else {
        r_prime
    };
    let lhs = PublicKey::from_secret_key(&secp, &s_prime);
    let e_tweak =
        Scalar::from_be_bytes(e.secret_bytes()).map_err(|e| SwapError::Crypto(e.to_string()))?;
    let ep = pk_even
        .mul_tweak(&secp, &e_tweak)
        .map_err(|e| SwapError::Crypto(e.to_string()))?;
    let rhs = r_prime_eff
        .combine(&ep)
        .map_err(|e| SwapError::Crypto(e.to_string()))?;
    if lhs != rhs {
        return Err(SwapError::Crypto(
            "adaptor pre-signature verification failed".into(),
        ));
    }
    Ok(())
}

/// Complete a BIP-340 signature using the adaptor secret `t`.
pub fn complete_adaptor(sig: &AdaptorSignature, adaptor_secret: &SecretKey) -> Result<[u8; 64]> {
    let s_prime = parse_secret(&sig.s_prime_hex)?;
    let r_x = parse_r_x(&sig.r_x_hex)?;
    let s_final = if sig.t_negated {
        add_secret(&s_prime, &adaptor_secret.negate())?
    } else {
        add_secret(&s_prime, adaptor_secret)?
    };
    let mut raw = [0u8; 64];
    raw[..32].copy_from_slice(&r_x);
    raw[32..].copy_from_slice(&s_final.secret_bytes());
    Ok(raw)
}

/// Recover adaptor secret `t` from a pre-signature and the published signature.
pub fn recover_adaptor_secret(pre: &AdaptorSignature, published: &[u8; 64]) -> Result<SecretKey> {
    let r_x = parse_r_x(&pre.r_x_hex)?;
    if published[..32] != r_x {
        return Err(SwapError::Crypto(
            "published signature R.x does not match pre-sig".into(),
        ));
    }
    let s_prime = parse_secret(&pre.s_prime_hex)?;
    let s_final = SecretKey::from_slice(&published[32..])
        .map_err(|e| SwapError::Crypto(format!("published s: {e}")))?;
    if pre.t_negated {
        add_secret(&s_prime, &s_final.negate())
    } else {
        add_secret(&s_final, &s_prime.negate())
    }
}

pub fn sign_bip340(sk: &SecretKey, msg: &[u8; 32]) -> [u8; 64] {
    let secp = Secp256k1::new();
    let kp = secp256k1::Keypair::from_secret_key(&secp, sk);
    let m = Message::from_digest(*msg);
    *secp.sign_schnorr(&m, &kp).as_ref()
}

pub fn verify_bip340(sig: &[u8; 64], msg: &[u8; 32], pk: &XOnlyPublicKey) -> Result<()> {
    let secp = Secp256k1::verification_only();
    let signature =
        Bip340Signature::from_slice(sig).map_err(|e| SwapError::Crypto(e.to_string()))?;
    let m = Message::from_digest(*msg);
    secp.verify_schnorr(&signature, &m, pk)
        .map_err(|e| SwapError::Crypto(format!("BIP-340 verify: {e}")))
}

pub fn xonly_from_secret(sk: &SecretKey) -> XOnlyPublicKey {
    let secp = Secp256k1::new();
    sk.x_only_public_key(&secp).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scalar::SwapScalar;

    #[test]
    fn adaptor_roundtrip_recovers_secret_and_verifies() {
        let mut saw_even = false;
        let mut saw_odd = false;
        for round in 0..24u8 {
            let signer = SwapScalar::random().to_secp_secret().unwrap();
            let adaptor = SwapScalar::random();
            let adaptor_sk = adaptor.to_secp_secret().unwrap();
            let adaptor_pk = adaptor.to_secp_pubkey().unwrap();
            let msg = [round; 32];
            let pre = encrypt_adaptor(&signer, &adaptor_pk, &msg).unwrap();
            verify_adaptor(&pre, &xonly_from_secret(&signer), &adaptor_pk, &msg).unwrap();
            if pre.t_negated {
                saw_odd = true;
            } else {
                saw_even = true;
            }
            let published = complete_adaptor(&pre, &adaptor_sk).unwrap();
            verify_bip340(&published, &msg, &xonly_from_secret(&signer)).unwrap();
            let recovered = recover_adaptor_secret(&pre, &published).unwrap();
            assert_eq!(recovered.secret_bytes(), adaptor_sk.secret_bytes());
        }
        assert!(saw_even && saw_odd, "need both R parities");
    }
}
