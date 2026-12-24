//! Shared Zovereign Swap core: engine trait, session state, offers, networks, journals.
//!
//! This crate is testnet / simnet / local-simulation only. Mainnet network names
//! and `kaspa:` / `zkas:` address prefixes are refused.

pub mod engine;
pub mod error;
pub mod journal;
pub mod network;
pub mod offer;
pub mod session;

pub use engine::{ClaimReceipt, CoreSession, LockReceipt, RefundReceipt, SwapEngine};
pub use error::{Result, SwapError};
pub use journal::{RecoveryJournal, JOURNAL_SCHEMA_VERSION};
pub use network::{format_address, reject_mainnet_address, validate_address, AddressKind, Network};
pub use offer::{MakerSide, SwapOffer, OFFER_HRP, OFFER_VERSION};
pub use session::{SwapRole, SwapSession, SwapState};
