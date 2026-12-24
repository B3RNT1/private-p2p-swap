use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};
use crate::offer::SwapOffer;

/// Role of a local peer in a two-party swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwapRole {
    Maker,
    Taker,
}

/// Typed swap session state machine.
///
/// Funds must never be locked before [`SwapState::JournalPersisted`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwapState {
    Offered,
    Prepared,
    JournalPersisted,
    ZkasLocked,
    KasLocked,
    CounterpartyVerified,
    KasClaimed,
    Settled,
    Refunded,
    Aborted,
}

impl SwapState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offered => "offered",
            Self::Prepared => "prepared",
            Self::JournalPersisted => "journal_persisted",
            Self::ZkasLocked => "zkas_locked",
            Self::KasLocked => "kas_locked",
            Self::CounterpartyVerified => "counterparty_verified",
            Self::KasClaimed => "kas_claimed",
            Self::Settled => "settled",
            Self::Refunded => "refunded",
            Self::Aborted => "aborted",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Settled | Self::Refunded | Self::Aborted)
    }
}

impl std::fmt::Display for SwapState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Per-peer swap session tracked by a [`crate::engine::SwapEngine`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SwapSession {
    pub swap_id: String,
    pub role: SwapRole,
    pub state: SwapState,
    pub offer: SwapOffer,
    pub kas_lock_id: Option<String>,
    pub zkas_lock_id: Option<String>,
    pub revealed_secret_hex: Option<String>,
}

impl SwapSession {
    pub fn new(swap_id: String, role: SwapRole, offer: SwapOffer) -> Self {
        Self {
            swap_id,
            role,
            state: SwapState::Offered,
            offer,
            kas_lock_id: None,
            zkas_lock_id: None,
            revealed_secret_hex: None,
        }
    }

    pub fn transition(&mut self, action: &str, next: SwapState) -> Result<()> {
        if !allowed(self.state, next) {
            return Err(SwapError::IllegalTransition {
                from: self.state.to_string(),
                action: action.to_string(),
            });
        }
        self.state = next;
        Ok(())
    }
}

fn allowed(from: SwapState, to: SwapState) -> bool {
    use SwapState::*;
    matches!(
        (from, to),
        (Offered, Prepared)
            | (Prepared, JournalPersisted)
            | (JournalPersisted, ZkasLocked)
            | (ZkasLocked, KasLocked)
            | (ZkasLocked, Refunded)
            | (KasLocked, CounterpartyVerified)
            | (KasLocked, Refunded)
            | (CounterpartyVerified, KasClaimed)
            | (CounterpartyVerified, Refunded)
            | (KasClaimed, Settled)
            | (KasClaimed, Refunded)
            | (Prepared, Aborted)
            | (JournalPersisted, Aborted)
            | (Offered, Aborted)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Network;
    use crate::offer::{MakerSide, OFFER_VERSION};

    fn dummy_offer() -> SwapOffer {
        SwapOffer {
            version: OFFER_VERSION,
            offer_id: "s".into(),
            network: Network::LocalSim,
            pair: crate::pair::SwapPair::KasZkas,
            maker_side: MakerSide::SellZkas,
            kas_amount_sompi: 1,
            zkas_amount_zats: 1,
            maker_kas_address: "kaspasim:aa".into(),
            maker_zkas_address: "zkassim:bb".into(),
            t_kas_refund_secs: 10,
            t_zkas_refund_secs: 20,
            created_unix: 1,
        }
    }

    #[test]
    fn rejects_lock_before_journal() {
        let mut session = SwapSession::new("id".into(), SwapRole::Maker, dummy_offer());
        session.transition("prepare", SwapState::Prepared).unwrap();
        let err = session
            .transition("lock", SwapState::ZkasLocked)
            .unwrap_err();
        assert!(matches!(err, SwapError::IllegalTransition { .. }));
    }
}
