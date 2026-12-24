//! 252-bit swap scalars valid on both secp256k1 and Pallas without modular wrap.

use ff::PrimeField;
use group::Group;
use pasta_curves::pallas;
use secp256k1::{PublicKey, Secp256k1, SecretKey};
use zeroize::{Zeroize, ZeroizeOnDrop};
use zovereign_core::{Result, SwapError};

/// Non-zero scalar in `1 <= x < 2^252`.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SwapScalar {
    le_bytes: [u8; 32],
}

impl SwapScalar {
    pub fn random() -> Self {
        let mut rng = rand::thread_rng();
        loop {
            let mut le = [0u8; 32];
            rand::RngCore::fill_bytes(&mut rng, &mut le);
            le[31] &= 0x0F;
            if le.iter().any(|b| *b != 0) {
                return Self { le_bytes: le };
            }
        }
    }

    pub fn from_le_bytes(le_bytes: [u8; 32]) -> Result<Self> {
        if le_bytes[31] & 0xF0 != 0 {
            return Err(SwapError::Crypto("swap scalar must be < 2^252".into()));
        }
        if le_bytes.iter().all(|b| *b == 0) {
            return Err(SwapError::Crypto("swap scalar cannot be zero".into()));
        }
        Ok(Self { le_bytes })
    }

    pub fn from_le_hex(hex_str: &str) -> Result<Self> {
        let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
        let bytes: [u8; 32] = raw
            .try_into()
            .map_err(|_| SwapError::Crypto("swap scalar must be 32 bytes".into()))?;
        Self::from_le_bytes(bytes)
    }

    pub fn to_le_bytes(&self) -> [u8; 32] {
        self.le_bytes
    }

    pub fn to_le_hex(&self) -> String {
        hex::encode(self.le_bytes)
    }

    pub fn to_be_bytes(&self) -> [u8; 32] {
        let mut be = self.le_bytes;
        be.reverse();
        be
    }

    pub fn to_secp_secret(&self) -> Result<SecretKey> {
        SecretKey::from_slice(&self.to_be_bytes()).map_err(|e| SwapError::Crypto(e.to_string()))
    }

    pub fn to_secp_pubkey(&self) -> Result<PublicKey> {
        let secp = Secp256k1::new();
        Ok(PublicKey::from_secret_key(&secp, &self.to_secp_secret()?))
    }

    pub fn to_pallas_scalar(&self) -> Result<pallas::Scalar> {
        Option::<pallas::Scalar>::from(pallas::Scalar::from_repr(self.le_bytes))
            .ok_or_else(|| SwapError::Crypto("swap scalar is not a canonical Pallas scalar".into()))
    }

    /// Add two 252-bit shares. The sum is reduced only as a Pallas/secp integer add
    /// of values that individually fit in 252 bits; the sum may exceed 252 bits but
    /// still fits both curve orders.
    pub fn wrapping_add(a: &Self, b: &Self) -> Result<CombinedShare> {
        let sa = a.to_pallas_scalar()?;
        let sb = b.to_pallas_scalar()?;
        Ok(CombinedShare { scalar: sa + sb })
    }
}

impl std::fmt::Debug for SwapScalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SwapScalar(..)")
    }
}

impl PartialEq for SwapScalar {
    fn eq(&self, other: &Self) -> bool {
        self.le_bytes == other.le_bytes
    }
}

impl Eq for SwapScalar {}

/// Sum of two adaptor shares used to spend the simulated 2-of-2 ZKAS note.
#[derive(Clone)]
pub struct CombinedShare {
    scalar: pallas::Scalar,
}

impl CombinedShare {
    pub fn pallas_scalar(&self) -> pallas::Scalar {
        self.scalar
    }
}

pub fn pallas_base() -> pallas::Point {
    pallas::Point::generator()
}

pub fn pallas_mul_base(scalar: &SwapScalar) -> Result<pallas::Point> {
    Ok(pallas_base() * scalar.to_pallas_scalar()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_and_overflow() {
        assert!(SwapScalar::from_le_bytes([0u8; 32]).is_err());
        let mut high = [1u8; 32];
        high[31] = 0x10;
        assert!(SwapScalar::from_le_bytes(high).is_err());
    }
}
