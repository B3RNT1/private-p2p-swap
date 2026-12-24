use crate::error::Result;
use crate::session::SwapSession;

/// Receipt returned after a successful lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockReceipt {
    pub swap_id: String,
    pub kas_lock_id: Option<String>,
    pub zkas_lock_id: Option<String>,
}

/// Receipt returned after a successful claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimReceipt {
    pub swap_id: String,
    pub claimed_asset: String,
    pub destination: String,
}

/// Receipt returned after a successful timeout refund.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundReceipt {
    pub swap_id: String,
    pub refunded_asset: String,
    pub destination: String,
}

/// Shared engine boundary from SPEC.md §3.
///
/// Chain-specific adapters implement this trait so later BTC, XMR, ZEC, ZMR,
/// SOL, and ETH engines can plug into the same coordinator.
pub trait SwapEngine {
    type Offer;
    type Session;

    fn prepare(&self, offer: &Self::Offer) -> Result<Self::Session>;
    fn lock(&self, session: &mut Self::Session) -> Result<LockReceipt>;
    fn verify_counterparty(&self, session: &Self::Session) -> Result<()>;
    fn claim(&self, session: &mut Self::Session) -> Result<ClaimReceipt>;
    fn refund(&self, session: &mut Self::Session) -> Result<RefundReceipt>;
}

/// Convenience alias used by the KAS↔ZKAS adapter.
pub type CoreSession = SwapSession;
