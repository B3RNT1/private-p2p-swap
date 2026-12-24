//! Length-prefixed JSON messages exchanged by maker and taker.

use serde::{Deserialize, Serialize};
use zovereign_core::{LockReceipt, Result, SwapError, SwapOffer, SwapPair, SwapRole};
use zovereign_engines::engine::PairPublicSetup;

pub const ALPN: &[u8] = b"zovereign-swap/0.1";
const MAX_FRAME: usize = 1_048_576;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SwapMessage {
    Hello {
        pair: SwapPair,
        role: SwapRole,
        offer: SwapOffer,
    },
    Setup {
        setup: WireSetup,
    },
    HandshakeReady,
    JournalPersisted,
    QuoteLocked {
        receipt: WireLockReceipt,
        note_hex: String,
    },
    BaseLocked {
        receipt: WireLockReceipt,
        buy_adaptor_json: String,
    },
    BaseClaimed {
        signature_hex: String,
    },
    QuoteClaimed,
    Abort {
        reason: String,
    },
    Refunded {
        asset: String,
    },
    Complete,
    Done,
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireSetup {
    pub role: SwapRole,
    pub base_address: String,
    pub quote_address: String,
    pub spend_pub_hex: String,
    pub adaptor_curve_hex: String,
    pub adaptor_pallas_hex: String,
    pub refund_adaptor_json: Option<String>,
}

impl From<PairPublicSetup> for WireSetup {
    fn from(setup: PairPublicSetup) -> Self {
        Self {
            role: setup.role,
            base_address: setup.base_address,
            quote_address: setup.quote_address,
            spend_pub_hex: setup.spend_pub_hex,
            adaptor_curve_hex: setup.adaptor_curve_hex,
            adaptor_pallas_hex: setup.adaptor_pallas_hex,
            refund_adaptor_json: None,
        }
    }
}

impl From<WireSetup> for PairPublicSetup {
    fn from(setup: WireSetup) -> Self {
        Self {
            role: setup.role,
            base_address: setup.base_address,
            quote_address: setup.quote_address,
            spend_pub_hex: setup.spend_pub_hex,
            adaptor_curve_hex: setup.adaptor_curve_hex,
            adaptor_pallas_hex: setup.adaptor_pallas_hex,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireLockReceipt {
    pub swap_id: String,
    pub kas_lock_id: Option<String>,
    pub zkas_lock_id: Option<String>,
}

impl From<LockReceipt> for WireLockReceipt {
    fn from(receipt: LockReceipt) -> Self {
        Self {
            swap_id: receipt.swap_id,
            kas_lock_id: receipt.kas_lock_id,
            zkas_lock_id: receipt.zkas_lock_id,
        }
    }
}

pub async fn write_message(
    send: &mut iroh::endpoint::SendStream,
    message: &SwapMessage,
) -> Result<()> {
    let bytes = serde_json::to_vec(message).map_err(|e| SwapError::Other(e.to_string()))?;
    if bytes.len() > MAX_FRAME {
        return Err(SwapError::Other("protocol frame exceeds 1 MiB".into()));
    }
    let len = (bytes.len() as u32).to_be_bytes();
    send.write_all(&len)
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    send.write_all(&bytes)
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    Ok(())
}

pub async fn read_message(recv: &mut iroh::endpoint::RecvStream) -> Result<SwapMessage> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf)
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(SwapError::Other(format!(
            "invalid protocol frame length {len}"
        )));
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    serde_json::from_slice(&buf).map_err(|e| SwapError::Other(e.to_string()))
}
