//! Simulated 2-of-2 shielded note lock.
//!
//! Live ZKAS uses Orchard SpendAuth 2-of-2 (`ak_A + ak_B`) as demonstrated by
//! RKKasZkasSwap. This local engine keeps the same share algebra on Pallas
//! without Halo 2 proving or gRPC.

use group::{Group, GroupEncoding};
use pasta_curves::pallas;
use zovereign_core::{Result, SwapError};

use crate::scalar::{pallas_mul_base, CombinedShare, SwapScalar};

#[derive(Clone, Debug)]
pub struct SharedNoteLock {
    pub ak_shared_hex: String,
    pub address_payload_hex: String,
}

pub fn share_point(share: &SwapScalar) -> Result<pallas::Point> {
    pallas_mul_base(share)
}

pub fn combine_shares(ak_a: &pallas::Point, ak_b: &pallas::Point) -> Result<pallas::Point> {
    if bool::from(ak_a.is_identity()) || bool::from(ak_b.is_identity()) {
        return Err(SwapError::Crypto(
            "individual adaptor shares cannot be the identity".into(),
        ));
    }
    let combined = *ak_a + *ak_b;
    if bool::from(combined.is_identity()) {
        return Err(SwapError::Crypto(
            "combined 2-of-2 note key cannot be the identity".into(),
        ));
    }
    Ok(combined)
}

pub fn lock_from_shares(share_a: &SwapScalar, share_b: &SwapScalar) -> Result<SharedNoteLock> {
    let ak_a = share_point(share_a)?;
    let ak_b = share_point(share_b)?;
    lock_from_points(&ak_a, &ak_b)
}

pub fn lock_from_points(ak_a: &pallas::Point, ak_b: &pallas::Point) -> Result<SharedNoteLock> {
    let combined = combine_shares(ak_a, ak_b)?;
    let bytes = combined.to_bytes();
    Ok(SharedNoteLock {
        ak_shared_hex: hex::encode(bytes),
        address_payload_hex: hex::encode(bytes),
    })
}

pub fn spend_with_shares(
    lock: &SharedNoteLock,
    share_a: &SwapScalar,
    share_b: &SwapScalar,
) -> Result<()> {
    let combined = SwapScalar::wrapping_add(share_a, share_b)?;
    spend_with_combined(lock, &combined)
}

pub fn spend_with_combined(lock: &SharedNoteLock, combined: &CombinedShare) -> Result<()> {
    let point = pallas::Point::generator() * combined.pallas_scalar();
    let bytes = point.to_bytes();
    if hex::encode(bytes) != lock.ak_shared_hex {
        return Err(SwapError::Crypto(
            "reconstructed 2-of-2 spend key does not match the locked note".into(),
        ));
    }
    Ok(())
}

pub fn parse_point(hex_str: &str) -> Result<pallas::Point> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    let bytes: [u8; 32] = raw
        .try_into()
        .map_err(|_| SwapError::Crypto("Pallas point must be 32 bytes".into()))?;
    Option::<pallas::Point>::from(pallas::Point::from_bytes(&bytes))
        .ok_or_else(|| SwapError::Crypto("invalid Pallas point encoding".into()))
}

pub fn point_hex(point: &pallas::Point) -> String {
    hex::encode(point.to_bytes())
}
