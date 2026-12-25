//! Multi-coin `SwapEngine` registry and local/simnet adapters.
//!
//! `kas-zkas` reuses the dedicated adaptor-signature engine. `btc-zkas`,
//! `xmr-zkas`, `zec-zkas`, `zmr-zkas`, and `usdt-zkas` are honest local/simnet
//! protocol simulations with documented live RPC boundaries. Mainnet is refused.

pub mod adaptor_ed25519;
pub mod demo;
pub mod engine;
pub mod ledger;
pub mod live_boundary;
pub mod registry;

pub use demo::{
    demo_offer, demo_password, placeholder_base_address, placeholder_quote_address, run_pair_demo,
    sample_mainnet_address, PairDemoKind, PairDemoReport,
};
pub use engine::{PairBoard, PairEngine, PairPublicSetup};
pub use ledger::PairLedger;
pub use live_boundary::{INTEGRATION_NOTE, LIVE_RPC_ENABLED};
pub use registry::{format_pair_table, EngineRegistry};
