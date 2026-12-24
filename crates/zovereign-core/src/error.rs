use thiserror::Error;

/// Errors shared by swap engines, offers, journals, and network guardrails.
#[derive(Debug, Error)]
pub enum SwapError {
    #[error("mainnet is refused in this prototype: {0}")]
    MainnetRefused(String),

    #[error("unsupported or unknown network: {0}")]
    UnknownNetwork(String),

    #[error("invalid address for {network}: {reason}")]
    InvalidAddress { network: String, reason: String },

    #[error("invalid offer: {0}")]
    InvalidOffer(String),

    #[error("illegal session transition from {from} via {action}")]
    IllegalTransition { from: String, action: String },

    #[error("counterparty verification failed: {0}")]
    CounterpartyVerification(String),

    #[error("timeout has not elapsed for {0}")]
    TimeoutNotElapsed(String),

    #[error("recovery journal error: {0}")]
    Journal(String),

    #[error("cryptographic failure: {0}")]
    Crypto(String),

    #[error("ledger error: {0}")]
    Ledger(String),

    #[error("keystore error: {0}")]
    Keystore(String),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, SwapError>;
